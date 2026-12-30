//! MT5-style deals → trades builder.
//!
//! Deals are the raw immutable rows from a broker (MetaTrader 5 "deal history").
//! A position (position id) is rebuilt into one [`Trade`]: weighted average entry,
//! weighted average exit, partial closes, scale-ins and reversals (in/out deals).
//!
//! `entry` values follow MT5: "in", "out", "inout", "out_by".

use crate::metrics::r_multiple;
use crate::model::{Side, Trade};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Deal {
    pub ticket: String,
    #[serde(default)]
    pub position_id: String,
    #[serde(default)]
    pub order_id: String,
    /// Deal time, ms since Unix epoch (UTC).
    pub time_ms: i64,
    /// "buy" or "sell".
    pub deal_type: String,
    /// "in" | "out" | "inout" | "out_by".
    pub entry: String,
    pub symbol: String,
    pub volume: f64,
    pub price: f64,
    #[serde(default)]
    pub profit: f64,
    #[serde(default)]
    pub commission: f64,
    #[serde(default)]
    pub swap: f64,
    #[serde(default)]
    pub fee: f64,
    #[serde(default)]
    pub sl: Option<f64>,
    #[serde(default)]
    pub tp: Option<f64>,
    #[serde(default)]
    pub magic: i64,
    #[serde(default)]
    pub comment: String,
}

/// Pip size heuristic per symbol.
pub fn pip_size(symbol: &str) -> f64 {
    let s = symbol.to_ascii_uppercase();
    if s.contains("JPY") {
        0.01
    } else if s.starts_with("XAU") || s.starts_with("XAG") {
        0.1
    } else if ["US30", "US500", "NAS100", "USTEC", "SPX500", "GER40", "UK100", "BTC", "ETH"]
        .iter()
        .any(|x| s.contains(x))
    {
        1.0
    } else {
        0.0001
    }
}

#[derive(Default)]
struct Leg {
    dir: Option<Side>,
    symbol: String,
    in_vol: f64,
    in_notional: f64,
    out_vol: f64,
    out_notional: f64,
    gross: f64,
    comm: f64,
    swap: f64,
    fee: f64,
    open_time: i64,
    close_time: Option<i64>,
    sl: Option<f64>,
    tp: Option<f64>,
}

impl Leg {
    fn begin(&mut self, d: &Deal, side: Side) {
        *self = Leg {
            dir: Some(side),
            symbol: d.symbol.clone(),
            open_time: d.time_ms,
            sl: d.sl,
            tp: d.tp,
            ..Default::default()
        };
    }

    fn finish(&self, pos_id: &str, account_id: i64) -> Option<Trade> {
        let dir = self.dir?;
        if self.in_vol <= 0.0 {
            return None;
        }
        let entry = self.in_notional / self.in_vol;
        let closed = self.out_vol > 1e-9;
        let exit = if closed {
            self.out_notional / self.out_vol
        } else {
            0.0
        };
        let close_time = if closed {
            self.close_time.unwrap_or(self.open_time)
        } else {
            0
        };
        let pnl = self.gross + self.comm + self.swap + self.fee;
        let pip = pip_size(&self.symbol);
        let pips = if closed && pip > 0.0 {
            Some((exit - entry) * dir.dir() / pip)
        } else {
            None
        };
        let duration_secs = if closed {
            ((close_time - self.open_time).max(0)) / 1000
        } else {
            0
        };
        let r = if closed {
            r_multiple(dir, entry, exit, self.sl)
        } else {
            None
        };
        Some(Trade {
            id: 0,
            account_id,
            position_id: pos_id.to_string(),
            symbol: self.symbol.clone(),
            side: dir,
            open_time: self.open_time,
            close_time,
            volume: if closed { self.out_vol } else { self.in_vol },
            entry_price: entry,
            exit_price: exit,
            sl: self.sl,
            tp: self.tp,
            gross_profit: self.gross,
            commission: self.comm,
            swap: self.swap,
            fee: self.fee,
            pnl,
            pips,
            duration_secs,
            r_multiple: r,
            status: if closed { "closed".into() } else { "open".into() },
            ..Default::default()
        })
    }
}

