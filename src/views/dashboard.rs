//! Dashboard: hero P&L + equity curve, KPI tiles, calendar, breakdown, daily P&L, recent trades.

use crate::app::{App, Page};
use crate::charts;
use crate::metrics::{self, breakdown};
use crate::model::*;
use crate::theme::{self, *};
use chrono::NaiveDate;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Layout, RichText, Sense, Stroke,
    StrokeKind, Ui,
};

pub fn period_bar(app: &mut App, ui: &mut Ui) {
    let items: Vec<(&str, bool)> = Period::ALL.iter().map(|p| (p.label(), app.period == *p)).collect();
    if let Some(i) = segmented(ui, &items) {
        app.period = Period::ALL[i];
        app.dirty = true;
    }
}

pub fn page_header(app: &mut App, ui: &mut Ui, eyebrow_text: &str, title: &str) {
    theme::page_header(ui, eyebrow_text, title, |ui| period_bar(app, ui));
}

fn short_dim(d: Dim) -> &'static str {
    match d {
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

fn short_date(d: &str) -> String {
    NaiveDate::parse_from_str(d, "%Y-%m-%d")
        .map(|x| x.format("%d %b").to_string())
        .unwrap_or_else(|_| d.to_string())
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

fn period_title(p: Period) -> &'static str {
    match p {
        Period::Today => "TODAY",
        Period::Week => "LAST 7 DAYS",
        Period::Month => "LAST 30 DAYS",
        Period::Quarter => "LAST 90 DAYS",
        Period::All => "ALL TIME",
    }
}

/// Paint a sequence of differently styled text runs on one baseline. Returns the end x.
pub fn paint_inline(p: &egui::Painter, mut x: f32, cy: f32, parts: &[(&str, FontId, Color32)]) -> f32 {
    for (txt, font, col) in parts {
        let g = p.layout_no_wrap(txt.to_string(), font.clone(), *col);
        let w = g.size().x;
        p.galley(pos2(x, cy - g.size().y / 2.0), g, *col);
        x += w;
    }
    x
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    page_header(app, ui, "Overview", "Dashboard");
    ui.add_space(14.0);

    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("dashboard_scroll")
        .auto_shrink([false, false]);
    if let Ok(v) = std::env::var("TRADERLOG_SCROLL") {
        if let Ok(off) = v.trim().parse::<f32>() {
            scroll = scroll.vertical_scroll_offset(off);
        }
    }
    scroll.show(ui, |ui| {
        let cur = app.currency.clone();
        let s = app.summary.clone();
        let tz = app.tz_offset_mins;
        let gap = 12.0f32;
        let avail = ui.available_width();

        // ---------- hero: net P&L + inline stats + equity curve ----------
        hero_card(ui, &s, &app.equity, app.initial_balance, tz, &cur, app.period);
        ui.add_space(gap);

        // ---------- compact KPI tiles ----------
        let best_trade = app
            .filtered
            .iter()
            .map(|t| t.pnl)
            .fold(f64::NEG_INFINITY, f64::max);
        let worst_trade = app
            .filtered
            .iter()
            .map(|t| t.pnl)
            .fold(f64::INFINITY, f64::min);
        let has_trades = !app.filtered.is_empty();
        let tw = ((avail - gap * 3.0) / 4.0).floor().max(120.0);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.horizontal(|ui| {
                kpi_tile(
                    ui,
                    tw,
                    88.0,
                    "AVG WIN",
                    &s.avg_win.map(|v| money(v, &cur)).unwrap_or_else(|| "—".into()),
                    &if has_trades {
                        format!("best +{}", money(best_trade.max(0.0), &cur))
                    } else {
                        "no trades yet".into()
                    },
                    GREEN,
                    GREEN,
                );
                kpi_tile(
                    ui,
                    tw,
                    88.0,
                    "AVG LOSS",
                    &s.avg_loss.map(|v| money(v, &cur)).unwrap_or_else(|| "—".into()),
                    &if has_trades {
                        format!("worst -{}", money(worst_trade.min(0.0).abs(), &cur))
                    } else {
                        "no trades yet".into()
                    },
                    RED,
                    RED,
                );
                kpi_tile(
                    ui,
                    tw,
                    88.0,
                    "PAYOFF RATIO",
                    &s.payoff.map(|v| format!("{:.2}×", v)).unwrap_or_else(|| "—".into()),
                    &format!(
                        "avg {} per trade",
                        s.avg_r.map(r_mult).unwrap_or_else(|| "—".into())
                    ),
                    YELLOW,
                    if s.payoff.unwrap_or(0.0) >= 1.0 { GREEN } else { TEXT },
                );
                kpi_tile(
                    ui,
                    tw,
                    88.0,
                    "AVG HOLD",
                    &s.avg_hold_secs.map(|v| duration(v as i64)).unwrap_or_else(|| "—".into()),
                    &format!("{:.2} lots traded", s.total_volume),
                    ACCENT_2,
                    TEXT,
                );
            });
        });
        ui.add_space(gap);

        // ---------- calendar + breakdown ----------
        let cal_w = ((avail - gap) * 0.465).floor().max(320.0);
        let brk_w = avail - gap - cal_w;
        let map = app.calendar_map();
        let today_str = metrics::local_date_str(metrics::now_ms(), tz);
        let mut nav_delta: i32 = 0;

        let month_prefix = format!("{:04}-{:02}-", app.cal_year, app.cal_month);
        let (mut m_pnl, mut m_up, mut m_down, mut m_trades) = (0.0f64, 0i64, 0i64, 0i64);
        for c in &app.calendar {
            if c.date.starts_with(&month_prefix) {
                m_pnl += c.pnl;
                m_trades += c.trades;
                if c.pnl > 0.0 {
                    m_up += 1;
                } else if c.pnl < 0.0 {
                    m_down += 1;
                }
            }
        }

        const ROW_A_H: f32 = 432.0;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.horizontal_top(|ui| {
                card_col_h(ui, cal_w, ROW_A_H, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.horizontal(|ui| {
                        section_title(ui, "P&L calendar");
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if chevron_button(ui, false).clicked() {
                                nav_delta = 1;
                            }
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(format!("{} {}", month_name(app.cal_month), app.cal_year))
                                    .font(font_medium(12.8))
                                    .color(TEXT),
                            );
                            ui.add_space(2.0);
                            if chevron_button(ui, true).clicked() {
                                nav_delta = -1;
                            }
                        });
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(
                            RichText::new(money_signed(m_pnl, &cur))
                                .font(font_mono(11.2))
                                .color(pnl_color(m_pnl)),
                        );
                        ui.label(
                            RichText::new(format!(
                                "in {}  ·  {} up / {} down  ·  {} trades",
                                month_name(app.cal_month).to_lowercase(),
                                m_up,
                                m_down,
                                m_trades
                            ))
                            .font(font_regular(11.0))
                            .color(MUTED),
                        );
                    });
                    charts::calendar_grid(
                        ui,
                        app.cal_year,
                        app.cal_month,
                        &map,
                        &cur,
                        &today_str,
                    );
                });
                card_col_h(ui, brk_w, ROW_A_H, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.horizontal(|ui| {
                        section_title(ui, "Breakdown");
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new("net P&L by dimension")
                                    .font(font_regular(11.0))
                                    .color(FAINT),
                            );
                        });
                    });
                    let mut new_dim: Option<Dim> = None;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                        for d in Dim::ALL {
                            if chip(ui, short_dim(d), app.dash_dim == d, ACCENT).clicked() {
                                new_dim = Some(d);
                            }
                        }
                    });
                    if let Some(d) = new_dim {
                        app.dash_dim = d;
                    }
                    ui.add_space(2.0);
                    let rows = breakdown(&app.filtered, app.dash_dim, tz);
                    let max_rows = (((ui.available_height() + 3.0) / 29.0).floor() as usize).clamp(5, 12);
                    charts::breakdown_bars(ui, &rows, max_rows, &cur);
                });
            });
        });

        if nav_delta != 0 {
            if nav_delta > 0 {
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

        ui.add_space(gap);

        // ---------- performance + daily P&L ----------
        let from_ms = app.period.from_ms(metrics::now_ms(), tz);
        let start_date = from_ms
            .map(|ms| metrics::local_date_str(ms, tz))
            .unwrap_or_else(|| "0000-00-00".to_string());
        let mut days: Vec<CalendarDay> = app
            .calendar
            .iter()
            .filter(|c| c.trades > 0 && c.date >= start_date)
            .cloned()
            .collect();
        days.sort_by(|a, b| a.date.cmp(&b.date));
        let perf_w = ((avail - gap) * 0.40).floor().max(320.0);
        let daily_w = avail - gap - perf_w;
        let row_h = 344.0;

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.horizontal_top(|ui| {
                card_col_h(ui, perf_w, row_h, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    section_title(ui, "Performance");
                    ui.label(
                        RichText::new("Day-level consistency over the selected period")
                            .font(font_regular(11.0))
                            .color(FAINT),
                    );
                    ui.add_space(2.0);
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
                            &money_signed(d.pnl, &cur),
                            GREEN,
                        ),
                        None => stat_line(ui, "Best day", "—", MUTED),
                    }
                    match &s.worst_day {
                        Some(d) => stat_line(
                            ui,
                            &format!("Worst day ({})", short_date(&d.date)),
                            &money_signed(d.pnl, &cur),
                            RED,
                        ),
                        None => stat_line(ui, "Worst day", "—", MUTED),
                    }
                    stat_line(
                        ui,
                        "Avg win / avg loss",
                        &match (s.avg_win, s.avg_loss) {
                            (Some(w), Some(l)) => format!("{} / {}", money(w, &cur), money(l, &cur)),
                            _ => "—".into(),
                        },
                        TEXT,
                    );
                    stat_line(
                        ui,
                        "Avg hold time",
                        &s.avg_hold_secs.map(|v| duration(v as i64)).unwrap_or_else(|| "—".into()),
                        TEXT,
                    );
                    stat_line(
                        ui,
                        "Costs (commission + swap)",
                        &money_signed(s.total_commission + s.total_swap, &cur),
                        MUTED,
                    );
                    stat_line(ui, "Volume traded", &format!("{:.2} lots", s.total_volume), TEXT);
                });
                card_col_h(ui, daily_w, row_h, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.horizontal(|ui| {
                        section_title(ui, "Daily P&L");
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = if days.len() == 1 {
                                "1 trading day".to_string()
                            } else {
                                format!("{} trading days", days.len())
                            };
                            ui.label(RichText::new(label).font(font_regular(11.0)).color(FAINT));
                        });
                    });
                    charts::daily_pnl_bars(ui, &days, &cur);
                    ui.add_space(2.0);
                    hline(ui);
                    ui.add_space(6.0);
                    streak_strip(ui, &s);
                });
            });
        });

        ui.add_space(gap);

        // ---------- recent trades ----------
        let mut recent: Vec<Trade> = app.filtered.clone();
        recent.sort_by_key(|t| std::cmp::Reverse(t.close_time));
        recent.truncate(8);
        let mut go_trades = false;
        let mut open_trade: Option<i64> = None;

        card_col(ui, avail, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    section_title(ui, "Recent trades");
                    ui.label(
                        RichText::new(format!(
                            "Latest {} closed trades in this period",
                            recent.len()
                        ))
                        .font(font_regular(11.0))
                        .color(FAINT),
                    );
                });
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if soft_button(ui, "View all", ACCENT).clicked() {
                        go_trades = true;
                    }
                });
            });
            ui.add_space(2.0);
            if recent.is_empty() {
                ui.add_space(14.0);
                ui.label(
                    RichText::new("No closed trades in this period")
                        .font(font_regular(12.5))
                        .color(MUTED),
                );
                ui.add_space(14.0);
            } else {
                for t in &recent {
                    if recent_row(ui, t, tz, &cur).clicked() {
                        open_trade = Some(t.id);
                    }
                }
            }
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
            font_regular(10.5),
            FAINT,
        );

        if go_trades {
            app.page = Page::Trades;
        }
        if let Some(id) = open_trade {
            app.page = Page::Trades;
            app.select_trade(id);
        }
    });
}

