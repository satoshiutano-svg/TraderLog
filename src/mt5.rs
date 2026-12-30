//! MT5 account sync: statement (HTML) + CSV / JSONL / EA spool parsers, folder scanning,
//! and applying parsed data straight into SQLite. No egui types here.

use crate::db::Db;
use crate::ingest::{build_trades, pip_size, Deal};
use crate::metrics::r_multiple;
use crate::model::{Side, Trade};
use chrono::NaiveDateTime;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SourceFormat {
    #[default]
    Unknown,
    /// MT5 "Trade History Report" HTML (Positions / Deals tables) — also MT4 statements.
    Mt5Html,
    /// Generic deals CSV (MT5 Python API export, broker deal export).
    Mt5DealsCsv,
    /// CSV spool written by the bundled MQL5 EA (`time_utc` column).
    EaCsv,
    /// One-row-per-trade CSV (positions exports, broker statements, MT4/MT5 exports).
    Mt5PositionsCsv,
    /// TraderLog's own CSV export (round-trips metadata).
    TraderLogCsv,
    /// JSON-lines deal spool (one deal object per line / JSON array).
    Jsonl,
    /// Live sync straight from the broker's MT5 WebTerminal endpoint.
    Live,
}

impl SourceFormat {
    pub fn label(self) -> &'static str {
        match self {
            SourceFormat::Unknown => "Unknown file",
            SourceFormat::Mt5Html => "MT5 HTML statement",
            SourceFormat::Mt5DealsCsv => "MT5 deals CSV",
            SourceFormat::EaCsv => "MT5 EA spool (CSV)",
            SourceFormat::Mt5PositionsCsv => "Positions CSV",
            SourceFormat::TraderLogCsv => "TraderLog CSV",
            SourceFormat::Jsonl => "MT5 EA spool (JSONL)",
            SourceFormat::Live => "MT5 live",
        }
    }

    /// Short tag stored on each trade row (`trades.source`).
    pub fn source_tag(self) -> &'static str {
        match self {
            SourceFormat::Unknown => "",
            SourceFormat::Mt5Html => "MT5 HTML",
            SourceFormat::Mt5DealsCsv => "MT5 CSV",
            SourceFormat::EaCsv | SourceFormat::Jsonl => "MT5 EA",
            SourceFormat::Mt5PositionsCsv => "CSV",
            SourceFormat::TraderLogCsv => "TraderLog CSV",
            SourceFormat::Live => "MT5 live",
        }
    }
}

/// Everything one file gave us. `deals` go into the raw deal archive and are rebuilt
/// into trades; `direct_trades` are already complete rows (positions tables / exports).
#[derive(Clone, Debug, Default)]
pub struct ParsedImport {
    pub format: SourceFormat,
    pub deals: Vec<Deal>,
    pub direct_trades: Vec<Trade>,
    pub skipped: usize,
    pub warnings: Vec<String>,
    /// Account details detected in statement headers (for prefilling a new account).
    pub hint_login: String,
    pub hint_server: String,
    pub hint_broker: String,
    pub hint_currency: String,
    pub has_meta: bool,
}

impl ParsedImport {
    pub fn is_empty(&self) -> bool {
        self.deals.is_empty() && self.direct_trades.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct ImportOutcome {
    pub new_trades: usize,
    pub updated_trades: usize,
    pub deals_stored: usize,
    pub skipped: usize,
}

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    pub size: i64,
    pub mtime_ms: i64,
}

// ---------------------------------------------------------------------------
// Text decoding + CSV + number/date helpers
// ---------------------------------------------------------------------------

/// Decode statement bytes: UTF-16 (BOM or zero-byte pattern), UTF-8 BOM, or lossy UTF-8.
pub fn decode_text(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        return utf16(bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])));
    }
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        return utf16(bytes[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])));
    }
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    // UTF-16 without BOM: lots of zero bytes on one side.
    if bytes.len() >= 16 {
        let sample = &bytes[..bytes.len().min(512)];
        let zeros_odd = sample.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
        let zeros_even = sample.iter().step_by(2).filter(|&&b| b == 0).count();
        let pairs = sample.len() / 2;
        if pairs > 0 && zeros_odd > pairs / 3 && zeros_even < pairs / 8 {
            return utf16(bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])));
        }
        if pairs > 0 && zeros_even > pairs / 3 && zeros_odd < pairs / 8 {
            return utf16(bytes.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])));
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn utf16(units: impl Iterator<Item = u16>) -> String {
    let v: Vec<u16> = units.collect();
    String::from_utf16_lossy(&v)
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < s.len() {
        if bytes[i] == b'&' {
            let mut semi = None;
            let mut j = i + 1;
            while j < s.len() && j <= i + 12 {
                if bytes[j] == b';' {
                    semi = Some(j);
                    break;
                }
                if bytes[j] == b'&' || bytes[j] == b' ' {
                    break;
                }
                j += 1;
            }
            if let Some(semi) = semi {
                let ent = &s[i + 1..semi];
                let rep = match ent.to_ascii_lowercase().as_str() {
                    "nbsp" => Some(" ".to_string()),
                    "amp" => Some("&".to_string()),
                    "lt" => Some("<".to_string()),
                    "gt" => Some(">".to_string()),
                    "quot" => Some("\"".to_string()),
                    "apos" => Some("'".to_string()),
                    _ => {
                        if let Some(hex) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
                            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).map(|c| c.to_string())
                        } else if let Some(dec) = ent.strip_prefix('#') {
                            dec.parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string())
                        } else {
                            None
                        }
                    }
                };
                if let Some(r) = rep {
                    out.push_str(&r);
                    i = semi + 1;
                    continue;
                }
            }
        }
        // advance one utf-8 char
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Strip tags, decode entities, collapse whitespace.
fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let decoded = decode_entities(&out);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Normalize a header/label: lowercase alphanumerics separated by single spaces.
fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut last_space = true;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim().to_string()
}

/// Parse a number the way broker statements write them ("1 234.56", "1,234.56", "0,50", "(12.30)").
fn parse_num(s: &str) -> Option<f64> {
    let mut t: String = s
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}')
        .collect();
    if t.is_empty() {
        return None;
    }
    let mut neg = false;
    if t.starts_with('(') && t.ends_with(')') {
        neg = true;
        t = t[1..t.len() - 1].to_string();
    }
    // Drop currency symbols and stray characters, keep digits . , - +
    t.retain(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+'));
    if t.is_empty() {
        return None;
    }
    if neg && !t.starts_with('-') {
        t.insert(0, '-');
    }
    let has_dot = t.contains('.');
    let has_comma = t.contains(',');
    if has_dot && has_comma {
        let last_dot = t.rfind('.').unwrap();
        let last_comma = t.rfind(',').unwrap();
        if last_comma > last_dot {
            // 1.234,56 → 1234.56
            t = t.replace('.', "").replace(',', ".");
        } else {
            // 1,234.56 → 1234.56
            t = t.replace(',', "");
        }
    } else if has_comma {
        let commas = t.matches(',').count();
        let digits_after = t.len() - t.rfind(',').unwrap() - 1;
        if commas == 1 && digits_after != 3 {
            t = t.replace(',', ".");
        } else {
            t = t.replace(',', "");
        }
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn parse_opt_num(s: &str) -> Option<f64> {
    let v = parse_num(s)?;
    Some(v)
}

/// Parse a timestamp string / epoch into ms. Returns UTC-naive ms (offset not applied).
fn parse_dt_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    // numeric epoch?
    if s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == '+') {
        if let Ok(v) = s.parse::<f64>() {
            if v.is_finite() && v > 0.0 {
                if v < 1.0e11 {
                    return Some((v * 1000.0).round() as i64); // seconds
                } else if v < 1.0e14 {
                    return Some(v.round() as i64); // ms
                } else {
                    return Some((v / 1000.0).round() as i64); // microseconds
                }
            }
            return None;
        }
    }
    let mut t = s.to_string();
    if let Some(stripped) = t.strip_suffix('Z').or_else(|| t.strip_suffix('z')) {
        t = stripped.to_string();
    }
    // "2024.12.30 15:04:05" / "2024/12/30 15:04:05" → unify date separators before the time part.
    let split = t
        .find(|c: char| c == ' ' || c == 'T' || c == 't')
        .unwrap_or(t.len());
    let (date_part, rest) = t.split_at(split);
    let mut date_norm = date_part.replace('.', "-").replace('/', "-");
    let mut time_part = rest.trim_start_matches(|c: char| c == ' ' || c == 'T' || c == 't').to_string();
    // trailing timezone "+00:00" / "+0000" → drop
    if let Some(pos) = time_part.rfind(|c: char| c == '+' || (c == '-' && time_part.len() > 3)) {
        if pos >= 5 && time_part[pos + 1..].chars().all(|c| c.is_ascii_digit() || c == ':') {
            time_part.truncate(pos);
        }
    }
    let time_part = time_part.trim().to_string();
    // European day-first "30-12-2024"? swap when first group is 2 digits and last is 4 digits.
    let groups: Vec<&str> = date_norm.split('-').collect();
    if groups.len() == 3 && groups[0].len() <= 2 && groups[2].len() == 4 {
        date_norm = format!("{}-{}-{}", groups[2], groups[1], groups[0]);
    }
    let full = if time_part.is_empty() {
        date_norm
    } else {
        format!("{} {}", date_norm, time_part)
    };
    for fmt in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%d",
    ] {
        if let Ok(dt) = NaiveDateTime::parse_from_str(&full, fmt) {
            return Some(dt.and_utc().timestamp_millis());
        }
        if !full.contains(':') {
            if let Ok(d) = chrono::NaiveDate::parse_from_str(&full, fmt) {
                return Some(d.and_hms_opt(0, 0, 0)?.and_utc().timestamp_millis());
            }
        }
    }
    None
}

fn shift_tz(ms: i64, tz_mins: i32) -> i64 {
    if ms <= 0 || tz_mins == 0 {
        ms
    } else {
        ms - tz_mins as i64 * 60_000
    }
}

// ---------------------------------------------------------------------------
// CSV tokenizer
// ---------------------------------------------------------------------------

fn detect_delim(text: &str) -> char {
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("sep=") {
            if let Some(c) = rest.chars().next() {
                return c;
            }
        }
        let mut counts = [0usize; 3];
        let mut in_q = false;
        for ch in line.chars() {
            match ch {
                '"' => in_q = !in_q,
                ',' if !in_q => counts[0] += 1,
                ';' if !in_q => counts[1] += 1,
                '\t' if !in_q => counts[2] += 1,
                _ => {}
            }
        }
        if counts[1] > counts[0] && counts[1] >= counts[2] {
            return ';';
        }
        if counts[2] > counts[0] && counts[2] > counts[1] {
            return '\t';
        }
        return ',';
    }
    ','
}

