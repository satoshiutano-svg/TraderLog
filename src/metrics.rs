//! Metrics engine — pure functions over trade lists.
//!
//! Conventions (matching TraderSync / TradeZella definitions):
//! - Net P&L   = sum(pnl) where pnl already includes commission + swap + fee
//! - Win rate  = wins / (wins + losses), breakeven trades excluded
//! - Profit factor = gross wins / |gross losses|
//! - Expectancy = net P&L / number of trades
//! - Payoff    = avg win / |avg loss|
//! - R-multiple = realized move / planned risk (entry vs stop)
//! - Max drawdown = largest peak-to-trough drop of the realized equity curve
//! - Day buckets use a fixed local offset (minutes east of UTC), e.g. PKT = +300.

use crate::model::*;
use chrono::{DateTime, Datelike, Timelike, Utc};
use std::collections::BTreeMap;

pub const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Current time, ms since Unix epoch (UTC).
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Round to `digits` decimal places.
pub fn round_to(x: f64, digits: i32) -> f64 {
    let m = 10f64.powi(digits);
    (x * m).round() / m
}

/// Shifted timestamp: its UTC fields show local wall-clock time.
pub fn local_dt(ms: i64, tz_offset_mins: i32) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(ms + tz_offset_mins as i64 * 60_000).unwrap_or_default()
}

pub fn local_date_str(ms: i64, tz_offset_mins: i32) -> String {
    local_dt(ms, tz_offset_mins).format("%Y-%m-%d").to_string()
}

pub fn local_hour(ms: i64, tz_offset_mins: i32) -> u32 {
    local_dt(ms, tz_offset_mins).hour()
}

/// 0 = Monday … 6 = Sunday.
pub fn local_weekday(ms: i64, tz_offset_mins: i32) -> u32 {
    local_dt(ms, tz_offset_mins).weekday().num_days_from_monday()
}

pub fn utc_hour(ms: i64) -> u32 {
    DateTime::from_timestamp_millis(ms).map(|d| d.hour()).unwrap_or(0)
}

/// Session buckets (UTC hour of entry, brokers vary — we document ours).
pub fn session_for_utc_hour(h: u32) -> &'static str {
    match h % 24 {
        0..=6 => "Asia",
        7..=11 => "London",
        12..=20 => "New York",
        _ => "After hours",
    }
}

/// Millisecond timestamp of local midnight for the day containing `now_ms`.
pub fn day_start_local_ms(now_ms: i64, tz_offset_mins: i32) -> i64 {
    let off = tz_offset_mins as i64 * 60_000;
    (now_ms + off).div_euclid(86_400_000) * 86_400_000 - off
}

impl Period {
    /// Start of the period (None = no lower bound). `to` is always now.
    pub fn from_ms(self, now_ms: i64, tz_offset_mins: i32) -> Option<i64> {
        match self {
            Period::All => None,
            Period::Today => Some(day_start_local_ms(now_ms, tz_offset_mins)),
            Period::Week => Some(day_start_local_ms(now_ms, tz_offset_mins) - 6 * 86_400_000),
            Period::Month => Some(day_start_local_ms(now_ms, tz_offset_mins) - 29 * 86_400_000),
            Period::Quarter => Some(day_start_local_ms(now_ms, tz_offset_mins) - 89 * 86_400_000),
            Period::Year => Some(day_start_local_ms(now_ms, tz_offset_mins) - 364 * 86_400_000),
        }
    }
}

#[allow(dead_code)]
pub fn r_multiple(side: Side, entry: f64, exit: f64, sl: Option<f64>) -> Option<f64> {
    let sl = sl?;
    let risk = (entry - sl).abs();
    if risk <= 0.0 {
        return None;
    }
    Some((exit - entry) * side.dir() / risk)
}

pub fn duration_bucket(secs: i64) -> &'static str {
    if secs < 300 {
        "< 5m"
    } else if secs < 900 {
        "5-15m"
    } else if secs < 1800 {
        "15-30m"
    } else if secs < 3600 {
        "30m-1h"
    } else if secs < 14_400 {
        "1-4h"
    } else {
        "4h+"
    }
}

impl Dim {
    pub fn key(self, t: &Trade, tz_offset_mins: i32) -> Option<String> {
        match self {
            Dim::Symbol => Some(t.symbol.clone()),
            Dim::Side => Some(t.side.label().to_string()),
            Dim::Setup => t.setup.clone().filter(|s| !s.trim().is_empty()),
            Dim::Session => Some(session_for_utc_hour(utc_hour(t.open_time)).to_string()),
            Dim::Weekday => Some(WEEKDAYS[local_weekday(t.open_time, tz_offset_mins) as usize].to_string()),
            Dim::Hour => Some(format!("{:02}:00", local_hour(t.open_time, tz_offset_mins))),
            Dim::Duration => Some(duration_bucket(t.duration_secs).to_string()),
            Dim::Tag => None, // handled per-tag in `breakdown`
        }
    }
}

