//! Custom-painted charts (no external plotting crates): equity curve, P&L calendar,
//! breakdown bars, R-multiple histogram, daily P&L bars.

use crate::metrics::WEEKDAYS;
use crate::model::{BreakdownRow, CalendarDay, EquityPoint, HistBucket};
use crate::theme::*;
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use eframe::egui::{
    pos2, vec2, Align2, Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2,
};
use std::collections::HashMap;

fn local_date_short(ms: i64, tz_offset_mins: i32) -> String {
    let shifted = ms + tz_offset_mins as i64 * 60_000;
    DateTime::<Utc>::from_timestamp_millis(shifted)
        .map(|d| d.format("%d %b").to_string())
        .unwrap_or_default()
}

/// Fake soft drop shadow (a translucent rect shifted down) for floating tooltips.
fn tooltip_box(p: &Painter, rect: Rect) {
    let r = CornerRadius::same(10);
    p.rect_filled(rect.translate(vec2(0.0, 3.0)), r, Color32::from_rgba_premultiplied(0, 0, 0, 70));
    p.rect_filled(rect, r, blend(SURFACE_2, BG, 0.12));
    p.rect_stroke(rect, r, Stroke::new(1.0, BORDER_HI), StrokeKind::Inside);
}

/// Cumulative realized equity curve with hover crosshair + glass tooltip.
pub fn equity_curve(
    ui: &mut Ui,
    points: &[EquityPoint],
    initial_balance: f64,
    tz_offset_mins: i32,
    currency: &str,
) {
    let height = 214.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let p = ui.painter_at(rect);

    if points.is_empty() {
        p.text(
            pos2(rect.center().x, rect.center().y - 10.0),
            Align2::CENTER_CENTER,
            "No closed trades in this period",
            font_medium(13.5),
            MUTED,
        );
        p.text(
            pos2(rect.center().x, rect.center().y + 12.0),
            Align2::CENTER_CENTER,
            "Pick a longer period to see your equity curve",
            font_regular(11.5),
            FAINT,
        );
        return;
    }

    let pad_l = 58.0;
    let pad_r = 10.0;
    let pad_t = 12.0;
    let pad_b = 24.0;
    let plot = Rect::from_min_max(
        pos2(rect.left() + pad_l, rect.top() + pad_t),
        pos2(rect.right() - pad_r, rect.bottom() - pad_b),
    );

    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for pt in points {
        min = min.min(pt.equity);
        max = max.max(pt.equity);
    }
    min = min.min(initial_balance);
    max = max.max(initial_balance);
    let span = (max - min).max(initial_balance.abs() * 0.01).max(1.0);
    let lo = min - span * 0.10;
    let hi = max + span * 0.10;

    let n = points.len();
    let x_of = |i: usize| -> f32 {
        if n <= 1 {
            plot.center().x
        } else {
            plot.left() + plot.width() * (i as f32 / (n - 1) as f32)
        }
    };
    let y_of = |v: f64| -> f32 { plot.bottom() - ((v - lo) / (hi - lo)) as f32 * plot.height() };

    // horizontal grid + y axis labels
    for g in 0..=3 {
        let v = lo + (hi - lo) * g as f64 / 3.0;
        let y = y_of(v);
        p.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, with_alpha(BORDER, if g == 0 { 150 } else { 80 })),
        );
        p.text(
            pos2(plot.left() - 9.0, y),
            Align2::RIGHT_CENTER,
            money_axis(v, currency),
            font_mono(9.8),
            FAINT,
        );
    }

    // x axis date labels (first, middle, last)
    let mut label_idx: Vec<usize> = vec![0];
    if n > 2 {
        label_idx.push(n / 2);
    }
    if n > 1 {
        label_idx.push(n - 1);
    }
    for &i in &label_idx {
        let align = if i == 0 && n > 1 {
            Align2::LEFT_TOP
        } else if i == n - 1 && n > 1 {
            Align2::RIGHT_TOP
        } else {
            Align2::CENTER_TOP
        };
        p.text(
            pos2(x_of(i), plot.bottom() + 8.0),
            align,
            local_date_short(points[i].t, tz_offset_mins),
            font_mono(9.2),
            FAINT,
        );
    }

    // starting balance dashed line
    let y0 = y_of(initial_balance);
    let mut x = plot.left();
    while x < plot.right() {
        let x2 = (x + 4.0).min(plot.right());
        p.line_segment([pos2(x, y0), pos2(x2, y0)], Stroke::new(1.0, with_alpha(MUTED, 130)));
        x += 9.0;
    }

    let final_pnl = points.last().map(|pt| pt.pnl).unwrap_or(0.0);
    let line_color = pnl_color(final_pnl);
    let line_main = blend(line_color, Color32::WHITE, 0.10);

    // area fill: vertical gradient mesh fading to transparent at the plot bottom
    let c_top = with_alpha(line_color, 58);
    let c_mid = with_alpha(line_color, 22);
    let c_bot = with_alpha(line_color, 0);
    let mut mesh = Mesh::default();
    for i in 0..n.saturating_sub(1) {
        let x1 = x_of(i);
        let x2 = x_of(i + 1);
        let y1 = y_of(points[i].equity);
        let y2 = y_of(points[i + 1].equity);
        let y_mid = ((y1 + y2) * 0.5).max(plot.top());
        let idx = mesh.vertices.len() as u32;
        // top strip (between curve and 45% of plot height)
        let yt1 = (y1 + (plot.bottom() - y1) * 0.45).max(y_mid);
        let yt2 = (y2 + (plot.bottom() - y2) * 0.45).max(y_mid);
        mesh.colored_vertex(pos2(x1, y1), c_top);
        mesh.colored_vertex(pos2(x2, y2), c_top);
        mesh.colored_vertex(pos2(x2, yt2), c_mid);
        mesh.colored_vertex(pos2(x1, yt1), c_mid);
        mesh.add_triangle(idx, idx + 1, idx + 2);
        mesh.add_triangle(idx, idx + 2, idx + 3);
        // bottom strip (fades to zero at the baseline)
        let idx = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(x1, yt1), c_mid);
        mesh.colored_vertex(pos2(x2, yt2), c_mid);
        mesh.colored_vertex(pos2(x2, plot.bottom()), c_bot);
        mesh.colored_vertex(pos2(x1, plot.bottom()), c_bot);
        mesh.add_triangle(idx, idx + 1, idx + 2);
        mesh.add_triangle(idx, idx + 2, idx + 3);
    }
    p.add(Shape::mesh(mesh));

    // main line: soft glow underneath + crisp 2px stroke
    if n >= 2 {
        let pts: Vec<Pos2> = points
            .iter()
            .enumerate()
            .map(|(i, pt)| pos2(x_of(i), y_of(pt.equity)))
            .collect();
        p.add(Shape::line(pts.clone(), Stroke::new(7.0, with_alpha(line_color, 22))));
        p.add(Shape::line(pts.clone(), Stroke::new(3.5, with_alpha(line_color, 36))));
        p.add(Shape::line(pts, Stroke::new(2.0, line_main)));
    }

    // live marker on the last point
    if let Some(last) = points.last() {
        let lp = pos2(x_of(n - 1), y_of(last.equity));
        p.circle_filled(lp, 11.0, with_alpha(line_color, 26));
        p.circle_filled(lp, 6.5, with_alpha(line_color, 60));
        p.circle_filled(lp, 3.6, line_main);
    }

    // hover crosshair + glass tooltip
    if let Some(mouse) = resp.hover_pos() {
        if plot.expand2(vec2(0.0, 6.0)).contains(mouse) {
            let rel = ((mouse.x - plot.left()) / plot.width().max(1.0)).clamp(0.0, 1.0);
            let idx = if n <= 1 {
                0
            } else {
                ((rel * (n - 1) as f32).round() as usize).min(n - 1)
            };
            let pt = &points[idx];
            let px = x_of(idx);
            let py = y_of(pt.equity);
            p.line_segment(
                [pos2(px, plot.top()), pos2(px, plot.bottom())],
                Stroke::new(1.0, with_alpha(ACCENT, 120)),
            );
            p.circle_filled(pos2(px, py), 9.0, with_alpha(ACCENT, 40));
            p.circle_filled(pos2(px, py), 5.0, BG);
            p.circle_filled(pos2(px, py), 3.6, line_main);
            p.circle_stroke(pos2(px, py), 5.2, Stroke::new(1.6, BG));

            let w = 214.0;
            let h = 62.0;
            let mut bx = px + 18.0;
            if bx + w > rect.right() {
                bx = (px - w - 18.0).max(rect.left());
            }
            let mut by = mouse.y - h - 14.0;
            if by < rect.top() {
                by = (mouse.y + 16.0).min(rect.bottom() - h);
            }
            let tip = Rect::from_min_size(pos2(bx, by), vec2(w, h));
            tooltip_box(&p, tip);
            let in_tip = tip.left_top();
            p.text(
                in_tip + vec2(12.0, 9.0),
                Align2::LEFT_TOP,
                format!("Trade #{}  ·  {}", idx + 1, dt_short(pt.t, tz_offset_mins)),
                font_regular(10.5),
                MUTED,
            );
            p.text(
                in_tip + vec2(12.0, 27.0),
                Align2::LEFT_TOP,
                money(pt.equity, currency),
                font_mono(13.5),
                TEXT,
            );
            p.text(
                in_tip + vec2(w - 12.0, 29.0),
                Align2::RIGHT_TOP,
                money_signed(pt.pnl, currency),
                font_mono(11.0),
                pnl_color(pt.pnl),
            );
        }
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_default();
    let next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    }
    .unwrap_or(first);
    (next - first).num_days().max(0) as u32
}

