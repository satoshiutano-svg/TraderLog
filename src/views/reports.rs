//! Reports: pinned header (period + CSV export), section tabs, summary strip,
//! full breakdown tables/charts, R distribution and risk stats.

use crate::app::{App, Page};
use crate::charts;
use crate::insights::{Insight, InsightBody, InsightKind, InsightTone};
use crate::metrics::{breakdown, r_histogram};
use crate::model::{BreakdownRow, Dim, Period, Summary};
use crate::theme;
use crate::theme::*;
use chrono::NaiveDate;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Layout, RichText, Sense, Stroke, StrokeKind, Ui,
};

const GAP: f32 = SP12;
const NARROW_BREAK: f32 = 760.0;
const ROW_H: f32 = 32.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Overview,
    Breakdowns,
    Risk,
    Insights,
}

impl Tab {
    fn from_idx(i: usize) -> Self {
        match i {
            1 => Tab::Breakdowns,
            2 => Tab::Risk,
            3 => Tab::Insights,
            _ => Tab::Overview,
        }
    }
}

fn tab_id() -> egui::Id {
    egui::Id::unique("reports_tab")
}

fn tab_from_env() -> Option<Tab> {
    let raw = crate::qa::var("TRADERLOG_REPORT_TAB")?;
    Some(match raw.trim().to_ascii_lowercase().as_str() {
        "breakdowns" | "1" => Tab::Breakdowns,
        "risk" | "2" => Tab::Risk,
        "insights" | "3" => Tab::Insights,
        _ => Tab::Overview,
    })
}

fn active_tab(ui: &Ui) -> Tab {
    ui.ctx()
        .data(|d| d.get_temp::<u8>(tab_id()))
        .map(|v| Tab::from_idx(v as usize))
        .or_else(tab_from_env)
        .unwrap_or(Tab::Overview)
}

fn short_date(iso: &str) -> String {
    NaiveDate::parse_from_str(iso, "%Y-%m-%d")
        .map(|d| d.format("%d %b").to_string())
        .unwrap_or_else(|_| iso.to_string())
}

/// Two equal-width cards when there is room, stacked otherwise. The closure gets the card width.
fn paired(
    ui: &mut Ui,
    avail: f32,
    gap: f32,
    left: impl FnOnce(&mut Ui, f32),
    right: impl FnOnce(&mut Ui, f32),
) {
    if avail >= NARROW_BREAK {
        let w = ((avail - gap) / 2.0).floor();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.horizontal_top(|ui| {
                left(ui, w);
                right(ui, w);
            });
        });
    } else {
        left(ui, avail);
        ui.add_space(gap);
        right(ui, avail);
    }
}

/// Stat rows laid out in `cols` columns (row-major); stacks to one column when `cols == 1`.
fn stat_grid(ui: &mut Ui, items: &[(&str, String, Color32)], cols: usize) {
    if items.is_empty() {
        return;
    }
    let cols = cols.max(1);
    let gap = SP24;
    let col_w = (((ui.available_width() - gap * (cols - 1) as f32) / cols as f32).floor()).max(120.0);
    let rows = (items.len() + cols - 1) / cols;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for c in 0..cols {
            ui.allocate_ui_with_layout(
                vec2(col_w, rows as f32 * 28.0),
                Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_width(col_w);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for r in 0..rows {
                        if let Some((label, value, color)) = items.get(r * cols + c) {
                            stat_line(ui, label, value, *color);
                        }
                    }
                },
            );
        }
    });
}