fn parse_csv_rows(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_q = false;
    let mut chars = text.chars().peekable();
    let push_row = |row: &mut Vec<String>, field: &mut String, rows: &mut Vec<Vec<String>>| {
        row.push(field.trim().trim_matches('\u{feff}').to_string());
        field.clear();
        if !row.is_empty() && row.iter().any(|c| !c.is_empty()) {
            let first = row[0].trim().to_ascii_lowercase();
            if !first.starts_with('#') && !first.starts_with("sep=") {
                rows.push(std::mem::take(row));
            } else {
                row.clear();
            }
        } else {
            row.clear();
        }
    };
    while let Some(ch) = chars.next() {
        if in_q {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_q = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.trim().is_empty() => {
                    field.clear();
                    in_q = true;
                }
                c if c == delim => {
                    row.push(field.trim().to_string());
                    field.clear();
                }
                '\r' => {}
                '\n' => push_row(&mut row, &mut field, &mut rows),
                _ => field.push(ch),
            }
        }
    }
    if !field.trim().is_empty() || !row.is_empty() {
        push_row(&mut row, &mut field, &mut rows);
    }
    rows
}

fn csv_table(text: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let delim = detect_delim(text);
    let rows = parse_csv_rows(text, delim);
    let mut it = rows.into_iter();
    let header = it.next().unwrap_or_default().iter().map(|h| norm(h)).collect();
    let body = it.filter(|r| r.iter().any(|c| !c.is_empty())).collect();
    (header, body)
}

// ---------------------------------------------------------------------------
// Direct (one row = one trade) rows: MT5/MT4 positions tables + CSV exports
// ---------------------------------------------------------------------------

fn idx_one(hs: &[String], names: &[&str]) -> Option<usize> {
    hs.iter().position(|h| names.contains(&h.as_str()))
}

fn parse_side(s: &str) -> Option<Side> {
    let n = norm(s);
    match n.as_str() {
        "" => None,
        "0" | "buy" | "long" | "b" | "buy limit" | "buy stop" | "buy stop limit" => Some(Side::Long),
        "1" | "sell" | "short" | "s" | "sell limit" | "sell stop" | "sell stop limit" => Some(Side::Short),
        _ => {
            if n.contains("sell") || n.contains("short") {
                Some(Side::Short)
            } else if n.contains("buy") || n.contains("long") {
                Some(Side::Long)
            } else {
                None
            }
        }
    }
}

#[derive(Default, Debug)]
struct DirectCols {
    time_open: Option<usize>,
    time_open_utc: bool,
    time_close: Option<usize>,
    time_close_utc: bool,
    price_open: Option<usize>,
    price_close: Option<usize>,
    position: Option<usize>,
    symbol: Option<usize>,
    side: Option<usize>,
    volume: Option<usize>,
    sl: Option<usize>,
    tp: Option<usize>,
    commission: Option<usize>,
    swap: Option<usize>,
    fee: Option<usize>,
    profit: Option<usize>,
    pnl: Option<usize>,
    setup: Option<usize>,
    emotion: Option<usize>,
    rating: Option<usize>,
    note: Option<usize>,
    tags: Option<usize>,
}

impl DirectCols {
    fn from_header(hs: &[String]) -> DirectCols {
        let mut c = DirectCols::default();
        let mut time_n = 0usize;
        let mut price_n = 0usize;
        for (i, h) in hs.iter().enumerate() {
            let h = h.as_str();
            match h {
                "open time" | "open time utc" | "opentime" | "time open" | "open date" | "date open" => {
                    if c.time_open.is_none() {
                        c.time_open = Some(i);
                        c.time_open_utc = h.ends_with("utc");
                    }
                }
                "close time" | "close time utc" | "closetime" | "time close" | "close date" | "date close" => {
                    if c.time_close.is_none() {
                        c.time_close = Some(i);
                        c.time_close_utc = h.ends_with("utc");
                    }
                }
                "time" | "time utc" | "time msc" | "time msc utc" | "date" | "datetime" => {
                    if time_n == 0 {
                        c.time_open = Some(i);
                        c.time_open_utc = h.ends_with("utc");
                    } else if time_n == 1 {
                        c.time_close = Some(i);
                        c.time_close_utc = h.ends_with("utc");
                    }
                    time_n += 1;
                }
                "entry price" | "open price" | "price open" | "entryprice" | "openprice" => {
                    if c.price_open.is_none() {
                        c.price_open = Some(i);
                    }
                }
                "exit price" | "close price" | "price close" | "exitprice" | "closeprice" => {
                    if c.price_close.is_none() {
                        c.price_close = Some(i);
                    }
                }
                "price" => {
                    if price_n == 0 {
                        c.price_open = Some(i);
                    } else if price_n == 1 {
                        c.price_close = Some(i);
                    }
                    price_n += 1;
                }
                // "position" is both a header ("Position" id) and a repeated column label.
                "position" | "position id" | "ticket" | "positionid" | "pos" | "deal" | "order" => {
                    if c.position.is_none() {
                        c.position = Some(i);
                    }
                }
                "symbol" | "item" | "instrument" | "pair" | "asset" => {
                    if c.symbol.is_none() {
                        c.symbol = Some(i);
                    }
                }
                "type" | "side" | "direction" | "action" => {
                    if c.side.is_none() {
                        c.side = Some(i);
                    }
                }
                "volume" | "size" | "lots" | "lot" | "qty" | "quantity" | "vol" => {
                    if c.volume.is_none() {
                        c.volume = Some(i);
                    }
                }
                "s l" | "sl" | "stop loss" | "stoploss" => {
                    if c.sl.is_none() {
                        c.sl = Some(i);
                    }
                }
                "t p" | "tp" | "take profit" | "takeprofit" => {
                    if c.tp.is_none() {
                        c.tp = Some(i);
                    }
                }
                "commission" | "comm" => {
                    if c.commission.is_none() {
                        c.commission = Some(i);
                    }
                }
                "swap" => {
                    if c.swap.is_none() {
                        c.swap = Some(i);
                    }
                }
                "fee" | "fees" | "taxes" | "tax" => {
                    if c.fee.is_none() {
                        c.fee = Some(i);
                    }
                }
                "profit" | "gross profit" | "gross pnl" | "grossprofit" => {
                    if c.profit.is_none() {
                        c.profit = Some(i);
                    }
                }
                "pnl" | "p l" | "net profit" | "net pnl" | "netprofit" => {
                    if c.pnl.is_none() {
                        c.pnl = Some(i);
                    }
                }
                "setup" => c.setup = Some(i),
                "emotion" | "mood" => c.emotion = Some(i),
                "rating" => c.rating = Some(i),
                "note" | "notes" => c.note = Some(i),
                "tags" | "tag" => c.tags = Some(i),
                _ => {}
            }
        }
        c
    }

    fn has_meta(&self) -> bool {
        self.setup.is_some() || self.emotion.is_some() || self.rating.is_some() || self.note.is_some() || self.tags.is_some()
    }
}

fn cell<'a>(row: &'a [String], i: Option<usize>) -> &'a str {
    i.and_then(|i| row.get(i)).map(String::as_str).unwrap_or("")
}

fn dedupe_position(seen: &mut HashMap<String, usize>, pos: &str) -> String {
    let n = seen.entry(pos.to_string()).or_insert(0);
    *n += 1;
    if *n == 1 {
        pos.to_string()
    } else {
        format!("{}-{}", pos, n)
    }
}

fn split_tags(s: &str) -> Vec<String> {
    let sep = if s.contains(';') { ';' } else { ',' };
    s.split(sep)
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

fn parse_direct_row(c: &DirectCols, row: &[String], tz_mins: i32, idx: usize) -> Option<Trade> {
    let symbol = cell(row, c.symbol).trim().to_string();
    if symbol.is_empty() {
        return None;
    }
    let side = parse_side(cell(row, c.side))?;
    let open_naive = parse_dt_ms(cell(row, c.time_open))?;
    let open_time = if c.time_open_utc { open_naive } else { shift_tz(open_naive, tz_mins) };
    if open_time <= 0 {
        return None;
    }
    let close_naive = parse_dt_ms(cell(row, c.time_close));
    let close_time = match close_naive {
        Some(v) if v > 0 => {
            if c.time_close_utc {
                v
            } else {
                shift_tz(v, tz_mins)
            }
        }
        _ => 0,
    };
    if close_time > 0 && close_time < open_time {
        return None;
    }
    let volume = parse_num(cell(row, c.volume)).unwrap_or(0.0).abs();
    if volume <= 0.0 {
        return None;
    }
    let entry_price = parse_num(cell(row, c.price_open)).unwrap_or(0.0);
    let exit_price = if close_time > 0 {
        parse_num(cell(row, c.price_close)).unwrap_or(0.0)
    } else {
        0.0
    };
    let sl = parse_opt_num(cell(row, c.sl)).filter(|v| *v > 0.0);
    let tp = parse_opt_num(cell(row, c.tp)).filter(|v| *v > 0.0);
    let commission = parse_num(cell(row, c.commission)).unwrap_or(0.0);
    let swap = parse_num(cell(row, c.swap)).unwrap_or(0.0);
    let fee = parse_num(cell(row, c.fee)).unwrap_or(0.0);
    let profit_raw = cell(row, c.profit);
    let pnl_raw = cell(row, c.pnl);
    let (gross, pnl) = match parse_num(pnl_raw) {
        Some(p) => (parse_num(profit_raw).unwrap_or(p - commission - swap - fee), p),
        None => {
            let g = parse_opt_num(profit_raw).unwrap_or(0.0);
            (g, g + commission + swap + fee)
        }
    };
    let closed = close_time > 0;
    let pips = if closed && entry_price > 0.0 && exit_price > 0.0 {
        let pip = pip_size(&symbol);
        if pip > 0.0 {
            Some(crate::metrics::round_to((exit_price - entry_price) * side.dir() / pip, 1))
        } else {
            None
        }
    } else {
        None
    };
    let r = if closed {
        r_multiple(side, entry_price, exit_price, sl)
    } else {
        None
    };
    let pos_raw = cell(row, c.position).trim();
    let position_id = if pos_raw.is_empty() {
        format!("imp-{}-{}-{}", open_time, symbol, idx)
    } else {
        pos_raw.to_string()
    };
    let rating = cell(row, c.rating).trim().parse::<i64>().ok().filter(|r| (1..=5).contains(r));
    let opt_text = |i: Option<usize>| {
        let t = cell(row, i).trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    };
    Some(Trade {
        id: 0,
        account_id: 0,
        position_id,
        symbol,
        side,
        open_time,
        close_time,
        volume,
        entry_price,
        exit_price,
        sl,
        tp,
        gross_profit: gross,
        commission,
        swap,
        fee,
        pnl,
        pips,
        duration_secs: if closed { (close_time - open_time).max(0) / 1000 } else { 0 },
        r_multiple: r,
        status: if closed { "closed".into() } else { "open".into() },
        source: String::new(),
        setup: opt_text(c.setup),
        emotion: opt_text(c.emotion),
        rating,
        note: opt_text(c.note),
        tags: split_tags(cell(row, c.tags)),
    })
}

fn parse_direct_table(hs: &[String], rows: &[Vec<String>], tz_mins: i32, out: &mut ParsedImport, skipped: &mut usize) -> Vec<Trade> {
    let c = DirectCols::from_header(hs);
    if c.has_meta() {
        out.has_meta = true;
    }
    let mut trades = Vec::new();
    let mut seen = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        if row.len() < hs.len() {
            continue;
        }
        match parse_direct_row(&c, row, tz_mins, i) {
            Some(mut t) => {
                t.position_id = dedupe_position(&mut seen, &t.position_id);
                trades.push(t);
            }
            None => *skipped += 1,
        }
    }
    trades
}

