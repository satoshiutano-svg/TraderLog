//! Core data model — shared by storage, analytics and the UI.

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Long,
    Short,
}

impl Side {
    #[allow(dead_code)]
    pub fn as_str(self) -> &'static str {
        match self {
            Side::Long => "long",
            Side::Short => "short",
        }
    }
    pub fn parse(s: &str) -> Side {
        match s.trim().to_ascii_lowercase().as_str() {
            "short" | "sell" | "s" => Side::Short,
            _ => Side::Long,
        }
    }
    pub fn dir(self) -> f64 {
        match self {
            Side::Long => 1.0,
            Side::Short => -1.0,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Side::Long => "LONG",
            Side::Short => "SHORT",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultKind {
    Win,
    Loss,
    Breakeven,
}

impl ResultKind {
    #[allow(dead_code)]
    pub fn parse(s: &str) -> Option<ResultKind> {
        match s.trim().to_ascii_lowercase().as_str() {
            "win" | "wins" => Some(ResultKind::Win),
            "loss" | "lose" => Some(ResultKind::Loss),
            "be" | "breakeven" | "flat" => Some(ResultKind::Breakeven),
            _ => None,
        }
    }
}

/// One closed (or still open) position.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Trade {
    pub id: i64,
    pub account_id: i64,
    pub position_id: String,
    pub symbol: String,
    pub side: Side,
    /// Entry time, ms since Unix epoch (UTC).
    pub open_time: i64,
    /// Exit time, ms since Unix epoch (UTC). 0 when the trade is still open.
    pub close_time: i64,
    pub volume: f64,
    pub entry_price: f64,
    pub exit_price: f64,
    pub sl: Option<f64>,
    pub tp: Option<f64>,
    /// Price P&L before costs (deposit currency).
    pub gross_profit: f64,
    pub commission: f64,
    pub swap: f64,
    pub fee: f64,
    /// Net P&L = gross_profit + commission + swap + fee.
    pub pnl: f64,
    pub pips: Option<f64>,
    pub duration_secs: i64,
    pub r_multiple: Option<f64>,
    /// "closed" | "open"
    pub status: String,
    /// Where the row came from: "" | "Demo" | "MT5 HTML" | "MT5 CSV" | "MT5 EA" | "CSV".
    #[serde(default)]
    pub source: String,
    // journal layer
    pub setup: Option<String>,
    pub emotion: Option<String>,
    pub rating: Option<i64>,
    pub note: Option<String>,
    pub tags: Vec<String>,
}

impl Trade {
    pub fn result(&self) -> ResultKind {
        if self.pnl > 0.0 {
            ResultKind::Win
        } else if self.pnl < 0.0 {
            ResultKind::Loss
        } else {
            ResultKind::Breakeven
        }
    }
    pub fn is_closed(&self) -> bool {
        self.status == "closed" && self.close_time > 0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub broker: String,
    /// MT5 account number / login (optional).
    #[serde(default)]
    pub login: String,
    /// MT5 broker server, e.g. "Exness-MT5Real8" (optional).
    #[serde(default)]
    pub server: String,
    pub currency: String,
    pub initial_balance: f64,
    pub is_demo: bool,
}

/// One import / sync event shown in the Sync page activity log.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SyncEvent {
    pub id: i64,
    pub ts: i64,
    pub account_id: i64,
    /// "Manual" | "Folder" | "System"
    pub kind: String,
    /// Format label, e.g. "MT5 HTML statement" or "MT5 EA spool".
    pub source: String,
    pub detail: String,
    /// "ok" | "error"
    pub status: String,
    pub new_trades: i64,
    pub updated_trades: i64,
    pub deals: i64,
    pub skipped: i64,
}

/// Fingerprint of a file already ingested from the sync folder.
#[derive(Clone, Debug, Default)]
pub struct SyncFile {
    pub path: String,
    pub account_id: i64,
    pub size: i64,
    pub mtime: i64,
    pub imported_at: i64,
    pub trades: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct JournalEntry {
    /// Local calendar date, "YYYY-MM-DD".
    pub date: String,
    pub note: String,
    pub mood: Option<String>,
    pub checklist: Vec<bool>,
    pub updated_at: i64,
}

/// Global dashboard filter (period + optional refinements).
#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
    pub account_id: Option<i64>,
    pub symbol: Option<String>,
    pub side: Option<Side>,
    pub setup: Option<String>,
    pub tag: Option<String>,
    pub result: Option<ResultKind>,
    pub session: Option<String>,
}

impl Filter {
    #[allow(dead_code)]
    pub fn matches(&self, t: &Trade, _tz_offset_mins: i32) -> bool {
        if let Some(f) = self.from_ms {
            if t.close_time < f {
                return false;
            }
        }
        if let Some(to) = self.to_ms {
            if t.close_time > to {
                return false;
            }
        }
        if let Some(a) = self.account_id {
            if t.account_id != a {
                return false;
            }
        }
        if let Some(s) = &self.symbol {
            if !t.symbol.eq_ignore_ascii_case(s) {
                return false;
            }
        }
        if let Some(sd) = self.side {
            if t.side != sd {
                return false;
            }
        }
        if let Some(s) = &self.setup {
            if t.setup.as_deref() != Some(s.as_str()) {
                return false;
            }
        }
        if let Some(tag) = &self.tag {
            if !t.tags.iter().any(|x| x == tag) {
                return false;
            }
        }
        if let Some(r) = self.result {
            if t.result() != r {
                return false;
            }
        }
        if let Some(sess) = &self.session {
            if crate::metrics::session_for_utc_hour(crate::metrics::utc_hour(t.open_time)) != sess.as_str() {
                return false;
            }
        }
        true
    }
}

/// Quick date-range presets for the dashboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Period {
    Today,
    Week,
    #[default]
    Month,
    Quarter,
    Year,
    All,
}