fn summary_strip(ui: &mut Ui, s: &Summary, cur: &str) {
    let outer_w = ui.available_width();
    card_frame().show(ui, |ui| {
        let inner_w = (outer_w - PAD * 2.0).max(100.0);
        ui.set_width(inner_w);

        let pf_color = match s.profit_factor {
            Some(v) if v >= 1.0 => blend(TEXT, GREEN, 0.65),
            Some(_) => blend(TEXT, RED, 0.65),
            None => MUTED,
        };
        let items: [(&str, String, Color32, String, &str); 6] = [
            (
                "NET P&L",
                money_signed(s.net_pnl, cur),
                pnl_color(s.net_pnl),
                match s.return_pct {
                    Some(v) => format!("{:+.2}% return", v * 100.0),
                    None => "no trades".into(),
                },
                "Net profit after commission, swap and fees. Return is measured against the starting balance.",
            ),
            (
                "WIN RATE",
                s.win_rate.map(pct).unwrap_or_else(|| "—".into()),
                TEXT,
                format!("{}W / {}L / {}BE", s.wins, s.losses, s.breakeven),
                "Wins divided by wins plus losses. Breakeven trades are excluded.",
            ),
            (
                "PROFIT FACTOR",
                s.profit_factor.map(|v| format!("{:.2}", v)).unwrap_or_else(|| "—".into()),
                pf_color,
                "gross win / loss".into(),
                "Gross profit divided by gross loss. Above 1.00 means the strategy is net positive.",
            ),
            (
                "EXPECTANCY",
                s.expectancy.map(|v| money_signed(v, cur)).unwrap_or_else(|| "—".into()),
                pnl_color(s.expectancy.unwrap_or(0.0)),
                "per trade".into(),
                "Average net P&L per closed trade.",
            ),
            (
                "AVG R",
                s.avg_r.map(r_mult).unwrap_or_else(|| "—".into()),
                pnl_color(s.avg_r.unwrap_or(0.0)),
                "per trade".into(),
                "Average R multiple across trades that have a stop loss.",
            ),
            (
                "MAX DRAWDOWN",
                money_signed(-s.max_dd, cur),
                if s.max_dd > 0.0001 { RED } else { MUTED },
                match s.max_dd_pct {
                    Some(v) => format!("{} of peak", pct(v)),
                    None => "no drawdown".into(),
                },
                "Largest peak-to-trough drop of the equity curve.",
            ),
        ];

        let cols: usize = if inner_w >= 860.0 { 6 } else { 3 };
        let rows = (items.len() + cols - 1) / cols;
        let cell_h = 66.0;
        let (rect, _) = ui.allocate_exact_size(vec2(inner_w, cell_h * rows as f32), Sense::hover());
        let p = ui.painter_at(rect);
        let col_w = rect.width() / cols as f32;

        for (i, (label, value, col, sub, tip)) in items.iter().enumerate() {
            let r = i / cols;
            let c = i % cols;
            let x0 = rect.left() + col_w * c as f32;
            let y0 = rect.top() + cell_h * r as f32;
            let cell_rect = egui::Rect::from_min_size(pos2(x0, y0), vec2(col_w, cell_h));
            let resp = ui
                .interact(cell_rect, ui.scope_id().with(("rep-stat", i)), Sense::hover())
                .on_hover_cursor(egui::CursorIcon::Help)
                .on_hover_ui(|ui| {
                    ui.set_max_width(240.0);
                    ui.label(RichText::new(*label).font(font_medium(11.5)).color(TEXT));
                    ui.label(RichText::new(*tip).font(font_regular(11.5)).color(MUTED));
                });
            let _ = resp;
            if c > 0 {
                p.line_segment(
                    [
                        pos2(x0, y0 + 10.0),
                        pos2(x0, y0 + cell_h - 10.0),
                    ],
                    Stroke::new(1.0, BORDER),
                );
            }
            if r > 0 && c == 0 {
                p.line_segment(
                    [pos2(rect.left(), y0), pos2(rect.right(), y0)],
                    Stroke::new(1.0, with_alpha(BORDER, 140)),
                );
            }

            let tx = x0 + if c == 0 { 2.0 } else { 16.0 };
            let max_w = (col_w - (if c == 0 { 2.0 } else { 16.0 }) - 12.0).max(24.0);
            let label_txt = fit_text(&p, &tracked(label), font_medium(11.0), max_w);
            p.text(
                pos2(tx, y0 + 13.0),
                Align2::LEFT_CENTER,
                &label_txt,
                font_medium(11.0),
                FAINT,
            );
            let fsize = fit_size(&p, value, font_mono, max_w, 20.0, 13.0);
            p.text(
                pos2(tx, y0 + 36.0),
                Align2::LEFT_CENTER,
                value,
                font_mono(fsize),
                *col,
            );
            let sub_txt = fit_text(&p, sub, font_regular(11.0), max_w);
            p.text(
                pos2(tx, y0 + 56.0),
                Align2::LEFT_CENTER,
                &sub_txt,
                font_regular(11.0),
                FAINT,
            );
        }
    });
}

fn chart_empty(ui: &mut Ui, height: f32, msg: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        msg,
        font_regular(12.0),
        MUTED,
    );
}