/// Month P&L heatmap. Days keyed by "YYYY-MM-DD"; `today` gets an accent ring.
pub fn calendar_grid(
    ui: &mut Ui,
    year: i32,
    month: u32,
    days: &HashMap<String, CalendarDay>,
    currency: &str,
    today: &str,
) {
    let gap = 5.0;
    let header_h = 22.0;
    let grid_h = ui.available_height().max(236.0);
    let first = match NaiveDate::from_ymd_opt(year, month, 1) {
        Some(d) => d,
        None => return,
    };
    let offset = first.weekday().num_days_from_monday() as usize;
    let dim = days_in_month(year, month);
    let rows = ((offset + dim as usize + 6) / 7).max(1) as f32;
    let cell_h = (grid_h - header_h - (rows - 1.0) * gap) / rows;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), grid_h), Sense::hover());
    let p = ui.painter_at(rect);
    let cell_w = (rect.width() - 6.0 * gap) / 7.0;

    // weekday headers
    for (i, name) in WEEKDAYS.iter().enumerate() {
        let short: String = name.chars().take(2).collect();
        let cx = rect.left() + i as f32 * (cell_w + gap) + cell_w / 2.0;
        let col = if i >= 5 { with_alpha(FAINT, 150) } else { FAINT };
        p.text(pos2(cx, rect.top() + 9.0), Align2::CENTER_CENTER, short, font_medium(9.6), col);
    }

    let mut max_abs = 0.0f64;
    for d in 1..=dim {
        let key = format!("{:04}-{:02}-{:02}", year, month, d);
        if let Some(c) = days.get(&key) {
            max_abs = max_abs.max(c.pnl.abs());
        }
    }
    let top = rect.top() + header_h;
    let mut tip: Option<(String, CalendarDay)> = None;

    for d in 1..=dim {
        let idx = offset + (d as usize - 1);
        let row = idx / 7;
        let col = idx % 7;
        let cell = Rect::from_min_size(
            pos2(rect.left() + col as f32 * (cell_w + gap), top + row as f32 * (cell_h + gap)),
            vec2(cell_w, cell_h),
        );
        let key = format!("{:04}-{:02}-{:02}", year, month, d);
        let cd = days.get(&key);
        let ratio = cd.map(|c| (c.pnl.abs() / max_abs.max(1e-9)) as f32).unwrap_or(0.0);
        let is_today = key == today;
        let radius = CornerRadius::same(9);

        let (bg, stroke_col) = match cd {
            Some(c) if c.pnl > 0.0 => (
                blend(SURFACE, GREEN, 0.09 + 0.36 * ratio),
                with_alpha(GREEN, (70.0 + 90.0 * ratio) as u8),
            ),
            Some(c) if c.pnl < 0.0 => (
                blend(SURFACE, RED, 0.09 + 0.36 * ratio),
                with_alpha(RED, (70.0 + 90.0 * ratio) as u8),
            ),
            Some(_) => (SURFACE_2, with_alpha(BORDER_HI, 140)),
            None => (blend(BG, SURFACE, 0.55), with_alpha(BORDER, 70)),
        };
        p.rect_filled(cell, radius, bg);
        p.rect_stroke(cell, radius, Stroke::new(1.0, stroke_col), StrokeKind::Inside);

        p.text(
            cell.left_top() + vec2(7.0, 5.0),
            Align2::LEFT_TOP,
            d.to_string(),
            font_medium(10.2),
            if cd.is_some() { TEXT } else { FAINT },
        );
        if is_today {
            // today marker: accent dot after the day number
            let dot = cell.left_top() + vec2(7.0 + if d >= 10 { 21.0 } else { 15.0 }, 11.0);
            p.circle_filled(dot, 2.0, ACCENT);
        }
        if let Some(c) = cd {
            if c.trades > 1 {
                p.text(
                    cell.right_top() + vec2(-6.0, 7.0),
                    Align2::RIGHT_CENTER,
                    format!("{}t", c.trades),
                    font_mono(8.4),
                    with_alpha(MUTED, 200),
                );
            }
            let col_txt = blend(pnl_color(c.pnl), Color32::WHITE, 0.25);
            p.text(
                cell.right_bottom() + vec2(-6.0, -4.0),
                Align2::RIGHT_BOTTOM,
                money_short(c.pnl, currency),
                font_mono(9.2),
                col_txt,
            );
        }
        if is_today && cd.is_none() {
            p.rect_stroke(cell, radius, Stroke::new(1.4, with_alpha(ACCENT, 190)), StrokeKind::Inside);
        }
        if let Some(hover) = resp.hover_pos() {
            if cell.contains(hover) {
                p.rect_stroke(
                    cell,
                    radius,
                    Stroke::new(1.5, blend(ACCENT, Color32::WHITE, 0.2)),
                    StrokeKind::Inside,
                );
                if let Some(c) = cd {
                    tip = Some((key.clone(), c.clone()));
                }
            }
        }
    }

    // floating tooltip at the top-right of the grid
    if let Some((date, c)) = tip {
        let w = 204.0;
        let h = 66.0;
        let box_rect = Rect::from_min_size(pos2(rect.right() - w, rect.top() - 6.0), vec2(w, h));
        tooltip_box(&p, box_rect);
        let pretty = NaiveDate::parse_from_str(&date, "%Y-%m-%d")
            .map(|d| d.format("%a, %d %b %Y").to_string())
            .unwrap_or(date);
        p.text(
            box_rect.left_top() + vec2(12.0, 9.0),
            Align2::LEFT_TOP,
            pretty,
            font_regular(10.5),
            MUTED,
        );
        p.text(
            box_rect.left_top() + vec2(12.0, 26.0),
            Align2::LEFT_TOP,
            money_signed(c.pnl, currency),
            font_mono(14.0),
            pnl_color(c.pnl),
        );
        p.text(
            box_rect.left_top() + vec2(12.0, 46.0),
            Align2::LEFT_TOP,
            format!("{} trades  ·  {} W / {} L", c.trades, c.wins, c.losses),
            font_regular(10.3),
            MUTED,
        );
    }
}

