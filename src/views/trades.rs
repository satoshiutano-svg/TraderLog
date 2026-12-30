//! Trades page: toolbar, trade table, trade ticket detail + journal editor.

use crate::app::App;
use crate::model::*;
use crate::theme::{self, *};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Layout, RichText, Sense, Stroke, StrokeKind,
    Ui,
};

fn filtered_indices(app: &App) -> Vec<usize> {
    let q = app.t_search.trim().to_ascii_lowercase();
    let mut idxs: Vec<usize> = app
        .trades
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            if let Some(sym) = &app.t_symbol {
                if &t.symbol != sym {
                    return false;
                }
            }
            if let Some(sd) = app.t_side {
                if t.side != sd {
                    return false;
                }
            }
            if let Some(r) = app.t_result {
                if t.result() != r {
                    return false;
                }
            }
            if let Some(su) = &app.t_setup {
                if t.setup.as_deref() != Some(su.as_str()) {
                    return false;
                }
            }
            if !q.is_empty() {
                let hay = format!(
                    "{} {} {} {}",
                    t.symbol,
                    t.setup.clone().unwrap_or_default(),
                    t.note.clone().unwrap_or_default(),
                    t.tags.join(" ")
                )
                .to_ascii_lowercase();
                if !hay.contains(&q) {
                    return false;
                }
            }
            true
        })
        .map(|(i, _)| i)
        .collect();
    idxs.sort_by_key(|&i| std::cmp::Reverse(app.trades[i].close_time));
    idxs
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let cur = app.currency.clone();
    let idxs = filtered_indices(app);

    // ---------- header ----------
    let count_txt = if idxs.len() == app.trades.len() {
        format!("{} closed trades", app.trades.len())
    } else {
        format!("{} of {} trades", idxs.len(), app.trades.len())
    };
    theme::page_header(ui, "History", "Trades", |ui| {
        ui.label(RichText::new(count_txt).font(font_regular(12.0)).color(MUTED));
    });
    ui.add_space(12.0);

    // ---------- filter toolbar ----------
    let syms = app.symbols.clone();
    let setups = app.setups.clone();
    let mut focus_resp: Option<egui::Response> = None;

    egui::Frame::new()
        .fill(blend(BG, SURFACE, 0.55))
        .stroke(Stroke::new(1.0, with_alpha(BORDER, 220)))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 7.0;
            // Row 1: search + result chips
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let resp = text_field(ui, &mut app.t_search, "Search symbol, setup, note…", 272.0);
                focus_resp = Some(resp);

                if chip(ui, "All", app.t_result.is_none(), ACCENT).clicked() {
                    app.t_result = None;
                }
                if chip(ui, "Wins", app.t_result == Some(ResultKind::Win), GREEN).clicked() {
                    app.t_result = if app.t_result == Some(ResultKind::Win) {
                        None
                    } else {
                        Some(ResultKind::Win)
                    };
                }
                if chip(ui, "Losses", app.t_result == Some(ResultKind::Loss), RED).clicked() {
                    app.t_result = if app.t_result == Some(ResultKind::Loss) {
                        None
                    } else {
                        Some(ResultKind::Loss)
                    };
                }
                if chip(ui, "BE", app.t_result == Some(ResultKind::Breakeven), YELLOW).clicked() {
                    app.t_result = if app.t_result == Some(ResultKind::Breakeven) {
                        None
                    } else {
                        Some(ResultKind::Breakeven)
                    };
                }
            });

            // Row 2: side + symbol/setup selects + reset
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if chip(ui, "Long", app.t_side == Some(Side::Long), GREEN).clicked() {
                    app.t_side = if app.t_side == Some(Side::Long) {
                        None
                    } else {
                        Some(Side::Long)
                    };
                }
                if chip(ui, "Short", app.t_side == Some(Side::Short), RED).clicked() {
                    app.t_side = if app.t_side == Some(Side::Short) {
                        None
                    } else {
                        Some(Side::Short)
                    };
                }

                // thin divider
                let (dr, _) = ui.allocate_exact_size(vec2(9.0, 26.0), Sense::hover());
                ui.painter().line_segment(
                    [pos2(dr.center().x, dr.center().y - 8.0), pos2(dr.center().x, dr.center().y + 8.0)],
                    Stroke::new(1.0, with_alpha(BORDER, 220)),
                );

                egui::ComboBox::from_id_salt("flt_symbol")
                    .width(104.0)
                    .selected_text(
                        RichText::new(app.t_symbol.clone().unwrap_or_else(|| "All symbols".into()))
                            .font(font_regular(12.0))
                            .color(if app.t_symbol.is_some() { TEXT } else { MUTED }),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut app.t_symbol, None, "All symbols");
                        for s in &syms {
                            ui.selectable_value(&mut app.t_symbol, Some(s.clone()), s);
                        }
                    });

                if !setups.is_empty() {
                    egui::ComboBox::from_id_salt("flt_setup")
                        .width(118.0)
                        .selected_text(
                            RichText::new(app.t_setup.clone().unwrap_or_else(|| "All setups".into()))
                                .font(font_regular(12.0))
                                .color(if app.t_setup.is_some() { TEXT } else { MUTED }),
                        )
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut app.t_setup, None, "All setups");
                            for s in &setups {
                                ui.selectable_value(&mut app.t_setup, Some(s.clone()), s);
                            }
                        });
                }

                let any_filter = !app.t_search.trim().is_empty()
                    || app.t_symbol.is_some()
                    || app.t_side.is_some()
                    || app.t_result.is_some()
                    || app.t_setup.is_some();
                if any_filter && ghost_button(ui, "Reset filters").clicked() {
                    app.t_search.clear();
                    app.t_symbol = None;
                    app.t_side = None;
                    app.t_result = None;
                    app.t_setup = None;
                }
            });
        });
    if app.focus_search {
        if let Some(r) = focus_resp {
            r.request_focus();
        }
        app.focus_search = false;
    }
    ui.add_space(12.0);

    // ---------- table + ticket ----------
    let in_detail = app
        .selected_trade
        .and_then(|id| app.trade_by_id(id))
        .cloned();
    let full_h = ui.available_height().max(160.0);
    let full_w = ui.available_width();
    let gap = 14.0;
    let detail_w = (full_w * 0.325).clamp(304.0, 368.0);
    let table_w = if in_detail.is_some() {
        (full_w - detail_w - gap).max(280.0)
    } else {
        full_w
    };
    let tz = app.tz_offset_mins;
    let mut clicked: Option<i64> = None;

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.horizontal_top(|ui| {
            egui::Frame::new()
                .fill(SURFACE)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(egui::Margin {
                    left: 12,
                    right: 12,
                    top: 10,
                    bottom: 10,
                })
                .shadow(egui::epaint::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_rgba_premultiplied(0, 0, 0, 56),
                })
                .show(ui, |ui| {
                    let inner_w = (table_w - 24.0).max(100.0);
                    let inner_h = (full_h - 20.0).max(80.0);
                    ui.set_width(inner_w);
                    ui.set_height(inner_h);
                    ui.vertical(|ui| {
                        ui.set_width(inner_w);
                        ui.set_height(inner_h);
                        paint_header(ui, inner_w);
                        ui.add_space(2.0);
                        if idxs.is_empty() {
                            ui.add_space(44.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("No trades match these filters").font(font_medium(14.0)).color(TEXT));
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("Try a different search or reset the filters above")
                                        .font(font_regular(11.8))
                                        .color(MUTED),
                                );
                            });
                        } else {
                            let scroll_h = (inner_h - 30.0).max(80.0);
                            egui::ScrollArea::vertical()
                                .id_salt("trades_scroll")
                                .max_height(scroll_h)
                                .auto_shrink([false, false])
                                .show_rows(ui, 38.0, idxs.len(), |ui, range| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    for &i in &idxs[range] {
                                        let t = &app.trades[i];
                                        let sel = app.selected_trade == Some(t.id);
                                        let resp = paint_row(ui, t, tz, &cur, sel, inner_w);
                                        if resp.clicked() {
                                            clicked = Some(t.id);
                                        }
                                    }
                                });
                        }
                    });
                });

            if let Some(t) = &in_detail {
                detail_panel(app, ui, t, &cur, detail_w, full_h);
            }
        });
    });

    if let Some(id) = clicked {
        if app.selected_trade == Some(id) {
            app.selected_trade = None;
        } else {
            app.select_trade(id);
        }
    }
}