fn empty_period_card(app: &mut App, ui: &mut Ui) {
    let outer_w = ui.available_width();
    let has_any_trades = !app.trades.is_empty();
    let period = app.period;
    let mut go_accounts = false;
    let mut show_all = false;

    card_frame().show(ui, |ui| {
        ui.set_width((outer_w - PAD * 2.0).max(100.0));
        ui.horizontal(|ui| {
            let (icon_rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            let p = ui.painter_at(icon_rect);
            p.rect_filled(icon_rect, CornerRadius::same(R_CTRL), SURFACE_2);
            p.rect_stroke(
                icon_rect,
                CornerRadius::same(R_CTRL),
                Stroke::new(1.0, BORDER),
                StrokeKind::Inside,
            );
            icon(&p, icon_rect.center(), Icon::Reports, MUTED);

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let (title, body) = if has_any_trades {
                    (
                        "No closed trades in this period",
                        "Pick a longer range to see your reports.",
                    )
                } else {
                    (
                        "No trades yet",
                        "Import a statement or sync an account to see reports.",
                    )
                };
                ui.label(RichText::new(title).font(font_medium(13.0)).color(TEXT));
                ui.label(RichText::new(body).font(font_regular(12.0)).color(MUTED));
            });

            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if has_any_trades {
                    if period != Period::All && soft_button(ui, "All time", ACCENT).clicked() {
                        show_all = true;
                    }
                } else if soft_button(ui, "Go to Accounts", ACCENT).clicked() {
                    go_accounts = true;
                }
            });
        });
    });

    if go_accounts {
        app.page = Page::Sync;
    }
    if show_all {
        app.period = Period::All;
        app.dirty = true;
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    // ---------- pinned header: title, helper line, period range, secondary export ----------
    theme::page_header(
        ui,
        "Analytics",
        "Reports",
        "Edge and risk by symbol, setup and session.",
        |ui| {
            ui.spacing_mut().item_spacing.x = SP8;
            if soft_button(ui, "Export CSV", MUTED)
                .on_hover_text("Save all closed trades as a CSV file")
                .clicked()
            {
                app.export_csv();
                let status = app.settings_status.clone();
                if status.starts_with("Export failed") {
                    app.toast_error(status);
                } else {
                    app.toast(status);
                }
            }
            let items: Vec<(&str, bool)> =
                Period::ALL.iter().map(|p| (p.label(), app.period == *p)).collect();
            if let Some(i) = segmented(ui, &items) {
                app.period = Period::ALL[i];
                app.dirty = true;
            }
        },
    );

    ui.add_space(SP12);

    // ---------- pinned section tabs ----------
    let tab = active_tab(ui);
    let total = app.filtered.len();
    ui.horizontal(|ui| {
        let tab_items = [
            ("Overview", tab == Tab::Overview),
            ("Breakdowns", tab == Tab::Breakdowns),
            ("Risk", tab == Tab::Risk),
            ("Insights", tab == Tab::Insights),
        ];
        if let Some(i) = segmented(ui, &tab_items) {
            ui.ctx().data_mut(|d| d.insert_temp(tab_id(), i as u8));
        }
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            let meta = format!(
                "{} · {} {}",
                app.period.title(),
                total,
                if total == 1 { "trade" } else { "trades" }
            );
            ui.label(RichText::new(meta).font(font_medium(11.0)).color(FAINT));
        });
    });

    ui.add_space(SP8);
    hline(ui);
    ui.add_space(SP12);

    // ---------- scrollable report body ----------
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("reports_scroll")
        .auto_shrink([false, false]);
    if let Some(v) = crate::qa::var("TRADERLOG_SCROLL") {
        if let Ok(off) = v.trim().parse::<f32>() {
            scroll = scroll.vertical_scroll_offset(off);
        }
    }

    scroll.show(ui, |ui| {
        if app.filtered.is_empty() {
            empty_period_card(app, ui);
            ui.add_space(GAP);
            return;
        }
        let cur = app.currency.clone();
        let avail = ui.available_width();
        match tab {
            Tab::Overview => overview_tab(ui, app, &cur, avail),
            Tab::Breakdowns => breakdowns_tab(ui, app, &cur, avail),
            Tab::Risk => risk_tab(ui, app, &cur, avail),
            Tab::Insights => insights_tab(ui, app, &cur, avail),
        }
        ui.add_space(GAP);
    });
}

// ---------- Overview ----------

fn overview_tab(ui: &mut Ui, app: &App, cur: &str, avail: f32) {
    let s = &app.summary;
    let tz = app.tz_offset_mins;
    summary_strip(ui, s, cur);
    ui.add_space(GAP);

    let syms = breakdown(&app.filtered, Dim::Symbol, tz);
    let setups = breakdown(&app.filtered, Dim::Setup, tz);
    // Share one row count so both cards stay level without padding empty rows.
    let slots = syms.len().max(setups.len()).clamp(1, 5);

    paired(
        ui,
        avail,
        GAP,
        |ui, w| {
            card_col(ui, w, |ui| {
                section_title(ui, "Top symbols");
                helper_text(ui, "Net P&L by symbol");
                ui.add_space(SP8);
                charts::breakdown_bars(ui, &syms, 5, slots, cur);
            });
        },
        |ui, w| {
            card_col(ui, w, |ui| {
                section_title(ui, "Top setups");
                helper_text(ui, "Net P&L by setup");
                ui.add_space(SP8);
                charts::breakdown_bars(ui, &setups, 5, slots, cur);
            });
        },
    );
    ui.add_space(GAP);

    let streak_text = if s.current_streak > 0 {
        format!("{} wins", s.current_streak)
    } else if s.current_streak < 0 {
        format!("{} losses", -s.current_streak)
    } else {
        "—".into()
    };
    let streak_col = if s.current_streak > 0 {
        GREEN
    } else if s.current_streak < 0 {
        RED
    } else {
        MUTED
    };
    let best_day = s
        .best_day
        .as_ref()
        .map(|d| (format!("{} · {}", short_date(&d.date), money_signed(d.pnl, cur)), pnl_color(d.pnl)))
        .unwrap_or_else(|| ("—".into(), MUTED));
    let worst_day = s
        .worst_day
        .as_ref()
        .map(|d| (format!("{} · {}", short_date(&d.date), money_signed(d.pnl, cur)), pnl_color(d.pnl)))
        .unwrap_or_else(|| ("—".into(), MUTED));

    let items: Vec<(&str, String, Color32)> = vec![
        ("Trading days", format!("{} ({} win / {} loss)", s.trading_days, s.winning_days, s.losing_days), TEXT),
        ("Avg hold time", s.avg_hold_secs.map(|v| duration(v as i64)).unwrap_or_else(|| "—".into()), TEXT),
        ("Day win rate", s.day_win_rate.map(pct).unwrap_or_else(|| "—".into()), TEXT),
        ("Current streak", streak_text, streak_col),
        ("Best day", best_day.0, best_day.1),
        ("Worst day", worst_day.0, worst_day.1),
        ("Costs (commission + swap)", money_signed(s.total_commission + s.total_swap, cur), MUTED),
        ("Total volume", format!("{:.2} lots", s.total_volume), MUTED),
    ];

    card_col(ui, avail, |ui| {
        section_title(ui, "At a glance");
        ui.add_space(SP12);
        let inner_w = ui.available_width();
        let cols = if inner_w >= 560.0 { 2 } else { 1 };
        stat_grid(ui, &items, cols);
    });
}