/// Closed trades sorted by close time (the order P&L is realized).
pub fn closed_sorted(trades: &[Trade]) -> Vec<&Trade> {
    let mut list: Vec<&Trade> = trades.iter().filter(|t| t.is_closed()).collect();
    list.sort_by_key(|t| (t.close_time, t.id));
    list
}

fn summarize(list: &[&Trade], initial_balance: f64, tz: i32) -> Summary {
    let mut s = Summary {
        initial_balance,
        ..Default::default()
    };
    let mut equity = initial_balance;
    let mut peak = initial_balance;
    let mut cur: i64 = 0;
    let mut days: BTreeMap<String, (f64, i64, i64, i64)> = BTreeMap::new();
    let mut hold_sum = 0.0;
    let mut hold_n: i64 = 0;
    let mut r_sum = 0.0;
    let mut r_n: i64 = 0;

    for t in list {
        s.net_pnl += t.pnl;
        s.total_volume += t.volume;
        s.total_commission += t.commission;
        s.total_swap += t.swap;

        match t.result() {
            ResultKind::Win => {
                s.wins += 1;
                s.gross_win += t.pnl;
                if cur < 0 {
                    cur = 0;
                }
                cur += 1;
                if cur > s.best_win_streak {
                    s.best_win_streak = cur;
                }
            }
            ResultKind::Loss => {
                s.losses += 1;
                s.gross_loss += t.pnl;
                if cur > 0 {
                    cur = 0;
                }
                cur -= 1;
                if -cur > s.worst_loss_streak {
                    s.worst_loss_streak = -cur;
                }
            }
            ResultKind::Breakeven => {
                s.breakeven += 1;
            }
        }

        equity += t.pnl;
        if equity > peak {
            peak = equity;
        }
        let dd = peak - equity;
        if dd > s.max_dd {
            s.max_dd = dd;
        }
        if peak > 0.0 {
            let pct = dd / peak;
            if s.max_dd_pct.map_or(true, |m| pct > m) {
                s.max_dd_pct = Some(pct);
            }
        }

        if t.duration_secs > 0 {
            hold_sum += t.duration_secs as f64;
            hold_n += 1;
        }
        if let Some(r) = t.r_multiple {
            r_sum += r;
            r_n += 1;
        }

        let d = local_date_str(t.close_time, tz);
        let e = days.entry(d).or_insert((0.0, 0, 0, 0));
        e.0 += t.pnl;
        e.1 += 1;
        match t.result() {
            ResultKind::Win => e.2 += 1,
            ResultKind::Loss => e.3 += 1,
            ResultKind::Breakeven => {}
        }
    }

    s.total_trades = list.len() as i64;
    s.current_streak = cur;

    let decided = s.wins + s.losses;
    s.win_rate = if decided > 0 {
        Some(s.wins as f64 / decided as f64)
    } else {
        None
    };
    s.profit_factor = if s.losses > 0 && s.gross_loss < 0.0 {
        Some(s.gross_win / -s.gross_loss)
    } else {
        None
    };
    s.expectancy = if s.total_trades > 0 {
        Some(s.net_pnl / s.total_trades as f64)
    } else {
        None
    };
    s.avg_win = if s.wins > 0 {
        Some(s.gross_win / s.wins as f64)
    } else {
        None
    };
    s.avg_loss = if s.losses > 0 {
        Some(s.gross_loss / s.losses as f64)
    } else {
        None
    };
    s.payoff = match (s.avg_win, s.avg_loss) {
        (Some(w), Some(l)) if l < 0.0 => Some(w / -l),
        _ => None,
    };
    s.avg_hold_secs = if hold_n > 0 {
        Some(hold_sum / hold_n as f64)
    } else {
        None
    };
    s.avg_r = if r_n > 0 { Some(r_sum / r_n as f64) } else { None };

    s.trading_days = days.len() as i64;
    let mut best: Option<DayPnl> = None;
    let mut worst: Option<DayPnl> = None;
    for (date, (pnl, n, _wins, _losses)) in &days {
        if *pnl > 0.0 {
            s.winning_days += 1;
        } else if *pnl < 0.0 {
            s.losing_days += 1;
        }
        let d = DayPnl {
            date: date.clone(),
            pnl: *pnl,
            trades: *n,
        };
        if best.as_ref().map_or(true, |b| d.pnl > b.pnl) {
            best = Some(d.clone());
        }
        if worst.as_ref().map_or(true, |w| d.pnl < w.pnl) {
            worst = Some(d);
        }
    }
    s.best_day = best;
    s.worst_day = worst;
    let day_decided = s.winning_days + s.losing_days;
    s.day_win_rate = if day_decided > 0 {
        Some(s.winning_days as f64 / day_decided as f64)
    } else {
        None
    };

    s.ending_balance = initial_balance + s.net_pnl;
    s.return_pct = if initial_balance > 0.0 {
        Some(s.net_pnl / initial_balance)
    } else {
        None
    };
    s
}