// ---------- table columns (responsive) ----------

#[derive(Clone, Copy)]
struct TableCols {
    pnl_w: f32,
    r_w: f32,
    hold_w: f32,
    exit_w: f32,
    entry_w: f32,
    lots_w: f32,
    show_r: bool,
    show_hold: bool,
    show_exit: bool,
    show_entry: bool,
    show_lots: bool,
    show_setup: bool,
    setup_x: f32,
    setup_w: f32,
}

const COL_PAD: f32 = 8.0;
const COL_TIME: f32 = 98.0;
const COL_SYMBOL: f32 = 72.0;
const COL_SIDE: f32 = 60.0;

fn cols_for(w: f32) -> TableCols {
    let left_end = COL_PAD + COL_TIME + COL_SYMBOL + COL_SIDE;
    let mut c = TableCols {
        pnl_w: 88.0,
        r_w: 46.0,
        hold_w: 56.0,
        exit_w: 68.0,
        entry_w: 68.0,
        lots_w: 42.0,
        show_r: false,
        show_hold: false,
        show_exit: false,
        show_entry: false,
        show_lots: false,
        show_setup: false,
        setup_x: 0.0,
        setup_w: 0.0,
    };
    let mut budget = w - left_end - COL_PAD - c.pnl_w;
    if budget >= c.r_w {
        c.show_r = true;
        budget -= c.r_w;
    }
    if budget >= c.hold_w {
        c.show_hold = true;
        budget -= c.hold_w;
    }
    if budget >= c.exit_w {
        c.show_exit = true;
        budget -= c.exit_w;
    }
    if budget >= c.entry_w {
        c.show_entry = true;
        budget -= c.entry_w;
    }
    if budget >= c.lots_w {
        c.show_lots = true;
        budget -= c.lots_w;
    }
    if budget >= 64.0 {
        c.show_setup = true;
        c.setup_x = left_end + 2.0;
        c.setup_w = budget - 8.0;
    }
    c
}

