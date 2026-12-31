//! Dashboard: hero P&L + equity curve, KPI tiles, calendar, breakdown, daily P&L,
//! recent trades and today's journal prompt.
//!
//! All derived chart data (breakdown rows, calendar map, daily series, sparklines,
//! recent indices) is computed once per data change and cached in a thread-local.

use crate::app::{App, Page};
use crate::charts;
use crate::metrics;
use crate::model::*;
use crate::theme::{self, *};
use chrono::NaiveDate;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Painter, Rect, RichText,
    Sense, Stroke, StrokeKind, Ui,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

pub fn period_bar(app: &mut App, ui: &mut Ui) {
    let items: Vec<(&str, bool)> = Period::ALL
        .iter()
        .map(|p| (p.label(), app.period == *p))
        .collect();
    if let Some(i) = segmented(ui, &items) {
        if app.period != Period::ALL[i] {
            app.period = Period::ALL[i];
            app.dirty = true;
        }
    }
}

/// Shared page header used by Dashboard and Reports.
pub fn page_header(app: &mut App, ui: &mut Ui, eyebrow_text: &str, title: &str) {
    let subtitle = match title {
        "Dashboard" => "P&L, equity and recent trades.",
        "Reports" => "Edge and risk by symbol, setup and session.",
        _ => "",
    };
    theme::page_header(ui, eyebrow_text, title, subtitle, |ui| period_bar(app, ui));
}

fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

fn short_date(d: &str) -> String {
    NaiveDate::parse_from_str(d, "%Y-%m-%d")
        .map(|x| x.format("%d %b").to_string())
        .unwrap_or_else(|_| d.to_string())
}

/// Paint a sequence of differently styled text runs on one baseline. Returns the end x.
fn paint_inline(p: &Painter, mut x: f32, cy: f32, parts: &[(&str, FontId, Color32)]) -> f32 {
    for (txt, font, col) in parts {
        let g = p.layout_no_wrap(txt.to_string(), font.clone(), *col);
        let w = g.size().x;
        p.galley(pos2(x, cy - g.size().y / 2.0), g, *col);
        x += w;
    }
    x
}

// ---------- cached derived data ----------

#[derive(Default)]
struct MonthStats {
    pnl: f64,
    up: i64,
    down: i64,
    trades: i64,
}

#[derive(Default)]
struct DashData {
    valid: bool,
    key: u64,
    cal_map: HashMap<String, CalendarDay>,
    month: MonthStats,
    breakdown: Vec<BreakdownRow>,
    days: Vec<CalendarDay>,
    recent: Vec<usize>,
    spark_wr: Vec<f32>,
    spark_pf: Vec<f32>,
    spark_avg_r: Vec<f32>,
    spark_exp: Vec<f32>,
    r_n: usize,
}

thread_local! {
    static CACHE: RefCell<DashData> = RefCell::new(DashData::default());
}

fn fingerprint(app: &App, now: i64) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    app.account_id.hash(&mut h);
    app.period.label().hash(&mut h);
    app.tz_offset_mins.hash(&mut h);
    app.cal_year.hash(&mut h);
    app.cal_month.hash(&mut h);
    app.dash_dim.as_str().hash(&mut h);
    app.initial_balance.to_bits().hash(&mut h);
    app.trades.len().hash(&mut h);
    app.filtered.len().hash(&mut h);
    metrics::local_date_str(now, app.tz_offset_mins).hash(&mut h);
    for c in &app.calendar {
        c.date.hash(&mut h);
        c.pnl.to_bits().hash(&mut h);
        c.trades.hash(&mut h);
        c.wins.hash(&mut h);
        c.losses.hash(&mut h);
    }
    for t in &app.filtered {
        t.id.hash(&mut h);
        t.open_time.hash(&mut h);
        t.close_time.hash(&mut h);
        t.duration_secs.hash(&mut h);
        t.pnl.to_bits().hash(&mut h);
        t.r_multiple.map(|v| v.to_bits()).hash(&mut h);
        t.symbol.hash(&mut h);
        t.side.label().hash(&mut h);
        t.setup.as_deref().hash(&mut h);
        t.tags.hash(&mut h);
    }
    h.finish()
}