// ---------- Breakdowns ----------

struct TableSpec<'a> {
    title: &'a str,
    rows: &'a [BreakdownRow],
    empty: &'a str,
}

fn table_card(ui: &mut Ui, w: f32, spec: &TableSpec, reserved: usize, cur: &str) {
    card_col(ui, w, |ui| {
        section_title(ui, spec.title);
        ui.add_space(SP8);
        let tw = ui.available_width();
        breakdown_table(ui, spec.rows, cur, reserved, tw, spec.empty);
    });
}

fn table_row(
    ui: &mut Ui,
    avail: f32,
    gap: f32,
    left: TableSpec,
    right: TableSpec,
    cur: &str,
) {
    let max_len = left.rows.len().max(right.rows.len());
    if avail >= NARROW_BREAK {
        let w = ((avail - gap) / 2.0).floor();
        let reserved = max_len.max(4);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.horizontal_top(|ui| {
                table_card(ui, w, &left, reserved, cur);
                table_card(ui, w, &right, reserved, cur);
            });
        });
    } else {
        let l_reserved = left.rows.len().max(2);
        let r_reserved = right.rows.len().max(2);
        table_card(ui, avail, &left, l_reserved, cur);
        ui.add_space(gap);
        table_card(ui, avail, &right, r_reserved, cur);
    }
}

fn breakdowns_tab(ui: &mut Ui, app: &App, cur: &str, avail: f32) {
    let tz = app.tz_offset_mins;
    let sym = breakdown(&app.filtered, Dim::Symbol, tz);
    let setup = breakdown(&app.filtered, Dim::Setup, tz);
    let session = breakdown(&app.filtered, Dim::Session, tz);
    let weekday = breakdown(&app.filtered, Dim::Weekday, tz);
    let mut hour = breakdown(&app.filtered, Dim::Hour, tz);
    hour.sort_by(|a, b| a.key.cmp(&b.key));
    let hold = breakdown(&app.filtered, Dim::Duration, tz);
    let side = breakdown(&app.filtered, Dim::Side, tz);
    let tag = breakdown(&app.filtered, Dim::Tag, tz);

    // Charts: symbol and setup P&L bars.
    paired(
        ui,
        avail,
        GAP,
        |ui, w| {
            card_col(ui, w, |ui| {
                section_title(ui, "Net P&L by symbol");
                helper_text(ui, "Best and worst symbols in this period");
                ui.add_space(SP8);
                charts::breakdown_bars(ui, &sym, 6, 1, cur);
            });
        },
        |ui, w| {
            card_col(ui, w, |ui| {
                section_title(ui, "Net P&L by setup");
                helper_text(ui, "Best and worst setups in this period");
                ui.add_space(SP8);
                charts::breakdown_bars(ui, &setup, 6, 1, cur);
            });
        },
    );
    ui.add_space(GAP);

    // Tables for every dimension (same coverage as before).
    table_row(
        ui,
        avail,
        GAP,
        TableSpec { title: "By symbol", rows: &sym, empty: "No trades in this period" },
        TableSpec { title: "By setup", rows: &setup, empty: "No trades in this period" },
        cur,
    );
    ui.add_space(GAP);
    table_row(
        ui,
        avail,
        GAP,
        TableSpec { title: "By session (UTC entry hour)", rows: &session, empty: "No trades in this period" },
        TableSpec { title: "By weekday (local close)", rows: &weekday, empty: "No trades in this period" },
        cur,
    );
    ui.add_space(GAP);
    table_row(
        ui,
        avail,
        GAP,
        TableSpec { title: "By entry hour (local)", rows: &hour, empty: "No trades in this period" },
        TableSpec { title: "By hold time", rows: &hold, empty: "No trades in this period" },
        cur,
    );
    ui.add_space(GAP);
    table_row(
        ui,
        avail,
        GAP,
        TableSpec { title: "Long vs short", rows: &side, empty: "No trades in this period" },
        TableSpec { title: "By tag", rows: &tag, empty: "No tagged trades in this period" },
        cur,
    );
}