fn paint_header(ui: &mut Ui, w: f32) {
    let c = cols_for(w);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    let p = ui.painter_at(rect);
    let cy = rect.center().y;
    let f = font_medium(8.8);
    let col = FAINT;
    let mut x = rect.left() + COL_PAD;
    p.text(pos2(x, cy), Align2::LEFT_CENTER, "CLOSED", f.clone(), col);
    x += COL_TIME;
    p.text(pos2(x, cy), Align2::LEFT_CENTER, "SYMBOL", f.clone(), col);
    x += COL_SYMBOL;
    p.text(pos2(x, cy), Align2::LEFT_CENTER, "SIDE", f.clone(), col);
    if c.show_setup {
        p.text(pos2(rect.left() + c.setup_x, cy), Align2::LEFT_CENTER, "SETUP", f.clone(), col);
    }

    let mut xr = rect.right() - COL_PAD;
    p.text(pos2(xr, cy), Align2::RIGHT_CENTER, "P&L", f.clone(), col);
    xr -= c.pnl_w;
    if c.show_r {
        p.text(pos2(xr, cy), Align2::RIGHT_CENTER, "R", f.clone(), col);
        xr -= c.r_w;
    }
    if c.show_hold {
        p.text(pos2(xr, cy), Align2::RIGHT_CENTER, "HOLD", f.clone(), col);
        xr -= c.hold_w;
    }
    if c.show_exit {
        p.text(pos2(xr, cy), Align2::RIGHT_CENTER, "EXIT", f.clone(), col);
        xr -= c.exit_w;
    }
    if c.show_entry {
        p.text(pos2(xr, cy), Align2::RIGHT_CENTER, "ENTRY", f.clone(), col);
        xr -= c.entry_w;
    }
    if c.show_lots {
        p.text(pos2(xr, cy), Align2::RIGHT_CENTER, "LOTS", f, col);
    }
    p.line_segment(
        [pos2(rect.left() + 2.0, rect.bottom()), pos2(rect.right() - 2.0, rect.bottom())],
        Stroke::new(1.0, with_alpha(BORDER, 200)),
    );
}