// ---------------------------------------------------------------------------
// MT5 / MT4 HTML statement
// ---------------------------------------------------------------------------

fn find_ci(lower: &str, needle: &str, from: usize) -> Option<usize> {
    if from >= lower.len() {
        return None;
    }
    lower[from..].find(needle).map(|p| p + from)
}

fn next_cell_tag(lower: &str, from: usize) -> Option<usize> {
    let a = find_ci(lower, "<td", from);
    let b = find_ci(lower, "<th", from);
    let valid = |p: usize| {
        let next = lower.as_bytes().get(p + 3).copied().unwrap_or(b'>');
        next == b'>' || next.is_ascii_whitespace()
    };
    match (a, b) {
        (Some(x), Some(y)) => {
            if !valid(x) {
                next_cell_tag(lower, x + 3)
            } else if !valid(y) {
                next_cell_tag(lower, y + 3)
            } else {
                Some(x.min(y))
            }
        }
        (Some(x), None) => {
            if valid(x) {
                Some(x)
            } else {
                next_cell_tag(lower, x + 3)
            }
        }
        (None, Some(y)) => {
            if valid(y) {
                Some(y)
            } else {
                next_cell_tag(lower, y + 3)
            }
        }
        (None, None) => None,
    }
}

fn cell_close(lower: &str, from: usize) -> Option<(usize, &'static str)> {
    let a = find_ci(lower, "</td", from);
    let b = find_ci(lower, "</th", from);
    match (a, b) {
        (Some(x), Some(y)) => {
            if x <= y {
                Some((x, "</td"))
            } else {
                Some((y, "</th"))
            }
        }
        (Some(x), None) => Some((x, "</td")),
        (None, Some(y)) => Some((y, "</th")),
        (None, None) => None,
    }
}

fn extract_html_rows(html: &str) -> Vec<Vec<String>> {
    let lower = html.to_ascii_lowercase();
    let mut rows = Vec::new();
    let mut i = 0usize;
    while let Some(tr) = find_ci(&lower, "<tr", i) {
        let after = lower.as_bytes().get(tr + 3).copied().unwrap_or(b'>');
        if !(after == b'>' || after.is_ascii_whitespace()) {
            i = tr + 3;
            continue;
        }
        let Some(gt) = find_ci(&lower, ">", tr) else { break };
        let Some(end) = find_ci(&lower, "</tr", gt) else { break };
        let chunk = &html[gt + 1..end];
        let cl = &lower[gt + 1..end];
        let mut cells = Vec::new();
        let mut j = 0usize;
        loop {
            let Some(pos) = next_cell_tag(cl, j) else { break };
            let Some(cgt) = find_ci(cl, ">", pos) else { break };
            let close = cell_close(cl, cgt + 1);
            let content_end = close.map(|(p, _)| p).unwrap_or(chunk.len());
            let content = if cgt + 1 <= content_end {
                &chunk[cgt + 1..content_end]
            } else {
                ""
            };
            cells.push(clean_text(content));
            j = match close {
                Some((p, l)) => p + l.len(),
                None => chunk.len(),
            };
            if j >= chunk.len() {
                break;
            }
        }
        if cells.iter().any(|c| !c.is_empty()) {
            rows.push(cells);
        }
        i = end + 5;
    }
    rows
}

fn parse_account_hint(v: &str, out: &mut ParsedImport) {
    let v = v.trim();
    let login: String = v.chars().take_while(|c| c.is_ascii_digit()).collect();
    if out.hint_login.is_empty() && !login.is_empty() {
        out.hint_login = login;
    }
    if let Some(open) = v.find('(') {
        if let Some(rel_close) = v[open + 1..].find(')') {
            let inside = &v[open + 1..open + 1 + rel_close];
            let parts: Vec<&str> = inside.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            if let Some(cur) = parts.first() {
                if out.hint_currency.is_empty() && cur.len() == 3 && cur.chars().all(|c| c.is_ascii_alphabetic()) {
                    out.hint_currency = cur.to_ascii_uppercase();
                }
            }
            if let Some(srv) = parts.get(1) {
                if out.hint_server.is_empty() {
                    out.hint_server = srv.trim().to_string();
                }
            }
        }
    }
}