fn breakdown_table(
    ui: &mut Ui,
    rows: &[BreakdownRow],
    cur: &str,
    reserved: usize,
    table_w: f32,
    empty_msg: &str,
) {
    let total_rows = reserved.max(rows.len()).max(1);
    let (rect, resp) = ui.allocate_exact_size(
        vec2(table_w, ROW_H * (total_rows as f32 + 1.0)),
        Sense::hover(),
    );
    let p = ui.painter_at(rect);
    let hdr = font_medium(11.0);

    // Column widths from the right: net P&L, avg R, PF, win%, trades.
    let widths = [86.0f32, 46.0, 40.0, 42.0, 30.0];
    let mut y = rect.top();
    let hy = y + ROW_H / 2.0;
    p.text(
        pos2(rect.left() + 9.0, hy),
        Align2::LEFT_CENTER,
        tracked("GROUP"),
        hdr.clone(),
        FAINT,
    );
    let mut xr = rect.right();
    for (title, w) in [
        ("NET P&L", widths[0]),
        ("AVG R", widths[1]),
        ("PF", widths[2]),
        ("WIN%", widths[3]),
        ("N", widths[4]),
    ] {
        p.text(pos2(xr - 4.0, hy), Align2::RIGHT_CENTER, tracked(title), hdr.clone(), FAINT);
        xr -= w;
    }
    p.line_segment(
        [pos2(rect.left(), y + ROW_H), pos2(rect.right(), y + ROW_H)],
        Stroke::new(1.0, BORDER),
    );
    y += ROW_H;

    if rows.is_empty() {
        let cy = y + (rect.bottom() - y) / 2.0;
        p.text(
            pos2(rect.center().x, cy),
            Align2::CENTER_CENTER,
            empty_msg,
            font_regular(12.0),
            MUTED,
        );
        return;
    }

    let hovered = resp.hover_pos().and_then(|m| {
        if m.x < rect.left() || m.x > rect.right() || m.y < y || m.y > y + rows.len() as f32 * ROW_H {
            return None;
        }
        let i = ((m.y - y) / ROW_H).floor() as usize;
        if i < rows.len() { Some(i) } else { None }
    });

    let key_w = (rect.width() - widths.iter().sum::<f32>() - 16.0).max(48.0);
    let max_abs = rows
        .iter()
        .map(|r| r.net_pnl.abs())
        .fold(0.0f64, f64::max)
        .max(1e-9);
    let bar_radius = CornerRadius::same(4);

    for (row_i, r) in rows.iter().enumerate() {
        let cy = y + ROW_H / 2.0;
        if hovered == Some(row_i) {
            let hr = egui::Rect::from_min_max(
                pos2(rect.left() + 1.0, y + 1.0),
                pos2(rect.right() - 1.0, y + ROW_H - 1.0),
            );
            p.rect_filled(hr, CornerRadius::same(R_CTRL), blend(SURFACE, SURFACE_2, 0.8));
        }
        if row_i > 0 {
            let sep = if hovered == Some(row_i) || hovered == Some(row_i - 1) {
                with_alpha(BORDER, 50)
            } else {
                with_alpha(BORDER, 110)
            };
            p.line_segment(
                [pos2(rect.left(), y), pos2(rect.right(), y)],
                Stroke::new(1.0, sep),
            );
        }

        // In-cell magnitude bar behind the group label, tinted by sign.
        let share = (r.net_pnl.abs() / max_abs) as f32;
        let bar_w = (6.0 + share * (key_w - 14.0)).min(key_w - 2.0);
        let bar = egui::Rect::from_min_size(
            pos2(rect.left() + 2.0, cy - 10.0),
            vec2(bar_w.max(4.0), 20.0),
        );
        p.rect_filled(bar, bar_radius, with_alpha(pnl_color(r.net_pnl), 26));

        let key = fit_text(&p, &r.key, font_medium(12.0), key_w - 12.0);
        p.text(pos2(rect.left() + 9.0, cy), Align2::LEFT_CENTER, key, font_medium(12.0), TEXT);

        let mut xr = rect.right();
        let net_txt = money_signed(r.net_pnl, cur);
        let net_fs = fit_size(&p, &net_txt, font_mono, widths[0] - 10.0, 11.5, 8.5);
        p.text(
            pos2(xr - 4.0, cy),
            Align2::RIGHT_CENTER,
            net_txt,
            font_mono(net_fs),
            pnl_color(r.net_pnl),
        );
        xr -= widths[0];

        p.text(
            pos2(xr - 4.0, cy),
            Align2::RIGHT_CENTER,
            r.avg_r.map(|v| format!("{:+.2}", v)).unwrap_or_else(|| "—".into()),
            font_mono(11.5),
            pnl_color(r.avg_r.unwrap_or(0.0)),
        );
        xr -= widths[1];

        let pf_col = match r.profit_factor {
            Some(v) if v >= 1.0 => blend(TEXT, GREEN, 0.55),
            Some(_) => blend(TEXT, RED, 0.55),
            None => MUTED,
        };
        p.text(
            pos2(xr - 4.0, cy),
            Align2::RIGHT_CENTER,
            r.profit_factor.map(|v| format!("{:.2}", v)).unwrap_or_else(|| "—".into()),
            font_mono(11.5),
            pf_col,
        );
        xr -= widths[2];

        p.text(
            pos2(xr - 4.0, cy),
            Align2::RIGHT_CENTER,
            r.win_rate.map(|v| format!("{:.0}%", v * 100.0)).unwrap_or_else(|| "—".into()),
            font_mono(11.5),
            if r.win_rate.is_some() { TEXT } else { MUTED },
        );
        xr -= widths[3];

        p.text(
            pos2(xr - 4.0, cy),
            Align2::RIGHT_CENTER,
            r.trades.to_string(),
            font_mono(11.5),
            MUTED,
        );

        y += ROW_H;
    }

    if let Some(i) = hovered {
        if let Some(r) = rows.get(i) {
            let _ = resp.on_hover_ui_at_pointer(|ui| {
                ui.label(RichText::new(&r.key).font(font_medium(12.5)).color(TEXT));
                ui.label(
                    RichText::new(format!(
                        "{} · {} {}",
                        money_signed(r.net_pnl, cur),
                        r.trades,
                        if r.trades == 1 { "trade" } else { "trades" }
                    ))
                    .font(font_mono(11.0))
                    .color(pnl_color(r.net_pnl)),
                );
            });
        }
    }
}

