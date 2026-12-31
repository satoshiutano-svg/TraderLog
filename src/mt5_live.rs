//! Live MT5 client over the WebTerminal WebSocket protocol — pure Rust, read-only.
//!
//! No MetaTrader terminal, no Wine, no EA, no helper binary. Connects straight to the
//! broker's MT5 web-terminal endpoint (TLS + WebSocket, AES-256-CBC encrypted frames),
//! logs in with account number + password + server, and reads the account record plus
//! deal history. Only read commands exist in this module: HELLO, LOGIN, ACCOUNT, HISTORY,
//! PING, LOGOUT. There is no order-sending code.
//!
//! Wire protocol ported from `rhamaxv/mt5direct` (MIT License, Copyright (c) 2026 rhamaxv);
//! server registry/server list come from MetaQuotes' public web-terminal directory.

use crate::ingest::Deal;
use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use std::collections::HashMap;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Overall budget for one connect attempt (DNS, TCP, TLS, WebSocket, sign-in,
/// account + first history). Keeps a dead host from spinning for minutes.
pub const CONNECT_DEADLINE: Duration = Duration::from_secs(25);
/// Per-address TCP connect timeout.
const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// TLS handshake timeout.
const TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Cap for each unknown-server HTTPS probe (the overall deadline still applies).
const PROBE_TIMEOUT: Duration = Duration::from_secs(6);
const CONNECT_TIMEOUT_MSG: &str = "Connection timed out — check your internet connection and try again";

type Aes256CbcEnc = cbc::Encryptor<aes::Aes256>;
type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;

const ZERO_IV: [u8; 16] = [0u8; 16];
/// Bootstrap key used for the HELLO handshake before the server hands us a session key.
const INITIAL_KEY: [u8; 32] = [
    0x02, 0xde, 0x02, 0xa1, 0xa6, 0x5c, 0xc7, 0x94, 0x68, 0x4f, 0xcb, 0xea, 0x1e, 0xcb, 0x0f, 0xd7,
    0x4a, 0xe6, 0x57, 0xe4, 0x36, 0x62, 0xc1, 0x1e, 0xee, 0x88, 0x5d, 0x2f, 0xd6, 0x4f, 0x49, 0x64,
];

const CMD_HELLO: u16 = 0;
const CMD_LOGOUT: u16 = 2;
const CMD_ACCOUNT: u16 = 3;
const CMD_INIT_TRADING: u16 = 4;
const CMD_HISTORY: u16 = 5;
const CMD_LOGIN: u16 = 28;
const CMD_PING: u16 = 51;

const WS_PATH: &str = "/terminal";
const LOGIN_TOKEN_SIZE: usize = 160;
const ACCOUNT_MIN_SIZE: usize = 89;
const DEAL_RECORD_SIZE: usize = 356;

/// Errors from the live client, already phrased for the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveError {
    /// Wrong account/password/server, or the account is disabled.
    Auth(String),
    /// No web-terminal host known or reachable for the server name.
    ServerNotFound(String),
    /// Socket/TLS problem or dropped connection.
    Network(String),
    /// Server answered with an error status or an unreadable payload.
    Protocol(String),
    /// Request timed out.
    Timeout(String),
    /// The worker was asked to stop.
    Stopped,
}

impl LiveError {
    pub fn message(&self) -> String {
        match self {
            LiveError::Auth(s)
            | LiveError::ServerNotFound(s)
            | LiveError::Network(s)
            | LiveError::Protocol(s)
            | LiveError::Timeout(s) => s.clone(),
            LiveError::Stopped => "Stopped".into(),
        }
    }
}

impl std::fmt::Display for LiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

// ---------------------------------------------------------------------------
// Encryption + framing
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct AesCipher {
    key: [u8; 32],
}

impl AesCipher {
    pub fn new(key: [u8; 32]) -> Self {
        Self { key }
    }

    pub fn encrypt(&self, plaintext: &[u8]) -> Vec<u8> {
        let enc = Aes256CbcEnc::new(&self.key.into(), &ZERO_IV.into());
        enc.encrypt_padded_vec_mut::<Pkcs7>(plaintext)
    }

    pub fn decrypt(&self, ciphertext: &[u8]) -> Option<Vec<u8>> {
        if ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
            return None;
        }
        let dec = Aes256CbcDec::new(&self.key.into(), &ZERO_IV.into());
        dec.decrypt_padded_vec_mut::<Pkcs7>(ciphertext).ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub cmd: u16,
    pub status: u8,
    pub payload: Vec<u8>,
}

/// Outbound wire frame: `[u32 encrypted_len][u32 1][AES(rand2 + cmd16 + payload)]`.
pub fn encode_frame(cipher: &AesCipher, cmd: u16, payload: &[u8]) -> Vec<u8> {
    let mut inner = Vec::with_capacity(4 + payload.len());
    let mut rnd = [0u8; 2];
    let _ = getrandom::fill(&mut rnd);
    inner.extend_from_slice(&rnd);
    inner.extend_from_slice(&cmd.to_le_bytes());
    inner.extend_from_slice(payload);
    let encrypted = cipher.encrypt(&inner);
    let mut out = Vec::with_capacity(8 + encrypted.len());
    out.extend_from_slice(&(encrypted.len() as u32).to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&encrypted);
    out
}

/// Inbound wire frame: skip 8 outer bytes, decrypt, then `rand2 + cmd16 + status8 + payload`.
pub fn decode_frame(cipher: &AesCipher, data: &[u8]) -> Option<Frame> {
    if data.len() < 8 {
        return None;
    }
    let pt = cipher.decrypt(&data[8..])?;
    if pt.len() < 5 {
        return None;
    }
    Some(Frame {
        cmd: u16::from_le_bytes([pt[2], pt[3]]),
        status: pt[4],
        payload: pt[5..].to_vec(),
    })
}

/// Build an inbound wire frame (used by tests and diagnostics).
#[cfg(test)]
fn encode_inbound(cipher: &AesCipher, cmd: u16, status: u8, payload: &[u8]) -> Vec<u8> {
    let mut inner = vec![0u8, 0u8];
    inner.extend_from_slice(&cmd.to_le_bytes());
    inner.push(status);
    inner.extend_from_slice(payload);
    let encrypted = cipher.encrypt(&inner);
    let mut out = Vec::with_capacity(8 + encrypted.len());
    out.extend_from_slice(&(encrypted.len() as u32).to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&encrypted);
    out
}

// ---------------------------------------------------------------------------
// Little-endian readers
// ---------------------------------------------------------------------------