fn parse_statement_meta(rows: &[Vec<String>], out: &mut ParsedImport) {
    for row in rows {
        for k in 0..row.len() {
            let key = norm(&row[k]);
            match key.as_str() {
                "account" => {
                    if let Some(v) = row.get(k + 1) {
                        parse_account_hint(v, out);
                    }
                }
                "company" | "broker" => {
                    if out.hint_broker.is_empty() {
                        if let Some(v) = row.get(k + 1) {
                            out.hint_broker = v.trim().to_string();
                        }
                    }
                }
                _ => {}
            }
            if key.starts_with("account ") {
                if let Some(pos) = row[k].find(':') {
                    parse_account_hint(&row[k][pos + 1..], out);
                }
            }
            if key.starts_with("company ") {
                if out.hint_broker.is_empty() {
                    if let Some(pos) = row[k].find(':') {
                        out.hint_broker = row[k][pos + 1..].trim().to_string();
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HtmlTable {
    Deals,
    Direct,
}

fn detect_html_header(cells: &[String]) -> Option<HtmlTable> {
    let hs: Vec<String> = cells.iter().map(|c| norm(c)).collect();
    let has = |names: &[&str]| hs.iter().any(|h| names.contains(&h.as_str()));
    if has(&["deal", "deal id"]) && has(&["direction", "entry", "entry type"]) {
        return Some(HtmlTable::Deals);
    }
    if has(&["position", "position id", "ticket"])
        && has(&["symbol", "item"])
        && has(&["type", "side"])
        && !has(&["direction"])
        && !has(&["state"])
    {
        return Some(HtmlTable::Direct);
    }
    None
}

fn parse_html(content: &str, tz_mins: i32, out: &mut ParsedImport) {
    out.format = SourceFormat::Mt5Html;
    let rows = extract_html_rows(content);
    parse_statement_meta(&rows, out);

    let mut deals: Vec<Deal> = Vec::new();
    let mut deals_have_position = false;
    let mut deals_header: Vec<String> = Vec::new();
    let mut direct_header: Vec<String> = Vec::new();
    let mut direct_rows: Vec<Vec<String>> = Vec::new();
    #[derive(Clone, Copy, PartialEq)]
    enum Cur {
        None,
        Deals,
        Direct,
    }
    let mut cur = Cur::None;
    let mut skipped = 0usize;
    let mut deal_idx = 0usize;

    for row in &rows {
        if let Some(t) = detect_html_header(row) {
            cur = match t {
                HtmlTable::Deals => {
                    if deals_header.is_empty() {
                        deals_header = row.iter().map(|c| norm(c)).collect();
                    }
                    Cur::Deals
                }
                HtmlTable::Direct => {
                    if direct_header.is_empty() {
                        direct_header = row.iter().map(|c| norm(c)).collect();
                    }
                    Cur::Direct
                }
            };
            continue;
        }
        if cur == Cur::None {
            continue;
        }
        let hdr = match cur {
            Cur::Deals => &deals_header,
            Cur::Direct => &direct_header,
            Cur::None => unreachable!(),
        };
        if row.len() < hdr.len() {
            cur = Cur::None;
            continue;
        }
        match cur {
            Cur::Deals => match parse_deal_row(hdr, row, tz_mins, deal_idx) {
                DealRow::Deal(d) => {
                    deal_idx += 1;
                    if !d.position_id.is_empty() {
                        deals_have_position = true;
                    }
                    deals.push(d);
                }
                DealRow::Skip => {
                    deal_idx += 1;
                    skipped += 1;
                }
                DealRow::NotData => {}
            },
            Cur::Direct => direct_rows.push(row.clone()),
            Cur::None => {}
        }
    }

    let direct = if direct_rows.is_empty() {
        Vec::new()
    } else {
        parse_direct_table(&direct_header, &direct_rows, tz_mins, out, &mut skipped)
    };

    if !direct.is_empty() {
        out.direct_trades = direct;
        out.skipped += skipped;
        return;
    }
    // No positions table (or nothing parseable): fall back to the deals table.
    if !deals.is_empty() {
        if !deals_have_position {
            pair_deals_without_position(&mut deals, out);
        }
        out.deals = deals;
    }
    out.skipped += skipped;
}

// ---------------------------------------------------------------------------
// Deals tables / CSV / JSONL
// ---------------------------------------------------------------------------

enum DealRow {
    Deal(Deal),
    /// A known non-trade row (balance, credit, commission…): ignore silently.
    NotData,
    /// A malformed trade row.
    Skip,
}

fn clean_ticket(s: &str) -> String {
    let t = s.trim();
    if let Some(base) = t.strip_suffix(".0") {
        if !base.is_empty() && base.chars().all(|c| c.is_ascii_digit()) {
            return base.to_string();
        }
    }
    t.to_string()
}

fn parse_deal_type(s: &str) -> Option<Option<&'static str>> {
    // Some(Some(buy|sell)) trade, Some(None) known non-trade, None unknown.
    let t = s.trim();
    if let Ok(v) = t.parse::<f64>() {
        if (v - 0.0).abs() < 1e-9 {
            return Some(Some("buy"));
        }
        if (v - 1.0).abs() < 1e-9 {
            return Some(Some("sell"));
        }
        if v >= 2.0 && v <= 30.0 {
            return Some(None);
        }
        return None;
    }
    match norm(t).as_str() {
        "buy" => Some(Some("buy")),
        "sell" => Some(Some("sell")),
        "balance" | "credit" | "charge" | "correction" | "bonus" | "commission" | "commission daily"
        | "commission monthly" | "commission agent" | "interest" | "dividend" | "split" | "tax" => Some(None),
        _ => None,
    }
}

fn parse_entry(s: &str) -> Option<&'static str> {
    let t = s.trim();
    if let Ok(v) = t.parse::<f64>() {
        return match v.round() as i64 {
            0 => Some("in"),
            1 => Some("out"),
            2 => Some("inout"),
            3 => Some("out_by"),
            _ => None,
        };
    }
    match norm(t).as_str() {
        "in" | "entry in" | "in by" => Some("in"),
        "out" | "entry out" => Some("out"),
        "inout" | "in out" | "entry inout" => Some("inout"),
        "out by" | "outby" | "entry out by" => Some("out_by"),
        _ => None,
    }
}

fn parse_deal_row(hs: &[String], row: &[String], tz_mins: i32, idx: usize) -> DealRow {
    let i_ticket = idx_one(hs, &["ticket", "deal", "deal id"]);
    let i_pos = idx_one(hs, &["position", "position id", "positionid", "pos"]);
    let i_order = idx_one(hs, &["order", "order id", "orderid"]);
    let i_msc = idx_one(hs, &["time msc", "time msc utc", "time ms", "time ms utc"]);
    let i_time = idx_one(hs, &["time", "time utc", "date", "date utc", "time msc", "time msc utc"]);
    let i_type = idx_one(hs, &["type", "deal type"]);
    let i_entry = idx_one(hs, &["entry", "direction", "entry type"]);
    let i_symbol = idx_one(hs, &["symbol", "item"]);
    let i_vol = idx_one(hs, &["volume", "lots", "size", "vol"]);
    let i_price = idx_one(hs, &["price"]);
    let i_comm = idx_one(hs, &["commission", "comm"]);
    let i_swap = idx_one(hs, &["swap"]);
    let i_profit = idx_one(hs, &["profit"]);
    let i_fee = idx_one(hs, &["fee", "fees", "taxes"]);
    let i_sl = idx_one(hs, &["sl", "s l", "stop loss"]);
    let i_tp = idx_one(hs, &["tp", "t p", "take profit"]);
    let i_magic = idx_one(hs, &["magic"]);
    let i_comment = idx_one(hs, &["comment"]);

    let type_raw = cell(row, i_type);
    let deal_type = match parse_deal_type(type_raw) {
        Some(Some(t)) => t,
        Some(None) => return DealRow::NotData,
        None => return DealRow::Skip,
    };
    let entry = match parse_entry(cell(row, i_entry)) {
        Some(e) => e,
        None => return DealRow::Skip,
    };

    let mut time_ms = 0i64;
    let mut is_utc = false;
    if let Some(i) = i_msc {
        if let Some(v) = parse_dt_ms(row.get(i).map(String::as_str).unwrap_or("")) {
            if v > 0 {
                time_ms = v;
                is_utc = hs.get(i).map(|h| h.ends_with("utc")).unwrap_or(false);
            }
        }
    }
    if time_ms == 0 {
        if let Some(i) = i_time {
            if let Some(v) = parse_dt_ms(row.get(i).map(String::as_str).unwrap_or("")) {
                if v > 0 {
                    time_ms = v;
                    is_utc = hs.get(i).map(|h| h.ends_with("utc")).unwrap_or(false);
                }
            }
        }
    }
    if time_ms <= 0 {
        return DealRow::Skip;
    }
    if !is_utc {
        time_ms = shift_tz(time_ms, tz_mins);
    }

    let symbol = cell(row, i_symbol).trim().to_string();
    if symbol.is_empty() {
        return DealRow::Skip;
    }
    let volume = parse_num(cell(row, i_vol)).unwrap_or(0.0).abs();
    if volume <= 0.0 {
        return DealRow::Skip;
    }
    let price = parse_num(cell(row, i_price)).unwrap_or(0.0);
    let mut ticket = clean_ticket(cell(row, i_ticket));
    if ticket.is_empty() {
        ticket = format!("auto-{}-{}", time_ms, idx);
    }
    let magic = parse_num(cell(row, i_magic)).map(|v| v as i64).unwrap_or(0);
    DealRow::Deal(Deal {
        ticket,
        position_id: clean_ticket(cell(row, i_pos)),
        order_id: clean_ticket(cell(row, i_order)),
        time_ms,
        deal_type: deal_type.to_string(),
        entry: entry.to_string(),
        symbol,
        volume,
        price,
        profit: parse_num(cell(row, i_profit)).unwrap_or(0.0),
        commission: parse_num(cell(row, i_comm)).unwrap_or(0.0),
        swap: parse_num(cell(row, i_swap)).unwrap_or(0.0),
        fee: parse_num(cell(row, i_fee)).unwrap_or(0.0),
        sl: parse_opt_num(cell(row, i_sl)).filter(|v| *v > 0.0),
        tp: parse_opt_num(cell(row, i_tp)).filter(|v| *v > 0.0),
        magic,
        comment: cell(row, i_comment).trim().to_string(),
    })
}

fn parse_deals_csv(hs: &[String], body: &[Vec<String>], tz_mins: i32, out: &mut ParsedImport) {
    let mut deals: Vec<Deal> = Vec::new();
    let mut has_pos = false;
    for (i, row) in body.iter().enumerate() {
        if row.len() < hs.len() && row.len() < 4 {
            out.skipped += 1;
            continue;
        }
        match parse_deal_row(hs, row, tz_mins, i) {
            DealRow::Deal(d) => {
                if !d.position_id.is_empty() {
                    has_pos = true;
                }
                deals.push(d);
            }
            DealRow::NotData => {}
            DealRow::Skip => out.skipped += 1,
        }
    }
    if !deals.is_empty() && !has_pos {
        pair_deals_without_position(&mut deals, out);
    }
    out.deals = deals;
}

/// Fallback for exports with no position id column: FIFO pairing per symbol.
/// "in" deals open synthetic positions; "out" deals consume open volume oldest-first,
/// splitting volume/profit proportionally when one exit covers several entries.
fn pair_deals_without_position(deals: &mut Vec<Deal>, out: &mut ParsedImport) {
    deals.sort_by(|a, b| a.time_ms.cmp(&b.time_ms).then_with(|| a.ticket.cmp(&b.ticket)));
    let mut queues: HashMap<String, VecDeque<(String, f64)>> = HashMap::new();
    let mut result: Vec<Deal> = Vec::new();
    let mut unmatched = 0usize;
    for d in deals.iter() {
        let sym = d.symbol.to_ascii_uppercase();
        match d.entry.as_str() {
            "in" => {
                let pos = format!("pos{}", d.ticket);
                queues.entry(sym).or_default().push_back((pos.clone(), d.volume));
                let mut nd = d.clone();
                nd.position_id = pos;
                result.push(nd);
            }
            "out" | "out_by" | "inout" => {
                let total = d.volume.max(1e-12);
                let mut remaining = d.volume;
                let mut pieces: Vec<(String, f64)> = Vec::new();
                if let Some(q) = queues.get_mut(&sym) {
                    while remaining > 1e-9 {
                        let Some(front) = q.front_mut() else { break };
                        let take = remaining.min(front.1);
                        if take <= 1e-9 {
                            break;
                        }
                        pieces.push((front.0.clone(), take));
                        front.1 -= take;
                        remaining -= take;
                        if front.1 <= 1e-9 {
                            q.pop_front();
                        }
                    }
                }
                if d.entry == "inout" && !pieces.is_empty() {
                    // The closing part becomes a normal "out" deal; leftover opens a new position.
                    for (i, (pos, take)) in pieces.iter().enumerate() {
                        let frac = take / total;
                        let mut nd = d.clone();
                        nd.entry = "out".into();
                        nd.position_id = pos.clone();
                        nd.volume = *take;
                        nd.profit = d.profit * frac;
                        nd.commission = d.commission * frac;
                        nd.swap = d.swap * frac;
                        nd.fee = d.fee * frac;
                        if pieces.len() > 1 {
                            nd.ticket = format!("{}-{}", d.ticket, i + 1);
                        }
                        result.push(nd);
                    }
                    if remaining > 1e-9 {
                        let pos = format!("pos{}-rev", d.ticket);
                        let mut nd = d.clone();
                        nd.ticket = format!("{}-rev", d.ticket);
                        nd.entry = "in".into();
                        nd.position_id = pos.clone();
                        nd.volume = remaining;
                        nd.profit = 0.0;
                        queues.entry(sym).or_default().push_back((pos, remaining));
                        result.push(nd);
                    }
                } else if pieces.is_empty() {
                    unmatched += 1;
                } else {
                    for (i, (pos, take)) in pieces.iter().enumerate() {
                        let frac = take / total;
                        let mut nd = d.clone();
                        nd.position_id = pos.clone();
                        nd.volume = *take;
                        nd.profit = d.profit * frac;
                        nd.commission = d.commission * frac;
                        nd.swap = d.swap * frac;
                        nd.fee = d.fee * frac;
                        if pieces.len() > 1 {
                            nd.ticket = format!("{}-{}", d.ticket, i + 1);
                        }
                        result.push(nd);
                    }
                }
            }
            _ => {}
        }
    }
    result.sort_by(|a, b| a.time_ms.cmp(&b.time_ms).then_with(|| a.ticket.cmp(&b.ticket)));
    out.warnings.push(format!(
        "No position ID column — paired deals first-in / first-out per symbol ({} unmatched exits ignored)",
        unmatched
    ));
    out.skipped += unmatched;
    *deals = result;
}

// ---------------------------------------------------------------------------
// JSONL / JSON deal spool
// ---------------------------------------------------------------------------

fn jval<'a>(v: &'a serde_json::Value, keys: &[&str]) -> Option<&'a serde_json::Value> {
    for k in keys {
        if let Some(x) = v.get(*k) {
            if x.is_null() {
                continue;
            }
            if let Some(s) = x.as_str() {
                if s.trim().is_empty() {
                    continue;
                }
            }
            return Some(x);
        }
    }
    None
}

fn jstr(v: &serde_json::Value, keys: &[&str]) -> String {
    match jval(v, keys) {
        Some(serde_json::Value::String(s)) => s.trim().to_string(),
        Some(serde_json::Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else {
                n.to_string()
            }
        }
        Some(serde_json::Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn jnum(v: &serde_json::Value, keys: &[&str]) -> Option<f64> {
    match jval(v, keys)? {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => parse_num(s),
        _ => None,
    }
}

fn json_deal_to_deal(v: &serde_json::Value, tz_mins: i32, idx: usize) -> DealRow {
    let type_raw = jstr(v, &["type", "deal_type", "dealType"]);
    let deal_type = match parse_deal_type(&type_raw) {
        Some(Some(t)) => t,
        Some(None) => return DealRow::NotData,
        None => return DealRow::Skip,
    };
    let entry_raw = jstr(v, &["entry", "direction", "entry_type", "entryType"]);
    let entry = match parse_entry(&entry_raw) {
        Some(e) => e,
        None => return DealRow::Skip,
    };
    // UTC fields first, then server-time fields.
    let mut time_ms = 0i64;
    if let Some(x) = jval(v, &["time_utc", "timeUtc", "time_iso", "timeIso", "time_msc_utc", "timeMscUtc"]) {
        let parsed = match x {
            serde_json::Value::String(s) => parse_dt_ms(s),
            serde_json::Value::Number(n) => n.as_f64().and_then(|f| parse_dt_ms(&format!("{:.0}", f))),
            _ => None,
        };
        if let Some(t) = parsed {
            if t > 0 {
                time_ms = t;
            }
        }
    }
    if time_ms == 0 {
        if let Some(x) = jval(v, &["time_msc", "timeMs", "time_ms", "timeMsMs", "time"]) {
            let parsed = match x {
                serde_json::Value::String(s) => parse_dt_ms(s),
                serde_json::Value::Number(n) => n.as_f64().and_then(|f| parse_dt_ms(&format!("{:.0}", f))),
                _ => None,
            };
            if let Some(t) = parsed {
                if t > 0 {
                    time_ms = shift_tz(t, tz_mins);
                }
            }
        }
    }
    if time_ms <= 0 {
        return DealRow::Skip;
    }
    let symbol = jstr(v, &["symbol", "instrument"]);
    if symbol.is_empty() {
        return DealRow::Skip;
    }
    let volume = jnum(v, &["volume", "lots", "size"]).unwrap_or(0.0).abs();
    if volume <= 0.0 {
        return DealRow::Skip;
    }
    let mut ticket = clean_ticket(&jstr(v, &["ticket", "deal"]));
    if ticket.is_empty() {
        ticket = format!("auto-{}-{}", time_ms, idx);
    }
    DealRow::Deal(Deal {
        ticket,
        position_id: clean_ticket(&jstr(v, &["position_id", "positionId", "position", "pos"])),
        order_id: clean_ticket(&jstr(v, &["order_id", "orderId", "order"])),
        time_ms,
        deal_type: deal_type.to_string(),
        entry: entry.to_string(),
        symbol,
        volume,
        price: jnum(v, &["price"]).unwrap_or(0.0),
        profit: jnum(v, &["profit"]).unwrap_or(0.0),
        commission: jnum(v, &["commission", "comm"]).unwrap_or(0.0),
        swap: jnum(v, &["swap"]).unwrap_or(0.0),
        fee: jnum(v, &["fee"]).unwrap_or(0.0),
        sl: jnum(v, &["sl"]).filter(|x| *x > 0.0),
        tp: jnum(v, &["tp"]).filter(|x| *x > 0.0),
        magic: jnum(v, &["magic"]).map(|x| x as i64).unwrap_or(0),
        comment: jstr(v, &["comment"]),
    })
}

fn parse_jsonl(content: &str, tz_mins: i32, out: &mut ParsedImport) {
    out.format = SourceFormat::Jsonl;
    let trimmed = content.trim().trim_start_matches('\u{feff}').trim();
    let mut values: Vec<serde_json::Value> = Vec::new();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
            match v {
                serde_json::Value::Array(arr) => values = arr,
                serde_json::Value::Object(ref obj) => {
                    if let Some(arr) = obj.get("deals").and_then(|d| d.as_array()) {
                        values = arr.clone();
                    } else if trimmed.starts_with('{') {
                        // Single JSON object (possibly pretty-printed across lines)
                        if obj.contains_key("ticket") || obj.contains_key("symbol") {
                            values.push(v);
                        } else {
                            // NDJSON object followed by more lines: fall through to line parse
                            values.clear();
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if values.is_empty() {
        for line in content.lines() {
            let l = line.trim().trim_start_matches('\u{feff}');
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            match serde_json::from_str::<serde_json::Value>(l) {
                Ok(serde_json::Value::Array(arr)) => values.extend(arr),
                Ok(serde_json::Value::Object(obj)) => {
                    if let Some(arr) = obj.get("deals").and_then(|d| d.as_array()) {
                        values.extend(arr.iter().cloned());
                    } else {
                        values.push(serde_json::Value::Object(obj));
                    }
                }
                _ => out.skipped += 1,
            }
        }
    }
    let mut deals: Vec<Deal> = Vec::new();
    let mut has_pos = false;
    for (i, v) in values.iter().enumerate() {
        match json_deal_to_deal(v, tz_mins, i) {
            DealRow::Deal(d) => {
                if !d.position_id.is_empty() {
                    has_pos = true;
                }
                deals.push(d);
            }
            DealRow::NotData => {}
            DealRow::Skip => out.skipped += 1,
        }
    }
    if !deals.is_empty() && !has_pos {
        pair_deals_without_position(&mut deals, out);
    }
    out.deals = deals;
}

// ---------------------------------------------------------------------------
// Entry points: parse_content / parse_file
// ---------------------------------------------------------------------------

fn detect_csv_format(hs: &[String]) -> SourceFormat {
    let has = |n: &str| hs.iter().any(|h| h == n);
    if has("open time utc") && (has("position id") || has("position")) && (has("tags") || has("setup")) {
        return SourceFormat::TraderLogCsv;
    }
    if has("time utc") && has("position id") && has("ticket") && (has("entry") || has("direction")) {
        return SourceFormat::EaCsv;
    }
    if has("entry") || (has("deal") && has("direction")) {
        return SourceFormat::Mt5DealsCsv;
    }
    SourceFormat::Mt5PositionsCsv
}

fn parse_csv_content(text: &str, tz_mins: i32, out: &mut ParsedImport) {
    let (hs, body) = csv_table(text);
    if hs.is_empty() {
        return;
    }
    out.format = detect_csv_format(&hs);
    match out.format {
        SourceFormat::TraderLogCsv | SourceFormat::Mt5PositionsCsv => {
            let mut skipped = 0usize;
            out.direct_trades = parse_direct_table(&hs, &body, tz_mins, out, &mut skipped);
            out.skipped += skipped;
        }
        SourceFormat::EaCsv | SourceFormat::Mt5DealsCsv => {
            parse_deals_csv(&hs, &body, tz_mins, out);
        }
        _ => {}
    }
}

/// Parse statement content that was already decoded to text.
pub fn parse_content(content: &str, ext: &str, tz_mins: i32) -> ParsedImport {
    let mut out = ParsedImport::default();
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    let trimmed = content.trim_start_matches('\u{feff}').trim_start();
    let head: String = trimmed.chars().take(800).collect::<String>().to_ascii_lowercase();
    let looks_html = matches!(ext.as_str(), "html" | "htm")
        || head.contains("<html")
        || head.contains("<table")
        || head.starts_with("<!doctype html")
        || (head.starts_with('<') && head.contains("<tr"));
    let looks_json = matches!(ext.as_str(), "jsonl" | "ndjson" | "json")
        || trimmed.starts_with('{')
        || trimmed.starts_with('[');
    if looks_html {
        parse_html(content, tz_mins, &mut out);
    } else if looks_json {
        parse_jsonl(content, tz_mins, &mut out);
    } else {
        parse_csv_content(content, tz_mins, &mut out);
    }
    let tag = out.format.source_tag();
    for t in &mut out.direct_trades {
        if t.source.is_empty() {
            t.source = tag.to_string();
        }
    }
    out
}

/// Read + decode + parse one file. `tz_mins` is the broker server offset from UTC
/// (e.g. 120 for a UTC+2 server) applied to server-time columns.
pub fn parse_file(path: &Path, tz_mins: i32) -> Result<ParsedImport, String> {
    let md = std::fs::metadata(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    if md.len() > 80 * 1024 * 1024 {
        return Err(format!(
            "{} is too large ({:.0} MB) — export a smaller history.",
            path.display(),
            md.len() as f64 / (1024.0 * 1024.0)
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let text = decode_text(&bytes);
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    Ok(parse_content(&text, ext, tz_mins))
}

// ---------------------------------------------------------------------------
// Applying an import to SQLite
// ---------------------------------------------------------------------------

/// Store parsed deals / trades for an account, rebuild affected positions, and
/// return how many trades were added or updated.
pub fn apply_import(db: &Db, account_id: i64, parsed: &ParsedImport) -> Result<ImportOutcome, String> {
    if parsed.is_empty() {
        return Err(
            "No trades found in this file. Use an MT5 HTML statement, deals/positions CSV, TraderLog export, or EA spool."
                .to_string(),
        );
    }
    if account_id <= 0 {
        return Err("No account selected".to_string());
    }
    let before = db.position_ids(account_id).map_err(|e| e.to_string())?;
    let mut outcome = ImportOutcome {
        skipped: parsed.skipped,
        ..Default::default()
    };
    let mut new_set: HashSet<String> = HashSet::new();
    let tag = parsed.format.source_tag();

    if !parsed.deals.is_empty() {
        let (n, keys) = db.insert_deals(account_id, &parsed.deals).map_err(|e| e.to_string())?;
        outcome.deals_stored = n;
        if n > 0 && !keys.is_empty() {
            let all = db.load_deals(account_id);
            let mut trades = build_trades(&all, account_id);
            let key_set: HashSet<&String> = keys.iter().collect();
            trades.retain(|t| key_set.contains(&t.position_id));
            for t in &mut trades {
                if t.source.is_empty() || t.source == "Demo" {
                    t.source = tag.to_string();
                }
            }
            for t in &trades {
                if before.contains(&t.position_id) {
                    outcome.updated_trades += 1;
                } else if new_set.insert(t.position_id.clone()) {
                    outcome.new_trades += 1;
                }
            }
            db.upsert_trades(&trades).map_err(|e| e.to_string())?;
        }
    }

    if !parsed.direct_trades.is_empty() {
        let mut trades = parsed.direct_trades.clone();
        for t in &mut trades {
            t.account_id = account_id;
            t.id = 0;
            if t.source.is_empty() || t.source == "Demo" {
                t.source = tag.to_string();
            }
            if before.contains(&t.position_id) {
                outcome.updated_trades += 1;
            } else if new_set.insert(t.position_id.clone()) {
                outcome.new_trades += 1;
            }
        }
        db.upsert_trades(&trades).map_err(|e| e.to_string())?;
        if parsed.has_meta {
            for t in &trades {
                if before.contains(&t.position_id) {
                    continue; // never clobber notes the user edited in TraderLog
                }
                if t.setup.is_some() || t.emotion.is_some() || t.rating.is_some() || t.note.is_some() || !t.tags.is_empty() {
                    if let Some(tid) = db.trade_id_for_position(account_id, &t.position_id) {
                        let _ = db.save_meta(
                            tid,
                            t.setup.as_deref(),
                            t.emotion.as_deref(),
                            t.rating,
                            t.note.as_deref(),
                            &t.tags,
                        );
                    }
                }
            }
        }
    }
    Ok(outcome)
}

// ---------------------------------------------------------------------------
// Folder sync + discovery helpers
// ---------------------------------------------------------------------------

const MAX_SYNC_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// `(size_bytes, mtime_ms)` of a regular file.
pub fn file_fingerprint(path: &Path) -> Option<(i64, i64)> {
    let md = std::fs::metadata(path).ok()?;
    if !md.is_file() {
        return None;
    }
    let mtime = md
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as i64;
    Some((md.len() as i64, mtime))
}

pub fn is_sync_candidate(path: &Path) -> bool {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if name.starts_with('.') || name.starts_with('~') {
        return false;
    }
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "csv" | "html" | "htm" | "jsonl" | "ndjson" | "json" | "txt")
}

/// Files waiting to be synced from the watch folder, oldest modification first.
pub fn scan_sync_dir(dir: &Path) -> Vec<FileEntry> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    let mut push_file = |e: std::fs::DirEntry| {
        let p = e.path();
        if !is_sync_candidate(&p) {
            return;
        }
        let Some((size, mtime)) = file_fingerprint(&p) else { return };
        if size <= 0 || size as u64 > MAX_SYNC_FILE_BYTES {
            return;
        }
        out.push(FileEntry {
            name: e.file_name().to_string_lossy().to_string(),
            path: p,
            size,
            mtime_ms: mtime,
        });
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            // One level deep: covers the EA's Common/Files/TraderLog subfolder.
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if let Ok(sub) = std::fs::read_dir(&p) {
                for se in sub.flatten() {
                    if !se.path().is_dir() {
                        push_file(se);
                    }
                }
            }
            continue;
        }
        push_file(e);
    }
    out.sort_by(|a, b| a.mtime_ms.cmp(&b.mtime_ms).then_with(|| a.name.cmp(&b.name)));
    out
}

/// Default folder watched for EA spool files.
pub fn default_sync_dir() -> PathBuf {
    crate::db::data_dir().join("sync")
}

/// Sync folder next to the active database (default DB → `data_dir/sync`;
/// temp DB → `<temp dir>/sync`, which keeps test runs self-contained).
pub fn default_sync_dir_for(db_path: &Path) -> PathBuf {
    match db_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.join("sync"),
        _ => default_sync_dir(),
    }
}

pub fn ensure_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))
}

fn push_unique_dirs(out: &mut Vec<PathBuf>, base: &Path) {
    let common = base.join("Common/Files");
    if common.is_dir() && !out.contains(&common) {
        out.push(common);
    }
}

/// Wine / MetaTrader 5 "Common\Files" folders on this machine (where the EA writes
/// its spool when "Common" is enabled in the EA inputs).
pub fn detect_mt5_dirs() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut prefixes: Vec<PathBuf> = Vec::new();
    if let Ok(p) = std::env::var("WINEPREFIX") {
        if !p.trim().is_empty() {
            prefixes.push(PathBuf::from(p));
        }
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        prefixes.push(home.join(".wine"));
        // PlayOnLinux / Bottles style prefixes
        for base in [
            home.join(".local/share/wineprefixes"),
            home.join(".local/share/bottles/bottles"),
            home.join(".PlayOnLinux/wineprefix"),
        ] {
            if let Ok(rd) = std::fs::read_dir(&base) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        prefixes.push(p);
                    }
                }
            }
        }
    }
    for prefix in &prefixes {
        let drive = prefix.join("drive_c");
        if !drive.is_dir() {
            continue;
        }
        // ProgramData is shared by all users of the prefix.
        push_unique_dirs(&mut out, &drive.join("ProgramData/MetaQuotes/Terminal"));
        if let Ok(rd) = std::fs::read_dir(drive.join("users")) {
            for u in rd.flatten() {
                push_unique_dirs(
                    &mut out,
                    &u.path().join("AppData/Roaming/MetaQuotes/Terminal"),
                );
            }
        }
    }
    out
}

/// Recent statement-like files in Downloads / Desktop (newest first) for quick import.
pub fn recent_import_files(limit: usize) -> Vec<PathBuf> {
    let mut files: Vec<(i64, PathBuf)> = Vec::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(home.join("Downloads"));
        dirs.push(home.join("Desktop"));
    }
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !is_sync_candidate(&p) {
                continue;
            }
            let Some((size, mtime)) = file_fingerprint(&p) else { continue };
            if size <= 0 || size as u64 > MAX_SYNC_FILE_BYTES {
                continue;
            }
            files.push((mtime, p));
        }
    }
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<PathBuf> = Vec::new();
    for (_, p) in files {
        if out.len() >= limit {
            break;
        }
        out.push(p);
    }
    out
}