fn rebuild(d: &mut DashData, key: u64, app: &App, now: i64) {
    d.valid = true;
    d.key = key;

    d.cal_map.clear();
    d.cal_map.reserve(app.calendar.len());
    for c in &app.calendar {
        d.cal_map.insert(c.date.clone(), c.clone());
    }

    let prefix = format!("{:04}-{:02}-", app.cal_year, app.cal_month);
    let mut ms = MonthStats::default();
    for c in &app.calendar {
        if c.date.starts_with(&prefix) {
            ms.pnl += c.pnl;
            ms.trades += c.trades;
            if c.pnl > 0.0 {
                ms.up += 1;
            } else if c.pnl < 0.0 {
                ms.down += 1;
            }
        }
    }
    d.month = ms;

    d.breakdown = metrics::breakdown(&app.filtered, app.dash_dim, app.tz_offset_mins);

    let from_ms = app.period.from_ms(now, app.tz_offset_mins);
    let start_date = from_ms
        .map(|v| metrics::local_date_str(v, app.tz_offset_mins))
        .unwrap_or_else(|| "0000-00-00".to_string());
    d.days.clear();
    d.days.extend(
        app.calendar
            .iter()
            .filter(|c| c.trades > 0 && c.date.as_str() >= start_date.as_str())
            .cloned(),
    );

    let n = app.filtered.len();
    let mut asc: Vec<usize> = (0..n).collect();
    asc.sort_by(|&a, &b| {
        let ta = &app.filtered[a];
        let tb = &app.filtered[b];
        ta.close_time.cmp(&tb.close_time).then(ta.id.cmp(&tb.id))
    });
    d.recent.clear();
    d.recent.extend(asc.iter().rev().take(5).copied());

    d.spark_wr.clear();
    d.spark_pf.clear();
    d.spark_avg_r.clear();
    d.spark_exp.clear();
    let (mut wins, mut losses, mut gw, mut gl, mut net) = (0i64, 0i64, 0.0f64, 0.0f64, 0.0f64);
    let (mut r_sum, mut r_n) = (0.0f64, 0usize);
    for (step, &i) in asc.iter().enumerate() {
        let t = &app.filtered[i];
        net += t.pnl;
        match t.result() {
            ResultKind::Win => {
                wins += 1;
                gw += t.pnl;
            }
            ResultKind::Loss => {
                losses += 1;
                gl += t.pnl;
            }
            ResultKind::Breakeven => {}
        }
        if let Some(r) = t.r_multiple {
            r_sum += r;
            r_n += 1;
        }
        let decided = wins + losses;
        if decided > 0 {
            d.spark_wr.push((wins as f64 / decided as f64) as f32);
        }
        let pf = if gl < 0.0 {
            (gw / -gl).min(4.0) as f32
        } else if gw > 0.0 {
            4.0
        } else {
            0.0
        };
        d.spark_pf.push(pf);
        if r_n > 0 {
            d.spark_avg_r.push((r_sum / r_n as f64) as f32);
        }
        d.spark_exp.push((net / (step + 1) as f64) as f32);
    }
    d.r_n = r_n;
}

// ---------- actions (applied after drawing, once the cache borrow ends) ----------

#[derive(Default)]
struct Actions {
    new_period: Option<Period>,
    new_dim: Option<Dim>,
    cal_delta: i32,
    go_trades: bool,
    open_trade: Option<i64>,
    go_journal: bool,
    go_sync: bool,
}

// ---------- page ----------

pub fn show(app: &mut App, ui: &mut Ui) {
    page_header(app, ui, "Overview", "Dashboard");
    ui.add_space(12.0);

    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("dashboard_scroll")
        .auto_shrink([false, false]);
    if let Some(v) = crate::qa::var("TRADERLOG_SCROLL") {
        if let Ok(off) = v.trim().parse::<f32>() {
            scroll = scroll.vertical_scroll_offset(off);
        }
    }

    let mut actions = Actions::default();
    scroll.show(ui, |ui| {
        let avail = ui.available_width();
        if app.trades.is_empty() {
            empty_state(ui, avail, &mut actions);
            return;
        }
        let now = metrics::now_ms();
        let today = metrics::local_date_str(now, app.tz_offset_mins);
        CACHE.with(|cell| {
            let mut guard = cell.borrow_mut();
            let fp = fingerprint(app, now);
            if !guard.valid || guard.key != fp {
                rebuild(&mut guard, fp, app, now);
            }
            let cache: &DashData = &guard;
            paint_dashboard(ui, app, cache, &today, now, &mut actions);
        });
    });

    if let Some(p) = actions.new_period {
        if app.period != p {
            app.period = p;
            app.dirty = true;
        }
    }
    if let Some(d) = actions.new_dim {
        app.dash_dim = d;
    }
    if actions.cal_delta != 0 {
        if actions.cal_delta > 0 {
            app.cal_month += 1;
            if app.cal_month > 12 {
                app.cal_month = 1;
                app.cal_year += 1;
            }
        } else if app.cal_month == 1 {
            app.cal_month = 12;
            app.cal_year -= 1;
        } else {
            app.cal_month -= 1;
        }
    }
    if actions.go_sync {
        app.page = Page::Sync;
    }
    if actions.go_trades {
        app.page = Page::Trades;
    }
    if let Some(id) = actions.open_trade {
        app.page = Page::Trades;
        app.select_trade(id);
    }
    if actions.go_journal {
        app.j_date = metrics::local_date_str(metrics::now_ms(), app.tz_offset_mins);
        app.page = Page::Journal;
    }
}