// ---------- hero ----------

fn hero_card(
    ui: &mut Ui,
    s: &Summary,
    equity: &[EquityPoint],
    initial_balance: f64,
    tz: i32,
    cur: &str,
    period: Period,
) {
    let outer_w = ui.available_width();
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(18))
        .inner_margin(egui::Margin::same(20))
        .shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 28,
            spread: 0,
            color: Color32::from_rgba_premultiplied(0, 0, 0, 64),
        })
        .show(ui, |ui| {
            let inner_w = (outer_w - 40.0).max(100.0);
            ui.set_width(inner_w);
            let head_h = 74.0;
            let chart_h = 214.0;
            let card_inner = egui::Rect::from_min_size(ui.cursor().min, vec2(inner_w, head_h + 6.0 + chart_h));
            // soft blue haze for the hero surface
            let glow_clip = card_inner.expand(18.0).intersect(ui.clip_rect());
            card_glow(&ui.painter().with_clip_rect(glow_clip), card_inner);

            let (hrect, _) = ui.allocate_exact_size(vec2(inner_w, head_h), Sense::hover());
            let p = ui.painter_at(hrect);
            let pnl_col = pnl_color(s.net_pnl);

            // ----- left: net P&L -----
            let lx = hrect.left() + 2.0;
            p.text(
                pos2(lx, hrect.top() + 6.0),
                Align2::LEFT_CENTER,
                format!("NET P&L  ·  {}", period_title(period)),
                font_medium(9.6),
                MUTED,
            );
            let big = money_signed(s.net_pnl, cur);
            let big_galley = p.layout_no_wrap(big.clone(), font_bold(35.0), pnl_col);
            let big_w = big_galley.size().x;
            p.galley(pos2(lx, hrect.top() + 35.0 - big_galley.size().y / 2.0), big_galley, pnl_col);
            if let Some(rp) = s.return_pct {
                let txt = format!("{:+.2}%", rp * 100.0);
                pill_at(
                    &p,
                    pos2(lx + big_w + 12.0, hrect.top() + 35.0 - 12.0),
                    &txt,
                    pnl_col,
                    with_alpha(pnl_col, 30),
                    font_medium(11.5),
                    10.0,
                    24.0,
                );
            }
            let costs = s.total_commission + s.total_swap;
            paint_inline(
                &p,
                lx,
                hrect.top() + 62.0,
                &[
                    ("Ending balance ", font_regular(11.2), MUTED),
                    (&money(s.ending_balance, cur), font_mono(11.5), TEXT),
                    ("   ·   ", font_regular(11.0), FAINT),
                    (&format!("{} trades", s.total_trades), font_regular(11.2), MUTED),
                    ("   ·   ", font_regular(11.0), FAINT),
                    ("costs ", font_regular(11.2), MUTED),
                    (&money_signed(costs, cur), font_mono(11.2), MUTED),
                ],
            );

            // ----- right: inline mini stats -----
            let compact = inner_w < 860.0;
            let col_w = if compact { 86.0 } else { 102.0 };
            let stats: [(&str, String, Color32, String); 4] = [
                (
                    "WIN RATE",
                    s.win_rate.map(pct).unwrap_or_else(|| "—".into()),
                    TEXT,
                    format!("{}W · {}L", s.wins, s.losses),
                ),
                (
                    "PROFIT FACTOR",
                    s.profit_factor.map(|v| format!("{:.2}", v)).unwrap_or_else(|| "—".into()),
                    match s.profit_factor {
                        Some(v) if v >= 1.0 => GREEN,
                        Some(_) => RED,
                        None => MUTED,
                    },
                    "gross win ÷ loss".into(),
                ),
                (
                    "EXPECTANCY",
                    s.expectancy.map(|v| money_signed(v, cur)).unwrap_or_else(|| "—".into()),
                    pnl_color(s.expectancy.unwrap_or(0.0)),
                    "per trade".into(),
                ),
                (
                    "MAX DRAWDOWN",
                    money_signed(-s.max_dd, cur),
                    if s.max_dd > 0.0 { RED } else { MUTED },
                    match s.max_dd_pct {
                        Some(v) => format!("{} of peak", pct(v)),
                        None => "no drawdown".into(),
                    },
                ),
            ];
            let right = hrect.right() - 3.0;
            for (i, (label, value, col, sub)) in stats.iter().enumerate() {
                let x1 = right - (i as f32) * col_w;
                let x0 = x1 - col_w;
                if i > 0 {
                    p.line_segment(
                        [pos2(x1 + 2.0, hrect.top() + 10.0), pos2(x1 + 2.0, hrect.top() + 62.0)],
                        Stroke::new(1.0, with_alpha(BORDER, 200)),
                    );
                }
                p.text(pos2(x0 + 10.0, hrect.top() + 9.0), Align2::LEFT_CENTER, *label, font_medium(8.8), FAINT);
                let fsize = fit_size(&p, value, font_mono, col_w - 16.0, 14.2, 10.5);
                p.text(
                    pos2(x0 + 10.0, hrect.top() + 32.0),
                    Align2::LEFT_CENTER,
                    value,
                    font_mono(fsize),
                    *col,
                );
                if !compact {
                    let sub_txt = fit_text(&p, sub, font_regular(10.0), col_w - 14.0);
                    p.text(
                        pos2(x0 + 10.0, hrect.top() + 52.0),
                        Align2::LEFT_CENTER,
                        sub_txt,
                        font_regular(10.0),
                        FAINT,
                    );
                }
            }

            ui.add_space(6.0);
            charts::equity_curve(ui, equity, initial_balance, tz, cur);
        });
}

