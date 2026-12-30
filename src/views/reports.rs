//! Reports: summary strip, full breakdown tables for every dimension, R distribution, risk stats.

use crate::app::App;
use crate::charts;
use crate::metrics::{breakdown, r_histogram};
use crate::model::{BreakdownRow, Dim, Summary};
use crate::theme::*;
use crate::views::dashboard::page_header;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Sense, Stroke, Ui,
};

fn two_col(
    ui: &mut Ui,
    w: f32,
    gap: f32,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui),
) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.horizontal_top(|ui| {
            card_col(ui, w, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                left(ui);
            });
            card_col(ui, w, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                right(ui);
            });
        });
    });
}

/// Rows a table reserves so paired cards in a row share the same height.
fn reserved_rows(a: &[BreakdownRow], b: &[BreakdownRow]) -> usize {
    a.len().min(12).max(6).max(b.len().min(12))
}

fn summary_strip(ui: &mut Ui, s: &Summary, cur: &str) {
    let outer_w = ui.available_width();
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(egui::Margin::same(18))
        .shadow(egui::epaint::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_rgba_premultiplied(0, 0, 0, 56),
        })
        .show(ui, |ui| {
            let inner_w = (outer_w - 36.0).max(100.0);
            ui.set_width(inner_w);
            let (rect, _) = ui.allocate_exact_size(vec2(inner_w, 62.0), Sense::hover());
            let p = ui.painter_at(rect);

            let items: [(&str, String, Color32, String); 6] = [
                (
                    "NET P&L",
                    money_signed(s.net_pnl, cur),
                    pnl_color(s.net_pnl),
                    match s.return_pct {
                        Some(v) => format!("{:+.2}% return", v * 100.0),
                        None => "no trades".into(),
                    },
                ),
                (
                    "WIN RATE",
                    s.win_rate.map(pct).unwrap_or_else(|| "—".into()),
                    TEXT,
                    format!("{}W / {}L / {}BE", s.wins, s.losses, s.breakeven),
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
                    "AVG R",
                    s.avg_r.map(r_mult).unwrap_or_else(|| "—".into()),
                    pnl_color(s.avg_r.unwrap_or(0.0)),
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
            let col_w = rect.width() / 6.0;
            for (i, (label, value, col, sub)) in items.iter().enumerate() {
                let x0 = rect.left() + col_w * i as f32;
                if i > 0 {
                    p.line_segment(
                        [
                            pos2(x0 - 2.0, rect.top() + 6.0),
                            pos2(x0 - 2.0, rect.bottom() - 6.0),
                        ],
                        Stroke::new(1.0, with_alpha(BORDER, 170)),
                    );
                }
                let tx = x0 + if i == 0 { 2.0 } else { 12.0 };
                let max_w = col_w - 16.0;
                p.text(pos2(tx, rect.top() + 6.0), Align2::LEFT_CENTER, *label, font_medium(8.8), FAINT);
                let fsize = fit_size(&p, value, font_mono, max_w, 18.0, 11.5);
                p.text(pos2(tx, rect.top() + 29.0), Align2::LEFT_CENTER, value, font_mono(fsize), *col);
                let sub_txt = fit_text(&p, sub, font_regular(10.3), max_w);
                p.text(pos2(tx, rect.top() + 50.0), Align2::LEFT_CENTER, sub_txt, font_regular(10.3), FAINT);
            }
        });
}

pub fn show(app: &mut App, ui: &mut Ui) {
    page_header(app, ui, "Analytics", "Reports");
    ui.add_space(14.0);
    let cur = app.currency.clone();
    let s = app.summary.clone();
    let tz = app.tz_offset_mins;
    let gap = 14.0;

    let sym = breakdown(&app.filtered, Dim::Symbol, tz);
    let setup = breakdown(&app.filtered, Dim::Setup, tz);
    let session = breakdown(&app.filtered, Dim::Session, tz);
    let weekday = breakdown(&app.filtered, Dim::Weekday, tz);
    let mut hour = breakdown(&app.filtered, Dim::Hour, tz);
    hour.sort_by(|a, b| a.key.cmp(&b.key));
    let hold = breakdown(&app.filtered, Dim::Duration, tz);
    let side = breakdown(&app.filtered, Dim::Side, tz);
    let tag = breakdown(&app.filtered, Dim::Tag, tz);

    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("reports_scroll")
        .auto_shrink([false, false]);
    if let Ok(v) = std::env::var("TRADERLOG_SCROLL") {
        if let Ok(off) = v.trim().parse::<f32>() {
            scroll = scroll.vertical_scroll_offset(off);
        }
    }
    scroll.show(ui, |ui| {
        let avail = ui.available_width();
        summary_strip(ui, &s, &cur);
        ui.add_space(gap);

        let w = ((avail - gap) / 2.0).floor().max(220.0);
        let tw = (w - PAD * 2.0).max(160.0);

        // Row 1: Symbol | Setup
        let n = reserved_rows(&sym, &setup);
        two_col(
            ui,
            w,
            gap,
            |ui| {
                section_title(ui, "By symbol");
                breakdown_table(ui, &sym, &cur, n, tw);
            },
            |ui| {
                section_title(ui, "By setup");
                breakdown_table(ui, &setup, &cur, n, tw);
            },
        );
        ui.add_space(gap);

        // Row 2: Session | Weekday
        let n = reserved_rows(&session, &weekday);
        two_col(
            ui,
            w,
            gap,
            |ui| {
                section_title(ui, "By session (UTC entry hour)");
                breakdown_table(ui, &session, &cur, n, tw);
            },
            |ui| {
                section_title(ui, "By weekday (local close)");
                breakdown_table(ui, &weekday, &cur, n, tw);
            },
        );
        ui.add_space(gap);

        // Row 3: Hour | Hold time
        let n = reserved_rows(&hour, &hold);
        two_col(
            ui,
            w,
            gap,
            |ui| {
                section_title(ui, "By entry hour (local)");
                breakdown_table(ui, &hour, &cur, n, tw);
            },
            |ui| {
                section_title(ui, "By hold time");
                breakdown_table(ui, &hold, &cur, n, tw);
            },
        );
        ui.add_space(gap);

        // Row 4: R distribution | Risk & streaks
        two_col(
            ui,
            w,
            gap,
            |ui| {
                section_title(ui, "R-multiple distribution");
                let buckets = r_histogram(&app.filtered);
                charts::r_histogram(ui, &buckets, &cur);
            },
            |ui| {
                section_title(ui, "Risk & streaks");
                ui.add_space(1.0);
                stat_line(
                    ui,
                    "Max drawdown",
                    &money_signed(-s.max_dd, &cur),
                    if s.max_dd > 0.0 { RED } else { MUTED },
                );
                stat_line(
                    ui,
                    "Max drawdown %",
                    &s.max_dd_pct.map(pct).unwrap_or_else(|| "—".into()),
                    MUTED,
                );
                stat_line(
                    ui,
                    "Avg win",
                    &s.avg_win.map(|v| money(v, &cur)).unwrap_or_else(|| "—".into()),
                    GREEN,
                );
                stat_line(
                    ui,
                    "Avg loss",
                    &s.avg_loss.map(|v| money(v, &cur)).unwrap_or_else(|| "—".into()),
                    RED,
                );
                stat_line(
                    ui,
                    "Payoff ratio",
                    &s.payoff.map(|v| format!("{:.2}×", v)).unwrap_or_else(|| "—".into()),
                    TEXT,
                );
                stat_line(
                    ui,
                    "Current streak",
                    &if s.current_streak > 0 {
                        format!("{} wins", s.current_streak)
                    } else if s.current_streak < 0 {
                        format!("{} losses", -s.current_streak)
                    } else {
                        "—".into()
                    },
                    if s.current_streak >= 0 { GREEN } else { RED },
                );
                stat_line(ui, "Best win streak", &format!("{} in a row", s.best_win_streak), GREEN);
                stat_line(ui, "Worst loss streak", &format!("{} in a row", s.worst_loss_streak), RED);
                stat_line(
                    ui,
                    "Avg hold time",
                    &s.avg_hold_secs.map(|v| duration(v as i64)).unwrap_or_else(|| "—".into()),
                    TEXT,
                );
                stat_line(
                    ui,
                    "Trading days",
                    &format!("{} ({} win / {} loss)", s.trading_days, s.winning_days, s.losing_days),
                    TEXT,
                );
                stat_line(
                    ui,
                    "Costs (comm + swap)",
                    &money_signed(s.total_commission + s.total_swap, &cur),
                    MUTED,
                );
            },
        );
        ui.add_space(gap);

        // Row 5: Side | Tag
        let n = reserved_rows(&side, &tag);
        two_col(
            ui,
            w,
            gap,
            |ui| {
                section_title(ui, "Long vs short");
                breakdown_table(ui, &side, &cur, n, tw);
            },
            |ui| {
                section_title(ui, "By tag");
                breakdown_table(ui, &tag, &cur, n, tw);
            },
        );
        ui.add_space(14.0);
    });
}

fn breakdown_table(ui: &mut Ui, rows: &[BreakdownRow], cur: &str, min_rows: usize, table_w: f32) {
    let shown = rows.len().min(12);
    let reserved = min_rows.max(shown);
    let row_h = 27.0;

    if rows.is_empty() {
        let (rect, _) = ui.allocate_exact_size(
            vec2(table_w, row_h * (reserved as f32 + 1.0)),
            Sense::hover(),
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No trades in this period",
            font_regular(12.0),
            MUTED,
        );
        return;
    }

    // column widths from the right: net P&L, avg R, PF, win%, trades
    let widths = [72.0f32, 36.0, 30.0, 34.0, 22.0];
    let (rect, _) = ui.allocate_exact_size(
        vec2(table_w, row_h * (reserved as f32 + 1.0)),
        Sense::hover(),
    );
    let p = ui.painter_at(rect);
    let hdr = font_medium(8.6);

    let mut y = rect.top();
    let hy = y + row_h / 2.0;
    p.text(pos2(rect.left() + 2.0, hy), Align2::LEFT_CENTER, "GROUP", hdr.clone(), FAINT);
    let mut xr = rect.right();
    for (title, w) in [
        ("NET P&L", widths[0]),
        ("AVG R", widths[1]),
        ("PF", widths[2]),
        ("WIN%", widths[3]),
        ("N", widths[4]),
    ] {
        p.text(pos2(xr - 4.0, hy), Align2::RIGHT_CENTER, title, hdr.clone(), FAINT);
        xr -= w;
    }
    p.line_segment(
        [pos2(rect.left(), y + row_h), pos2(rect.right(), y + row_h)],
        Stroke::new(1.0, with_alpha(BORDER, 190)),
    );
    y += row_h;

    let key_w = (rect.width() - widths.iter().sum::<f32>() - 14.0).max(40.0);
    let max_abs = rows[..shown]
        .iter()
        .map(|r| r.net_pnl.abs())
        .fold(0.0f64, f64::max)
        .max(1e-9);
    let bar_radius = CornerRadius::same(5);

    for (row_i, r) in rows.iter().take(shown).enumerate() {
        let cy = y + row_h / 2.0;
        if row_i > 0 {
            p.line_segment(
                [pos2(rect.left(), y), pos2(rect.right(), y)],
                Stroke::new(1.0, with_alpha(BORDER, 52)),
            );
        }
        // in-cell magnitude bar behind the group label, tinted by sign
        let share = (r.net_pnl.abs() / max_abs) as f32;
        let bar_w = 6.0 + share * (key_w - 8.0);
        let bar = egui::Rect::from_min_size(
            pos2(rect.left(), cy - 9.5),
            vec2(bar_w.max(4.0), 19.0),
        );
        p.rect_filled(bar, bar_radius, with_alpha(pnl_color(r.net_pnl), 24));

        let key = fit_text(&p, &r.key, font_medium(11.8), key_w - 8.0);
        p.text(pos2(rect.left() + 5.0, cy), Align2::LEFT_CENTER, key, font_medium(11.8), TEXT);

        let mut xr = rect.right();
        p.text(
            pos2(xr - 4.0, cy),
            Align2::RIGHT_CENTER,
            money_signed(r.net_pnl, cur),
            font_mono(11.2),
            pnl_color(r.net_pnl),
        );
        xr -= widths[0];
        p.text(
            pos2(xr - 4.0, cy),
            Align2::RIGHT_CENTER,
            r.avg_r.map(|v| format!("{:+.2}", v)).unwrap_or_else(|| "—".into()),
            font_mono(11.0),
            pnl_color(r.avg_r.unwrap_or(0.0)),
        );
        xr -= widths[1];
        p.text(
            pos2(xr - 4.0, cy),
            Align2::RIGHT_CENTER,
            r.profit_factor.map(|v| format!("{:.2}", v)).unwrap_or_else(|| "—".into()),
            font_mono(11.0),
            match r.profit_factor {
                Some(v) if v >= 1.0 => blend(TEXT, GREEN, 0.35),
                Some(_) => blend(TEXT, RED, 0.45),
                None => MUTED,
            },
        );
        xr -= widths[2];
        p.text(
            pos2(xr - 4.0, cy),
            Align2::RIGHT_CENTER,
            r.win_rate.map(|v| format!("{:.0}%", v * 100.0)).unwrap_or_else(|| "—".into()),
            font_mono(11.0),
            TEXT,
        );
        xr -= widths[3];
        p.text(
            pos2(xr - 4.0, cy),
            Align2::RIGHT_CENTER,
            r.trades.to_string(),
            font_mono(11.0),
            MUTED,
        );
        y += row_h;
    }
}