fn paint_dashboard(
    ui: &mut Ui,
    app: &App,
    cache: &DashData,
    today: &str,
    now: i64,
    actions: &mut Actions,
) {
    let avail = ui.available_width();
    let gap = 12.0;
    let cur = app.currency.as_str();
    let s = &app.summary;
    let tz = app.tz_offset_mins;
    let has = s.total_trades > 0;

    // ---------- hero ----------
    hero_card(ui, app, cache, cur, actions);
    ui.add_space(gap);

    // ---------- KPI tiles ----------
    kpi_row(ui, avail, s, cache, cur, has);
    ui.add_space(gap);

    // ---------- calendar + breakdown ----------
    const ROW_A_H: f32 = 356.0;
    let cal_w = ((avail - gap) * 0.46).floor().clamp(300.0, 480.0);
    let brk_w = (avail - gap - cal_w).max(260.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.horizontal_top(|ui| {
            card_col_h(ui, cal_w, ROW_A_H, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    section_title(ui, "P&L calendar");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if chevron_button(ui, false)
                            .on_hover_text("Next month")
                            .clicked()
                        {
                            actions.cal_delta = 1;
                        }
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(format!("{} {}", month_name(app.cal_month), app.cal_year))
                                .font(font_medium(13.0))
                                .color(TEXT),
                        );
                        ui.add_space(2.0);
                        if chevron_button(ui, true)
                            .on_hover_text("Previous month")
                            .clicked()
                        {
                            actions.cal_delta = -1;
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if cache.month.trades > 0 {
                        ui.label(
                            RichText::new(money_signed(cache.month.pnl, cur))
                                .font(font_mono(12.0))
                                .color(pnl_color(cache.month.pnl)),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} up · {} down · {} trades",
                                cache.month.up, cache.month.down, cache.month.trades
                            ))
                            .font(font_regular(12.0))
                            .color(MUTED),
                        );
                    } else {
                        ui.label(
                            RichText::new(format!("No trades in {}", month_name(app.cal_month)))
                                .font(font_regular(12.0))
                                .color(FAINT),
                        );
                    }
                });
                charts::calendar_grid(ui, app.cal_year, app.cal_month, &cache.cal_map, cur, today);
            });

            card_col_h(ui, brk_w, ROW_A_H, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    section_title(ui, "Breakdown");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new("Net P&L by dimension")
                                .font(font_regular(12.0))
                                .color(FAINT),
                        );
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for d in Dim::ALL {
                        if chip(ui, d.label(), app.dash_dim == d, ACCENT).clicked() {
                            actions.new_dim = Some(d);
                        }
                    }
                });
                let row_h = 29.0;
                let max_rows = (((ui.available_height() + 3.0) / row_h).floor() as usize).clamp(4, 12);
                charts::breakdown_bars(ui, &cache.breakdown, max_rows, max_rows, cur);
            });
        });
    });
    ui.add_space(gap);

    // ---------- performance + daily P&L ----------
    const ROW_B_H: f32 = 320.0;
    let perf_w = ((avail - gap) * 0.38).floor().clamp(300.0, 420.0);
    let daily_w = (avail - gap - perf_w).max(280.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.horizontal_top(|ui| {
            card_col_h(ui, perf_w, ROW_B_H, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                section_title(ui, "Performance");
                ui.label(
                    RichText::new("Day-level consistency in this period")
                        .font(font_regular(12.0))
                        .color(FAINT),
                );
                ui.add_space(2.0);
                if !has {
                    ui.add_space(22.0);
                    ui.label(
                        RichText::new("No closed trades in this period")
                            .font(font_regular(12.0))
                            .color(MUTED),
                    );
                    return;
                }
                stat_line(
                    ui,
                    "Day win rate",
                    &s.day_win_rate.map(pct).unwrap_or_else(|| "—".into()),
                    TEXT,
                );
                stat_line(
                    ui,
                    "Winning / losing days",
                    &format!("{} / {}", s.winning_days, s.losing_days),
                    TEXT,
                );
                match &s.best_day {
                    Some(d) => stat_line(
                        ui,
                        &format!("Best day ({})", short_date(&d.date)),
                        &money_signed(d.pnl, cur),
                        GREEN,
                    ),
                    None => stat_line(ui, "Best day", "—", MUTED),
                }
                match &s.worst_day {
                    Some(d) => stat_line(
                        ui,
                        &format!("Worst day ({})", short_date(&d.date)),
                        &money_signed(d.pnl, cur),
                        RED,
                    ),
                    None => stat_line(ui, "Worst day", "—", MUTED),
                }
                stat_line(
                    ui,
                    "Payoff ratio",
                    &s.payoff.map(|v| format!("{:.2}×", v)).unwrap_or_else(|| "—".into()),
                    TEXT,
                );
                stat_line(
                    ui,
                    "Avg win / avg loss",
                    &match (s.avg_win, s.avg_loss) {
                        (Some(w), Some(l)) => format!("{} / {}", money(w, cur), money(l, cur)),
                        _ => "—".into(),
                    },
                    TEXT,
                );
                stat_line(
                    ui,
                    "Avg hold time",
                    &s.avg_hold_secs
                        .map(|v| duration(v as i64))
                        .unwrap_or_else(|| "—".into()),
                    TEXT,
                );
                stat_line(ui, "Volume traded", &format!("{:.2} lots", s.total_volume), TEXT);
            });

            card_col_h(ui, daily_w, ROW_B_H, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    section_title(ui, "Daily P&L");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if cache.days.is_empty() {
                            "No trading days".to_string()
                        } else if cache.days.len() == 1 {
                            "1 trading day".to_string()
                        } else {
                            format!("{} trading days", cache.days.len())
                        };
                        ui.label(RichText::new(label).font(font_regular(12.0)).color(FAINT));
                    });
                });
                charts::daily_pnl_bars(ui, &cache.days, cur);
                if has {
                    ui.add_space(2.0);
                    hline(ui);
                    ui.add_space(6.0);
                    streak_strip(ui, s);
                }
            });
        });
    });
    ui.add_space(gap);

    // ---------- recent trades + today's journal ----------
    const ROW_C_H: f32 = 268.0;
    let journal_w = ((avail - gap) * 0.34).floor().clamp(280.0, 420.0);
    let recent_w = (avail - gap - journal_w).max(320.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.horizontal_top(|ui| {
            card_col_h(ui, recent_w, ROW_C_H, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    section_title(ui, "Recent trades");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ghost_button(ui, "View all").clicked() {
                            actions.go_trades = true;
                        }
                    });
                });
                ui.add_space(2.0);
                if cache.recent.is_empty() {
                    let h = ui.available_height().max(80.0);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), h),
                        Layout::top_down(Align::Center),
                        |ui| {
                            ui.add_space(56.0);
                            ui.label(
                                RichText::new("No closed trades in this period")
                                    .font(font_regular(12.0))
                                    .color(MUTED),
                            );
                            ui.add_space(8.0);
                            if soft_button(ui, "View all time", ACCENT).clicked() {
                                actions.new_period = Some(Period::All);
                            }
                        },
                    );
                } else {
                    let n = cache.recent.len();
                    for (k, &idx) in cache.recent.iter().enumerate() {
                        let Some(t) = app.filtered.get(idx) else { continue };
                        if recent_row(ui, t, tz, cur, k + 1 == n).clicked() {
                            actions.open_trade = Some(t.id);
                        }
                    }
                }
            });

            card_col_h(ui, journal_w, ROW_C_H, |ui| {
                journal_card(ui, app, today, now, cur, actions);
            });
        });
    });

    ui.add_space(14.0);
    let (foot, _) = ui.allocate_exact_size(vec2(avail, 20.0), Sense::hover());
    ui.painter().text(
        pos2(foot.center().x, foot.center().y),
        Align2::CENTER_CENTER,
        format!(
            "TraderLog v{}  ·  local-first  ·  your data never leaves this PC",
            env!("CARGO_PKG_VERSION")
        ),
        font_regular(11.0),
        FAINT,
    );
}