// ---------- KPI tiles ----------

fn kpi_tile(
    ui: &mut Ui,
    w: f32,
    h: f32,
    label: &str,
    value: &str,
    sub: &str,
    dot: Color32,
    value_color: Color32,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter_at(rect);
    let r = CornerRadius::same(14);
    p.rect_filled(rect, r, SURFACE);
    p.rect_stroke(rect, r, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    p.line_segment(
        [rect.left_top() + vec2(14.0, 0.5), rect.right_top() + vec2(-14.0, 0.5)],
        Stroke::new(1.0, with_alpha(BORDER_HI, 160)),
    );
    p.circle_filled(pos2(rect.left() + 18.0, rect.top() + 20.0), 2.6, dot);
    p.text(
        pos2(rect.left() + 27.0, rect.top() + 20.0),
        Align2::LEFT_CENTER,
        label,
        font_medium(9.2),
        FAINT,
    );
    let fsize = fit_size(&p, value, font_mono, w - 30.0, 20.0, 12.5);
    p.text(
        pos2(rect.left() + 16.0, rect.top() + 46.0),
        Align2::LEFT_CENTER,
        value,
        font_mono(fsize),
        value_color,
    );
    let subtxt = fit_text(&p, sub, font_regular(10.6), w - 30.0);
    p.text(
        pos2(rect.left() + 16.0, rect.top() + 70.0),
        Align2::LEFT_CENTER,
        subtxt,
        font_regular(10.6),
        FAINT,
    );
}

// ---------- streaks strip ----------

fn streak_strip(ui: &mut Ui, s: &Summary) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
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
                [pos2(x - 6.0, rect.top() + 8.0), pos2(x - 6.0, rect.bottom() - 6.0)],
                Stroke::new(1.0, with_alpha(BORDER, 160)),
            );
        }
        let tx = x + if i == 0 { 2.0 } else { 8.0 };
        p.text(pos2(tx, rect.top() + 11.0), Align2::LEFT_CENTER, *label, font_medium(8.6), FAINT);
        p.text(pos2(tx, rect.top() + 32.0), Align2::LEFT_CENTER, value, font_mono(12.2), *col);
    }
}

