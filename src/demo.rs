//! Deterministic demo data — a realistic 6-month trading history so the app is alive
//! on first launch, before any broker is connected.

use crate::ingest::pip_size;
use crate::metrics::{local_dt, round_to};
use crate::model::*;
use chrono::{Datelike, Duration, NaiveDate};

/// Small deterministic PRNG (xorshift64*). No external crates.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in [0, 1).
    pub fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
    pub fn int(&mut self, a: i64, b: i64) -> i64 {
        if b <= a {
            return a;
        }
        a + (self.next() % ((b - a + 1) as u64)) as i64
    }
    pub fn pick<'a, T>(&mut self, list: &'a [T]) -> &'a T {
        &list[(self.next() % list.len() as u64) as usize]
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.f() < p
    }
}

struct Spec {
    symbol: &'static str,
    base: f64,
    pip_value_per_lot: f64,
    min_risk_pips: i64,
    max_risk_pips: i64,
    digits: i32,
    weight: f64,
}

const SPECS: [Spec; 6] = [
    Spec { symbol: "EURUSD", base: 1.0850, pip_value_per_lot: 10.0, min_risk_pips: 8, max_risk_pips: 25, digits: 5, weight: 0.24 },
    Spec { symbol: "GBPUSD", base: 1.2700, pip_value_per_lot: 10.0, min_risk_pips: 10, max_risk_pips: 30, digits: 5, weight: 0.16 },
    Spec { symbol: "XAUUSD", base: 2650.0, pip_value_per_lot: 10.0, min_risk_pips: 30, max_risk_pips: 90, digits: 2, weight: 0.22 },
    Spec { symbol: "US30", base: 44000.0, pip_value_per_lot: 1.0, min_risk_pips: 60, max_risk_pips: 180, digits: 1, weight: 0.15 },
    Spec { symbol: "BTCUSD", base: 95000.0, pip_value_per_lot: 1.0, min_risk_pips: 250, max_risk_pips: 900, digits: 1, weight: 0.10 },
    Spec { symbol: "NAS100", base: 21000.0, pip_value_per_lot: 1.0, min_risk_pips: 40, max_risk_pips: 140, digits: 1, weight: 0.13 },
];

pub const SETUPS: [&str; 5] = [
    "ORB Breakout",
    "VWAP Bounce",
    "Support Flip",
    "Trend Pullback",
    "News Fade",
];
pub const EMOTIONS: [&str; 7] = ["Calm", "Focused", "Confident", "Anxious", "FOMO", "Revenge", "Tired"];
pub const TAGS: [&str; 8] = ["A+ setup", "News day", "Early exit", "Chased", "Revenge trade", "Scalp", "Swing", "FOMO"];
pub const MOODS: [&str; 7] = ["Focused", "Calm", "Confident", "Anxious", "FOMO", "Tired", "Disciplined"];
pub const CHECKLIST: [&str; 5] = [
    "Followed my plan",
    "Fixed risk per trade",
    "No revenge trading",
    "No overtrading",
    "Journaled my trades",
];
const NOTES: [&str; 8] = [
    "Clean entry, followed the plan.",
    "Entered early, before confirmation.",
    "Chased the move - late entry.",
    "Cut too soon, target hit after.",
    "Held through noise, worked out.",
    "Revenge trade after a loss.",
    "Textbook setup, patience paid.",
    "Moved stop to breakeven too fast.",
];
const JOURNAL_NOTES: [&str; 6] = [
    "Followed the plan, took only A setups.",
    "Overtraded after a loss - cut it out tomorrow.",
    "Good day. Patience paid off in the London session.",
    "Chased the move twice. Need to wait for confirmation.",
    "No trades today, stayed flat - that is a win too.",
    "Solid execution, let winners run to target.",
];

pub const INITIAL_BALANCE: f64 = 10_000.0;
pub const RISK_PER_TRADE: f64 = 75.0; // 0.75% of 10k

fn pick_weighted<'a>(rng: &mut Rng, specs: &'a [Spec]) -> &'a Spec {
    let mut total = 0.0;
    for s in specs {
        total += s.weight;
    }
    let mut x = rng.f() * total;
    for s in specs {
        x -= s.weight;
        if x <= 0.0 {
            return s;
        }
    }
    &specs[specs.len() - 1]
}

fn local_ms_for(date: NaiveDate, hour: u32, minute: u32, tz_offset_mins: i32) -> i64 {
    let naive = date.and_hms_opt(hour % 24, minute % 60, 0).unwrap();
    naive.and_utc().timestamp_millis() - tz_offset_mins as i64 * 60_000
}