fn paint_row(
    ui: &mut Ui,
    t: &Trade,
    tz: i32,
    cur: &str,
    selected: bool,
    w: f32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("row-hov"), resp.hovered(), 0.12);
    let p = ui.painter_at(rect);
    let radius = CornerRadius::same(8);
    if selected {
        p.rect_filled(rect, radius, blend(SURFACE, ACCENT, 0.15));
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, blend(BORDER, ACCENT, 0.45)),
            StrokeKind::Inside,
        );
        let bar = egui::Rect::from_center_size(
            pos2(rect.left() + 1.5, rect.center().y),
            vec2(3.0, 20.0),
        );
        p.rect_filled(bar, CornerRadius::same(2), ACCENT);
    } else if hover > 0.01 {
        p.rect_filled(rect, radius, blend(SURFACE, SURFACE_2, hover));
    }
    let c = cols_for(w);
    let cy = rect.center().y;

    // left columns
    let mut x = rect.left() + COL_PAD + 4.0;
    p.text(
        pos2(x, cy),
        Align2::LEFT_CENTER,
        dt_short(t.close_time, tz),
        font_mono(10.4),
        MUTED,
    );
    x += COL_TIME;
    p.text(pos2(x, cy), Align2::LEFT_CENTER, &t.symbol, font_medium(12.4), TEXT);
    x += COL_SYMBOL;
    let sc = side_color(t.side);
    badge(&p, pos2(x, cy - 9.5), t.side.label(), sc, with_alpha(sc, 24));

    // right columns
    let mut xr = rect.right() - COL_PAD - 2.0;
    p.text(
        pos2(xr, cy),
        Align2::RIGHT_CENTER,
        money_signed(t.pnl, cur),
        font_mono(12.0),
        pnl_color(t.pnl),
    );
    xr -= c.pnl_w;
    if c.show_r {
        let rtxt = t.r_multiple.map(r_mult).unwrap_or_else(|| "—".into());
        p.text(
            pos2(xr, cy),
            Align2::RIGHT_CENTER,
            rtxt,
            font_mono(11.2),
            pnl_color(t.r_multiple.unwrap_or(0.0)),
        );
        xr -= c.r_w;
    }
    if c.show_hold {
        p.text(
            pos2(xr, cy),
            Align2::RIGHT_CENTER,
            duration(t.duration_secs),
            font_regular(11.2),
            MUTED,
        );
        xr -= c.hold_w;
    }
    if c.show_exit {
        p.text(
            pos2(xr, cy),
            Align2::RIGHT_CENTER,
            price(t.exit_price, &t.symbol),
            font_mono(10.8),
            TEXT,
        );
        xr -= c.exit_w;
    }
    if c.show_entry {
        p.text(
            pos2(xr, cy),
            Align2::RIGHT_CENTER,
            price(t.entry_price, &t.symbol),
            font_mono(10.8),
            MUTED,
        );
        xr -= c.entry_w;
    }
    if c.show_lots {
        p.text(
            pos2(xr, cy),
            Align2::RIGHT_CENTER,
            format!("{:.2}", t.volume),
            font_mono(10.8),
            MUTED,
        );
    }
    if c.show_setup && c.setup_w > 20.0 {
        let txt = fit_text(
            &p,
            t.setup.as_deref().unwrap_or("—"),
            font_regular(11.4),
            c.setup_w,
        );
        p.text(
            pos2(rect.left() + c.setup_x, cy),
            Align2::LEFT_CENTER,
            txt,
            font_regular(11.4),
            MUTED,
        );
    }
    // subtle row divider
    if !selected {
        p.line_segment(
            [pos2(rect.left() + 6.0, rect.bottom() + 0.5), pos2(rect.right() - 6.0, rect.bottom() + 0.5)],
            Stroke::new(1.0, with_alpha(BORDER, 46)),
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------- trade ticket (detail panel) ----------

fn field_label(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text.to_uppercase()).font(font_medium(9.0)).color(FAINT));
}