// ---------- empty state ----------

fn empty_state(ui: &mut Ui, avail: f32, actions: &mut Actions) {
    let col_w = avail.min(680.0);
    let pad = ((avail - col_w) / 2.0).max(0.0);
    ui.horizontal(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_width(col_w);
            card_col(ui, col_w, |ui| {
                if theme::empty_state(
                    ui,
                    Icon::Sync,
                    "No trades yet",
                    "Connect your MT5 account to sync closed trades, or import a statement from the Accounts page.",
                    Some("Connect MT5 account"),
                ) {
                    actions.go_sync = true;
                }
            });
        });
    });
}

// ---------- hero ----------

fn hero_card(ui: &mut Ui, app: &App, cache: &DashData, cur: &str, actions: &mut Actions) {
    let s = &app.summary;
    let has = s.total_trades > 0;
    let outer_w = ui.available_width();
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(R_CARD))
        .inner_margin(egui::Margin::same(SP16 as i8))
        .show(ui, |ui| {
            let inner_w = (outer_w - SP32).max(120.0);
            ui.set_width(inner_w);
            ui.spacing_mut().item_spacing.y = 0.0;

            let head_h = 82.0;
            let (hrect, _) = ui.allocate_exact_size(vec2(inner_w, head_h), Sense::hover());
            let p = ui.painter_at(hrect);
            let pnl_col = if has { pnl_color(s.net_pnl) } else { MUTED };
            let lx = hrect.left();
            let top = hrect.top();

            // eyebrow
            p.text(
                pos2(lx, top + 11.0),
                Align2::LEFT_CENTER,
                tracked(&format!("Net P&L · {}", app.period.title())),
                font_medium(11.0),
                FAINT,
            );

            // account context, right
            if let Some(a) = app.accounts.iter().find(|a| a.id == app.account_id) {
                let mut nx = hrect.right();
                if a.is_demo {
                    let g = p.layout_no_wrap("DEMO".to_string(), font_medium(11.0), YELLOW);
                    let bw = g.size().x + 14.0;
                    let br = Rect::from_min_size(pos2(nx - bw, top + 1.0), vec2(bw, 20.0));
                    p.rect_filled(br, CornerRadius::same(R_PILL), with_alpha(YELLOW, 24));
                    p.galley(
                        pos2(br.left() + 7.0, br.center().y - g.size().y / 2.0),
                        g,
                        YELLOW,
                    );
                    nx = br.left() - 8.0;
                }
                let max_name_w = (nx - lx - 190.0).max(60.0);
                let name = fit_text(&p, &a.name, font_medium(12.0), max_name_w);
                p.text(
                    pos2(nx, top + 11.0),
                    Align2::RIGHT_CENTER,
                    name,
                    font_medium(12.0),
                    MUTED,
                );
            }

            // big net P&L (tweened on period/account change) + return pill
            let shown_pnl = if has {
                if theme::reduce_motion() {
                    s.net_pnl
                } else {
                    ui.ctx().animate_value_with_time(
                        ui.scope_id().with("dash-hero-pnl"),
                        s.net_pnl as f32,
                        0.24,
                    ) as f64
                }
            } else {
                0.0
            };
            let big = if has {
                money_signed(shown_pnl, cur)
            } else {
                money(0.0, cur)
            };
            let fsize = fit_size(&p, &big, font_bold, (inner_w - 130.0).max(140.0), 30.0, 20.0);
            let g = p.layout_no_wrap(big, font_bold(fsize), pnl_col);
            let big_w = g.size().x;
            p.galley(pos2(lx, top + 41.0 - g.size().y / 2.0), g, pnl_col);
            if has {
                if let Some(rp) = s.return_pct {
                    let txt = format!("{:+.2}%", rp * 100.0);
                    pill_at(
                        &p,
                        pos2(lx + big_w + 12.0, top + 41.0 - 11.0),
                        &txt,
                        pnl_col,
                        with_alpha(pnl_col, 26),
                        font_medium(11.0),
                        9.0,
                        22.0,
                    );
                }
            }

            // context line
            if has {
                let costs = s.total_commission + s.total_swap;
                paint_inline(
                    &p,
                    lx,
                    top + 69.0,
                    &[
                        ("Ending balance ", font_regular(12.0), MUTED),
                        (&money(s.ending_balance, cur), font_mono(12.0), TEXT),
                        ("   ·   ", font_regular(11.0), FAINT),
                        (&format!("{} trades", s.total_trades), font_mono(12.0), MUTED),
                        ("   ·   ", font_regular(11.0), FAINT),
                        ("costs ", font_regular(12.0), MUTED),
                        (&money_signed(costs, cur), font_mono(12.0), MUTED),
                    ],
                );
            } else {
                paint_inline(
                    &p,
                    lx,
                    top + 69.0,
                    &[
                        ("Ending balance ", font_regular(12.0), MUTED),
                        (
                            &money(app.initial_balance + s.net_pnl, cur),
                            font_mono(12.0),
                            TEXT,
                        ),
                        ("   ·   ", font_regular(11.0), FAINT),
                        (
                            &format!(
                                "No closed trades in {}",
                                app.period.title().to_lowercase()
                            ),
                            font_regular(12.0),
                            MUTED,
                        ),
                    ],
                );
            }

            ui.add_space(6.0);
            if has && !app.equity.is_empty() {
                charts::equity_curve(
                    ui,
                    &app.equity,
                    app.initial_balance,
                    app.tz_offset_mins,
                    cur,
                );
            } else {
                let slot_w = ui.available_width();
                ui.allocate_ui_with_layout(
                    vec2(slot_w, charts::EQUITY_HEIGHT),
                    Layout::top_down(Align::Center),
                    |ui| {
                        ui.add_space(60.0);
                        ui.label(
                            RichText::new(format!(
                                "No closed trades in the {}",
                                app.period.title().to_lowercase()
                            ))
                            .font(font_medium(13.0))
                            .color(MUTED),
                        );
                        ui.add_space(8.0);
                        if soft_button(ui, "View all time", ACCENT).clicked() {
                            actions.new_period = Some(Period::All);
                        }
                    },
                );
            }
            let _ = cache;
        });
}