fn deal_side(d: &Deal) -> Side {
    if d.deal_type.eq_ignore_ascii_case("sell") {
        Side::Short
    } else {
        Side::Long
    }
}

/// Rebuild trades from raw deal rows. One trade per position id.
pub fn build_trades(deals: &[Deal], account_id: i64) -> Vec<Trade> {
    let mut groups: BTreeMap<String, Vec<&Deal>> = BTreeMap::new();
    for d in deals {
        let key = if d.position_id.is_empty() {
            d.ticket.clone()
        } else {
            d.position_id.clone()
        };
        groups.entry(key).or_default().push(d);
    }
    let mut out = Vec::new();
    for (pos_id, mut ds) in groups {
        ds.sort_by_key(|d| d.time_ms);
        out.extend(build_one(&pos_id, &ds, account_id));
    }
    out.sort_by_key(|t| t.open_time);
    out
}

fn build_one(pos_id: &str, deals: &[&Deal], account_id: i64) -> Vec<Trade> {
    let mut out = Vec::new();
    let mut st = Leg::default();
    for d in deals {
        let side = deal_side(d);
        let kind = d.entry.trim().to_ascii_lowercase();
        match kind.as_str() {
            "in" => {
                if st.dir.is_none() {
                    st.begin(d, side);
                }
                st.comm += d.commission;
                st.swap += d.swap;
                st.fee += d.fee;
                st.in_vol += d.volume;
                st.in_notional += d.volume * d.price;
            }
            "out" | "out_by" => {
                if st.dir.is_none() {
                    continue;
                }
                st.comm += d.commission;
                st.swap += d.swap;
                st.fee += d.fee;
                st.gross += d.profit;
                st.out_vol += d.volume;
                st.out_notional += d.volume * d.price;
                st.close_time = Some(d.time_ms);
            }
            "inout" => {
                // Reversal deal: closes the open position, the rest opens the opposite side.
                if st.dir.is_some() {
                    let remaining = (st.in_vol - st.out_vol).max(0.0);
                    let closing = d.volume.min(remaining);
                    st.comm += d.commission;
                    st.swap += d.swap;
                    st.fee += d.fee;
                    if closing > 0.0 {
                        st.gross += d.profit;
                        st.out_vol += closing;
                        st.out_notional += closing * d.price;
                        st.close_time = Some(d.time_ms);
                    }
                    if st.out_vol >= st.in_vol - 1e-9 {
                        if let Some(t) = st.finish(pos_id, account_id) {
                            out.push(t);
                        }
                        let rest = d.volume - closing;
                        st = Leg::default();
                        if rest > 1e-9 {
                            st.begin(d, side);
                            st.in_vol = rest;
                            st.in_notional = rest * d.price;
                        }
                    }
                } else {
                    st.begin(d, side);
                    st.comm += d.commission;
                    st.swap += d.swap;
                    st.fee += d.fee;
                    st.in_vol = d.volume;
                    st.in_notional = d.volume * d.price;
                }
            }
            _ => {}
        }
    }
    if st.dir.is_some() {
        if let Some(t) = st.finish(pos_id, account_id) {
            out.push(t);
        }
    }
    out
}