/// Source of the bundled MQL5 sync Expert Advisor.
pub const EA_SOURCE: &str = include_str!("../assets/mq5/TraderLogSync.mq5");

/// Short human file name for a path.
pub fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Account;

    fn tmp_db(tag: &str) -> Db {
        let p = std::env::temp_dir().join(format!("traderlog_mt5_{}_{}.db", tag, std::process::id()));
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(p.with_extension("db-wal"));
        let _ = std::fs::remove_file(p.with_extension("db-shm"));
        Db::open(&p).unwrap()
    }

    #[test]
    fn numbers_and_dates() {
        assert_eq!(parse_num("1 234.56"), Some(1234.56));
        assert_eq!(parse_num("1,234.56"), Some(1234.56));
        assert_eq!(parse_num("0,50"), Some(0.5));
        assert_eq!(parse_num("(12.30)"), Some(-12.3));
        assert_eq!(parse_num("-45.00"), Some(-45.0));
        assert_eq!(parse_num("1.234,50"), Some(1234.5));
        assert_eq!(parse_num(""), None);
        // 2024-12-30 15:00:00 UTC
        let expect = 1_735_570_800_000i64;
        assert_eq!(parse_dt_ms("2024.12.30 15:00:00"), Some(expect));
        assert_eq!(parse_dt_ms("2024-12-30 15:00:00.000"), Some(expect));
        assert_eq!(parse_dt_ms("2024-12-30T15:00:00Z"), Some(expect));
        assert_eq!(parse_dt_ms("2024/12/30 15:00"), Some(expect));
        assert_eq!(parse_dt_ms("1735570800"), Some(expect));
        assert_eq!(parse_dt_ms("1735570800000"), Some(expect));
        assert_eq!(parse_dt_ms("30.12.2024 15:00:00"), Some(expect));
        assert_eq!(parse_dt_ms("garbage"), None);
    }

    #[test]
    fn decodes_utf16_and_bom() {
        let text = "Account: 123 (USD, Demo-Server)";
        let mut le = vec![0xFF, 0xFE];
        for u in text.encode_utf16() {
            le.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_text(&le), text);
        let mut be = vec![0u8];
        be.clear();
        for u in text.encode_utf16() {
            be.extend_from_slice(&u.to_be_bytes());
        }
        // no BOM, zero-pattern detection for BE
        assert_eq!(decode_text(&be), text);
        let mut with_bom = vec![0xEF, 0xBB, 0xBF];
        with_bom.extend_from_slice(b"hello");
        assert_eq!(decode_text(&with_bom), "hello");
        // UTF-16LE without BOM
        let mut le2 = Vec::new();
        for u in "ticket,type\n1,buy\n".encode_utf16() {
            le2.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_text(&le2), "ticket,type\n1,buy\n");
    }

    #[test]
    fn html_positions_statement() {
        let html = r#"
<html><body>
<table><tr><td>Name:</td><td>Test User</td><td>Account:</td><td>5001058 (USD, MetaQuotes-Demo, hedge)</td></tr>
<tr><td>Company:</td><td>MetaQuotes Software Corp.</td><td>Date:</td><td>2024.12.30 20:00:00</td></tr></table>
<div>Positions</div>
<table cellspacing="0">
<tr><th>Time</th><th>Position</th><th>Symbol</th><th>Type</th><th>Volume</th><th>Price</th><th>S / L</th><th>T / P</th><th>Time</th><th>Price</th><th>Commission</th><th>Swap</th><th>Profit</th></tr>
<tr><td>2024.12.30 10:00:00</td><td>101</td><td>EURUSD</td><td>buy</td><td>0.10</td><td>1.10000</td><td>1.09500</td><td>1.11000</td><td>2024.12.30 11:30:00</td><td>1.10500</td><td>-1.00</td><td>0.00</td><td>50.00</td></tr>
<tr><td>2024.12.30 12:00:00</td><td>102</td><td>XAUUSD</td><td>sell</td><td>0.20</td><td>2&nbsp;000.00</td><td>0.00</td><td>0.00</td><td>2024.12.30 12:30:00</td><td>1&nbsp;990.00</td><td>-2.50</td><td>-1.00</td><td>200.00</td></tr>
<tr><td>Total</td><td></td><td></td><td></td><td></td><td></td><td></td><td></td><td></td><td></td><td>-3.50</td><td>-1.00</td><td>250.00</td></tr>
</table>
<div>Deals</div>
<table>
<tr><th>Time</th><th>Deal</th><th>Symbol</th><th>Type</th><th>Direction</th><th>Volume</th><th>Price</th><th>Order</th><th>Commission</th><th>Swap</th><th>Profit</th><th>Balance</th><th>Comment</th></tr>
<tr><td>2024.12.30 10:00:00</td><td>9001</td><td>EURUSD</td><td>buy</td><td>in</td><td>0.10</td><td>1.10000</td><td>8001</td><td>-1.00</td><td>0.00</td><td>0.00</td><td>10000.00</td><td></td></tr>
<tr><td>2024.12.30 10:00:01</td><td>9002</td><td></td><td>balance</td><td></td><td></td><td></td><td></td><td></td><td></td><td>0.00</td><td>10000.00</td><td></td></tr>
</table>
</body></html>"#;
        let p = parse_content(html, "html", 120); // server UTC+2
        assert_eq!(p.format, SourceFormat::Mt5Html);
        assert_eq!(p.hint_login, "5001058");
        assert_eq!(p.hint_server, "MetaQuotes-Demo");
        assert_eq!(p.hint_broker, "MetaQuotes Software Corp.");
        assert_eq!(p.hint_currency, "USD");
        // Positions table wins over Deals for HTML reports.
        assert!(p.deals.is_empty());
        assert_eq!(p.direct_trades.len(), 2);
        let t = &p.direct_trades[0];
        assert_eq!(t.position_id, "101");
        assert_eq!(t.symbol, "EURUSD");
        assert_eq!(t.side, Side::Long);
        assert!((t.volume - 0.1).abs() < 1e-12);
        assert!((t.entry_price - 1.1).abs() < 1e-9);
        assert!((t.exit_price - 1.105).abs() < 1e-9);
        assert_eq!(t.sl, Some(1.095));
        assert_eq!(t.tp, Some(1.11));
        // 10:00 server (UTC+2) = 08:00 UTC
        assert_eq!(t.open_time, parse_dt_ms("2024-12-30 08:00:00").unwrap());
        assert_eq!(t.close_time, parse_dt_ms("2024-12-30 09:30:00").unwrap());
        assert_eq!(t.duration_secs, 5400);
        assert!((t.pnl - 49.0).abs() < 1e-9);
        assert_eq!(t.status, "closed");
        assert_eq!(t.source, "MT5 HTML");
        assert!((t.pips.unwrap() - 50.0).abs() < 1e-9);
        let t2 = &p.direct_trades[1];
        assert_eq!(t2.side, Side::Short);
        assert!((t2.entry_price - 2000.0).abs() < 1e-9);
        assert!((t2.pnl - 196.5).abs() < 1e-9);
        assert_eq!(t2.sl, None);
        assert_eq!(t2.tp, None);
        assert_eq!(t2.position_id, "102");
        assert!(p.skipped <= 1);
        let _ = &p.warnings;
    }

    #[test]
    fn html_deals_only_with_and_without_position() {
        let with_pos = r#"<table>
<tr><td>Time</td><td>Deal</td><td>Position</td><td>Symbol</td><td>Type</td><td>Direction</td><td>Volume</td><td>Price</td><td>Order</td><td>Commission</td><td>Swap</td><td>Profit</td><td>Balance</td><td>Comment</td></tr>
<tr><td>2024.12.30 10:00:00</td><td>11</td><td>77</td><td>EURUSD</td><td>buy</td><td>in</td><td>0.10</td><td>1.10000</td><td>5</td><td>-0.50</td><td>0</td><td>0</td><td>0</td><td>open</td></tr>
<tr><td>2024.12.30 10:05:00</td><td>12</td><td>77</td><td>EURUSD</td><td>sell</td><td>out</td><td>0.10</td><td>1.10300</td><td>6</td><td>-0.50</td><td>0</td><td>30.00</td><td>0</td><td>tp</td></tr>
</table>"#;
        let p = parse_content(with_pos, "html", 0);
        assert_eq!(p.direct_trades.len(), 0);
        assert_eq!(p.deals.len(), 2);
        assert_eq!(p.deals[0].position_id, "77");
        assert_eq!(p.deals[0].entry, "in");
        assert_eq!(p.deals[1].deal_type, "sell");
        assert_eq!(p.deals[1].entry, "out");
        let trades = build_trades(&p.deals, 1);
        assert_eq!(trades.len(), 1);
        assert_eq!(trades[0].status, "closed");
        assert!((trades[0].pnl - 29.0).abs() < 1e-9);

        // No Position column → paired FIFO into one position.
        let no_pos = r#"<table>
<tr><th>Time</th><th>Deal</th><th>Symbol</th><th>Type</th><th>Direction</th><th>Volume</th><th>Price</th><th>Order</th><th>Commission</th><th>Swap</th><th>Profit</th><th>Balance</th><th>Comment</th></tr>
<tr><td>2024.12.30 10:00:00</td><td>21</td><td>EURUSD</td><td>buy</td><td>in</td><td>0.10</td><td>1.10000</td><td>5</td><td>0</td><td>0</td><td>0</td><td>0</td><td></td></tr>
<tr><td>2024.12.30 10:05:00</td><td>22</td><td>EURUSD</td><td>sell</td><td>out</td><td>0.10</td><td>1.10300</td><td>6</td><td>0</td><td>0</td><td>30.00</td><td>0</td><td></td></tr>
</table>"#;
        let p2 = parse_content(no_pos, "html", 0);
        assert_eq!(p2.deals.len(), 2);
        assert_eq!(p2.deals[0].position_id, "pos21");
        assert_eq!(p2.deals[1].position_id, "pos21");
        assert!(!p2.warnings.is_empty());
        let tr = build_trades(&p2.deals, 1);
        assert_eq!(tr.len(), 1);
        assert_eq!(tr[0].status, "closed");
        assert!((tr[0].pnl - 30.0).abs() < 1e-9);
    }

    #[test]
    fn deals_csv_numeric_with_tz_and_fifo_split() {
        let csv = "ticket,order,time,time_msc,type,entry,symbol,volume,price,commission,swap,profit,fee,magic,comment\n\
101,1,1735570800,1735570800000,0,0,EURUSD,0.10,1.10000,-1.00,0.00,0.00,0.00,42,open\n\
102,2,1735571100,1735571100000,1,1,EURUSD,0.10,1.10500,-1.00,0.00,50.00,0.00,42,close\n";
        let p = parse_content(csv, "csv", 120);
        assert_eq!(p.format, SourceFormat::Mt5DealsCsv);
        assert_eq!(p.deals.len(), 2);
        assert_eq!(p.deals[0].deal_type, "buy");
        assert_eq!(p.deals[0].entry, "in");
        assert_eq!(p.deals[1].deal_type, "sell");
        assert_eq!(p.deals[1].entry, "out");
        // time_msc 1735570800000 is UTC 15:00; broker is UTC+2 → 13:00 UTC
        assert_eq!(p.deals[0].time_ms, parse_dt_ms("2024-12-30 13:00:00").unwrap());
        assert_eq!(p.deals[0].magic, 42);
        assert!(!p.warnings.is_empty()); // no position column → paired
        assert_eq!(p.deals[0].position_id, "pos101");
        assert_eq!(p.deals[1].position_id, "pos101");
        let tr = build_trades(&p.deals, 3);
        assert_eq!(tr.len(), 1);
        assert_eq!(tr[0].status, "closed");
        assert!((tr[0].pnl - 48.0).abs() < 1e-9);

        // One entry 0.20, two exits 0.10 each without position ids → split exits.
        let csv2 = "ticket,time,type,entry,symbol,volume,price,profit,commission,swap,fee\n\
1,1735570800,0,0,XAUUSD,0.20,2000,0,0,0,0\n\
2,1735570860,1,1,XAUUSD,0.10,2010,100,0,0,0\n\
3,1735570920,1,1,XAUUSD,0.10,2020,200,0,0,0\n";
        let p2 = parse_content(csv2, "csv", 0);
        assert_eq!(p2.deals.len(), 3);
        let tr2 = build_trades(&p2.deals, 1);
        assert_eq!(tr2.len(), 1);
        assert!((tr2[0].volume - 0.20).abs() < 1e-9);
        assert!((tr2[0].gross_profit - 300.0).abs() < 1e-9);
        assert!((tr2[0].exit_price - 2015.0).abs() < 1e-9);
        assert_eq!(tr2[0].status, "closed");

        // Entry with no matching exit is reported skipped.
        let csv3 = "ticket,time,type,entry,symbol,volume,price,profit\n9,1735570800,1,1,EURUSD,0.10,1.10,5\n";
        let p3 = parse_content(csv3, "csv", 0);
        assert!(p3.deals.is_empty());
        assert_eq!(p3.skipped, 1);
    }

    #[test]
    fn ea_csv_and_jsonl_spool_are_utc() {
        let csv = "ticket,position_id,time_utc,type,entry,symbol,volume,price,profit,commission,swap,fee,sl,tp,magic,comment\n\
501,77,2024.12.30 15:00:00,buy,in,EURUSD,0.10,1.10000,0.00,-0.50,0.00,0.00,0,0,1001,\"a, b\"\n\
502,77,2024.12.30 15:30:00,sell,out,EURUSD,0.10,1.10500,50.00,-0.50,0.00,0.00,0,0,1001,close\n";
        let p = parse_content(csv, "csv", 180); // UTC+3 — EA file must NOT be shifted
        assert_eq!(p.format, SourceFormat::EaCsv);
        assert_eq!(p.deals.len(), 2);
        assert_eq!(p.deals[0].time_ms, parse_dt_ms("2024-12-30 15:00:00").unwrap());
        assert_eq!(p.deals[0].position_id, "77");
        assert_eq!(p.deals[0].comment, "a, b");
        assert_eq!(p.deals[0].magic, 1001);
        let tr = build_trades(&p.deals, 1);
        assert_eq!(tr.len(), 1);
        assert_eq!(tr[0].status, "closed");
        assert!((tr[0].pnl - 49.0).abs() < 1e-9);

        let jsonl = r#"{"ticket":501,"position_id":77,"time_utc":"2024-12-30 15:00:00","type":0,"entry":0,"symbol":"EURUSD","volume":0.1,"price":1.1,"commission":-0.5}
{"ticket":502,"position_id":77,"time_utc":"2024-12-30 15:30:00","type":1,"entry":1,"symbol":"EURUSD","volume":0.1,"price":1.105,"profit":50,"commission":-0.5}"#;
        let pj = parse_content(jsonl, "jsonl", 180);
        assert_eq!(pj.format, SourceFormat::Jsonl);
        assert_eq!(pj.deals.len(), 2);
        assert_eq!(pj.deals[0].position_id, "77");
        assert_eq!(pj.deals[0].time_ms, parse_dt_ms("2024-12-30 15:00:00").unwrap());
        let trj = build_trades(&pj.deals, 1);
        assert_eq!(trj.len(), 1);
        assert!((trj[0].pnl - 49.0).abs() < 1e-9);

        let arr = r#"[{"ticket":1,"position_id":9,"time_utc":"2024-12-30 15:00:00","type":"buy","entry":"in","symbol":"EURUSD","volume":"0.10","price":"1.1"}]"#;
        let pa = parse_content(arr, "json", 0);
        assert_eq!(pa.format, SourceFormat::Jsonl);
        assert_eq!(pa.deals.len(), 1);
        assert_eq!(pa.deals[0].deal_type, "buy");
    }

    #[test]
    fn mt4_style_positions_csv_semicolon() {
        let csv = "Ticket;Open Time;Type;Size;Item;Price;S / L;T / P;Close Time;Price;Commission;Taxes;Swap;Profit\n\
1001;2024.12.30 10:00:00;buy;0.10;EURUSD;1.10000;1.09500;1.11000;2024.12.30 11:00:00;1.10500;-1.00;0.00;0.00;50.00\n\
Total;;;;;;; ;;;;;;\n";
        let p = parse_content(csv, "csv", 0);
        assert_eq!(p.format, SourceFormat::Mt5PositionsCsv);
        assert_eq!(p.direct_trades.len(), 1);
        let t = &p.direct_trades[0];
        assert_eq!(t.position_id, "1001");
        assert_eq!(t.symbol, "EURUSD");
        assert_eq!(t.side, Side::Long);
        assert_eq!(t.open_time, parse_dt_ms("2024-12-30 10:00:00").unwrap());
        assert_eq!(t.close_time, parse_dt_ms("2024-12-30 11:00:00").unwrap());
        assert_eq!(t.sl, Some(1.095));
        assert_eq!(t.tp, Some(1.11));
        assert!((t.pnl - 49.0).abs() < 1e-9);
        assert_eq!(t.source, "CSV");
        assert!(p.skipped >= 1);

        // Duplicate ticket rows (partial closes) get stable suffixes.
        let csv2 = "Ticket,Open Time,Type,Size,Item,Price,Close Time,Price,Profit\n\
7,2024.12.30 10:00:00,buy,0.10,EURUSD,1.1,2024.12.30 10:30:00,1.11,10\n\
7,2024.12.30 10:00:00,buy,0.10,EURUSD,1.1,2024.12.30 10:40:00,1.12,20\n";
        let p2 = parse_content(csv2, "csv", 0);
        assert_eq!(p2.direct_trades.len(), 2);
        assert_eq!(p2.direct_trades[0].position_id, "7");
        assert_eq!(p2.direct_trades[1].position_id, "7-2");
    }

    #[test]
    fn traderlog_csv_roundtrip() {
        let original = Trade {
            id: 1,
            account_id: 1,
            position_id: "pos-1".into(),
            symbol: "EURUSD".into(),
            side: Side::Short,
            open_time: parse_dt_ms("2024-12-30 10:00:00").unwrap(),
            close_time: parse_dt_ms("2024-12-30 11:00:00").unwrap(),
            volume: 0.2,
            entry_price: 1.2,
            exit_price: 1.19,
            sl: Some(1.205),
            tp: None,
            gross_profit: 200.0,
            commission: -1.5,
            swap: -0.25,
            fee: -0.1,
            pnl: 198.15,
            pips: Some(10.0),
            duration_secs: 3600,
            r_multiple: Some(2.0),
            status: "closed".into(),
            source: "MT5 CSV".into(),
            setup: Some("ORB".into()),
            emotion: Some("Calm".into()),
            rating: Some(4),
            note: Some("held, \"patient\" entry".into()),
            tags: vec!["A+".into(), "News".into()],
        };
        let csv = crate::ingest::trades_csv(&[original.clone()]);
        let p = parse_content(&csv, "csv", 0);
        assert_eq!(p.format, SourceFormat::TraderLogCsv);
        assert!(p.has_meta);
        assert_eq!(p.direct_trades.len(), 1);
        let t = &p.direct_trades[0];
        assert_eq!(t.position_id, "pos-1");
        assert_eq!(t.symbol, "EURUSD");
        assert_eq!(t.side, Side::Short);
        assert_eq!(t.open_time, original.open_time);
        assert_eq!(t.close_time, original.close_time);
        assert_eq!(t.sl, Some(1.205));
        assert_eq!(t.tp, None);
        assert!((t.gross_profit - 200.0).abs() < 1e-9);
        assert!((t.commission + 1.5).abs() < 1e-9);
        assert!((t.fee + 0.1).abs() < 1e-9);
        assert!((t.pnl - 198.15).abs() < 1e-9);
        assert_eq!(t.duration_secs, 3600);
        assert_eq!(t.setup.as_deref(), Some("ORB"));
        assert_eq!(t.emotion.as_deref(), Some("Calm"));
        assert_eq!(t.rating, Some(4));
        assert_eq!(t.note.as_deref(), Some("held, \"patient\" entry"));
        assert_eq!(t.tags, vec!["A+".to_string(), "News".to_string()]);
        assert_eq!(t.source, "TraderLog CSV");
    }

    #[test]
    fn apply_import_builds_and_updates_trades() {
        let db = tmp_db("apply");
        let acc = Account {
            name: "Live".into(),
            broker: "Exness".into(),
            login: "123".into(),
            server: "Exness-MT5Real8".into(),
            currency: "USD".into(),
            initial_balance: 1000.0,
            is_demo: false,
            ..Default::default()
        };
        let acc_id = db.insert_account(&acc).unwrap();

        let part1 = "ticket,position_id,time_utc,type,entry,symbol,volume,price,profit,commission,swap,fee,sl,tp,magic,comment\n\
1,90,2024.12.30 10:00:00,buy,in,EURUSD,0.10,1.10000,0,-0.50,0,0,0,0,7,\n";
        let p1 = parse_content(part1, "csv", 0);
        let o1 = apply_import(&db, acc_id, &p1).unwrap();
        assert_eq!(o1.deals_stored, 1);
        assert_eq!(o1.new_trades, 1); // open trade tracked while waiting for the exit
        assert_eq!(o1.updated_trades, 0);
        // Re-importing the same file changes nothing.
        let o1b = apply_import(&db, acc_id, &p1).unwrap();
        assert_eq!(o1b.deals_stored, 0);
        assert_eq!(o1b.new_trades, 0);
        assert_eq!(o1b.updated_trades, 0);

        let part2 = "ticket,position_id,time_utc,type,entry,symbol,volume,price,profit,commission,swap,fee,sl,tp,magic,comment\n\
2,90,2024.12.30 10:30:00,sell,out,EURUSD,0.10,1.10500,50,-0.50,0,0,0,0,7,\n";
        let p2 = parse_content(part2, "csv", 0);
        let o2 = apply_import(&db, acc_id, &p2).unwrap();
        assert_eq!(o2.deals_stored, 1);
        assert_eq!(o2.new_trades, 0);
        assert_eq!(o2.updated_trades, 1);
        let trades = db.load_trades();
        let t = trades.iter().find(|t| t.position_id == "90").unwrap();
        assert_eq!(t.status, "closed");
        assert!((t.pnl - 49.0).abs() < 1e-9);
        assert_eq!(t.source, "MT5 EA");
        assert!((t.open_time - parse_dt_ms("2024-12-30 10:00:00").unwrap()).abs() == 0);

        // HTML positions import with a fresh position id.
        let html = r#"<table><tr><th>Time</th><th>Position</th><th>Symbol</th><th>Type</th><th>Volume</th><th>Price</th><th>S / L</th><th>T / P</th><th>Time</th><th>Price</th><th>Commission</th><th>Swap</th><th>Profit</th></tr>
<tr><td>2024.12.29 09:00:00</td><td>500</td><td>XAUUSD</td><td>buy</td><td>0.10</td><td>2000</td><td></td><td></td><td>2024.12.29 10:00:00</td><td>2005</td><td>0</td><td>0</td><td>50</td></tr></table>"#;
        let ph = parse_content(html, "html", 0);
        let oh = apply_import(&db, acc_id, &ph).unwrap();
        assert_eq!(oh.new_trades, 1);
        assert_eq!(oh.updated_trades, 0);
        assert_eq!(db.load_trades().len(), 2);
        // Unknown/empty file is an error.
        let pe = parse_content("foo,bar\n1,2\n", "csv", 0);
        assert!(apply_import(&db, acc_id, &pe).is_err());
        drop(db);
        let _ = std::fs::remove_file(std::env::temp_dir().join(format!("traderlog_mt5_apply_{}.db", std::process::id())));
    }

    #[test]
    fn folder_scan_fingerprint_and_helpers() {
        let dir = std::env::temp_dir().join(format!("traderlog_mt5_scan_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.csv"), "ticket,time,type,entry,symbol,volume,price\n").unwrap();
        std::fs::write(dir.join("readme.md"), "ignore").unwrap();
        std::fs::write(dir.join(".hidden.csv"), "x").unwrap();
        std::fs::write(dir.join("empty.csv"), "").unwrap();
        std::fs::create_dir_all(dir.join("TraderLog")).unwrap();
        std::fs::write(dir.join("TraderLog/deals_1.csv"), "ticket,type\n1,buy\n").unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::write(dir.join(".hidden/x.csv"), "ticket,type\n2,buy\n").unwrap();
        let files = scan_sync_dir(&dir);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "a.csv");
        assert_eq!(files[1].name, "deals_1.csv");
        let fp = file_fingerprint(&files[0].path).unwrap();
        assert_eq!(fp.0, files[0].size);
        let missing = std::env::temp_dir().join("definitely_missing_traderlog_file.csv");
        assert_eq!(file_fingerprint(&missing), None);
        let parsed = parse_file(&files[0].path, 0).unwrap();
        assert_eq!(parsed.format, SourceFormat::Mt5DealsCsv);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!EA_SOURCE.is_empty());
        assert!(EA_SOURCE.contains("OnTradeTransaction"));
    }
}