/// Diverging horizontal bars for a breakdown dimension.
pub fn breakdown_bars(ui: &mut Ui, rows: &[BreakdownRow], max_rows: usize, currency: &str) {
    let row_h = 29.0;
    if rows.is_empty() {
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), row_h * max_rows as f32),
            Sense::hover(),
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No trades for this breakdown yet",
            font_regular(12.0),
            MUTED,
        );
        return;
    }
    let shown = rows.len().min(max_rows);
    let max_abs = rows[..shown]
        .iter()
        .map(|r| r.net_pnl.abs())
        .fold(0.0f64, f64::max)
        .max(1e-9);
    let (rect, _resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h * max_rows as f32), Sense::hover());
    let p = ui.painter_at(rect);

    let label_w = 92.0;
    let value_w = 88.0;
    let bar_left = rect.left() + label_w + 8.0;
    let bar_right = rect.right() - value_w - 10.0;
    let center = (bar_left + bar_right) / 2.0;
    let half = ((bar_right - bar_left) / 2.0 - 4.0).max(1.0);

    for (i, r) in rows[..shown].iter().enumerate() {
        let cy = rect.top() + row_h * (i as f32 + 0.5);
        let label = fit_text(&p, &r.key, font_medium(11.8), label_w);
        p.text(pos2(rect.left(), cy), Align2::LEFT_CENTER, label, font_medium(11.8), TEXT);

        // subtle full-width track + centre tick
        let track = Rect::from_min_max(pos2(bar_left, cy - 3.0), pos2(bar_right, cy + 3.0));
        p.rect_filled(track, CornerRadius::same(3), with_alpha(SURFACE_2, 200));
        p.line_segment(
            [pos2(center, cy - 7.0), pos2(center, cy + 7.0)],
            Stroke::new(1.0, with_alpha(BORDER_HI, 200)),
        );

        let len = (r.net_pnl.abs() / max_abs) as f32 * half;
        let color = pnl_color(r.net_pnl);
        let bar = if r.net_pnl >= 0.0 {
            Rect::from_min_max(pos2(center, cy - 3.0), pos2(center + len.max(2.0), cy + 3.0))
        } else {
            Rect::from_min_max(pos2(center - len.max(2.0), cy - 3.0), pos2(center, cy + 3.0))
        };
        p.rect_filled(bar, CornerRadius::same(3), blend(color, Color32::WHITE, 0.06));
        // glowing tip
        let tip_x = if r.net_pnl >= 0.0 { bar.right() } else { bar.left() };
        p.circle_filled(pos2(tip_x, cy), 4.5, with_alpha(color, 55));

        p.text(
            pos2(rect.right(), cy),
            Align2::RIGHT_CENTER,
            money_signed(r.net_pnl, currency),
            font_mono(11.2),
            color,
        );
    }
}

