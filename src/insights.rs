//! Insight engine — deterministic, plain-language findings from closed trades.
//!
//! Rules are pure (closed trades + timezone offset in, `Insight`s out) so the UI only
//! formats sentences. Conventions:
//! - Only closed trades (`status == "closed"`, `close_time > 0`) count.
//! - Group findings (weekday, session, setup) reuse `metrics::breakdown` buckets and need
//!   at least `MIN_GROUP_TRADES` (3) trades; an edge needs net P&L > +0.005, a leak
//!   < -0.005. Weekday buckets use the local weekday of `open_time`; sessions use the UTC
//!   open hour (same as every other session stat in the app).
//! - `AfterLossStreak`: trades opened within `AFTER_LOSS_WINDOW_MINS` (30) minutes of the
//!   close of the second (or later) consecutive loss, walking closed trades in close-time
//!   order. Flagged as a leak only with >= 3 such trades and negative net P&L.
//! - `HoldLosers`: average hold time of losing trades > 1.3x winners' average, both
//!   groups >= 3 timed trades.
//! Findings are ordered: weekdays (leak, edge), sessions (leak, edge), setups (leak, edge),
//! after-loss streak, hold-losers.

use crate::metrics::breakdown;
use crate::model::{BreakdownRow, Dim, ResultKind, Trade};