/// Headline statistics for a set of trades.
pub fn compute(trades: &[Trade], initial_balance: f64, tz_offset_mins: i32) -> Summary {
    let list = closed_sorted(trades);
    summarize(&list, initial_balance, tz_offset_mins)
}

/// Realized equity curve (one point per closed trade, plus the starting point).
pub fn equity_curve(trades: &[Trade], initial_balance: f64) -> Vec<EquityPoint> {
    let list = closed_sorted(trades);
    if list.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(list.len() + 1);
    let mut cum = 0.0;
    let mut peak = initial_balance;
    out.push(EquityPoint {
        t: list[0].close_time - 1,
        equity: initial_balance,
        pnl: 0.0,
        dd: 0.0,
    });
    let mut equity = initial_balance;
    for t in &list {
        cum += t.pnl;
        equity += t.pnl;
        if equity > peak {
            peak = equity;
        }
        out.push(EquityPoint {
            t: t.close_time,
            equity,
            pnl: cum,
            dd: peak - equity,
        });
    }
    out
}

/// Daily aggregates in local time (for the P&L calendar and day stats).
pub fn daily_pnl(trades: &[Trade], tz_offset_mins: i32) -> Vec<CalendarDay> {
    let mut map: BTreeMap<String, CalendarDay> = BTreeMap::new();
    for t in closed_sorted(trades) {
        let date = local_date_str(t.close_time, tz_offset_mins);
        let e = map.entry(date.clone()).or_insert_with(|| CalendarDay {
            date,
            ..Default::default()
        });
        e.pnl += t.pnl;
        e.trades += 1;
        match t.result() {
            ResultKind::Win => e.wins += 1,
            ResultKind::Loss => e.losses += 1,
            ResultKind::Breakeven => {}
        }
    }
    map.into_values().collect()
}

/// Group statistics by a dimension, best net P&L first.
/// A trade with several tags counts once in each tag group.
pub fn breakdown(trades: &[Trade], dim: Dim, tz_offset_mins: i32) -> Vec<BreakdownRow> {
    let list = closed_sorted(trades);
    let mut groups: BTreeMap<String, Vec<&Trade>> = BTreeMap::new();
    for t in &list {
        match dim {
            Dim::Tag => {
                for tag in &t.tags {
                    if !tag.trim().is_empty() {
                        groups.entry(tag.clone()).or_default().push(t);
                    }
                }
            }
            _ => {
                if let Some(k) = dim.key(t, tz_offset_mins) {
                    groups.entry(k).or_default().push(t);
                }
            }
        }
    }
    let mut rows: Vec<BreakdownRow> = groups
        .into_iter()
        .map(|(key, group)| {
            let s = summarize(&group, 0.0, tz_offset_mins);
            BreakdownRow {
                key,
                trades: s.total_trades,
                net_pnl: s.net_pnl,
                win_rate: s.win_rate,
                profit_factor: s.profit_factor,
                expectancy: s.expectancy,
                avg_r: s.avg_r,
            }
        })
        .collect();
    rows.sort_by(|a, b| b.net_pnl.partial_cmp(&a.net_pnl).unwrap_or(std::cmp::Ordering::Equal));
    rows
}