/// Vertical histogram of R-multiples.
pub fn r_histogram(ui: &mut Ui, buckets: &[HistBucket], currency: &str) {
    let height = 300.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let p = ui.painter_at(rect);
    if buckets.is_empty() {
        return;
    }
    let n = buckets.len();
    let max_c = buckets.iter().map(|b| b.count).max().unwrap_or(0).max(1) as f32;
    let pad_b = 28.0;
    let pad_t = 42.0;
    let slot = rect.width() / n as f32;
    let bar_w = (slot * 0.56).min(46.0);
    let baseline_y = rect.bottom() - pad_b;
    let usable_h = rect.height() - pad_b - pad_t;

    // faint grid at 50% and 100%
    for frac in [0.5f32, 1.0] {
        let y = baseline_y - usable_h * frac;
        p.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.0, with_alpha(BORDER, 80)),
        );
    }
    p.line_segment(
        [pos2(rect.left(), baseline_y), pos2(rect.right(), baseline_y)],
        Stroke::new(1.0, with_alpha(BORDER_HI, 180)),
    );

    let hovered = resp.hover_pos().and_then(|m| {
        if m.y < rect.top() || m.y > rect.bottom() || m.x < rect.left() || m.x > rect.right() {
            None
        } else {
            Some((((m.x - rect.left()) / slot).floor() as usize).min(n - 1))
        }
    });

    for (i, b) in buckets.iter().enumerate() {
        let cx = rect.left() + slot * (i as f32 + 0.5);
        let bh = (b.count as f32 / max_c) * usable_h;
        let color = if i < n / 2 { RED } else { GREEN };
        let hot = hovered == Some(i);
        let bar = Rect::from_min_max(
            pos2(cx - bar_w / 2.0, baseline_y - bh),
            pos2(cx + bar_w / 2.0, baseline_y),
        );
        if b.count > 0 {
            let r = CornerRadius { nw: 5, ne: 5, sw: 2, se: 2 };
            let fill = if hot {
                color
            } else {
                with_alpha(color, 205)
            };
            p.rect_filled(bar, r, fill);
            if hot {
                p.rect_filled(bar.expand(2.0), CornerRadius { nw: 7, ne: 7, sw: 2, se: 2 }, with_alpha(color, 34));
                p.rect_filled(bar, r, color);
            }
        }
        p.text(
            pos2(cx, baseline_y - bh - 8.0),
            Align2::CENTER_BOTTOM,
            b.count.to_string(),
            font_mono(10.5),
            if b.count > 0 { TEXT } else { FAINT },
        );
        p.text(
            pos2(cx, rect.bottom() - 11.0),
            Align2::CENTER_CENTER,
            b.label.clone(),
            font_mono(9.2),
            if hot { TEXT } else { MUTED },
        );
    }

    if let Some(i) = hovered {
        if let Some(b) = buckets.get(i) {
            let cx = rect.left() + slot * (i as f32 + 0.5);
            let w = 148.0;
            let h = 40.0;
            let mut bx = cx + 10.0;
            if bx + w > rect.right() {
                bx = (cx - w - 10.0).max(rect.left());
            }
            let tip = Rect::from_min_size(pos2(bx, rect.top() - 4.0), vec2(w, h));
            tooltip_box(&p, tip);
            let color = if i < n / 2 { RED } else { GREEN };
            p.text(
                tip.left_top() + vec2(10.0, 12.0),
                Align2::LEFT_CENTER,
                format!("{}  ({} trade{})", b.label, b.count, if b.count == 1 { "" } else { "s" }),
                font_regular(10.2),
                MUTED,
            );
            p.text(
                tip.right_top() + vec2(-10.0, 12.0),
                Align2::RIGHT_CENTER,
                money_signed(b.net_pnl, currency),
                font_mono(11.0),
                color,
            );
        }
    }
}