fn csv_field(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn csv_time(ms: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms)
        .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

fn opt_num(v: Option<f64>, digits: usize) -> String {
    match v {
        Some(x) => format!("{:.*}", digits, x),
        None => String::new(),
    }
}

/// CSV export (one row per trade, UTC timestamps).
pub fn trades_csv(trades: &[Trade]) -> String {
    let mut out = String::from(
        "id,position_id,symbol,side,open_time_utc,close_time_utc,volume,entry_price,exit_price,sl,tp,gross_profit,commission,swap,fee,pnl,pips,duration_secs,r_multiple,status,setup,emotion,rating,note,tags\n",
    );
    for t in trades {
        let row = [
            t.id.to_string(),
            csv_field(&t.position_id),
            csv_field(&t.symbol),
            t.side.as_str().to_string(),
            csv_time(t.open_time),
            csv_time(t.close_time),
            format!("{:.2}", t.volume),
            format!("{}", t.entry_price),
            format!("{}", t.exit_price),
            opt_num(t.sl, 5),
            opt_num(t.tp, 5),
            format!("{:.2}", t.gross_profit),
            format!("{:.2}", t.commission),
            format!("{:.2}", t.swap),
            format!("{:.2}", t.fee),
            format!("{:.2}", t.pnl),
            opt_num(t.pips, 1),
            t.duration_secs.to_string(),
            opt_num(t.r_multiple, 2),
            t.status.clone(),
            csv_field(t.setup.as_deref().unwrap_or("")),
            csv_field(t.emotion.as_deref().unwrap_or("")),
            t.rating.map(|r| r.to_string()).unwrap_or_default(),
            csv_field(t.note.as_deref().unwrap_or("")),
            csv_field(&t.tags.join("; ")),
        ];
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deal(ticket: &str, pos: &str, minute: i64, side: &str, entry: &str, vol: f64, price: f64, profit: f64) -> Deal {
        Deal {
            ticket: ticket.into(),
            position_id: pos.into(),
            time_ms: 1_767_225_600_000 + minute * 60_000,
            deal_type: side.into(),
            entry: entry.into(),
            symbol: "EURUSD".into(),
            volume: vol,
            price,
            profit,
            commission: -1.0,
            ..Default::default()
        }
    }

    #[test]
    fn simple_long_trade() {
        let deals = vec![
            {
                let mut d = deal("1", "p1", 0, "buy", "in", 0.10, 1.1000, 0.0);
                d.sl = Some(1.0950);
                d.tp = Some(1.1100);
                d
            },
            deal("2", "p1", 30, "sell", "out", 0.10, 1.1050, 50.0),
        ];
        let tr = build_trades(&deals, 7);
        assert_eq!(tr.len(), 1);
        let t = &tr[0];
        assert_eq!(t.side, Side::Long);
        assert_eq!(t.account_id, 7);
        assert_eq!(t.position_id, "p1");
        assert_eq!(t.status, "closed");
        assert!((t.entry_price - 1.1).abs() < 1e-12);
        assert!((t.exit_price - 1.105).abs() < 1e-12);
        assert!((t.gross_profit - 50.0).abs() < 1e-12);
        assert!((t.commission + 2.0).abs() < 1e-12);
        assert!((t.pnl - 48.0).abs() < 1e-12);
        assert!((t.pips.unwrap() - 50.0).abs() < 1e-9);
        assert_eq!(t.duration_secs, 1800);
        assert!((t.r_multiple.unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn partial_close_weighted_prices() {
        let deals = vec![
            deal("1", "p2", 0, "sell", "in", 0.20, 1.2000, 0.0),
            deal("2", "p2", 10, "buy", "out", 0.10, 1.1900, 100.0),
            deal("3", "p2", 20, "buy", "out", 0.10, 1.1950, 50.0),
        ];
        let tr = build_trades(&deals, 1);
        assert_eq!(tr.len(), 1);
        let t = &tr[0];
        assert_eq!(t.side, Side::Short);
        assert!((t.volume - 0.20).abs() < 1e-12);
        assert!((t.exit_price - 1.1925).abs() < 1e-12);
        assert!((t.gross_profit - 150.0).abs() < 1e-12);
        assert_eq!(t.status, "closed");
        // 3 commissions of -1
        assert!((t.commission + 3.0).abs() < 1e-12);
    }

    #[test]
    fn scale_in_average_entry() {
        let deals = vec![
            deal("1", "p3", 0, "buy", "in", 0.10, 1.1000, 0.0),
            deal("2", "p3", 5, "buy", "in", 0.10, 1.1020, 0.0),
            deal("3", "p3", 15, "sell", "out", 0.20, 1.1050, 60.0),
        ];
        let tr = build_trades(&deals, 1);
        assert_eq!(tr.len(), 1);
        let t = &tr[0];
        assert!((t.entry_price - 1.101).abs() < 1e-12);
        assert!((t.volume - 0.20).abs() < 1e-12);
        assert_eq!(t.status, "closed");
    }

    #[test]
    fn open_position_not_closed() {
        let deals = vec![deal("1", "p4", 0, "buy", "in", 0.10, 1.1000, 0.0)];
        let tr = build_trades(&deals, 1);
        assert_eq!(tr.len(), 1);
        assert_eq!(tr[0].status, "open");
        assert_eq!(tr[0].close_time, 0);
        assert_eq!(tr[0].volume, 0.10);
    }

    #[test]
    fn inout_reversal_splits_into_two_trades() {
        // Long 0.10 opened at 1.10; a sell INOUT of 0.20 at 1.105 closes the long 0.10
        // and opens a short 0.10 (MT5 netting: inout volume = closed volume + reversed volume).
        let mut rev = deal("2", "p5", 10, "sell", "inout", 0.20, 1.1050, 50.0);
        rev.commission = -1.0;
        let deals = vec![
            deal("1", "p5", 0, "buy", "in", 0.10, 1.1000, 0.0),
            rev,
            deal("3", "p5", 20, "buy", "out", 0.10, 1.1000, 50.0),
        ];
        let tr = build_trades(&deals, 1);
        assert_eq!(tr.len(), 2);
        assert_eq!(tr[0].side, Side::Long);
        assert_eq!(tr[0].status, "closed");
        assert!((tr[0].exit_price - 1.105).abs() < 1e-12);
        assert_eq!(tr[1].side, Side::Short);
        assert_eq!(tr[1].status, "closed");
        assert!((tr[1].entry_price - 1.105).abs() < 1e-12);
        assert!((tr[1].exit_price - 1.1).abs() < 1e-12);
    }

    #[test]
    fn pip_sizes() {
        assert_eq!(pip_size("EURUSD"), 0.0001);
        assert_eq!(pip_size("USDJPY"), 0.01);
        assert_eq!(pip_size("XAUUSD"), 0.1);
        assert_eq!(pip_size("US30"), 1.0);
        assert_eq!(pip_size("BTCUSD"), 1.0);
    }

    #[test]
    fn csv_export_escapes_fields() {
        let mut t = sample_closed();
        t.note = Some("held, \"patient\" entry".into());
        t.tags = vec!["A+".into(), "News".into()];
        let csv = trades_csv(&[t]);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[1].contains("\"held, \"\"patient\"\" entry\""));
        assert!(lines[1].ends_with("A+; News"));
    }

    fn sample_closed() -> Trade {
        Trade {
            id: 1,
            account_id: 1,
            position_id: "p1".into(),
            symbol: "EURUSD".into(),
            side: Side::Long,
            open_time: 1_767_225_600_000,
            close_time: 1_767_229_200_000,
            volume: 0.1,
            entry_price: 1.1,
            exit_price: 1.102,
            pnl: 20.0,
            duration_secs: 3600,
            r_multiple: Some(1.0),
            status: "closed".into(),
            ..Default::default()
        }
    }

    #[test]
    fn empty_position_id_falls_back_to_ticket() {
        let mut d = deal("9", "", 0, "buy", "in", 0.10, 1.1, 0.0);
        d.entry = "in".into();
        let deals = vec![d, deal("10", "", 5, "sell", "out", 0.10, 1.11, 100.0)];
        // different tickets without position ids → two separate rows: one open, one ignored exit
        let tr = build_trades(&deals, 1);
        assert_eq!(tr.len(), 1);
        assert_eq!(tr[0].position_id, "9");
        assert_eq!(tr[0].status, "open");
    }
}