/// R-multiple histogram (only trades that have an R value).
pub fn r_histogram(trades: &[Trade]) -> Vec<HistBucket> {
    const LABELS: [&str; 7] = [
        "< -2R", "-2 to -1R", "-1 to 0R", "0 to 1R", "1 to 2R", "2 to 3R", "> +3R",
    ];
    let edges: [f64; 6] = [-2.0, -1.0, 0.0, 1.0, 2.0, 3.0];
    let mut out: Vec<HistBucket> = LABELS
        .iter()
        .map(|l| HistBucket {
            label: l.to_string(),
            count: 0,
            net_pnl: 0.0,
        })
        .collect();
    for t in trades.iter().filter(|t| t.is_closed()) {
        if let Some(r) = t.r_multiple {
            let idx = edges.iter().position(|e| r < *e).unwrap_or(6);
            out[idx].count += 1;
            out[idx].net_pnl += t.pnl;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(id: i64, day: i64, pnl: f64, r: Option<f64>) -> Trade {
        // 2026-01-01T00:00:00Z = 1767225600000 ms
        let base = 1_767_225_600_000i64;
        let close = base + day * 86_400_000 + 3_600_000;
        Trade {
            id,
            account_id: 1,
            position_id: format!("p{id}"),
            symbol: "EURUSD".into(),
            side: Side::Long,
            open_time: close - 1_800_000,
            close_time: close,
            volume: 0.1,
            entry_price: 1.1,
            exit_price: 1.1,
            pnl,
            duration_secs: 1800,
            r_multiple: r,
            status: "closed".into(),
            ..Default::default()
        }
    }

    #[test]
    fn empty_summary() {
        let s = compute(&[], 10_000.0, 300);
        assert_eq!(s.total_trades, 0);
        assert_eq!(s.net_pnl, 0.0);
        assert!(s.win_rate.is_none());
        assert!(s.profit_factor.is_none());
        assert_eq!(s.ending_balance, 10_000.0);
    }

    #[test]
    fn core_metrics() {
        let trades = vec![
            tr(1, 0, 200.0, Some(0.5)),
            tr(2, 0, -100.0, Some(-0.2)),
            tr(3, 1, 300.0, Some(0.8)),
            tr(4, 1, -100.0, Some(-0.2)),
            tr(5, 2, 0.0, None),
        ];
        let s = compute(&trades, 10_000.0, 300);
        assert_eq!(s.total_trades, 5);
        assert_eq!(s.wins, 2);
        assert_eq!(s.losses, 2);
        assert_eq!(s.breakeven, 1);
        assert_eq!(s.net_pnl, 300.0);
        assert!((s.win_rate.unwrap() - 0.5).abs() < 1e-9); // BE excluded
        assert!((s.profit_factor.unwrap() - 2.5).abs() < 1e-9);
        assert!((s.avg_win.unwrap() - 250.0).abs() < 1e-9);
        assert!((s.avg_loss.unwrap() + 100.0).abs() < 1e-9);
        assert!((s.payoff.unwrap() - 2.5).abs() < 1e-9);
        assert!((s.expectancy.unwrap() - 60.0).abs() < 1e-9);
        assert!((s.max_dd - 100.0).abs() < 1e-9);
        assert_eq!(s.trading_days, 3);
        assert_eq!(s.winning_days, 2);
        assert_eq!(s.losing_days, 0); // day 0 net +100, day 1 net +200, day 2 flat
        assert_eq!(s.best_day.as_ref().unwrap().date, "2026-01-02");
        assert!((s.avg_r.unwrap() - 0.225).abs() < 1e-9);
        assert_eq!(s.ending_balance, 10_300.0);
    }

    #[test]
    fn streaks_and_drawdown() {
        let trades = vec![
            tr(1, 0, 100.0, None),
            tr(2, 0, 100.0, None),
            tr(3, 0, -150.0, None),
            tr(4, 0, -100.0, None),
            tr(5, 0, -50.0, None),
            tr(6, 0, 400.0, None),
        ];
        let s = compute(&trades, 1_000.0, 0);
        assert_eq!(s.best_win_streak, 2);
        assert_eq!(s.worst_loss_streak, 3);
        assert_eq!(s.current_streak, 1);
        // equity: 1100, 1200, 1050, 950, 900, 1300 → peak 1200 → dd 300
        assert!((s.max_dd - 300.0).abs() < 1e-9);
        assert!((s.max_dd_pct.unwrap() - 0.25).abs() < 1e-9);
    }

    #[test]
    fn equity_curve_points() {
        let trades = vec![tr(1, 0, 100.0, None), tr(2, 1, -40.0, None)];
        let eq = equity_curve(&trades, 1_000.0);
        assert_eq!(eq.len(), 3);
        assert_eq!(eq[0].equity, 1_000.0);
        assert_eq!(eq[1].equity, 1_100.0);
        assert_eq!(eq[2].equity, 1_060.0);
        assert_eq!(eq[2].dd, 40.0);
        assert_eq!(eq[2].pnl, 60.0);
    }

    #[test]
    fn calendar_uses_local_offset() {
        // 2026-01-01 23:30 UTC → PKT (+300) is 2026-01-02 04:30
        let base = 1_767_225_600_000i64 + 23 * 3_600_000 + 1_800_000;
        let t = Trade {
            id: 1,
            close_time: base,
            open_time: base - 1000,
            pnl: 50.0,
            status: "closed".into(),
            ..Default::default()
        };
        let days_utc = daily_pnl(std::slice::from_ref(&t), 0);
        assert_eq!(days_utc[0].date, "2026-01-01");
        let days_pkt = daily_pnl(&[t], 300);
        assert_eq!(days_pkt[0].date, "2026-01-02");
    }

    #[test]
    fn breakdowns_group_and_sort() {
        let mut a = tr(1, 0, 100.0, None);
        a.symbol = "XAUUSD".into();
        a.tags = vec!["A+".into(), "News".into()];
        let mut b = tr(2, 0, -50.0, None);
        b.symbol = "EURUSD".into();
        b.tags = vec!["News".into()];
        let trades = vec![a, b];
        let rows = breakdown(&trades, Dim::Symbol, 0);
        assert_eq!(rows[0].key, "XAUUSD");
        assert_eq!(rows[1].key, "EURUSD");
        assert_eq!(rows[0].trades, 1);
        let tag_rows = breakdown(&trades, Dim::Tag, 0);
        assert_eq!(tag_rows.len(), 2);
        assert_eq!(tag_rows[0].key, "A+");
        assert_eq!(tag_rows[1].key, "News");
        assert_eq!(tag_rows[1].trades, 2);
        assert!((tag_rows[1].net_pnl - 50.0).abs() < 1e-9);
    }

    #[test]
    fn filter_checks() {
        let mut t = tr(1, 0, 100.0, None);
        t.setup = Some("ORB".into());
        t.tags = vec!["A+".into()];
        let mut f = Filter {
            setup: Some("ORB".into()),
            result: Some(ResultKind::Win),
            ..Default::default()
        };
        assert!(f.matches(&t, 0));
        f.result = Some(ResultKind::Loss);
        assert!(!f.matches(&t, 0));
        f.result = Some(ResultKind::Win);
        f.tag = Some("News".into());
        assert!(!f.matches(&t, 0));
        f.tag = None;
        f.side = Some(Side::Short);
        assert!(!f.matches(&t, 0));
    }

    #[test]
    fn r_histogram_buckets() {
        let trades = vec![
            tr(1, 0, 10.0, Some(-2.5)),
            tr(2, 0, 10.0, Some(-1.0)), // boundary goes to the next bucket (-1 to 0)
            tr(3, 0, 10.0, Some(0.5)),
            tr(4, 0, 10.0, Some(4.2)),
            tr(5, 0, 10.0, None), // ignored
        ];
        let h = r_histogram(&trades);
        assert_eq!(h[0].count, 1); // -2.5
        assert_eq!(h[1].count, 0); // [-2, -1) empty
        assert_eq!(h[2].count, 1); // -1.0 lands on the lower edge of "-1 to 0R"
        assert_eq!(h[3].count, 1); // 0.5
        assert_eq!(h[6].count, 1); // 4.2
        assert_eq!(h.iter().map(|b| b.count).sum::<i64>(), 4);
    }

    #[test]
    fn period_ranges() {
        let now = 1_767_225_600_000i64 + 10 * 86_400_000 + 5 * 3_600_000; // 10 Jan 05:00 UTC
        let tz = 300; // PKT: local 10:00
        let today_start = day_start_local_ms(now, tz);
        assert_eq!((now - today_start) / 3_600_000, 10);
        assert_eq!(Period::Today.from_ms(now, tz), Some(today_start));
        assert_eq!(Period::Week.from_ms(now, tz), Some(today_start - 6 * 86_400_000));
        assert_eq!(Period::Month.from_ms(now, tz), Some(today_start - 29 * 86_400_000));
        assert_eq!(Period::Quarter.from_ms(now, tz), Some(today_start - 89 * 86_400_000));
        assert_eq!(Period::Year.from_ms(now, tz), Some(today_start - 364 * 86_400_000));
        assert_eq!(Period::All.from_ms(now, tz), None);
        assert_eq!(Period::ALL, [Period::Week, Period::Month, Period::Quarter, Period::Year, Period::All]);
        let labels: Vec<&str> = Period::ALL.iter().map(|p| p.label()).collect();
        assert_eq!(labels, vec!["1W", "1M", "3M", "1Y", "All"]);
    }
}