// ---------- Risk ----------

fn risk_tab(ui: &mut Ui, app: &App, cur: &str, avail: f32) {
    let s = &app.summary;
    let buckets = r_histogram(&app.filtered);
    let has_r = buckets.iter().any(|b| b.count > 0);

    let mut largest_win: Option<f64> = None;
    let mut largest_loss: Option<f64> = None;
    for t in &app.filtered {
        if t.pnl > 0.005 {
            largest_win = Some(largest_win.map_or(t.pnl, |v| v.max(t.pnl)));
        } else if t.pnl < -0.005 {
            largest_loss = Some(largest_loss.map_or(t.pnl, |v| v.min(t.pnl)));
        }
    }

    let draw = |ui: &mut Ui| {
        section_title(ui, "R-multiple distribution");
        helper_text(ui, "Trade count per R bucket; hover a bar for net P&L");
        ui.add_space(SP8);
        if has_r {
            charts::r_histogram(ui, &buckets, cur);
        } else {
            chart_empty(ui, 300.0, "No trades with an R multiple in this period");
        }
    };

    let stats = |ui: &mut Ui| {
        section_title(ui, "Win / loss stats");
        helper_text(ui, "Closed trades in this period");
        ui.add_space(SP12);
        stat_line(ui, "Avg win", &s.avg_win.map(|v| money(v, cur)).unwrap_or_else(|| "—".into()), GREEN);
        stat_line(ui, "Avg loss", &s.avg_loss.map(|v| money(v, cur)).unwrap_or_else(|| "—".into()), RED);
        stat_line(ui, "Payoff ratio", &s.payoff.map(|v| format!("{:.2}×", v)).unwrap_or_else(|| "—".into()), TEXT);
        stat_line(
            ui,
            "Largest win",
            &largest_win.map(|v| money_signed(v, cur)).unwrap_or_else(|| "—".into()),
            if largest_win.is_some() { GREEN } else { MUTED },
        );
        stat_line(
            ui,
            "Largest loss",
            &largest_loss.map(|v| money_signed(v, cur)).unwrap_or_else(|| "—".into()),
            if largest_loss.is_some() { RED } else { MUTED },
        );
        stat_line(
            ui,
            "Expectancy",
            &s.expectancy.map(|v| money_signed(v, cur)).unwrap_or_else(|| "—".into()),
            pnl_color(s.expectancy.unwrap_or(0.0)),
        );
        stat_line(
            ui,
            "Avg R",
            &s.avg_r.map(r_mult).unwrap_or_else(|| "—".into()),
            pnl_color(s.avg_r.unwrap_or(0.0)),
        );
        stat_line(
            ui,
            "Max drawdown",
            &money_signed(-s.max_dd, cur),
            if s.max_dd > 0.0001 { RED } else { MUTED },
        );
        stat_line(
            ui,
            "Max drawdown %",
            &s.max_dd_pct.map(pct).unwrap_or_else(|| "—".into()),
            MUTED,
        );
        stat_line(
            ui,
            "Costs (commission + swap)",
            &money_signed(s.total_commission + s.total_swap, cur),
            MUTED,
        );
    };

    const RISK_ROW_H: f32 = 392.0;
    if avail >= NARROW_BREAK {
        let w = ((avail - GAP) / 2.0).floor();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            ui.horizontal_top(|ui| {
                card_col_h(ui, w, RISK_ROW_H, |ui| draw(ui));
                card_col_h(ui, w, RISK_ROW_H, |ui| stats(ui));
            });
        });
    } else {
        card_col(ui, avail, |ui| draw(ui));
        ui.add_space(GAP);
        card_col(ui, avail, |ui| stats(ui));
    }
    ui.add_space(GAP);

    let streak = if s.current_streak > 0 {
        (format!("{} wins", s.current_streak), GREEN)
    } else if s.current_streak < 0 {
        (format!("{} losses", -s.current_streak), RED)
    } else {
        ("—".into(), MUTED)
    };
    let best_streak = if s.best_win_streak > 0 {
        (format!("{} in a row", s.best_win_streak), GREEN)
    } else {
        ("—".into(), MUTED)
    };
    let worst_streak = if s.worst_loss_streak > 0 {
        (format!("{} in a row", s.worst_loss_streak), RED)
    } else {
        ("—".into(), MUTED)
    };
    let best_day = s
        .best_day
        .as_ref()
        .map(|d| (format!("{} · {}", short_date(&d.date), money_signed(d.pnl, cur)), pnl_color(d.pnl)))
        .unwrap_or_else(|| ("—".into(), MUTED));
    let worst_day = s
        .worst_day
        .as_ref()
        .map(|d| (format!("{} · {}", short_date(&d.date), money_signed(d.pnl, cur)), pnl_color(d.pnl)))
        .unwrap_or_else(|| ("—".into(), MUTED));

    let items: Vec<(&str, String, Color32)> = vec![
        ("Current streak", streak.0, streak.1),
        ("Best win streak", best_streak.0, best_streak.1),
        ("Worst loss streak", worst_streak.0, worst_streak.1),
        ("Trading days", s.trading_days.to_string(), TEXT),
        ("Winning days", s.winning_days.to_string(), GREEN),
        ("Losing days", s.losing_days.to_string(), RED),
        ("Day win rate", s.day_win_rate.map(pct).unwrap_or_else(|| "—".into()), TEXT),
        ("Avg hold time", s.avg_hold_secs.map(|v| duration(v as i64)).unwrap_or_else(|| "—".into()), TEXT),
        ("Best day", best_day.0, best_day.1),
        ("Worst day", worst_day.0, worst_day.1),
        ("Total volume", format!("{:.2} lots", s.total_volume), MUTED),
        (
            "Total trades",
            format!("{} ({}W / {}L / {}BE)", s.total_trades, s.wins, s.losses, s.breakeven),
            TEXT,
        ),
    ];

    card_col(ui, avail, |ui| {
        section_title(ui, "Streaks & consistency");
        ui.add_space(SP12);
        let inner_w = ui.available_width();
        let cols = if inner_w >= 560.0 { 2 } else { 1 };
        stat_grid(ui, &items, cols);
    });
}