// ---------- KPI tiles ----------

fn kpi_row(ui: &mut Ui, avail: f32, s: &Summary, cache: &DashData, cur: &str, has: bool) {
    let gap = 12.0;
    let tw = ((avail - gap * 3.0) / 4.0).floor().max(120.0);
    let empty_sub = "No trades in this period";

    let ctx = ui.ctx().clone();
    let id_base = ui.scope_id();
    let tween = move |id: &str, target: f64| -> f64 {
        if theme::reduce_motion() {
            return target;
        }
        ctx.animate_value_with_time(id_base.with(("dash-kpi", id)), target as f32, 0.22) as f64
    };
    let wr_val = s
        .win_rate
        .map(|v| pct(tween("wr", v)))
        .unwrap_or_else(|| "—".into());
    let wr_sub = if has {
        if s.breakeven > 0 {
            format!("{}W · {}L · {}BE", s.wins, s.losses, s.breakeven)
        } else {
            format!("{}W · {}L", s.wins, s.losses)
        }
    } else {
        empty_sub.to_string()
    };

    let (pf_val, pf_col, pf_sub) = match (s.profit_factor, has) {
        (Some(v), _) => (
            format!("{:.2}", tween("pf", v)),
            if v >= 1.0 { GREEN } else { RED },
            "Gross win ÷ gross loss".to_string(),
        ),
        (None, true) if s.gross_win > 0.0 => (
            "—".to_string(),
            GREEN,
            "No losing trades".to_string(),
        ),
        (None, _) => ("—".to_string(), MUTED, empty_sub.to_string()),
    };

    let r_val = s
        .avg_r
        .map(|v| r_mult(tween("r", v)))
        .unwrap_or_else(|| "—".into());
    let r_col = s.avg_r.map(pnl_color).unwrap_or(MUTED);
    let r_sub = if has {
        if cache.r_n > 0 {
            format!("Across {} of {} trades", cache.r_n, s.total_trades)
        } else {
            "No stop-loss data".to_string()
        }
    } else {
        empty_sub.to_string()
    };

    let ex_val = s
        .expectancy
        .map(|v| money_signed(tween("ex", v), cur))
        .unwrap_or_else(|| "—".into());
    let ex_col = s.expectancy.map(pnl_color).unwrap_or(MUTED);
    let ex_sub = if has {
        format!("Per trade · {} trades", s.total_trades)
    } else {
        empty_sub.to_string()
    };

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            kpi_tile(
                ui,
                tw,
                96.0,
                "Win rate",
                &wr_val,
                if has { TEXT } else { MUTED },
                &wr_sub,
                &cache.spark_wr,
                "Wins divided by wins plus losses.",
            );
            kpi_tile(
                ui,
                tw,
                96.0,
                "Profit factor",
                &pf_val,
                pf_col,
                &pf_sub,
                &cache.spark_pf,
                "Gross profit divided by gross loss.",
            );
            kpi_tile(
                ui,
                tw,
                96.0,
                "Avg R",
                &r_val,
                r_col,
                &r_sub,
                &cache.spark_avg_r,
                "Average R multiple over trades with a stop loss.",
            );
            kpi_tile(
                ui,
                tw,
                96.0,
                "Expectancy",
                &ex_val,
                ex_col,
                &ex_sub,
                &cache.spark_exp,
                "Average net P&L per trade.",
            );
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn kpi_tile(
    ui: &mut Ui,
    w: f32,
    h: f32,
    label: &str,
    value: &str,
    value_col: Color32,
    sub: &str,
    spark: &[f32],
    tooltip: &str,
) {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter_at(rect);
    let r = CornerRadius::same(R_CARD);
    p.rect_filled(rect, r, SURFACE);
    p.rect_stroke(rect, r, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    let x = rect.left() + 16.0;
    let pw = (w - 32.0).max(20.0);
    p.text(
        pos2(x, rect.top() + 17.0),
        Align2::LEFT_CENTER,
        tracked(label),
        font_medium(11.0),
        MUTED,
    );
    let fs = fit_size(&p, value, font_mono, pw, 20.0, 13.0);
    p.text(
        pos2(x, rect.top() + 42.0),
        Align2::LEFT_CENTER,
        value,
        font_mono(fs),
        value_col,
    );
    let sub_txt = fit_text(&p, sub, font_regular(11.0), pw);
    p.text(
        pos2(x, rect.top() + 63.0),
        Align2::LEFT_CENTER,
        sub_txt,
        font_regular(11.0),
        FAINT,
    );
    let sr = Rect::from_min_max(pos2(x, rect.top() + 75.0), pos2(x + pw, rect.top() + 90.0));
    paint_sparkline(&p, sr, spark, ACCENT);
    let _ = resp.on_hover_text(tooltip);
}

fn paint_sparkline(p: &Painter, rect: Rect, data: &[f32], color: Color32) {
    if rect.width() < 8.0 || rect.height() < 4.0 {
        return;
    }
    if data.len() < 2 {
        // No series yet: a quiet dashed baseline keeps the tile rhythm intact.
        let y = rect.center().y;
        let mut x = rect.left();
        while x < rect.right() {
            let x2 = (x + 4.0).min(rect.right());
            p.line_segment(
                [pos2(x, y), pos2(x2, y)],
                Stroke::new(1.0, with_alpha(FAINT, 90)),
            );
            x += 8.0;
        }
        return;
    }
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    for &v in data {
        if v.is_finite() {
            min = min.min(v);
            max = max.max(v);
        }
    }
    if !min.is_finite() || !max.is_finite() {
        return;
    }
    let raw = max - min;
    let (lo, hi) = if raw < 1e-6 {
        (min - 1.0, max + 1.0)
    } else {
        (min - raw * 0.12, max + raw * 0.12)
    };
    let span = (hi - lo).max(1e-6);
    let y_of = |v: f32| rect.bottom() - ((v - lo) / span) * rect.height();
    let n = data.len();
    let budget = (rect.width() / 3.0).clamp(8.0, 64.0) as usize;
    let step = ((n as f32) / budget as f32).ceil().max(1.0) as usize;
    let mut pts: Vec<egui::Pos2> = Vec::with_capacity(n / step + 2);
    let mut i = 0;
    while i < n {
        let x = rect.left() + rect.width() * (i as f32 / (n - 1) as f32);
        pts.push(pos2(x, y_of(data[i])));
        i += step;
    }
    if let Some(&last) = data.last() {
        let lp = pos2(rect.right(), y_of(last));
        if pts.last().map_or(true, |q| (q.x - lp.x).abs() > 0.5) {
            pts.push(lp);
        }
    }
    if pts.len() < 2 {
        return;
    }
    p.add(egui::Shape::line(pts, Stroke::new(1.5, with_alpha(color, 230))));
    if let Some(&last) = data.last() {
        p.circle_filled(pos2(rect.right() - 1.5, y_of(last)), 2.0, color);
    }
}

// ---------- streaks strip ----------

fn streak_strip(ui: &mut Ui, s: &Summary) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let p = ui.painter_at(rect);
    let col_w = rect.width() / 3.0;
    let cur_streak = if s.current_streak > 0 {
        (format!("{} wins", s.current_streak), GREEN)
    } else if s.current_streak < 0 {
        (format!("{} losses", -s.current_streak), RED)
    } else {
        ("—".to_string(), MUTED)
    };
    let items = [
        ("CURRENT STREAK", cur_streak.0, cur_streak.1),
        (
            "BEST WIN STREAK",
            format!("{} in a row", s.best_win_streak),
            GREEN,
        ),
        (
            "WORST LOSS STREAK",
            format!("{} in a row", s.worst_loss_streak),
            RED,
        ),
    ];
    for (i, (label, value, col)) in items.iter().enumerate() {
        let x = rect.left() + col_w * i as f32;
        if i > 0 {
            p.line_segment(
                [
                    pos2(x - 6.0, rect.top() + 8.0),
                    pos2(x - 6.0, rect.bottom() - 6.0),
                ],
                Stroke::new(1.0, with_alpha(BORDER, 180)),
            );
        }
        let tx = x + if i == 0 { 2.0 } else { 8.0 };
        p.text(
            pos2(tx, rect.top() + 12.0),
            Align2::LEFT_CENTER,
            tracked(label),
            font_medium(11.0),
            MUTED,
        );
        let val = fit_text(&p, value, font_mono(13.0), col_w - 18.0);
        p.text(
            pos2(tx, rect.top() + 34.0),
            Align2::LEFT_CENTER,
            val,
            font_mono(13.0),
            *col,
        );
    }
}

// ---------- recent trades ----------

fn recent_row(ui: &mut Ui, t: &Trade, tz: i32, cur: &str, last: bool) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
    let hover = anim_bool(ui.ctx(), resp.id.with("row-hov"), resp.hovered(), 0.12);
    let p = ui.painter_at(rect);
    if hover > 0.01 {
        p.rect_filled(rect, CornerRadius::same(R_CTRL), blend(SURFACE, SURFACE_2, hover));
    }
    let cy = rect.center().y;
    let pnl_r = rect.right() - 6.0;
    let r_r = rect.right() - 102.0;

    let mut x = rect.left() + 8.0;
    p.text(
        pos2(x, cy),
        Align2::LEFT_CENTER,
        dt_short(t.close_time, tz),
        font_mono(11.0),
        MUTED,
    );
    x += 92.0;
    let sym = fit_text(&p, &t.symbol, font_medium(13.0), 62.0);
    p.text(pos2(x, cy), Align2::LEFT_CENTER, sym, font_medium(13.0), TEXT);
    x += 68.0;
    let sc = side_color(t.side);
    badge(&p, pos2(x, cy - 10.0), t.side.label(), sc, with_alpha(sc, 26));

    let setup_x = x + 60.0;
    let setup_end = r_r - 54.0;
    if setup_end - setup_x > 24.0 {
        let raw = t
            .setup
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("—");
        let txt = fit_text(&p, raw, font_regular(12.0), setup_end - setup_x);
        p.text(pos2(setup_x, cy), Align2::LEFT_CENTER, txt, font_regular(12.0), MUTED);
    }

    match t.r_multiple {
        Some(r) => p.text(
            pos2(r_r, cy),
            Align2::RIGHT_CENTER,
            r_mult(r),
            font_mono(11.5),
            pnl_color(r),
        ),
        None => p.text(
            pos2(r_r, cy),
            Align2::RIGHT_CENTER,
            "—",
            font_mono(11.5),
            FAINT,
        ),
    };
    p.text(
        pos2(pnl_r, cy),
        Align2::RIGHT_CENTER,
        money_signed(t.pnl, cur),
        font_mono(13.0),
        pnl_color(t.pnl),
    );
    if !last {
        p.line_segment(
            [
                pos2(rect.left() + 4.0, rect.bottom()),
                pos2(rect.right() - 4.0, rect.bottom()),
            ],
            Stroke::new(1.0, with_alpha(BORDER, 110)),
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------- today's journal ----------

fn journal_snippet(note: &str, max_chars: usize) -> String {
    let flat: String = note.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return String::new();
    }
    if flat.chars().count() <= max_chars {
        return flat;
    }
    let cut: String = flat.chars().take(max_chars).collect();
    format!("{}…", cut.trim_end())
}

fn journal_card(
    ui: &mut Ui,
    app: &App,
    today: &str,
    now: i64,
    cur: &str,
    actions: &mut Actions,
) {
    let _ = cur;
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.horizontal(|ui| {
        section_title(ui, "Today's journal");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let pretty = NaiveDate::parse_from_str(today, "%Y-%m-%d")
                .map(|d| d.format("%a, %d %b").to_string())
                .unwrap_or_default();
            ui.label(RichText::new(pretty).font(font_regular(12.0)).color(FAINT));
        });
    });

    let entry = app.journal.iter().find(|e| e.date == today);
    let has_entry = entry
        .map(|e| {
            !e.note.trim().is_empty()
                || e.mood
                    .as_deref()
                    .map(|m| !m.trim().is_empty())
                    .unwrap_or(false)
                || e.checklist.iter().any(|&b| b)
        })
        .unwrap_or(false);

    if let Some(e) = entry.filter(|_| has_entry) {
        if let Some(mood) = e.mood.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
            pill(ui, mood, ACCENT, with_alpha(ACCENT, 26));
        }
        let snippet = journal_snippet(&e.note, 130);
        if snippet.is_empty() {
            ui.label(
                RichText::new("Mood or checklist logged, no note yet.")
                    .font(font_regular(12.0))
                    .color(MUTED),
            );
        } else {
            ui.add(
                egui::Label::new(RichText::new(snippet).font(font_regular(13.0)).color(TEXT)).wrap(),
            );
        }
        ui.label(
            RichText::new(format!("Edited {}", rel_time(e.updated_at, now)))
                .font(font_regular(11.0))
                .color(FAINT),
        );
    } else {
        ui.add_space(4.0);
        ui.label(
            RichText::new("What went well today?")
                .font(font_medium(15.0))
                .color(TEXT),
        );
        ui.add(
            egui::Label::new(
                RichText::new("Note the setups that worked and one thing to do better tomorrow.")
                    .font(font_regular(12.0))
                    .color(MUTED),
            )
            .wrap(),
        );
    }

    ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
        let label = if has_entry {
            "Open entry"
        } else {
            "Write today's entry"
        };
        if soft_button(ui, label, ACCENT).clicked() {
            actions.go_journal = true;
        }
    });
}