fn read_u16(d: &[u8], off: usize) -> u16 {
    d.get(off..off + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .unwrap_or(0)
}

fn read_u32(d: &[u8], off: usize) -> u32 {
    d.get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .unwrap_or(0)
}

fn read_i64(d: &[u8], off: usize) -> i64 {
    d.get(off..off + 8)
        .map(|b| i64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
        .unwrap_or(0)
}

fn read_u64(d: &[u8], off: usize) -> u64 {
    d.get(off..off + 8)
        .map(|b| u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
        .unwrap_or(0)
}

fn read_f64(d: &[u8], off: usize) -> f64 {
    f64::from_bits(read_u64(d, off))
}

/// Fixed-width UTF-16-LE field, cut at the first NUL. Empty if out of range.
fn read_wchar(d: &[u8], off: usize, len: usize) -> String {
    let Some(slice) = d.get(off..off + len) else {
        return String::new();
    };
    let mut units = Vec::with_capacity(len / 2);
    for ch in slice.chunks_exact(2) {
        let u = u16::from_le_bytes([ch[0], ch[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

fn push_wchar(out: &mut Vec<u8>, value: &str, pad_bytes: usize) {
    let enc = value.encode_utf16().flat_map(|u| u.to_le_bytes()).collect::<Vec<u8>>();
    let n = enc.len().min(pad_bytes);
    out.extend_from_slice(&enc[..n]);
    out.resize(out.len() + (pad_bytes - n), 0);
}

// ---------------------------------------------------------------------------
// Login payload
// ---------------------------------------------------------------------------

/// Build the cmd 28 password-login body (920 bytes). Pure and unit-tested.
pub fn build_login_payload(login: i64, password: &str, device_hash: &[u8; 16], host: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(920);
    out.extend_from_slice(&0u32.to_le_bytes()); // request id
    push_wchar(&mut out, password, 64);
    push_wchar(&mut out, "", 128);
    out.extend_from_slice(device_hash);
    push_wchar(&mut out, "", 64);
    push_wchar(&mut out, "", 64);
    out.extend_from_slice(&0u64.to_le_bytes());
    push_wchar(&mut out, "", 128);
    let host_u16 = host.encode_utf16().count().min(128) as u32;
    out.extend_from_slice(&host_u16.to_le_bytes());
    push_wchar(&mut out, host, 256);
    out.extend_from_slice(&(login as u64).to_le_bytes());
    out.resize(out.len() + LOGIN_TOKEN_SIZE, 0); // token: empty -> zeros
    out.extend_from_slice(&0u64.to_le_bytes()); // um
    out.extend_from_slice(&0u64.to_le_bytes()); // tail
    out
}

// ---------------------------------------------------------------------------
// Account + deal parsing
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveAccountInfo {
    pub balance: f64,
    pub credit: f64,
    pub currency: String,
    /// 2 = demo on the servers observed so far.
    pub account_type: u32,
    pub leverage: u32,
    pub group: String,
    pub server_id: u16,
    pub server: String,
    pub company: String,
}

impl LiveAccountInfo {
    pub fn is_demo(&self) -> bool {
        self.account_type == 2
    }
}

/// Parse a successful ACCOUNT (cmd 3) reply payload. `None` if too short.
pub fn parse_account_payload(payload: &[u8]) -> Option<LiveAccountInfo> {
    if payload.len() < ACCOUNT_MIN_SIZE {
        return None;
    }
    let n = payload.len();
    Some(LiveAccountInfo {
        balance: read_f64(payload, 9),
        credit: read_f64(payload, 17),
        currency: read_wchar(payload, 25, 64),
        account_type: if n >= 97 { read_u32(payload, 89) } else { 0 },
        leverage: if n >= 97 { read_u32(payload, 93) } else { 0 },
        group: if n >= 353 { read_wchar(payload, 97, 256) } else { String::new() },
        server_id: if n >= 355 { read_u16(payload, 353) } else { 0 },
        server: if n >= 483 { read_wchar(payload, 355, 128) } else { String::new() },
        company: if n >= 611 { read_wchar(payload, 483, 128) } else { String::new() },
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveDeal {
    pub ticket: i64,
    pub order: i64,
    pub position_id: i64,
    /// Unix seconds, UTC.
    pub time_sec: u32,
    pub symbol: String,
    /// 0 buy, 1 sell.
    pub action: u32,
    /// 0 in, 1 out, 2 inout, 3 out_by.
    pub entry: u32,
    pub price: f64,
    pub volume: f64,
    pub profit: f64,
    pub comment: String,
}

impl LiveDeal {
    pub fn entry_name(&self) -> Option<&'static str> {
        match self.entry {
            0 => Some("in"),
            1 => Some("out"),
            2 => Some("inout"),
            3 => Some("out_by"),
            _ => None,
        }
    }

    /// Convert into the journal's raw deal row (same shape as the EA/CSV importers).
    pub fn to_ingest_deal(&self) -> Deal {
        Deal {
            ticket: self.ticket.to_string(),
            position_id: if self.position_id != 0 {
                self.position_id.to_string()
            } else {
                self.ticket.to_string()
            },
            order_id: self.order.to_string(),
            time_ms: self.time_sec as i64 * 1000,
            deal_type: if self.action == 0 { "buy" } else { "sell" }.to_string(),
            entry: self.entry_name().unwrap_or("in").to_string(),
            symbol: self.symbol.clone(),
            volume: self.volume,
            price: self.price,
            profit: self.profit,
            commission: 0.0,
            swap: 0.0,
            fee: 0.0,
            sl: None,
            tp: None,
            magic: 0,
            comment: self.comment.clone(),
        }
    }
}

fn clean_price(v: f64) -> Option<f64> {
    if v > 0.0 && v < 1e10 {
        Some(v)
    } else {
        None
    }
}

fn parse_deal_record(rec: &[u8]) -> Option<LiveDeal> {
    if rec.len() < DEAL_RECORD_SIZE {
        return None;
    }
    let action = read_u32(rec, 152);
    let entry = read_u32(rec, 156);
    // Only real trade deals: skip balance/credit/commission/etc. records.
    if action > 1 || entry > 3 {
        return None;
    }
    Some(LiveDeal {
        ticket: read_i64(rec, 0),
        order: read_i64(rec, 72),
        time_sec: read_u32(rec, 80),
        symbol: read_wchar(rec, 88, 64),
        action,
        entry,
        price: read_f64(rec, 160),
        volume: read_u64(rec, 192) as f64 / 1e8,
        profit: read_f64(rec, 200),
        position_id: read_i64(rec, 248),
        comment: read_wchar(rec, 256, 64),
    })
}

/// Parse a successful HISTORY (cmd 5) reply: `[u32 deal_count][deals...][orders...]`.
pub fn parse_history_payload(payload: &[u8]) -> Vec<LiveDeal> {
    if payload.len() < 4 {
        return Vec::new();
    }
    let count = read_u32(payload, 0) as usize;
    let mut deals = Vec::new();
    let mut off = 4usize;
    for _ in 0..count {
        if off + DEAL_RECORD_SIZE > payload.len() {
            break;
        }
        if let Some(d) = parse_deal_record(&payload[off..off + DEAL_RECORD_SIZE]) {
            deals.push(d);
        }
        off += DEAL_RECORD_SIZE;
    }
    deals
}

/// Kept for tests/diagnostics: SL/TP live in the deal record but TraderLog's deal rows
/// carry them as options.
#[allow(dead_code)]
pub fn deal_sl_tp(rec: &[u8]) -> (Option<f64>, Option<f64>) {
    if rec.len() < 192 {
        return (None, None);
    }
    (clean_price(read_f64(rec, 176)), clean_price(read_f64(rec, 184)))
}

// ---------------------------------------------------------------------------
// Server discovery (MetaQuotes directory list + web-terminal registry)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub server: String,
    pub broker: String,
    pub build: u32,
}

impl Endpoint {
    pub fn address(&self) -> String {
        if self.port == 443 {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
struct Pattern {
    host: String,
    #[serde(default = "default_port")]
    port: u16,
}

fn default_port() -> u16 {
    443
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
struct Registry {
    #[serde(default)]
    servers: HashMap<String, String>,
    #[serde(default)]
    patterns: HashMap<String, Pattern>,
}

fn registry() -> &'static Registry {
    static REG: OnceLock<Registry> = OnceLock::new();
    REG.get_or_init(|| {
        serde_json::from_str::<Registry>(include_str!("../assets/mt5/webterminals.json"))
            .unwrap_or_default()
    })
}

fn bundled_servers() -> &'static Vec<String> {
    static SERVERS: OnceLock<Vec<String>> = OnceLock::new();
    SERVERS.get_or_init(|| {
        serde_json::from_str::<Vec<String>>(include_str!("../assets/mt5/servers.json"))
            .unwrap_or_default()
    })
}

struct ServerEntry {
    name: &'static str,
    lower: String,
}

/// Bundled server names with their lowercase form computed once (the connect form
/// searches this list every frame while the server field has text).
fn server_index() -> &'static [ServerEntry] {
    static INDEX: OnceLock<Vec<ServerEntry>> = OnceLock::new();
    INDEX
        .get_or_init(|| {
            bundled_servers()
                .iter()
                .map(|name| ServerEntry {
                    name: name.as_str(),
                    lower: name.to_ascii_lowercase(),
                })
                .collect()
        })
        .as_slice()
}

/// Searchable list of MT5 trade server names (MetaQuotes directory snapshot).
pub fn search_servers(query: &str, limit: usize) -> Vec<String> {
    let q = query.trim().to_ascii_lowercase();
    let all = server_index();
    if q.is_empty() {
        return all.iter().take(limit).map(|e| e.name.to_string()).collect();
    }
    let mut hits: Vec<(u8, &ServerEntry)> = Vec::new();
    for entry in all {
        let lower = entry.lower.as_str();
        if lower.starts_with(&q) {
            hits.push((0, entry));
        } else if let Some((broker, _)) = lower.split_once('-') {
            if broker == q {
                hits.push((1, entry));
            } else if lower.contains(&q) {
                hits.push((2, entry));
            }
        } else if lower.contains(&q) {
            hits.push((2, entry));
        }
    }
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(b.1.name)));
    hits.into_iter()
        .take(limit)
        .map(|(_, e)| e.name.to_string())
        .collect()
}

fn split_address(address: &str) -> (String, u16) {
    match address.rsplit_once(':') {
        Some((host, port)) => (host.to_string(), port.parse().unwrap_or(443)),
        None => (address.to_string(), 443),
    }
}

fn candidate_addresses(name: &str) -> Vec<String> {
    let reg = registry();
    let mut out: Vec<String> = Vec::new();
    if let Some((_, addr)) = reg.servers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
        out.push(addr.clone());
    }
    if let Some((broker, code)) = name.split_once('-') {
        let code_l = code.to_ascii_lowercase();
        let broker_l = broker.to_ascii_lowercase();
        if let Some((_, pat)) = reg.patterns.iter().find(|(k, _)| k.eq_ignore_ascii_case(broker)) {
            let host = pat
                .host
                .replace("{code}", &code_l)
                .replace("{broker}", &broker_l);
            out.push(if pat.port == 443 {
                host
            } else {
                format!("{host}:{}", pat.port)
            });
        }
        out.push(format!("{code_l}.{broker_l}webterm.com"));
        out.push(format!("{code_l}.webterminal-{broker_l}.com"));
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|a| seen.insert(a.to_ascii_lowercase()));
    out
}

/// Extract the `window.__terminal_params = {...}` JSON object from a terminal page.
pub fn extract_terminal_params(page: &str) -> Option<serde_json::Value> {
    let idx = page.find("__terminal_params")?;
    let rest = &page[idx..];
    let start = rest.find('{')?;
    let bytes = rest.as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return serde_json::from_str(&rest[start..=i]).ok();
                }
            }
            _ => {}
        }
    }
    None
}

fn http_get(url: &str, timeout: Duration) -> Result<String, String> {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .build();
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .tls_config(tls)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut resp = agent
        .get(url)
        .header("User-Agent", "TraderLog/0.1")
        .call()
        .map_err(|e| e.to_string())?;
    resp.body_mut().read_to_string().map_err(|e| e.to_string())
}

fn inspect_host(host: &str, port: u16, timeout: Duration) -> Vec<Endpoint> {
    let url = format!("https://{host}:{port}{WS_PATH}");
    let Ok(page) = http_get(&url, timeout) else {
        return Vec::new();
    };
    let Some(params) = extract_terminal_params(&page) else {
        return Vec::new();
    };
    let broker = params
        .get("broker")
        .and_then(|b| b.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let build = params.get("build").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let mut out = Vec::new();
    if let Some(servers) = params.get("servers").and_then(|v| v.as_array()) {
        for s in servers {
            if let Some(name) = s.get("server").and_then(|v| v.as_str()) {
                out.push(Endpoint {
                    host: host.to_string(),
                    port,
                    server: name.to_string(),
                    broker: broker.clone(),
                    build,
                });
            }
        }
    }
    out
}

/// Endpoint from the bundled verified registry (exact host or broker pattern).
/// No network probe: the HTTPS page check is slow/flaky and the WSS login already
/// proves the host serves this account.
fn registry_endpoint(name: &str) -> Option<Endpoint> {
    let reg = registry();
    if let Some((_, addr)) = reg.servers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
        let (host, port) = split_address(addr);
        return Some(Endpoint {
            host,
            port,
            server: name.to_string(),
            broker: String::new(),
            build: 0,
        });
    }
    if let Some((broker, code)) = name.split_once('-') {
        if let Some((_, pat)) = reg.patterns.iter().find(|(k, _)| k.eq_ignore_ascii_case(broker)) {
            let host = pat
                .host
                .replace("{code}", &code.to_ascii_lowercase())
                .replace("{broker}", &broker.to_ascii_lowercase());
            return Some(Endpoint {
                host,
                port: pat.port,
                server: name.to_string(),
                broker: broker.to_string(),
                build: 0,
            });
        }
    }
    None
}

/// Find the web-terminal host serving `server`. Known servers come straight from the
/// bundled registry; anything else falls back to probing guessed hosts, capped by
/// `deadline` so an unknown server cannot spin for minutes.
pub fn resolve_server_until(server: &str, deadline: Instant) -> Result<Endpoint, LiveError> {
    let name = server.trim();
    if name.is_empty() {
        return Err(LiveError::ServerNotFound("Enter your broker's MT5 server name".into()));
    }
    if let Some(ep) = registry_endpoint(name) {
        return Ok(ep);
    }
    let candidates = candidate_addresses(name);
    if candidates.is_empty() {
        return Err(LiveError::ServerNotFound(format!(
            "Unknown server '{name}'. Pick the exact server name from the list."
        )));
    }
    for addr in &candidates {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining < Duration::from_millis(200) {
            return Err(LiveError::Timeout(format!(
                "Timed out finding a web terminal for '{name}'. Check your internet connection and try again."
            )));
        }
        let (host, port) = split_address(addr);
        for ep in inspect_host(&host, port, remaining.min(PROBE_TIMEOUT)) {
            if ep.server.eq_ignore_ascii_case(name) {
                return Ok(ep);
            }
        }
    }
    if Instant::now() >= deadline {
        return Err(LiveError::Timeout(format!(
            "Timed out finding a web terminal for '{name}'. Check your internet connection and try again."
        )));
    }
    // Network/probe failure (not a bad server name) so the worker retries with backoff.
    Err(LiveError::Network(format!(
        "Could not reach a web terminal for '{name}'. Check your internet connection, or use manual import for this account."
    )))
}

/// Resolve a server with the default connect deadline.
pub fn resolve_server(server: &str) -> Result<Endpoint, LiveError> {
    resolve_server_until(server, Instant::now() + CONNECT_DEADLINE)
}

// ---------------------------------------------------------------------------
// Live session (blocking WebSocket, read-only commands only)
// ---------------------------------------------------------------------------

pub struct LiveSession {
    ws: tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
    cipher: AesCipher,
    server_id: u16,
    queue: Vec<Frame>,
    trading_inited: bool,
}

/// Resolve `host:port` on a helper thread so a dead resolver cannot block past `deadline`.
fn resolve_addrs(host: &str, port: u16, deadline: Instant) -> Result<Vec<SocketAddr>, LiveError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(LiveError::Timeout(CONNECT_TIMEOUT_MSG.into()));
    }
    let (tx, rx) = mpsc::channel();
    let target = format!("{host}:{port}");
    std::thread::Builder::new()
        .name("traderlog-dns".into())
        .spawn(move || {
            let res = target
                .to_socket_addrs()
                .map(|it| it.collect::<Vec<_>>());
            let _ = tx.send(res);
        })
        .map_err(|e| LiveError::Network(format!("Could not start DNS lookup: {e}")))?;
    match rx.recv_timeout(remaining) {
        Ok(Ok(addrs)) if !addrs.is_empty() => Ok(addrs),
        Ok(Ok(_)) => Err(LiveError::Network(format!("No address found for {host}"))),
        Ok(Err(e)) => Err(LiveError::Network(format!("Could not resolve {host}: {e}"))),
        Err(_) => Err(LiveError::Timeout(format!("Timed out finding {host}"))),
    }
}

impl LiveSession {
    /// Connect, TLS-verify, and run the HELLO handshake (switches to the session key).
    pub fn open(endpoint: &Endpoint, stop: &std::sync::atomic::AtomicBool) -> Result<Self, LiveError> {
        Self::open_until(endpoint, stop, Instant::now() + CONNECT_DEADLINE)
    }

    /// Like [`LiveSession::open`], bounded by `deadline`: each address gets at most 8 s to
    /// accept TCP, the TLS handshake at most 10 s, and the WebSocket upgrade + HELLO must
    /// finish before the deadline.
    pub fn open_until(
        endpoint: &Endpoint,
        stop: &std::sync::atomic::AtomicBool,
        deadline: Instant,
    ) -> Result<Self, LiveError> {
        use std::sync::atomic::Ordering;
        if stop.load(Ordering::Relaxed) {
            return Err(LiveError::Stopped);
        }
        let host = endpoint.host.as_str();
        let addrs = resolve_addrs(host, endpoint.port, deadline)?;
        let mut tcp: Option<TcpStream> = None;
        let mut last_err: Option<std::io::Error> = None;
        for addr in addrs {
            if stop.load(Ordering::Relaxed) {
                return Err(LiveError::Stopped);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            match TcpStream::connect_timeout(&addr, remaining.min(TCP_CONNECT_TIMEOUT)) {
                Ok(s) => {
                    tcp = Some(s);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        let tcp = match tcp {
            Some(s) => s,
            None => {
                if Instant::now() >= deadline
                    || last_err
                        .as_ref()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::TimedOut)
                {
                    return Err(LiveError::Timeout(format!("Connection to {host} timed out")));
                }
                let why = last_err
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "no address to connect to".into());
                return Err(LiveError::Network(format!("Could not connect to {host}: {why}")));
            }
        };
        let _ = tcp.set_nodelay(true);

        // TLS handshake: bounded by its own timeout and the overall deadline.
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(LiveError::Timeout(CONNECT_TIMEOUT_MSG.into()));
        }
        let tls_timeout = remaining.min(TLS_HANDSHAKE_TIMEOUT);
        let _ = tcp.set_read_timeout(Some(tls_timeout));
        let _ = tcp.set_write_timeout(Some(tls_timeout));
        let connector = native_tls::TlsConnector::builder()
            .build()
            .map_err(|e| LiveError::Network(format!("TLS setup failed: {e}")))?;
        let started = Instant::now();
        let tls = match connector.connect(host, tcp) {
            Ok(s) => s,
            Err(native_tls::HandshakeError::WouldBlock(_)) => {
                return Err(LiveError::Timeout(format!(
                    "TLS handshake with {host} timed out"
                )));
            }
            Err(native_tls::HandshakeError::Failure(e)) => {
                let timed_out =
                    started.elapsed() >= tls_timeout.saturating_sub(Duration::from_millis(150));
                if timed_out {
                    return Err(LiveError::Timeout(format!(
                        "TLS handshake with {host} timed out"
                    )));
                }
                return Err(LiveError::Network(format!("Could not connect to {host}: {e}")));
            }
        };

        // WebSocket upgrade, bounded by the remaining deadline.
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(LiveError::Timeout(CONNECT_TIMEOUT_MSG.into()));
        }
        let ws_timeout = remaining.min(TLS_HANDSHAKE_TIMEOUT);
        let _ = tls.get_ref().set_read_timeout(Some(ws_timeout));
        let _ = tls.get_ref().set_write_timeout(Some(ws_timeout));
        let url = format!("wss://{}:{}{}", endpoint.host, endpoint.port, WS_PATH);
        let stream = tungstenite::stream::MaybeTlsStream::NativeTls(tls);
        let (mut ws, _resp) = tungstenite::client(url.as_str(), stream).map_err(|e| {
            let msg = e.to_string().to_ascii_lowercase();
            if Instant::now() >= deadline || msg.contains("timed out") || msg.contains("would block")
            {
                LiveError::Timeout(format!("Connection to {} timed out", endpoint.host))
            } else {
                LiveError::Network(format!("Could not connect to {}: {e}", endpoint.host))
            }
        })?;
        if let tungstenite::stream::MaybeTlsStream::NativeTls(tls) = ws.get_mut() {
            let _ = tls.get_mut().set_read_timeout(Some(Duration::from_millis(250)));
            let _ = tls.get_mut().set_write_timeout(Some(Duration::from_secs(10)));
        }
        let mut s = LiveSession {
            ws,
            cipher: AesCipher::new(INITIAL_KEY),
            server_id: 0,
            queue: Vec::new(),
            trading_inited: false,
        };
        s.send_frame(CMD_HELLO, &[0u8; 64])?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(LiveError::Timeout(CONNECT_TIMEOUT_MSG.into()));
        }
        let resp = s.recv_frame(
            CMD_HELLO,
            remaining.min(Duration::from_secs(12)),
            stop,
        )?;
        if resp.status != 0 || resp.payload.len() < 98 {
            return Err(LiveError::Protocol(
                "Handshake with the broker's web terminal failed".into(),
            ));
        }
        s.server_id = read_u16(&resp.payload, 0);
        let mut key = [0u8; 32];
        key.copy_from_slice(&resp.payload[66..98]);
        s.cipher = AesCipher::new(key);
        Ok(s)
    }

    pub fn server_id(&self) -> u16 {
        self.server_id
    }

    fn send_frame(&mut self, cmd: u16, payload: &[u8]) -> Result<(), LiveError> {
        let wire = encode_frame(&self.cipher, cmd, payload);
        self.ws
            .send(tungstenite::Message::Binary(wire.into()))
            .map_err(|e| match e {
                tungstenite::Error::Io(io) => LiveError::Network(format!("Connection lost: {io}")),
                other => LiveError::Network(format!("Connection lost: {other}")),
            })
    }

    fn recv_frame(
        &mut self,
        expected_cmd: u16,
        timeout: Duration,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Frame, LiveError> {
        use std::sync::atomic::Ordering;
        if let Some(pos) = self.queue.iter().position(|f| f.cmd == expected_cmd) {
            return Ok(self.queue.remove(pos));
        }
        let deadline = Instant::now() + timeout;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err(LiveError::Stopped);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(LiveError::Timeout(
                    "The MT5 server did not answer in time".into(),
                ));
            }
            let _ = self.ws.flush();
            match self.ws.read() {
                Ok(tungstenite::Message::Binary(data)) => {
                    let Some(frame) = decode_frame(&self.cipher, &data) else {
                        continue;
                    };
                    if frame.cmd == expected_cmd {
                        return Ok(frame);
                    }
                    self.queue.push(frame);
                }
                Ok(tungstenite::Message::Ping(_)) | Ok(tungstenite::Message::Pong(_)) => {
                    let _ = self.ws.flush();
                }
                Ok(tungstenite::Message::Close(_)) => {
                    return Err(LiveError::Network("The server closed the connection".into()));
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(io))
                    if matches!(
                        io.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    // Idle poll window — loop around and re-check the stop flag/deadline.
                }
                Err(e) => {
                    return Err(LiveError::Network(format!("Connection lost: {e}")));
                }
            }
        }
    }

    fn request(
        &mut self,
        cmd: u16,
        payload: &[u8],
        timeout: Duration,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Frame, LiveError> {
        // Drop stale pushes of the same command (the server can push state unprompted).
        self.queue.retain(|f| f.cmd != cmd);
        self.send_frame(cmd, payload)?;
        self.recv_frame(cmd, timeout, stop)
    }

    /// Like [`LiveSession::request`], capping the wait so it also respects an overall
    /// connect deadline.
    fn request_until(
        &mut self,
        cmd: u16,
        payload: &[u8],
        base_timeout: Duration,
        deadline: Option<Instant>,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Frame, LiveError> {
        let timeout = match deadline {
            Some(d) => {
                let remaining = d.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(LiveError::Timeout(CONNECT_TIMEOUT_MSG.into()));
                }
                base_timeout.min(remaining)
            }
            None => base_timeout,
        };
        self.request(cmd, payload, timeout, stop)
    }

    /// Password login (cmd 28). Investor (read-only) passwords work here.
    pub fn login(
        &mut self,
        login: i64,
        password: &str,
        host: &str,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<(), LiveError> {
        self.login_until(login, password, host, stop, None)
    }

    /// Like [`LiveSession::login`], bounded by an optional overall deadline.
    pub fn login_until(
        &mut self,
        login: i64,
        password: &str,
        host: &str,
        stop: &std::sync::atomic::AtomicBool,
        deadline: Option<Instant>,
    ) -> Result<(), LiveError> {
        let mut device = [0u8; 16];
        getrandom::fill(&mut device).map_err(|e| LiveError::Protocol(format!("RNG failed: {e}")))?;
        let payload = build_login_payload(login, password, &device, host);
        let resp = self.request_until(
            CMD_LOGIN,
            &payload,
            Duration::from_secs(15),
            deadline,
            stop,
        )?;
        if resp.status != 0 {
            return Err(LiveError::Auth(format!(
                "Login rejected (code {}). Check the account number, password and server — an investor (read-only) password also works.",
                resp.status
            )));
        }
        Ok(())
    }

    pub fn account_info(
        &mut self,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<LiveAccountInfo, LiveError> {
        self.account_info_until(stop, None)
    }

    pub fn account_info_until(
        &mut self,
        stop: &std::sync::atomic::AtomicBool,
        deadline: Option<Instant>,
    ) -> Result<LiveAccountInfo, LiveError> {
        let resp = self.request_until(CMD_ACCOUNT, &[], Duration::from_secs(12), deadline, stop)?;
        if resp.status != 0 {
            return Err(LiveError::Protocol(format!(
                "Account info request failed (code {})",
                resp.status
            )));
        }
        parse_account_payload(&resp.payload)
            .ok_or_else(|| LiveError::Protocol("Unexpected account info reply".into()))
    }

    /// Deal history for `[from_ts, to_ts]`; `(0, 0)` asks for everything the server sends.
    pub fn history(
        &mut self,
        from_ts: u32,
        to_ts: u32,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Vec<LiveDeal>, LiveError> {
        self.history_until(from_ts, to_ts, stop, None)
    }

    /// Like [`LiveSession::history`], bounded by an optional overall deadline.
    pub fn history_until(
        &mut self,
        from_ts: u32,
        to_ts: u32,
        stop: &std::sync::atomic::AtomicBool,
        deadline: Option<Instant>,
    ) -> Result<Vec<LiveDeal>, LiveError> {
        // The web terminal opens the trading session (INIT_TRADING, read-only snapshot of
        // open positions/orders) before asking for history; some servers ignore HISTORY
        // until then. Failure here is non-fatal — the HISTORY reply is authoritative.
        if !self.trading_inited {
            self.trading_inited = true;
            let _ = self.request_until(
                CMD_INIT_TRADING,
                &[],
                Duration::from_secs(8),
                deadline,
                stop,
            );
        }
        let mut payload = Vec::with_capacity(8);
        payload.extend_from_slice(&from_ts.to_le_bytes());
        payload.extend_from_slice(&to_ts.to_le_bytes());
        // The first HISTORY request after login is sometimes dropped by the web terminal
        // host (no reply, later ones answer instantly), so retry once on timeout.
        let resp = match self.request_until(
            CMD_HISTORY,
            &payload,
            Duration::from_millis(1500),
            deadline,
            stop,
        ) {
            Err(LiveError::Timeout(_)) => self.request_until(
                CMD_HISTORY,
                &payload,
                Duration::from_secs(20),
                deadline,
                stop,
            )?,
            other => other?,
        };
        // Some servers answer an empty history with status 1 and no payload; mt5direct
        // parses the payload regardless, so an empty payload is simply "no deals yet".
        Ok(parse_history_payload(&resp.payload))
    }

    pub fn ping(&mut self, stop: &std::sync::atomic::AtomicBool) -> Result<(), LiveError> {
        let resp = self.request(CMD_PING, &[], Duration::from_secs(6), stop)?;
        if resp.status != 0 {
            return Err(LiveError::Network(format!("Keep-alive failed (code {})", resp.status)));
        }
        Ok(())
    }

    pub fn logout(&mut self, stop: &std::sync::atomic::AtomicBool) {
        let _ = self.request(CMD_LOGOUT, &[], Duration::from_millis(800), stop);
    }
}

/// Everything one successful fetch gives us.
#[derive(Clone, Debug)]
pub struct LiveSnapshot {
    pub account: LiveAccountInfo,
    pub deals: Vec<LiveDeal>,
    pub endpoint: Endpoint,
}

/// One-shot connect + login + account + full deal history (used by tests and diagnostics).
pub fn fetch_once(
    server: &str,
    login: i64,
    password: &str,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<LiveSnapshot, LiveError> {
    let deadline = Instant::now() + CONNECT_DEADLINE;
    let endpoint = resolve_server_until(server, deadline)?;
    let mut session = LiveSession::open_until(&endpoint, stop, deadline)?;
    session.login_until(login, password, &endpoint.host, stop, Some(deadline))?;
    let account = session.account_info_until(stop, Some(deadline))?;
    let deals = session.history_until(0, 0, stop, Some(deadline))?;
    session.logout(stop);
    Ok(LiveSnapshot {
        account,
        deals,
        endpoint,
    })
}

// ---------------------------------------------------------------------------
// Credential vault (GNOME Keyring via Secret Service)
// ---------------------------------------------------------------------------

const KEYRING_SERVICE: &str = "traderlog-mt5";

fn keyring_user(login: &str, server: &str) -> String {
    format!("{}@{}", login.trim(), server.trim().to_ascii_lowercase())
}

/// Save (or replace) the MT5 password in the desktop keyring. Never touches SQLite.
pub fn keyring_set(login: &str, server: &str, password: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, &keyring_user(login, server))
        .map_err(|e| format!("Keyring unavailable: {e}"))?;
    entry
        .set_password(password)
        .map_err(|e| format!("Could not save password to keyring: {e}"))
}

/// Load the saved MT5 password, distinguishing "no saved password" from a keyring
/// error so the worker can explain why it needs the password again.
pub fn keyring_lookup(login: &str, server: &str) -> Result<Option<String>, String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, &keyring_user(login, server))
        .map_err(|e| format!("Keyring unavailable: {e}"))?;
    match entry.get_password() {
        Ok(p) => Ok(Some(p)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Could not read the saved password from the keyring: {e}")),
    }
}

/// Load the saved MT5 password, if any (errors collapse to `None`).
pub fn keyring_get(login: &str, server: &str) -> Option<String> {
    keyring_lookup(login, server).ok().flatten()
}

/// Remove the saved MT5 password. A missing entry counts as success.
pub fn keyring_remove(login: &str, server: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, &keyring_user(login, server))
        .map_err(|e| format!("Keyring unavailable: {e}"))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("Could not remove the saved password: {e}")),
    }
}