// ---------- Insights ----------

const INSIGHT_CARD_H: f32 = 112.0;

fn tone_style(tone: InsightTone) -> (Color32, &'static str) {
    match tone {
        InsightTone::Edge => (GREEN, "EDGE"),
        InsightTone::Leak => (RED, "LEAK"),
        InsightTone::Pattern => (YELLOW, "PATTERN"),
    }
}

struct InsightCopy {
    headline: String,
    value: String,
    value_color: Color32,
    detail: String,
}

fn trade_word(n: i64) -> &'static str {
    if n == 1 {
        "trade"
    } else {
        "trades"
    }
}

fn win_rate_tail(win_rate: Option<f64>) -> String {
    match win_rate {
        Some(w) => format!(" · {} win rate", pct(w)),
        None => String::new(),
    }
}

fn insight_copy(ins: &Insight, cur: &str) -> InsightCopy {
    let group_detail = |trades: i64, win_rate: Option<f64>| {
        format!("net over {} {}{}", trades, trade_word(trades), win_rate_tail(win_rate))
    };
    match (&ins.kind, &ins.body) {
        (
            InsightKind::WorstWeekday,
            InsightBody::Group { subject, trades, net_pnl, win_rate },
        ) => InsightCopy {
            headline: format!("You lose most on {}s", subject),
            value: money_signed(*net_pnl, cur),
            value_color: RED,
            detail: group_detail(*trades, *win_rate),
        },
        (
            InsightKind::BestWeekday,
            InsightBody::Group { subject, trades, net_pnl, win_rate },
        ) => InsightCopy {
            headline: format!("Your edge shows on {}s", subject),
            value: money_signed(*net_pnl, cur),
            value_color: GREEN,
            detail: group_detail(*trades, *win_rate),
        },
        (
            InsightKind::WorstSession,
            InsightBody::Group { subject, trades, net_pnl, win_rate },
        ) => InsightCopy {
            headline: format!("The {} session is your leak", subject),
            value: money_signed(*net_pnl, cur),
            value_color: RED,
            detail: group_detail(*trades, *win_rate),
        },
        (
            InsightKind::BestSession,
            InsightBody::Group { subject, trades, net_pnl, win_rate },
        ) => InsightCopy {
            headline: format!("The {} session carries your edge", subject),
            value: money_signed(*net_pnl, cur),
            value_color: GREEN,
            detail: group_detail(*trades, *win_rate),
        },
        (
            InsightKind::WorstSetup,
            InsightBody::Group { subject, trades, net_pnl, win_rate },
        ) => InsightCopy {
            headline: format!("{} is a losing setup", subject),
            value: money_signed(*net_pnl, cur),
            value_color: RED,
            detail: group_detail(*trades, *win_rate),
        },
        (
            InsightKind::BestSetup,
            InsightBody::Group { subject, trades, net_pnl, win_rate },
        ) => InsightCopy {
            headline: format!("{} is your edge setup", subject),
            value: money_signed(*net_pnl, cur),
            value_color: GREEN,
            detail: group_detail(*trades, *win_rate),
        },
        (
            InsightKind::AfterLossStreak,
            InsightBody::AfterLossStreak { trades, net_pnl, win_rate, window_mins },
        ) => InsightCopy {
            headline: "Trades after 2+ straight losses leak".into(),
            value: money_signed(*net_pnl, cur),
            value_color: RED,
            detail: format!(
                "net · {} {} opened within {} min of a 2+ loss streak{}",
                trades,
                trade_word(*trades),
                window_mins,
                win_rate_tail(*win_rate)
            ),
        },
        (
            InsightKind::HoldLosers,
            InsightBody::HoldLosers { winners, losers, winner_avg_secs, loser_avg_secs },
        ) => InsightCopy {
            headline: "You hold losers longer than winners".into(),
            value: format!("{:.1}×", loser_avg_secs / winner_avg_secs),
            value_color: YELLOW,
            detail: format!(
                "longer for losers — avg {} vs {} for winners ({} losses / {} wins)",
                duration(*loser_avg_secs as i64),
                duration(*winner_avg_secs as i64),
                losers,
                winners
            ),
        },
        _ => InsightCopy {
            headline: "—".into(),
            value: String::new(),
            value_color: MUTED,
            detail: String::new(),
        },
    }
}