fn facts_grid(ui: &mut Ui, t: &Trade, tz: i32, cur: &str) {
    let rows: [((&str, String, Color32), (&str, String, Color32)); 6] = [
        (
            ("Entry", price(t.entry_price, &t.symbol), TEXT),
            ("Exit", price(t.exit_price, &t.symbol), TEXT),
        ),
        (
            (
                "Stop loss",
                t.sl.map(|v| price(v, &t.symbol)).unwrap_or_else(|| "—".into()),
                MUTED,
            ),
            (
                "Take profit",
                t.tp.map(|v| price(v, &t.symbol)).unwrap_or_else(|| "—".into()),
                MUTED,
            ),
        ),
        (
            ("Volume", format!("{:.2} lots", t.volume), TEXT),
            (
                "R multiple",
                t.r_multiple.map(r_mult).unwrap_or_else(|| "—".into()),
                pnl_color(t.r_multiple.unwrap_or(0.0)),
            ),
        ),
        (
            (
                "Pips",
                t.pips.map(|v| format!("{:+.1}", v)).unwrap_or_else(|| "—".into()),
                if t.pips.unwrap_or(0.0) >= 0.0 { TEXT } else { RED },
            ),
            ("Hold time", duration(t.duration_secs), TEXT),
        ),
        (
            ("Opened", dt_short(t.open_time, tz), MUTED),
            ("Closed", dt_short(t.close_time, tz), MUTED),
        ),
        (
            (
                "Gross P&L",
                money_signed(t.gross_profit, cur),
                pnl_color(t.gross_profit),
            ),
            (
                "Costs",
                money_signed(t.commission + t.swap + t.fee, cur),
                MUTED,
            ),
        ),
    ];
    let row_h = 40.0;
    let total_h = row_h * rows.len() as f32 + 24.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), total_h), Sense::hover());
    let p = ui.painter_at(rect);
    let col_w = (rect.width() - 12.0) / 2.0;
    for (i, (left, right)) in rows.iter().enumerate() {
        let y = rect.top() + row_h * i as f32;
        if i > 0 {
            p.line_segment(
                [pos2(rect.left(), y), pos2(rect.right(), y)],
                Stroke::new(1.0, with_alpha(BORDER, 60)),
            );
        }
        for (j, (label, value, color)) in [left, right].iter().enumerate() {
            let x = rect.left() + (col_w + 12.0) * j as f32;
            p.text(
                pos2(x, y + 11.0),
                Align2::LEFT_CENTER,
                label.to_uppercase(),
                font_medium(8.4),
                FAINT,
            );
            let val = fit_text(&p, value, font_mono(11.8), col_w);
            p.text(pos2(x, y + 27.0), Align2::LEFT_CENTER, val, font_mono(11.8), *color);
        }
    }
    // position id line
    let y = rect.bottom() - 10.0;
    p.text(pos2(rect.left(), y), Align2::LEFT_CENTER, "POSITION ID", font_medium(8.4), FAINT);
    p.text(
        pos2(rect.right(), y),
        Align2::RIGHT_CENTER,
        &t.position_id,
        font_mono(9.8),
        FAINT,
    );
}