/// Build a demo account with ~6 months of trades and some journal entries.
pub fn generate_demo(now_ms: i64, tz_offset_mins: i32) -> (Account, Vec<Trade>, Vec<JournalEntry>) {
    let mut rng = Rng::new(0x7AD3_2106);
    let today = local_dt(now_ms, tz_offset_mins).date_naive();
    let mut trades: Vec<Trade> = Vec::new();
    let mut counter = 0i64;

    for back in (0..180).rev() {
        let date = today - Duration::days(back);
        let wd = date.weekday().num_days_from_monday();
        if wd >= 5 {
            continue;
        }

        // number of trades today
        let u = rng.f();
        let n: i64 = if u < 0.32 {
            0
        } else if u < 0.62 {
            rng.int(1, 2)
        } else if u < 0.86 {
            rng.int(3, 5)
        } else if u < 0.96 {
            rng.int(6, 8)
        } else {
            rng.int(9, 12)
        };
        let tilt = n >= 9;
        // A disciplined trader: ~55% win rate, cut losses short, let winners run.
        // Days with 9+ trades are overtrading tilt days and perform worse.
        let win_prob = if tilt { 0.45 } else { 0.57 };

        for _ in 0..n {
            // session (UTC hour) -> local hour
            let us = rng.f();
            let utc_h: i64 = if us < 0.22 {
                rng.int(1, 6) // Asia
            } else if us < 0.62 {
                rng.int(7, 11) // London
            } else {
                rng.int(12, 17) // New York
            };
            let local_h = (utc_h + (tz_offset_mins as i64 / 60)).rem_euclid(24) as u32;
            let minute = rng.int(0, 59) as u32;
            let open_time = local_ms_for(date, local_h, minute, tz_offset_mins);

            let spec = pick_weighted(&mut rng, &SPECS);
            let side = if rng.chance(0.5) { Side::Long } else { Side::Short };
            let pip = pip_size(spec.symbol);
            let risk_pips = rng.int(spec.min_risk_pips, spec.max_risk_pips) as f64;

            // R outcome
            let draw = rng.f();
            let rr: f64 = if draw < win_prob {
                let v = rng.f();
                0.40 + 2.0 * v.powf(1.95)
            } else if rng.chance(0.10) {
                rng.range(-0.05, 0.05) // scratch
            } else if rng.chance(0.07) && !tilt {
                -rng.range(1.25, 1.9) // stop slipped / bad loss
            } else {
                -rng.range(0.78, 1.02)
            };

            let gross = round_to(rr * RISK_PER_TRADE, 2);
            let commission = -round_to(rng.range(2.5, 7.5), 2);
            let swap = if rr < 0.0 && rng.chance(0.3) {
                -round_to(rng.range(0.5, 3.0), 2)
            } else {
                0.0
            };
            let pnl = round_to(gross + commission + swap, 2);

            let volume = round_to((RISK_PER_TRADE / (risk_pips * spec.pip_value_per_lot)).max(0.01), 2);
            let entry = round_to(spec.base * (1.0 + rng.range(-0.02, 0.02)), spec.digits);
            let dir = side.dir();
            let exit = round_to(entry + dir * rr * risk_pips * pip, spec.digits);
            let sl = round_to(entry - dir * risk_pips * pip, spec.digits);
            let tp = round_to(entry + dir * risk_pips * pip * 2.0, spec.digits);

            let mut secs = rng.int(120, 14_400);
            if rng.chance(0.06) {
                secs = rng.int(14_400, 86_400); // swing
            }
            let close_time = open_time + secs * 1000;
            if close_time > now_ms {
                continue;
            }

            let setup = if rng.chance(0.92) {
                Some(rng.pick(&SETUPS).to_string())
            } else {
                None
            };
            let emotion = if rng.chance(0.45) {
                Some(rng.pick(&EMOTIONS).to_string())
            } else {
                None
            };
            let rating = if rng.chance(0.4) { Some(rng.int(2, 5)) } else { None };
            let note = if rng.chance(0.28) {
                Some(rng.pick(&NOTES).to_string())
            } else {
                None
            };
            let mut tags: Vec<String> = Vec::new();
            if rng.chance(0.32) {
                let t1 = rng.pick(&TAGS).to_string();
                tags.push(t1);
                if rng.chance(0.35) {
                    let t2 = rng.pick(&TAGS).to_string();
                    if !tags.contains(&t2) {
                        tags.push(t2);
                    }
                }
            }

            counter += 1;
            trades.push(Trade {
                id: 0,
                account_id: 0, // filled in by caller after account insert
                position_id: format!("demo-{:04}", counter),
                symbol: spec.symbol.to_string(),
                side,
                open_time,
                close_time,
                volume,
                entry_price: entry,
                exit_price: exit,
                sl: Some(sl),
                tp: Some(tp),
                gross_profit: gross,
                commission,
                swap,
                fee: 0.0,
                pnl,
                pips: Some(round_to(rr * risk_pips, 1)),
                duration_secs: secs,
                r_multiple: Some(round_to(rr, 2)),
                status: "closed".into(),
                source: "Demo".into(),
                setup,
                emotion,
                rating,
                note,
                tags,
            });
        }
    }

    // a few journal entries over the last 3 weeks
    let mut journal: Vec<JournalEntry> = Vec::new();
    for back in 0..21i64 {
        let date = today - Duration::days(back);
        if date.weekday().num_days_from_monday() >= 5 {
            continue;
        }
        if rng.chance(0.45) {
            let checklist: Vec<bool> = (0..CHECKLIST.len()).map(|i| rng.chance(0.82 - i as f64 * 0.03)).collect();
            journal.push(JournalEntry {
                date: date.format("%Y-%m-%d").to_string(),
                note: rng.pick(&JOURNAL_NOTES).to_string(),
                mood: Some(rng.pick(&MOODS).to_string()),
                checklist,
                updated_at: now_ms - back * 86_400_000,
            });
        }
    }

    let account = Account {
        id: 0,
        name: "Demo Account".into(),
        broker: "TraderLog Demo".into(),
        login: String::new(),
        server: String::new(),
        currency: "USD".into(),
        initial_balance: INITIAL_BALANCE,
        is_demo: true,
    };
    (account, trades, journal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_is_deterministic_and_reasonable() {
        let now = 1_798_000_000_000i64; // fixed clock
        let (acc, t1, j1) = generate_demo(now, 300);
        let (_, t2, _) = generate_demo(now, 300);
        assert_eq!(t1.len(), t2.len());
        assert!(t1.len() > 180, "expected a few hundred trades, got {}", t1.len());
        assert!(t1.len() < 1200, "too many demo trades: {}", t1.len());
        assert!(acc.is_demo);
        assert_eq!(acc.initial_balance, 10_000.0);
        // all trades closed in the past, before now
        assert!(t1.iter().all(|t| t.close_time <= now && t.open_time < t.close_time));
        assert!(t1.iter().all(|t| t.status == "closed"));
        // some journal history
        assert!(!j1.is_empty());
        // every trade has a unique position id and R value
        let mut ids: Vec<&str> = t1.iter().map(|t| t.position_id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), t1.len());
        assert!(t1.iter().all(|t| t.r_multiple.is_some()));
        // outcome mix: both wins and losses exist
        assert!(t1.iter().any(|t| t.pnl > 0.0));
        assert!(t1.iter().any(|t| t.pnl < 0.0));
    }

    #[test]
    fn demo_account_is_profitable_and_realistic() {
        let now = 1_798_000_000_000i64;
        let (_, trades, _) = generate_demo(now, 300);
        let s = crate::metrics::compute(&trades, INITIAL_BALANCE, 300);
        let wr = s.win_rate.unwrap_or(0.0);
        let pf = s.profit_factor.unwrap_or(0.0);
        let ret = s.return_pct.unwrap_or(0.0);
        eprintln!(
            "demo: trades={} net={:.2} ret={:.1}% wr={:.1}% pf={:.2} maxdd={:.2} ({:?})",
            s.total_trades, s.net_pnl, ret * 100.0, wr * 100.0, pf, s.max_dd, s.max_dd_pct
        );
        assert!(s.net_pnl > 0.0, "demo should be a winning account, net={}", s.net_pnl);
        assert!((0.25..=0.55).contains(&ret), "return should look realistic, got {ret}");
        assert!((0.50..=0.65).contains(&wr), "win rate should be realistic, got {wr}");
        assert!(pf > 1.2 && pf < 2.0, "profit factor should be realistic, got {pf}");
        assert!(s.max_dd > 0.0, "a real account has drawdowns");
        assert!(s.max_dd_pct.unwrap_or(1.0) < 0.15, "drawdown should be controlled");
    }
}