pub const MIN_GROUP_TRADES: i64 = 3;
pub const AFTER_LOSS_WINDOW_MINS: i64 = 30;
pub const AFTER_LOSS_WINDOW_MS: i64 = AFTER_LOSS_WINDOW_MINS * 60_000;
pub const HOLD_RATIO: f64 = 1.3;
const EPS: f64 = 0.005;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsightTone {
    /// Something that makes money / works.
    Edge,
    /// Something that costs money / leaks.
    Leak,
    /// A habit worth noticing (not a direct P&L claim).
    Pattern,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsightKind {
    BestWeekday,
    WorstWeekday,
    BestSession,
    WorstSession,
    BestSetup,
    WorstSetup,
    AfterLossStreak,
    HoldLosers,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InsightBody {
    Group {
        subject: String,
        trades: i64,
        net_pnl: f64,
        win_rate: Option<f64>,
    },
    AfterLossStreak {
        trades: i64,
        net_pnl: f64,
        win_rate: Option<f64>,
        window_mins: i64,
    },
    HoldLosers {
        winners: i64,
        losers: i64,
        winner_avg_secs: f64,
        loser_avg_secs: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Insight {
    pub kind: InsightKind,
    pub tone: InsightTone,
    pub body: InsightBody,
}

/// "Fri" -> "Friday"; unknown keys pass through unchanged.
pub fn weekday_full(key: &str) -> String {
    match key {
        "Mon" => "Monday",
        "Tue" => "Tuesday",
        "Wed" => "Wednesday",
        "Thu" => "Thursday",
        "Fri" => "Friday",
        "Sat" => "Saturday",
        "Sun" => "Sunday",
        other => other,
    }
    .to_string()
}

fn win_rate_of(trades: &[&Trade]) -> Option<f64> {
    let wins = trades.iter().filter(|t| t.result() == ResultKind::Win).count();
    let losses = trades.iter().filter(|t| t.result() == ResultKind::Loss).count();
    let decided = wins + losses;
    if decided > 0 {
        Some(wins as f64 / decided as f64)
    } else {
        None
    }
}

fn group_insight(
    rows: &[BreakdownRow],
    subject: impl Fn(&str) -> String,
    best: bool,
    kind: InsightKind,
    tone: InsightTone,
) -> Option<Insight> {
    let mut pick: Option<&BreakdownRow> = None;
    for r in rows {
        if r.trades < MIN_GROUP_TRADES {
            continue;
        }
        if best {
            if r.net_pnl > EPS && pick.map_or(true, |p| r.net_pnl > p.net_pnl) {
                pick = Some(r);
            }
        } else if r.net_pnl < -EPS && pick.map_or(true, |p| r.net_pnl < p.net_pnl) {
            pick = Some(r);
        }
    }
    pick.map(|r| Insight {
        kind,
        tone,
        body: InsightBody::Group {
            subject: subject(&r.key),
            trades: r.trades,
            net_pnl: r.net_pnl,
            win_rate: r.win_rate,
        },
    })
}

/// Trades opened soon after the second (or later) consecutive loss.
fn after_loss_streak(closed: &[&Trade]) -> Option<Insight> {
    let mut by_open: Vec<&Trade> = closed.to_vec();
    by_open.sort_by_key(|t| (t.open_time, t.close_time));
    let mut bucket: Vec<&Trade> = Vec::new();
    for t in by_open {
        let upto = closed.partition_point(|c| c.close_time <= t.open_time);
        let mut streak = 0usize;
        let mut last_loss_close: Option<i64> = None;
        for c in closed[..upto].iter().rev() {
            if std::ptr::eq(*c, t) {
                continue;
            }
            if c.result() == ResultKind::Loss {
                streak += 1;
                if streak == 1 {
                    last_loss_close = Some(c.close_time);
                }
            } else {
                break;
            }
        }
        if streak >= 2 {
            if let Some(lc) = last_loss_close {
                if t.open_time - lc <= AFTER_LOSS_WINDOW_MS {
                    bucket.push(t);
                }
            }
        }
    }
    if bucket.len() < MIN_GROUP_TRADES as usize {
        return None;
    }
    let net: f64 = bucket.iter().map(|t| t.pnl).sum();
    if net >= -EPS {
        return None;
    }
    Some(Insight {
        kind: InsightKind::AfterLossStreak,
        tone: InsightTone::Leak,
        body: InsightBody::AfterLossStreak {
            trades: bucket.len() as i64,
            net_pnl: net,
            win_rate: win_rate_of(&bucket),
            window_mins: AFTER_LOSS_WINDOW_MINS,
        },
    })
}

/// Losers held much longer than winners.
fn hold_losers(closed: &[&Trade]) -> Option<Insight> {
    let winners: Vec<&Trade> = closed
        .iter()
        .copied()
        .filter(|t| t.result() == ResultKind::Win && t.duration_secs > 0)
        .collect();
    let losers: Vec<&Trade> = closed
        .iter()
        .copied()
        .filter(|t| t.result() == ResultKind::Loss && t.duration_secs > 0)
        .collect();
    if winners.len() < MIN_GROUP_TRADES as usize || losers.len() < MIN_GROUP_TRADES as usize {
        return None;
    }
    let winner_avg =
        winners.iter().map(|t| t.duration_secs as f64).sum::<f64>() / winners.len() as f64;
    let loser_avg =
        losers.iter().map(|t| t.duration_secs as f64).sum::<f64>() / losers.len() as f64;
    if loser_avg <= winner_avg * HOLD_RATIO {
        return None;
    }
    Some(Insight {
        kind: InsightKind::HoldLosers,
        tone: InsightTone::Pattern,
        body: InsightBody::HoldLosers {
            winners: winners.len() as i64,
            losers: losers.len() as i64,
            winner_avg_secs: winner_avg,
            loser_avg_secs: loser_avg,
        },
    })
}

/// Compute all insights for a set of trades (usually the period-filtered closed trades).
pub fn compute(trades: &[Trade], tz_offset_mins: i32) -> Vec<Insight> {
    let closed: Vec<&Trade> = trades.iter().filter(|t| t.is_closed()).collect();
    if closed.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();

    let weekdays = breakdown(trades, Dim::Weekday, tz_offset_mins);
    if let Some(i) = group_insight(
        &weekdays,
        weekday_full,
        false,
        InsightKind::WorstWeekday,
        InsightTone::Leak,
    ) {
        out.push(i);
    }
    if let Some(i) = group_insight(
        &weekdays,
        weekday_full,
        true,
        InsightKind::BestWeekday,
        InsightTone::Edge,
    ) {
        out.push(i);
    }

    let sessions = breakdown(trades, Dim::Session, tz_offset_mins);
    if let Some(i) = group_insight(
        &sessions,
        str::to_string,
        false,
        InsightKind::WorstSession,
        InsightTone::Leak,
    ) {
        out.push(i);
    }
    if let Some(i) = group_insight(
        &sessions,
        str::to_string,
        true,
        InsightKind::BestSession,
        InsightTone::Edge,
    ) {
        out.push(i);
    }

    let setups = breakdown(trades, Dim::Setup, tz_offset_mins);
    if let Some(i) = group_insight(
        &setups,
        str::to_string,
        false,
        InsightKind::WorstSetup,
        InsightTone::Leak,
    ) {
        out.push(i);
    }
    if let Some(i) = group_insight(
        &setups,
        str::to_string,
        true,
        InsightKind::BestSetup,
        InsightTone::Edge,
    ) {
        out.push(i);
    }

    if let Some(i) = after_loss_streak(&closed) {
        out.push(i);
    }
    if let Some(i) = hold_losers(&closed) {
        out.push(i);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Side;

    /// 2026-01-05 00:00 UTC is a Monday.
    const MON: i64 = 1_767_571_200_000;
    const DAY: i64 = 86_400_000;
    const HOUR: i64 = 3_600_000;

    fn raw(id: i64, open_ms: i64, close_ms: i64, pnl: f64, setup: Option<&str>, hold: i64) -> Trade {
        Trade {
            id,
            account_id: 1,
            position_id: format!("p{id}"),
            symbol: "EURUSD".into(),
            side: Side::Long,
            open_time: open_ms,
            close_time: close_ms,
            pnl,
            duration_secs: hold,
            setup: setup.map(str::to_string),
            status: "closed".into(),
            ..Default::default()
        }
    }

    /// Trade opened at `weekday` (0 = Mon) `hour` UTC, lasting `close_min` minutes.
    fn tr(
        id: i64,
        weekday: i64,
        hour: i64,
        close_min: i64,
        pnl: f64,
        setup: Option<&str>,
        hold: i64,
    ) -> Trade {
        let open = MON + weekday * DAY + hour * HOUR;
        raw(id, open, open + close_min * 60_000, pnl, setup, hold)
    }

    fn has_kind(out: &[Insight], kind: InsightKind) -> bool {
        out.iter().any(|i| i.kind == kind)
    }

    #[test]
    fn empty_and_single_trade_yield_nothing() {
        assert!(compute(&[], 0).is_empty());
        let one = vec![tr(1, 4, 15, 30, -25.0, None, 1800)];
        assert!(compute(&one, 0).is_empty());
    }

    #[test]
    fn weekday_leak_and_edge() {
        let mut v = Vec::new();
        for i in 0..3 {
            v.push(tr(i, 4, 15, 30, -10.0, None, 1800)); // Fridays, New York
        }
        for i in 3..6 {
            v.push(tr(i, 1, 15, 30, 20.0, None, 1800)); // Tuesdays, New York
        }
        let out = compute(&v, 0);
        let worst = out
            .iter()
            .find(|i| i.kind == InsightKind::WorstWeekday)
            .expect("worst weekday");
        assert_eq!(worst.tone, InsightTone::Leak);
        assert_eq!(
            worst.body,
            InsightBody::Group {
                subject: "Friday".into(),
                trades: 3,
                net_pnl: -30.0,
                win_rate: Some(0.0),
            }
        );
        let best = out
            .iter()
            .find(|i| i.kind == InsightKind::BestWeekday)
            .expect("best weekday");
        assert_eq!(best.tone, InsightTone::Edge);
        assert_eq!(
            best.body,
            InsightBody::Group {
                subject: "Tuesday".into(),
                trades: 3,
                net_pnl: 60.0,
                win_rate: Some(1.0),
            }
        );
        // Leak before edge.
        let wi = out.iter().position(|i| i.kind == InsightKind::WorstWeekday).unwrap();
        let bi = out.iter().position(|i| i.kind == InsightKind::BestWeekday).unwrap();
        assert!(wi < bi);
    }

    #[test]
    fn groups_with_fewer_than_three_trades_are_ignored() {
        let mut v = Vec::new();
        for i in 0..2 {
            v.push(tr(i, 4, 15, 30, -10.0, None, 1800));
        }
        for i in 2..4 {
            v.push(tr(i, 1, 15, 30, 20.0, None, 1800));
        }
        let out = compute(&v, 0);
        assert!(!has_kind(&out, InsightKind::WorstWeekday));
        assert!(!has_kind(&out, InsightKind::BestWeekday));
    }

    #[test]
    fn session_and_setup_findings() {
        let mut v = Vec::new();
        // Monday 09:00 UTC = London session.
        for i in 0..3 {
            v.push(tr(i, 0, 9, 30, 25.0, Some("Breakout"), 600));
        }
        for i in 3..6 {
            v.push(tr(i, 0, 9, 30, -15.0, Some("Reversal"), 1800));
        }
        let out = compute(&v, 0);
        let best_setup = out
            .iter()
            .find(|i| i.kind == InsightKind::BestSetup)
            .expect("best setup");
        assert_eq!(
            best_setup.body,
            InsightBody::Group {
                subject: "Breakout".into(),
                trades: 3,
                net_pnl: 75.0,
                win_rate: Some(1.0),
            }
        );
        let worst_setup = out
            .iter()
            .find(|i| i.kind == InsightKind::WorstSetup)
            .expect("worst setup");
        assert_eq!(
            worst_setup.body,
            InsightBody::Group {
                subject: "Reversal".into(),
                trades: 3,
                net_pnl: -45.0,
                win_rate: Some(0.0),
            }
        );
        // All 6 are London with net +30 -> session edge; no losing session.
        let best_session = out
            .iter()
            .find(|i| i.kind == InsightKind::BestSession)
            .expect("best session");
        assert_eq!(
            best_session.body,
            InsightBody::Group {
                subject: "London".into(),
                trades: 6,
                net_pnl: 30.0,
                win_rate: Some(0.5),
            }
        );
        assert!(!has_kind(&out, InsightKind::WorstSession));
    }

    #[test]
    fn after_loss_streak_counts_only_within_window() {
        let base = MON + 9 * HOUR; // Monday 09:00 UTC
        let mut v = Vec::new();
        let mut id = 0;
        let mut mk = |v: &mut Vec<Trade>, open_min: i64, close_min: i64, pnl: f64| {
            id += 1;
            v.push(raw(id, base + open_min * 60_000, base + close_min * 60_000, pnl, None, 600));
        };
        // Two losses, then two follow-ups inside the 30 min window -> qualify.
        mk(&mut v, 0, 10, -10.0);
        mk(&mut v, 15, 20, -10.0);
        mk(&mut v, 25, 30, -10.0); // 5 min after 2nd consecutive loss
        mk(&mut v, 35, 40, -10.0); // 5 min after 3rd loss
        // 60 min after the 4th loss -> outside the window.
        mk(&mut v, 100, 110, 5.0);
        // Win breaks the streak.
        mk(&mut v, 200, 210, -10.0);

        // Tuesday: a win first, then two losses, then two follow-ups inside the window.
        let tue = MON + DAY + 9 * HOUR;
        let mut mkt = |v: &mut Vec<Trade>, open_min: i64, close_min: i64, pnl: f64| {
            id += 1;
            v.push(raw(id, tue + open_min * 60_000, tue + close_min * 60_000, pnl, None, 600));
        };
        mkt(&mut v, 0, 5, 5.0); // breaks Monday's streak
        mkt(&mut v, 10, 20, -10.0);
        mkt(&mut v, 25, 30, -10.0); // 2nd loss
        mkt(&mut v, 35, 40, -10.0); // 5 min after 2nd consecutive loss -> qualify
        mkt(&mut v, 45, 50, -10.0); // 5 min after 3rd loss -> qualify

        let out = compute(&v, 0);
        let ins = out
            .iter()
            .find(|i| i.kind == InsightKind::AfterLossStreak)
            .expect("after-loss streak insight");
        assert_eq!(ins.tone, InsightTone::Leak);
        assert_eq!(
            ins.body,
            InsightBody::AfterLossStreak {
                trades: 4,
                net_pnl: -40.0,
                win_rate: Some(0.0),
                window_mins: 30,
            }
        );
    }

    #[test]
    fn after_loss_streak_needs_three_trades_and_negative_net() {
        let base = MON + 9 * HOUR;
        let mut v = Vec::new();
        // Only one qualifying follow-up -> below the 3-trade threshold.
        v.push(raw(1, base, base + 10 * 60_000, -10.0, None, 600));
        v.push(raw(2, base + 15 * 60_000, base + 20 * 60_000, -10.0, None, 600));
        v.push(raw(3, base + 25 * 60_000, base + 30 * 60_000, -10.0, None, 600));
        assert!(!has_kind(&compute(&v, 0), InsightKind::AfterLossStreak));

        // Three qualifying follow-ups with positive net -> no leak flagged.
        let mut w = Vec::new();
        w.push(raw(1, base, base + 10 * 60_000, -10.0, None, 600));
        w.push(raw(2, base + 15 * 60_000, base + 20 * 60_000, -10.0, None, 600));
        w.push(raw(3, base + 25 * 60_000, base + 30 * 60_000, -10.0, None, 600));
        w.push(raw(4, base + 35 * 60_000, base + 40 * 60_000, -10.0, None, 600));
        w.push(raw(5, base + 45 * 60_000, base + 50 * 60_000, 100.0, None, 600));
        assert!(!has_kind(&compute(&w, 0), InsightKind::AfterLossStreak));
    }

    #[test]
    fn hold_losers_flags_slow_losers_only() {
        let mut slow_losers = Vec::new();
        for i in 0..3 {
            slow_losers.push(tr(i, 0, 9, 30, 10.0, None, 600));
        }
        for i in 3..6 {
            slow_losers.push(tr(i, 0, 9, 30, -10.0, None, 1800));
        }
        let out = compute(&slow_losers, 0);
        let ins = out
            .iter()
            .find(|i| i.kind == InsightKind::HoldLosers)
            .expect("hold losers insight");
        assert_eq!(ins.tone, InsightTone::Pattern);
        assert_eq!(
            ins.body,
            InsightBody::HoldLosers {
                winners: 3,
                losers: 3,
                winner_avg_secs: 600.0,
                loser_avg_secs: 1800.0,
            }
        );

        let mut fast_losers = Vec::new();
        for i in 0..3 {
            fast_losers.push(tr(i, 0, 9, 30, 10.0, None, 1800));
        }
        for i in 3..6 {
            fast_losers.push(tr(i, 0, 9, 30, -10.0, None, 600));
        }
        assert!(!has_kind(&compute(&fast_losers, 0), InsightKind::HoldLosers));
    }

    #[test]
    fn weekday_full_maps_keys() {
        assert_eq!(weekday_full("Mon"), "Monday");
        assert_eq!(weekday_full("Fri"), "Friday");
        assert_eq!(weekday_full("Sun"), "Sunday");
        assert_eq!(weekday_full("Xyz"), "Xyz");
    }
}