fn insight_count(ins: &Insight) -> Option<String> {
    match &ins.body {
        InsightBody::Group { trades, .. } | InsightBody::AfterLossStreak { trades, .. } => {
            Some(format!("{} {}", trades, trade_word(*trades)))
        }
        InsightBody::HoldLosers { winners, losers, .. } => {
            Some(format!("{} losses / {} wins", losers, winners))
        }
    }
}

fn insight_card(ui: &mut Ui, w: f32, ins: &Insight, cur: &str) {
    let (tone_col, badge) = tone_style(ins.tone);
    let copy = insight_copy(ins, cur);
    card_col_h(ui, w, INSIGHT_CARD_H, |ui| {
        ui.horizontal(|ui| {
            pill(ui, badge, tone_col, with_alpha(tone_col, 24));
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(count) = insight_count(ins) {
                    ui.label(RichText::new(count).font(font_medium(11.0)).color(FAINT));
                }
            });
        });
        ui.add_space(SP12);
        let inner_w = ui.available_width();
        let p = ui.painter().clone();
        let head = fit_text(&p, &copy.headline, font_medium(14.0), inner_w);
        ui.label(RichText::new(head).font(font_medium(14.0)).color(TEXT));
        ui.add_space(SP8);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(&copy.value).font(font_mono(13.0)).color(copy.value_color),
                )
                .wrap(),
            );
            ui.add(egui::Label::new(RichText::new(&copy.detail).font(font_regular(12.0)).color(MUTED)).wrap());
        });
    });
}

fn insights_tab(ui: &mut Ui, app: &App, cur: &str, avail: f32) {
    if app.insights.is_empty() {
        card_col(ui, avail, |ui| {
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                let p = ui.painter_at(icon_rect);
                p.rect_filled(icon_rect, CornerRadius::same(R_CTRL), SURFACE_2);
                p.rect_stroke(
                    icon_rect,
                    CornerRadius::same(R_CTRL),
                    Stroke::new(1.0, BORDER),
                    StrokeKind::Inside,
                );
                icon(&p, icon_rect.center(), Icon::Spark, MUTED);

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new("No clear pattern yet").font(font_medium(13.0)).color(TEXT));
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Insights need at least 3 closed trades in a weekday, session or setup group, \
                                 or at least 3 entries within 30 min of 2+ straight losses. Widen the period \
                                 or add more trades.",
                            )
                            .font(font_regular(12.0))
                            .color(MUTED),
                        )
                        .wrap(),
                    );
                });
            });
        });
        return;
    }

    section_title(ui, "What your trades say");
    helper_text(ui, "Patterns in closed trades for this period · group rules need at least 3 trades");
    ui.add_space(SP12);

    let cols = if avail >= 600.0 { 2 } else { 1 };
    let card_w = if cols == 2 { ((avail - GAP) / 2.0).floor() } else { avail };
    for row in app.insights.chunks(cols) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            ui.horizontal_top(|ui| {
                for ins in row {
                    insight_card(ui, card_w, ins, cur);
                }
            });
        });
        ui.add_space(GAP);
    }
}