pub fn keyring_delete(login: &str, server: &str) {
    let _ = keyring_remove(login, server);
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u64(buf: &mut [u8], off: usize, v: u64) {
        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn put_i64(buf: &mut [u8], off: usize, v: i64) {
        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn put_f64(buf: &mut [u8], off: usize, v: f64) {
        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn put_wchar(buf: &mut [u8], off: usize, s: &str) {
        let enc = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect::<Vec<u8>>();
        buf[off..off + enc.len()].copy_from_slice(&enc);
    }

    #[test]
    fn aes_roundtrip_and_frame_codec() {
        let c = AesCipher::new([7u8; 32]);
        let pt = b"hello mt5 payload";
        assert_eq!(c.decrypt(&c.encrypt(pt)).unwrap(), pt);
        // PKCS#7 pads to a 16-byte boundary.
        assert_eq!(c.encrypt(pt).len() % 16, 0);
        // Short ciphertext does not parse.
        assert!(decode_frame(&c, &[0u8; 8]).is_none());

        let inbound = encode_inbound(&c, CMD_ACCOUNT, 0, &[1, 2, 3]);
        let frame = decode_frame(&c, &inbound).unwrap();
        assert_eq!(frame.cmd, CMD_ACCOUNT);
        assert_eq!(frame.status, 0);
        assert_eq!(frame.payload, vec![1, 2, 3]);

        // Outbound header: [len][1] and encrypted inner starts with 2 random bytes + cmd.
        let wire = encode_frame(&c, CMD_HISTORY, &[9, 9]);
        assert_eq!(&wire[4..8], &1u32.to_le_bytes());
        assert_eq!(read_u32(&wire, 0) as usize, wire.len() - 8);
        let inner = c.decrypt(&wire[8..]).unwrap();
        assert_eq!(inner[2..4], CMD_HISTORY.to_le_bytes());
        assert_eq!(&inner[4..], &[9, 9]);
    }

    #[test]
    fn login_payload_layout_matches_protocol() {
        let dev = [0x07u8; 16];
        let host = "mt5trial6.exwebterm.com";
        let pl = build_login_payload(414545497, "pw", &dev, host);
        assert_eq!(pl.len(), 920);
        assert_eq!(&pl[4..8], &"pw".encode_utf16().flat_map(|u| u.to_le_bytes()).collect::<Vec<u8>>()[..]);
        assert_eq!(&pl[196..212], &dev);
        assert_eq!(read_u32(&pl, 476) as usize, host.len());
        let host_enc: Vec<u8> = host.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(&pl[480..480 + host_enc.len()], &host_enc[..]);
        assert!(pl[480 + host_enc.len()..736].iter().all(|b| *b == 0));
        assert_eq!(read_u64(&pl, 736), 414545497);
        assert!(pl[744..904].iter().all(|b| *b == 0));
        // WCHAR fields are NUL-padded after the text.
        assert_eq!(pl[8], 0);
    }

    #[test]
    fn parse_account_record() {
        let mut buf = vec![0u8; 760];
        put_f64(&mut buf, 9, 100000.5);
        put_f64(&mut buf, 17, 25.0);
        put_wchar(&mut buf, 25, "USD");
        put_u32(&mut buf, 89, 2);
        put_u32(&mut buf, 93, 500);
        put_wchar(&mut buf, 97, "Demo\\MetaQuotes-Demo");
        put_u32(&mut buf, 0, 0); // no-op keep length
        buf[353..355].copy_from_slice(&6416u16.to_le_bytes());
        put_wchar(&mut buf, 355, "MetaQuotes-Demo");
        put_wchar(&mut buf, 483, "MetaQuotes Ltd.");
        let info = parse_account_payload(&buf).unwrap();
        assert_eq!(info.balance, 100000.5);
        assert_eq!(info.credit, 25.0);
        assert_eq!(info.currency, "USD");
        assert_eq!(info.account_type, 2);
        assert!(info.is_demo());
        assert_eq!(info.leverage, 500);
        assert_eq!(info.group, "Demo\\MetaQuotes-Demo");
        assert_eq!(info.server, "MetaQuotes-Demo");
        assert_eq!(info.company, "MetaQuotes Ltd.");
        // Short payloads: minimum 89 bytes parses, shorter does not.
        assert!(parse_account_payload(&buf[..88]).is_none());
        let min = parse_account_payload(&buf[..89]).unwrap();
        assert_eq!(min.balance, 100000.5);
        assert_eq!(min.leverage, 0);
        assert!(min.server.is_empty());
    }

    #[test]
    fn parse_history_deals_and_skips_non_trades() {
        fn deal(id: i64, action: u32, entry: u32, symbol: &str, t: u32, price: f64, vol_raw: u64, profit: f64) -> Vec<u8> {
            let mut rec = vec![0u8; DEAL_RECORD_SIZE];
            put_i64(&mut rec, 0, id);
            put_i64(&mut rec, 72, 66);
            put_u32(&mut rec, 80, t);
            put_wchar(&mut rec, 88, symbol);
            put_u32(&mut rec, 152, action);
            put_u32(&mut rec, 156, entry);
            put_f64(&mut rec, 160, price);
            put_u64(&mut rec, 192, vol_raw);
            put_f64(&mut rec, 200, profit);
            put_i64(&mut rec, 248, 900 + id);
            put_wchar(&mut rec, 256, "tp");
            rec
        }
        let mut payload = Vec::new();
        payload.extend_from_slice(&3u32.to_le_bytes());
        payload.extend_from_slice(&deal(55, 1, 1, "XAUUSD", 1_700_000_000, 2000.5, 2_000_000, -3.25));
        payload.extend_from_slice(&deal(56, 2, 0, "", 1_700_000_100, 0.0, 0, 500.0)); // balance deal -> skipped
        payload.extend_from_slice(&deal(57, 0, 0, "EURUSD", 1_700_000_200, 1.10, 10_000_000, 0.0));
        // Orders tail (ignored).
        payload.extend_from_slice(&1u32.to_le_bytes());
        payload.extend_from_slice(&vec![0u8; DEAL_RECORD_SIZE]);

        let deals = parse_history_payload(&payload);
        assert_eq!(deals.len(), 2);
        let d = &deals[0];
        assert_eq!(d.ticket, 55);
        assert_eq!(d.symbol, "XAUUSD");
        assert_eq!(d.time_sec, 1_700_000_000);
        assert_eq!(d.action, 1);
        assert_eq!(d.entry, 1);
        assert_eq!(d.entry_name(), Some("out"));
        assert_eq!(d.price, 2000.5);
        assert!((d.volume - 0.02).abs() < 1e-12);
        assert_eq!(d.profit, -3.25);
        assert_eq!(d.position_id, 955);
        assert_eq!(d.comment, "tp");
        assert_eq!(deals[1].entry_name(), Some("in"));
        assert!(parse_history_payload(b"\x01\x00").is_empty());
    }

    #[test]
    fn live_deal_maps_to_ingest_deal() {
        let d = LiveDeal {
            ticket: 10,
            order: 11,
            position_id: 12,
            time_sec: 1_700_000_000,
            symbol: "EURUSD".into(),
            action: 1,
            entry: 3,
            price: 1.1,
            volume: 0.1,
            profit: 5.0,
            comment: String::new(),
        };
        let row = d.to_ingest_deal();
        assert_eq!(row.ticket, "10");
        assert_eq!(row.position_id, "12");
        assert_eq!(row.time_ms, 1_700_000_000_000);
        assert_eq!(row.deal_type, "sell");
        assert_eq!(row.entry, "out_by");
        assert_eq!(row.profit, 5.0);
        // Position-less deal falls back to the deal ticket.
        let mut d2 = d.clone();
        d2.position_id = 0;
        assert_eq!(d2.to_ingest_deal().position_id, "10");
    }

    #[test]
    fn extract_terminal_params_handles_strings_and_braces() {
        let page = r#"<html><script>window.__terminal_params = { "build": 6416, "broker": { "name": "Broker } Ltd" }, "servers": [ { "server": "Broker-Demo" }, { "server": "Broker-Live" } ] };</script></html>"#;
        let v = extract_terminal_params(page).unwrap();
        assert_eq!(v["build"], 6416);
        assert_eq!(v["broker"]["name"], "Broker } Ltd");
        assert!(extract_terminal_params("<html>nothing</html>").is_none());
        assert!(extract_terminal_params("__terminal_params = { broken").is_none());
    }

    #[test]
    fn server_search_ranks_prefix_then_broker_then_contains() {
        let demo = search_servers("MetaQuotes", 12);
        assert!(demo.iter().any(|s| s == "MetaQuotes-Demo"));
        assert!(demo.iter().any(|s| s == "MetaQuotes-Data"));
        // Prefix matches come before broker-prefix matches.
        let ex = search_servers("Exness", 30);
        assert!(ex.iter().any(|s| s.starts_with("Exness-MT5")));
        assert!(search_servers("MetaQuotes", 1).len() == 1);
        // Bundled list is non-trivial.
        assert!(bundled_servers().len() > 1000);
    }

    #[test]
    fn registry_maps_metaquotes_demo() {
        let cands = candidate_addresses("MetaQuotes-Demo");
        assert_eq!(cands.first().map(String::as_str), Some("web.metatrader.app"));
        assert!(candidate_addresses("Exness-MT5Trial6").contains(&"mt5trial6.exwebterm.com".to_string()));
        assert!(candidate_addresses("OnlyOneWord").is_empty());
        // Known servers resolve from the bundled registry with no network probe.
        let ep = resolve_server("MetaQuotes-Demo").unwrap();
        assert_eq!(ep.host, "web.metatrader.app");
        assert_eq!(ep.port, 443);
        let ex = resolve_server("Exness-MT5Trial6").unwrap();
        assert_eq!(ex.host, "mt5trial6.exwebterm.com");
        assert!(matches!(resolve_server("OnlyOneWord"), Err(LiveError::ServerNotFound(_))));
        // Fusion Markets: verified hosts from their MT5 WebTrader page.
        let fd = resolve_server("FusionMarkets-Demo").unwrap();
        assert_eq!((fd.host.as_str(), fd.port), ("mt5-demo.fusionmarkets.com", 443));
        let fl = resolve_server("FusionMarkets-Live").unwrap();
        assert_eq!((fl.host.as_str(), fl.port), ("mt5-1.fusionmarkets.com", 443));
    }

    /// Ignored: handshake-only probe against a server in the registry (no credentials).
    /// TRADERLOG_HELLO_SERVER=FusionMarkets-Demo cargo test --offline hello_probe -- --ignored --nocapture
    #[test]
    #[ignore = "live network probe"]
    fn hello_probe_from_env() {
        let server = std::env::var("TRADERLOG_HELLO_SERVER").expect("server");
        let ep = resolve_server(&server).expect("resolve");
        let stop = std::sync::atomic::AtomicBool::new(false);
        let t = std::time::Instant::now();
        let s = LiveSession::open(&ep, &stop).expect("hello");
        println!("{} -> {} server_id={} in {}ms", server, ep.address(), s.server_id(), t.elapsed().as_millis());
        assert!(s.server_id() > 0);
    }

    /// Real network test (ignored by default). Set env vars to run:
    /// `TRADERLOG_LIVE_LOGIN`, `TRADERLOG_LIVE_PASSWORD`, `TRADERLOG_LIVE_SERVER`.
    #[test]
    #[ignore = "live network test against a real MT5 account"]
    fn live_fetch_metaquotes_demo() {
        let login: i64 = std::env::var("TRADERLOG_LIVE_LOGIN").unwrap().parse().unwrap();
        let password = std::env::var("TRADERLOG_LIVE_PASSWORD").unwrap();
        let server = std::env::var("TRADERLOG_LIVE_SERVER").unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let snap = fetch_once(&server, login, &password, &stop).expect("live fetch");
        println!("endpoint {} -> {:?}", snap.endpoint.address(), snap.account);
        assert!(snap.account.balance > 0.0);
        assert!(!snap.account.currency.is_empty());
        println!("deals: {}", snap.deals.len());
    }

    #[test]
    fn resolve_unknown_server_respects_an_expired_deadline() {
        let t = Instant::now();
        let res = resolve_server_until("NoSuchBroker-X", Instant::now() - Duration::from_millis(1));
        assert!(matches!(res, Err(LiveError::Timeout(_))), "got {res:?}");
        assert!(t.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn connection_refused_is_reported_without_hanging() {
        // Bind then drop a local listener so the port refuses connections immediately.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let ep = Endpoint {
            host: "127.0.0.1".into(),
            port,
            server: "test".into(),
            broker: String::new(),
            build: 0,
        };
        let stop = std::sync::atomic::AtomicBool::new(false);
        let t = Instant::now();
        let res = LiveSession::open_until(&ep, &stop, Instant::now() + CONNECT_DEADLINE);
        let err = res.err();
        assert!(matches!(err, Some(LiveError::Network(_))), "got {err:?}");
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    #[test]
    #[ignore]
    fn keyring_probe_from_env() {
        let login = std::env::var("TRADERLOG_KEYRING_LOGIN").expect("login");
        let server = std::env::var("TRADERLOG_KEYRING_SERVER").expect("server");
        match keyring_lookup(&login, &server) {
            Ok(Some(p)) => println!("keyring: found ({} chars)", p.len()),
            Ok(None) => println!("keyring: missing"),
            Err(e) => println!("keyring: error {e}"),
        }
    }

    #[test]
    #[ignore]
    fn keyring_set_from_env() {
        let login = std::env::var("TRADERLOG_KEYRING_LOGIN").expect("login");
        let server = std::env::var("TRADERLOG_KEYRING_SERVER").expect("server");
        if std::env::var("TRADERLOG_KEYRING_DELETE").is_ok() {
            keyring_delete(&login, &server);
            assert_eq!(keyring_get(&login, &server), None);
            return;
        }
        let pw = std::env::var("TRADERLOG_KEYRING_PASSWORD").expect("password");
        keyring_set(&login, &server, &pw).expect("keyring set");
        assert_eq!(keyring_get(&login, &server).as_deref(), Some(pw.as_str()));
    }

}