/// Diverging daily P&L bars (one bar per trading day, sorted ascending by date).
pub fn daily_pnl_bars(ui: &mut Ui, days: &[CalendarDay], currency: &str) {
    let height = 150.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let p = ui.painter_at(rect);
    if days.is_empty() {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No trading days in this period",
            font_regular(12.0),
            MUTED,
        );
        return;
    }
    let pad_t = 14.0;
    let pad_b = 22.0;
    let mid_y = rect.top() + pad_t + (rect.height() - pad_t - pad_b) / 2.0;
    let half = (rect.height() - pad_t - pad_b) / 2.0;
    let max_abs = days
        .iter()
        .map(|d| d.pnl.abs())
        .fold(0.0f64, f64::max)
        .max(1e-9);

    p.line_segment(
        [pos2(rect.left(), mid_y), pos2(rect.right(), mid_y)],
        Stroke::new(1.0, with_alpha(BORDER_HI, 150)),
    );

    let n = days.len();
    let slot = rect.width() / n as f32;
    let bar_w = (slot * 0.62).clamp(2.0, 16.0);

    let hovered = resp.hover_pos().and_then(|m| {
        if m.y < rect.top() || m.y > rect.bottom() || m.x < rect.left() || m.x > rect.right() {
            None
        } else {
            Some((((m.x - rect.left()) / slot).floor() as usize).min(n - 1))
        }
    });

    // date labels: first, middle, last
    let mut label_idx: Vec<usize> = vec![0];
    if n > 2 {
        label_idx.push(n / 2);
    }
    if n > 1 {
        label_idx.push(n - 1);
    }
    for &i in &label_idx {
        let align = if i == 0 && n > 1 {
            Align2::LEFT_CENTER
        } else if i == n - 1 && n > 1 {
            Align2::RIGHT_CENTER
        } else {
            Align2::CENTER_CENTER
        };
        let txt = NaiveDate::parse_from_str(&days[i].date, "%Y-%m-%d")
            .map(|d| d.format("%d %b").to_string())
            .unwrap_or_else(|_| days[i].date.clone());
        let lx = match align {
            Align2::LEFT_CENTER => rect.left(),
            Align2::RIGHT_CENTER => rect.right(),
            _ => rect.left() + slot * (i as f32 + 0.5),
        };
        p.text(pos2(lx, rect.bottom() - 8.0), align, txt, font_mono(8.8), FAINT);
    }

    for (i, d) in days.iter().enumerate() {
        let cx = rect.left() + slot * (i as f32 + 0.5);
        let hgt = ((d.pnl.abs() / max_abs) as f32 * half).max(1.5);
        let color = pnl_color(d.pnl);
        let hot = hovered == Some(i);
        let bar = if d.pnl >= 0.0 {
            Rect::from_min_max(pos2(cx - bar_w / 2.0, mid_y - hgt), pos2(cx + bar_w / 2.0, mid_y))
        } else {
            Rect::from_min_max(pos2(cx - bar_w / 2.0, mid_y), pos2(cx + bar_w / 2.0, mid_y + hgt))
        };
        let r = CornerRadius::same((bar_w * 0.25).clamp(1.0, 3.0) as u8);
        p.rect_filled(bar, r, if hot { color } else { with_alpha(color, 205) });
        if hot {
            p.rect_stroke(bar.expand(1.5), r, Stroke::new(1.2, blend(color, Color32::WHITE, 0.35)), StrokeKind::Inside);
        }
    }

    // tooltip
    if let Some(i) = hovered {
        let d = &days[i];
        let pretty = NaiveDate::parse_from_str(&d.date, "%Y-%m-%d")
            .map(|x| x.format("%a, %d %b").to_string())
            .unwrap_or_else(|_| d.date.clone());
        let w = 172.0;
        let h = 54.0;
        let cx = rect.left() + slot * (i as f32 + 0.5);
        let mut bx = cx + 12.0;
        if bx + w > rect.right() {
            bx = (cx - w - 12.0).max(rect.left());
        }
        let by = (rect.top() - 2.0).max(rect.top());
        let tip = Rect::from_min_size(pos2(bx, by), vec2(w, h));
        tooltip_box(&p, tip);
        p.text(
            tip.left_top() + vec2(10.0, 7.0),
            Align2::LEFT_TOP,
            pretty,
            font_regular(10.2),
            MUTED,
        );
        p.text(
            tip.left_top() + vec2(10.0, 24.0),
            Align2::LEFT_TOP,
            money_signed(d.pnl, currency),
            font_mono(12.5),
            pnl_color(d.pnl),
        );
        p.text(
            tip.left_top() + vec2(w - 10.0, 27.0),
            Align2::RIGHT_TOP,
            format!("{}t", d.trades),
            font_mono(10.0),
            MUTED,
        );
    }
}