fn detail_panel(app: &mut App, ui: &mut Ui, t: &Trade, cur: &str, w: f32, h: f32) {
    card_col_h(ui, w, h, |ui| {
        let mut d_scroll = egui::ScrollArea::vertical()
            .id_salt("detail_scroll")
            .auto_shrink([false, false]);
        if let Ok(v) = std::env::var("TRADERLOG_SCROLL") {
            if let Ok(off) = v.trim().parse::<f32>() {
                d_scroll = d_scroll.vertical_scroll_offset(off);
            }
        }
        d_scroll.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(RichText::new(&t.symbol).font(font_bold(21.0)).color(TEXT));
                    let sc = side_color(t.side);
                    pill(ui, t.side.label(), sc, with_alpha(sc, 26));
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if close_button(ui).clicked() {
                            app.selected_trade = None;
                        }
                    });
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new(money_signed(t.pnl, cur))
                        .font(font_bold(30.0))
                        .color(pnl_color(t.pnl)),
                );
                ui.label(
                    RichText::new(format!("Closed {}", dt_long(t.close_time, app.tz_offset_mins)))
                        .font(font_regular(11.2))
                        .color(MUTED),
                );
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if let Some(r) = t.r_multiple {
                        let rc = pnl_color(r);
                        pill(ui, &r_mult(r), rc, with_alpha(rc, 26));
                    }
                    if let Some(p) = t.pips {
                        let pc = if p >= 0.0 { GREEN } else { RED };
                        pill(ui, &format!("{:+.1} pips", p), pc, with_alpha(pc, 22));
                    }
                    if t.duration_secs > 0 {
                        pill(ui, &format!("held {}", duration(t.duration_secs)), MUTED, with_alpha(SURFACE_2, 255));
                    }
                });

                ui.add_space(4.0);
                hline(ui);
                facts_grid(ui, t, app.tz_offset_mins, cur);
                hline(ui);

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    section_title(ui, "Journal");
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("Trade notes").font(font_regular(10.8)).color(FAINT));
                    });
                });

                field_label(ui, "Setup");
                let fw = ui.available_width();
                text_field(ui, &mut app.edit_setup, "e.g. ORB Breakout", fw);
                let setups = app.setups.clone();
                if !setups.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                        for s in &setups {
                            let sel = app.edit_setup == *s;
                            if chip(ui, s, sel, ACCENT).clicked() {
                                app.edit_setup = if sel { String::new() } else { s.clone() };
                            }
                        }
                    });
                }

                field_label(ui, "Emotion");
                text_field(ui, &mut app.edit_emotion, "Calm, FOMO, Revenge…", fw);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                    for e in crate::demo::EMOTIONS {
                        let sel = app.edit_emotion == e;
                        if chip(ui, e, sel, PURPLE).clicked() {
                            app.edit_emotion = if sel { String::new() } else { e.to_string() };
                        }
                    }
                });

                field_label(ui, "Rating");
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    star_rating(ui, &mut app.edit_rating);
                    if app.edit_rating > 0 {
                        ui.label(
                            RichText::new(format!("{} / 5", app.edit_rating))
                                .font(font_mono(10.8))
                                .color(MUTED),
                        );
                    } else {
                        ui.label(RichText::new("unrated").font(font_regular(10.8)).color(FAINT));
                    }
                });

                field_label(ui, "Tags");
                text_field(ui, &mut app.edit_tags, "A+ setup, News day", fw);

                field_label(ui, "Note");
                text_area(
                    ui,
                    &mut app.edit_note,
                    "What did you see? What did you do right or wrong?",
                    4,
                );

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if primary_button(ui, "Save journal").clicked() {
                        app.save_selected_meta();
                    }
                    if !app.meta_status.is_empty() {
                        let ok = !app.meta_status.to_ascii_lowercase().contains("fail");
                        ui.label(
                            RichText::new(&app.meta_status)
                                .font(font_regular(11.5))
                                .color(if ok { GREEN } else { RED }),
                        );
                    }
                });
                ui.add_space(6.0);
            });
    });
}