// ---------- recent trades ----------

fn recent_row(ui: &mut Ui, t: &Trade, tz: i32, cur: &str) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("row-hov"), resp.hovered(), 0.12);
    let p = ui.painter_at(rect);
    if hover > 0.01 {
        p.rect_filled(rect, CornerRadius::same(8), blend(SURFACE, SURFACE_2, hover));
    }
    let cy = rect.center().y;

    let mut x = rect.left() + 10.0;
    p.text(
        pos2(x, cy),
        Align2::LEFT_CENTER,
        dt_short(t.close_time, tz),
        font_mono(10.8),
        MUTED,
    );
    x += 108.0;
    p.text(pos2(x, cy), Align2::LEFT_CENTER, &t.symbol, font_medium(12.5), TEXT);
    x += 76.0;
    let sc = side_color(t.side);
    badge(&p, pos2(x, cy - 9.5), t.side.label(), sc, with_alpha(sc, 24));

    let pnl_txt = money_signed(t.pnl, cur);
    let pnl_galley = p.layout_no_wrap(pnl_txt.clone(), font_mono(12.2), pnl_color(t.pnl));
    let pnl_w = pnl_galley.size().x;
    p.galley(pos2(rect.right() - 10.0 - pnl_w, cy - pnl_galley.size().y / 2.0), pnl_galley, pnl_color(t.pnl));
    let right_block = pnl_w + 110.0;
    let rtxt = t.r_multiple.map(r_mult).unwrap_or_else(|| "—".into());
    p.text(
        pos2(rect.right() - right_block + 20.0, cy),
        Align2::RIGHT_CENTER,
        rtxt,
        font_mono(11.2),
        pnl_color(t.r_multiple.unwrap_or(0.0)),
    );

    let setup_x = x + 60.0;
    let setup_w = (rect.right() - right_block - 6.0) - setup_x;
    if setup_w > 24.0 {
        let txt = fit_text(&p, t.setup.as_deref().unwrap_or("—"), font_regular(11.6), setup_w);
        p.text(pos2(setup_x, cy), Align2::LEFT_CENTER, txt, font_regular(11.6), MUTED);
    }
    p.line_segment(
        [pos2(rect.left() + 6.0, rect.bottom()), pos2(rect.right() - 6.0, rect.bottom())],
        Stroke::new(1.0, with_alpha(BORDER, 60)),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