impl Period {
    /// Periods shown in the UI range control (1W / 1M / 3M / 1Y / All).
    pub const ALL: [Period; 5] = [
        Period::Week,
        Period::Month,
        Period::Quarter,
        Period::Year,
        Period::All,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Period::Today => "Today",
            Period::Week => "1W",
            Period::Month => "1M",
            Period::Quarter => "3M",
            Period::Year => "1Y",
            Period::All => "All",
        }
    }
    /// Human title used in cards ("LAST 30 DAYS").
    pub fn title(self) -> &'static str {
        match self {
            Period::Today => "TODAY",
            Period::Week => "LAST 7 DAYS",
            Period::Month => "LAST 30 DAYS",
            Period::Quarter => "LAST 90 DAYS",
            Period::Year => "LAST 12 MONTHS",
            Period::All => "ALL TIME",
        }
    }
    /// Length of the range in days (None for all time).
    pub fn days(self) -> Option<i64> {
        match self {
            Period::Today => Some(1),
            Period::Week => Some(7),
            Period::Month => Some(30),
            Period::Quarter => Some(90),
            Period::Year => Some(365),
            Period::All => None,
        }
    }
}

/// Aggregate stats over a trade list.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Summary {
    pub net_pnl: f64,
    pub gross_win: f64,
    /// Sum of losing trades (negative).
    pub gross_loss: f64,
    pub total_trades: i64,
    pub wins: i64,
    pub losses: i64,
    pub breakeven: i64,
    /// 0..1 fraction.
    pub win_rate: Option<f64>,
    pub profit_factor: Option<f64>,
    #[allow(dead_code)]
    pub expectancy: Option<f64>,
    pub avg_win: Option<f64>,
    /// Negative number.
    pub avg_loss: Option<f64>,
    pub payoff: Option<f64>,
    pub max_dd: f64,
    /// 0..1 fraction of peak.
    pub max_dd_pct: Option<f64>,
    pub best_day: Option<DayPnl>,
    pub worst_day: Option<DayPnl>,
    pub trading_days: i64,
    pub winning_days: i64,
    pub losing_days: i64,
    /// 0..1 fraction.
    pub day_win_rate: Option<f64>,
    pub avg_hold_secs: Option<f64>,
    /// Positive = winning streak, negative = losing streak.
    pub current_streak: i64,
    pub best_win_streak: i64,
    pub worst_loss_streak: i64,
    pub avg_r: Option<f64>,
    pub total_volume: f64,
    pub total_commission: f64,
    pub total_swap: f64,
    pub initial_balance: f64,
    pub ending_balance: f64,
    /// 0..1 fraction of initial balance.
    pub return_pct: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DayPnl {
    pub date: String,
    pub pnl: f64,
    pub trades: i64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EquityPoint {
    pub t: i64,
    pub equity: f64,
    /// Cumulative net P&L.
    pub pnl: f64,
    /// Drawdown from running peak (positive number).
    #[allow(dead_code)]
    pub dd: f64,
}

#[derive(Clone, Debug, Default)]
pub struct CalendarDay {
    pub date: String,
    pub pnl: f64,
    pub trades: i64,
    pub wins: i64,
    pub losses: i64,
}

#[derive(Clone, Debug, Default)]
pub struct BreakdownRow {
    pub key: String,
    pub trades: i64,
    pub net_pnl: f64,
    pub win_rate: Option<f64>,
    pub profit_factor: Option<f64>,
    #[allow(dead_code)]
    pub expectancy: Option<f64>,
    pub avg_r: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct HistBucket {
    pub label: String,
    pub count: i64,
    pub net_pnl: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dim {
    Symbol,
    Side,
    Setup,
    Session,
    Weekday,
    Hour,
    Duration,
    Tag,
}

impl Dim {
    pub const ALL: [Dim; 8] = [
        Dim::Symbol,
        Dim::Side,
        Dim::Setup,
        Dim::Session,
        Dim::Weekday,
        Dim::Hour,
        Dim::Duration,
        Dim::Tag,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Dim::Symbol => "Symbol",
            Dim::Side => "Side",
            Dim::Setup => "Setup",
            Dim::Session => "Session",
            Dim::Weekday => "Weekday",
            Dim::Hour => "Hour",
            Dim::Duration => "Hold time",
            Dim::Tag => "Tag",
        }
    }
    #[allow(dead_code)]
    pub fn as_str(self) -> &'static str {
        match self {
            Dim::Symbol => "symbol",
            Dim::Side => "side",
            Dim::Setup => "setup",
            Dim::Session => "session",
            Dim::Weekday => "weekday",
            Dim::Hour => "hour",
            Dim::Duration => "duration",
            Dim::Tag => "tag",
        }
    }
}

impl fmt::Display for Dim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}
