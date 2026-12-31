//! Trades page: single-row filter toolbar, virtualized table, detail panel + journal editor.

use crate::app::{App, Page, TradeSort};
use crate::model::*;
use crate::theme::{self, *};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Layout, Margin, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, Ui,
};

// ---------- page ----------

pub fn show(app: &mut App, ui: &mut Ui) {
    let cur = app.currency.clone();
    let total = app.trades.len();

    // ---------- header ----------
    let shown_now = app.trade_rows().len();
    let count_txt = if total == 0 || shown_now == total {
        format!("{total} trade{}", if total == 1 { "" } else { "s" })
    } else {
        format!("{shown_now} / {total}")
    };
    theme::page_header(
        ui,
        "History",
        "Trades",
        "Closed positions, filters and notes.",
        |ui| {
            if total > 0 {
                ui.label(
                    RichText::new(&count_txt)
                        .font(font_mono(11.0))
                        .color(FAINT),
                )
                .on_hover_text("Shown / total closed trades");
            }
        },
    );
    ui.add_space(12.0);

    // ---------- empty account ----------
    if total == 0 {
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if empty_state(
                ui,
                Icon::Trades,
                "No trades yet",
                "Connect your MT5 account for read-only live sync, or import an MT5 statement from Accounts.",
                Some("Go to Accounts"),
            ) {
                app.page = Page::Sync;
            }
        });
        return;
    }

    // ---------- filter toolbar (single row) ----------
    let syms = app.symbols.clone();
    let setups = app.setups.clone();
    let mut focus_resp: Option<egui::Response> = None;
    let mut filters_changed = false;
    let any_before = any_filter(app);

    let wide = ui.available_width() >= 780.0;
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(R_CARD))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let results = [ResultKind::Win, ResultKind::Loss, ResultKind::Breakeven];
            let sides = [Side::Long, Side::Short];
            let periods: Vec<Period> = Period::ALL
                .iter()
                .copied()
                .filter(|p| *p != Period::All)
                .collect();
            if app.t_search.contains('\n') {
                app.t_search = app.t_search.replace('\n', " ");
            }
            if wide {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    let fixed = 108.0 + 100.0 + 92.0 + 108.0 + 84.0 + 6.0 * 6.0 + 30.0;
                    let sw = (ui.available_width() - fixed).clamp(150.0, 360.0);
                    let resp = search_input(ui, &mut app.t_search, "Search…", sw);
                    focus_resp = Some(resp);
                    let mut sym = app.t_symbol.clone();
                    if filter_select(ui, "flt_symbol", 108.0, &mut sym, "Symbol", &syms, |s| s.clone()) {
                        app.t_symbol = sym;
                        filters_changed = true;
                    }
                    let mut res = app.t_result;
                    if filter_select(ui, "flt_result", 100.0, &mut res, "Result", &results, |r| {
                        match r {
                            ResultKind::Win => "Win".into(),
                            ResultKind::Loss => "Loss".into(),
                            ResultKind::Breakeven => "BE".into(),
                        }
                    }) {
                        app.t_result = res;
                        filters_changed = true;
                    }
                    let mut side = app.t_side;
                    if filter_select(ui, "flt_side", 92.0, &mut side, "Side", &sides, |s| {
                        match s {
                            Side::Long => "Long".into(),
                            Side::Short => "Short".into(),
                        }
                    }) {
                        app.t_side = side;
                        filters_changed = true;
                    }
                    let mut setup = app.t_setup.clone();
                    if filter_select(ui, "flt_setup", 108.0, &mut setup, "Setup", &setups, |s| {
                        s.clone()
                    }) {
                        app.t_setup = setup;
                        filters_changed = true;
                    }
                    let mut per = if app.t_period == Period::All { None } else { Some(app.t_period) };
                    if filter_select(ui, "flt_period", 84.0, &mut per, "All time", &periods, |p| {
                        p.label().to_string()
                    }) {
                        app.t_period = per.unwrap_or(Period::All);
                        filters_changed = true;
                    }
                    if any_before
                        && icon_button(ui, Icon::Refresh, "Reset filters").clicked()
                    {
                        clear_filters(app);
                        filters_changed = true;
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    let period_w = 104.0;
                    let filters_w = 104.0;
                    let sw = (ui.available_width() - period_w - filters_w - 14.0).max(120.0);
                    let resp = search_input(ui, &mut app.t_search, "Search…", sw);
                    focus_resp = Some(resp);
                    let mut per = if app.t_period == Period::All { None } else { Some(app.t_period) };
                    if filter_select(ui, "flt_period_n", period_w, &mut per, "All time", &periods, |p| {
                        p.label().to_string()
                    }) {
                        app.t_period = per.unwrap_or(Period::All);
                        filters_changed = true;
                    }
                    let n_active = active_filter_count(app);
                    let label = if n_active > 0 {
                        format!("Filters · {n_active}")
                    } else {
                        "Filters".to_string()
                    };
                    let btn = soft_button_sized(
                        ui,
                        &label,
                        if n_active > 0 { ACCENT } else { MUTED },
                        filters_w,
                        34.0,
                        true,
                    )
                    .on_hover_text("Symbol, result, side and setup filters");
                    let _ = egui::Popup::from_toggle_button_response(&btn)
                        .gap(6.0)
                        .width(236.0)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
                            field_label(ui, "Symbol");
                            let mut sym = app.t_symbol.clone();
                            if filter_select(ui, "flt_symbol_n", 212.0, &mut sym, "All symbols", &syms, |s| s.clone()) {
                                app.t_symbol = sym;
                                filters_changed = true;
                            }
                            field_label(ui, "Result");
                            let mut res = app.t_result;
                            if filter_select(ui, "flt_result_n", 212.0, &mut res, "All results", &results, |r| {
                                match r {
                                    ResultKind::Win => "Win".into(),
                                    ResultKind::Loss => "Loss".into(),
                                    ResultKind::Breakeven => "BE".into(),
                                }
                            }) {
                                app.t_result = res;
                                filters_changed = true;
                            }
                            field_label(ui, "Side");
                            let mut side = app.t_side;
                            if filter_select(ui, "flt_side_n", 212.0, &mut side, "Long & short", &sides, |s| {
                                match s {
                                    Side::Long => "Long".into(),
                                    Side::Short => "Short".into(),
                                }
                            }) {
                                app.t_side = side;
                                filters_changed = true;
                            }
                            field_label(ui, "Setup");
                            let mut setup = app.t_setup.clone();
                            if filter_select(ui, "flt_setup_n", 212.0, &mut setup, "All setups", &setups, |s| s.clone()) {
                                app.t_setup = setup;
                                filters_changed = true;
                            }
                        });
                });
                if active_filter_count(app) > 0 {
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        if let Some(s) = app.t_symbol.clone() {
                            if chip(ui, &format!("Symbol: {s}  ×"), true, ACCENT).clicked() {
                                app.t_symbol = None;
                                filters_changed = true;
                            }
                        }
                        if let Some(r) = app.t_result {
                            let lbl = match r {
                                ResultKind::Win => "Win",
                                ResultKind::Loss => "Loss",
                                ResultKind::Breakeven => "BE",
                            };
                            if chip(ui, &format!("Result: {lbl}  ×"), true, ACCENT).clicked() {
                                app.t_result = None;
                                filters_changed = true;
                            }
                        }
                        if let Some(s) = app.t_side {
                            let lbl = match s {
                                Side::Long => "Long",
                                Side::Short => "Short",
                            };
                            if chip(ui, &format!("Side: {lbl}  ×"), true, ACCENT).clicked() {
                                app.t_side = None;
                                filters_changed = true;
                            }
                        }
                        if let Some(s) = app.t_setup.clone() {
                            if chip(ui, &format!("Setup: {s}  ×"), true, ACCENT).clicked() {
                                app.t_setup = None;
                                filters_changed = true;
                            }
                        }
                        if ghost_button(ui, "Clear all").clicked() {
                            clear_filters(app);
                            filters_changed = true;
                        }
                    });
                }
            }
        });
    if filters_changed {
        app.invalidate_trades();
    }
    if app.focus_search {
        if let Some(r) = focus_resp {
            r.request_focus();
        }
        app.focus_search = false;
    }
    ui.add_space(12.0);

    // ---------- table + detail ----------
    let idxs: Vec<usize> = app.trade_rows().to_vec();
    // If active filters hide the selected trade, close the detail panel so table and
    // inspector never disagree about what is being viewed.
    if let Some(sel) = app.selected_trade {
        if !idxs.iter().any(|&i| app.trades[i].id == sel) {
            app.selected_trade = None;
        }
    }
    let in_detail = app
        .selected_trade
        .and_then(|id| app.trade_by_id(id))
        .cloned();
    let full_h = ui.available_height().max(180.0);
    let full_w = ui.available_width();
    let gap = 14.0;
    let detail_w = (full_w * 0.34).clamp(320.0, 404.0);
    let table_w = if in_detail.is_some() {
        (full_w - detail_w - gap).max(280.0)
    } else {
        full_w
    };
    let tz = app.tz_offset_mins;
    let mut clicked: Option<i64> = None;
    let mut reset_from_table = false;
    let mut sort_click: Option<TradeSort> = None;

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(table_w, full_h),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    card_col_h(ui, table_w, full_h, |ui| {
                        let inner_w = ui.available_width();
                        if let Some(col) =
                            paint_header(ui, inner_w, app.t_sort, app.t_sort_desc)
                        {
                            sort_click = Some(col);
                        }
                        ui.add_space(2.0);
                        if idxs.is_empty() {
                            ui.add_space(44.0);
                            ui.vertical_centered(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                                let p = ui.painter_at(r);
                                p.rect_filled(r, CornerRadius::same(10), SURFACE_2);
                                p.rect_stroke(
                                    r,
                                    CornerRadius::same(10),
                                    Stroke::new(1.0, BORDER),
                                    StrokeKind::Inside,
                                );
                                theme::icon(&p, r.center(), Icon::Search, MUTED);
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new("No trades match these filters")
                                        .font(font_medium(14.0))
                                        .color(TEXT),
                                );
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new("Try a wider period or clear the filters.")
                                        .font(font_regular(12.0))
                                        .color(MUTED),
                                );
                                ui.add_space(12.0);
                                if soft_button(ui, "Reset filters", ACCENT).clicked() {
                                    reset_from_table = true;
                                }
                            });
                        } else {
                            let scroll_h = (ui.available_height()).max(80.0);
                            let mut scroll = egui::ScrollArea::vertical()
                                .id_salt("trades_scroll")
                                .max_height(scroll_h)
                                .auto_shrink([false, false]);
                            if let Some(row) = app.t_reveal.take() {
                                // Keep the newly selected row roughly centered in the table.
                                let row = row.min(idxs.len().saturating_sub(1));
                                let off =
                                    (row as f32 * 38.0 - scroll_h * 0.5 + 19.0).max(0.0);
                                scroll = scroll.vertical_scroll_offset(off);
                            } else if let Some(v) = crate::qa::var("TRADERLOG_SCROLL") {
                                if let Ok(off) = v.trim().parse::<f32>() {
                                    scroll = scroll.vertical_scroll_offset(off);
                                }
                            }
                            scroll.show_rows(ui, 38.0, idxs.len(), |ui, range| {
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
                },
            );

            if let Some(t) = &in_detail {
                ui.allocate_ui_with_layout(
                    vec2(detail_w, full_h),
                    Layout::top_down(egui::Align::Min),
                    |ui| {
                        detail_panel(app, ui, t, &cur, detail_w, full_h);
                    },
                );
            }
        });
    });

    if reset_from_table {
        clear_filters(app);
    }
    if let Some(col) = sort_click {
        app.toggle_trade_sort(col);
    }
    if let Some(id) = clicked {
        if app.selected_trade == Some(id) {
            app.selected_trade = None;
        } else {
            app.select_trade(id);
        }
    }
}

fn any_filter(app: &App) -> bool {
    !app.t_search.trim().is_empty()
        || app.t_symbol.is_some()
        || app.t_side.is_some()
        || app.t_result.is_some()
        || app.t_setup.is_some()
        || app.t_period != Period::All
}

fn clear_filters(app: &mut App) {
    app.t_search.clear();
    app.t_symbol = None;
    app.t_side = None;
    app.t_result = None;
    app.t_setup = None;
    app.t_period = Period::All;
    app.invalidate_trades();
}

/// Number of active dropdown filters (search and period are shown separately).
fn active_filter_count(app: &App) -> usize {
    [
        app.t_symbol.is_some(),
        app.t_result.is_some(),
        app.t_side.is_some(),
        app.t_setup.is_some(),
    ]
    .iter()
    .filter(|b| **b)
    .count()
}

/// Toolbar search input with a leading search icon and focus ring.
fn search_input(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> egui::Response {
    let resp = ui.add(
        egui::TextEdit::singleline(value)
            .frame(
                egui::Frame::new()
                    .fill(FIELD)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(CornerRadius::same(R_CTRL))
                    .inner_margin(Margin {
                        left: 28,
                        right: 10,
                        top: 7,
                        bottom: 7,
                    }),
            )
            .hint_text(RichText::new(hint).font(font_regular(12.5)).color(FAINT))
            .font(font_regular(13.0))
            .text_color(TEXT)
            .desired_width((width - 38.0).max(80.0)),
    );
    let p = ui.painter();
    theme::icon(
        p,
        pos2(resp.rect.left() + 13.0, resp.rect.center().y),
        Icon::Search,
        if resp.has_focus() { ACCENT } else { FAINT },
    );
    if resp.has_focus() {
        p.rect_stroke(
            resp.rect.expand(1.0),
            CornerRadius::same(R_CTRL),
            Stroke::new(2.0, with_alpha(ACCENT, 118)),
            StrokeKind::Outside,
        );
    } else if resp.hovered() {
        p.rect_stroke(
            resp.rect,
            CornerRadius::same(R_CTRL),
            Stroke::new(1.0, BORDER_HI),
            StrokeKind::Inside,
        );
    }
    resp
}

/// Compact dropdown filter. Returns true when the selection changed.
fn filter_select<T: Clone + PartialEq>(
    ui: &mut Ui,
    id_salt: &str,
    width: f32,
    current: &mut Option<T>,
    all_label: &str,
    options: &[T],
    label: impl Fn(&T) -> String,
) -> bool {
    let before = current.clone();
    let text = match current.as_ref() {
        Some(v) => label(v),
        None => all_label.to_string(),
    };
    let active = current.is_some();
    egui::ComboBox::from_id_salt(id_salt)
        .width(width)
        .selected_text(
            RichText::new(text)
                .font(font_medium(12.0))
                .color(if active { ACCENT } else { MUTED }),
        )
        .show_ui(ui, |ui| {
            ui.set_min_width(width);
            ui.selectable_value(current, None, all_label);
            for opt in options {
                ui.selectable_value(current, Some(opt.clone()), label(opt));
            }
        });
    *current != before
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

const ROW_PAD: f32 = 8.0;
const DOT_COL: f32 = 10.0;
const COL_TIME: f32 = 86.0;
const COL_SYMBOL: f32 = 64.0;
const COL_SIDE: f32 = 54.0;

fn cols_for(w: f32) -> TableCols {
    let left_end = ROW_PAD + DOT_COL + COL_TIME + COL_SYMBOL + COL_SIDE;
    let mut c = TableCols {
        pnl_w: 86.0,
        r_w: 44.0,
        hold_w: 54.0,
        exit_w: 66.0,
        entry_w: 66.0,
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
    let mut budget = w - left_end - ROW_PAD - c.pnl_w;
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

fn paint_header(ui: &mut Ui, w: f32, sort: TradeSort, desc: bool) -> Option<TradeSort> {
    let c = cols_for(w);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
    let p = ui.painter_at(rect);
    let cy = rect.center().y;
    let f = font_medium(10.0);
    let col = FAINT;
    let mut clicked: Option<TradeSort> = None;
    let mut x = rect.left() + ROW_PAD + DOT_COL;
    let r_closed = Rect::from_min_max(
        pos2(x - 4.0, rect.top()),
        pos2(x + COL_TIME - 6.0, rect.bottom()),
    );
    if sort_cell(ui, &p, r_closed, "Closed", false, TradeSort::Closed, sort, desc) {
        clicked = Some(TradeSort::Closed);
    }
    x += COL_TIME;
    let r_sym = Rect::from_min_max(
        pos2(x - 4.0, rect.top()),
        pos2(x + COL_SYMBOL - 4.0, rect.bottom()),
    );
    if sort_cell(ui, &p, r_sym, "Symbol", false, TradeSort::Symbol, sort, desc) {
        clicked = Some(TradeSort::Symbol);
    }
    x += COL_SYMBOL;
    p.text(pos2(x, cy), Align2::LEFT_CENTER, tracked("Side"), f.clone(), col);
    if c.show_setup {
        p.text(
            pos2(rect.left() + c.setup_x, cy),
            Align2::LEFT_CENTER,
            tracked("Setup"),
            f.clone(),
            col,
        );
    }

    let mut xr = rect.right() - ROW_PAD;
    let r_pnl = Rect::from_min_max(pos2(xr - c.pnl_w, rect.top()), pos2(xr, rect.bottom()));
    if sort_cell(ui, &p, r_pnl, "P&L", true, TradeSort::Pnl, sort, desc) {
        clicked = Some(TradeSort::Pnl);
    }
    xr -= c.pnl_w;
    if c.show_r {
        let r_r = Rect::from_min_max(pos2(xr - c.r_w, rect.top()), pos2(xr, rect.bottom()));
        if sort_cell(ui, &p, r_r, "R", true, TradeSort::R, sort, desc) {
            clicked = Some(TradeSort::R);
        }
        xr -= c.r_w;
    }
    if c.show_hold {
        p.text(pos2(xr, cy), Align2::RIGHT_CENTER, tracked("Hold"), f.clone(), col);
        xr -= c.hold_w;
    }
    if c.show_exit {
        p.text(pos2(xr, cy), Align2::RIGHT_CENTER, tracked("Exit"), f.clone(), col);
        xr -= c.exit_w;
    }
    if c.show_entry {
        p.text(pos2(xr, cy), Align2::RIGHT_CENTER, tracked("Entry"), f.clone(), col);
        xr -= c.entry_w;
    }
    if c.show_lots {
        p.text(pos2(xr, cy), Align2::RIGHT_CENTER, tracked("Lots"), f, col);
    }
    p.line_segment(
        [
            pos2(rect.left() + 2.0, rect.bottom()),
            pos2(rect.right() - 2.0, rect.bottom()),
        ],
        Stroke::new(1.0, with_alpha(BORDER, 200)),
    );
    clicked
}

#[allow(clippy::too_many_arguments)]
fn sort_cell(
    ui: &mut Ui,
    p: &egui::Painter,
    rect: Rect,
    label: &str,
    align_right: bool,
    key: TradeSort,
    cur: TradeSort,
    desc: bool,
) -> bool {
    let active = key == cur;
    let resp = ui.interact(rect, ui.scope_id().with(("th", key as u8)), Sense::click());
    let hover = anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let col = if active {
        TEXT
    } else {
        blend(FAINT, TEXT, hover)
    };
    let g = p.layout_no_wrap(tracked(label), font_medium(10.0), col);
    let cy = rect.center().y;
    let arrow_w = if active { 11.0 } else { 0.0 };
    let x = if align_right {
        rect.right() - g.size().x - arrow_w
    } else {
        rect.left()
    };
    p.galley(pos2(x, cy - g.size().y / 2.0), g, col);
    if active {
        let cx = if align_right {
            rect.right() - 4.0
        } else {
            x + p
                .layout_no_wrap(tracked(label), font_medium(10.0), col)
                .size()
                .x
                + 10.0
        };
        let tri = if desc {
            vec![
                pos2(cx - 3.0, cy - 1.5),
                pos2(cx + 3.0, cy - 1.5),
                pos2(cx, cy + 2.5),
            ]
        } else {
            vec![
                pos2(cx - 3.0, cy + 1.5),
                pos2(cx + 3.0, cy + 1.5),
                pos2(cx, cy - 2.5),
            ]
        };
        p.add(Shape::convex_polygon(tri, col, Stroke::NONE));
    }
    let clicked = resp.clicked();
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!(
            "Sort by {label}{}",
            if active {
                if desc { " (descending)" } else { " (ascending)" }
            } else {
                ""
            }
        ));
    clicked
}

fn paint_row(ui: &mut Ui, t: &Trade, tz: i32, cur: &str, selected: bool, w: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    let hover = anim_bool(ui.ctx(), resp.id.with("row-hov"), resp.hovered(), 0.12);
    let p = ui.painter_at(rect);
    let radius = CornerRadius::same(6);
    if selected {
        p.rect_filled(rect, radius, ACCENT_DIM);
        let bar = egui::Rect::from_min_size(
            pos2(rect.left(), rect.top() + 5.0),
            vec2(2.0, rect.height() - 10.0),
        );
        p.rect_filled(bar, CornerRadius::same(1), ACCENT);
    } else if hover > 0.01 {
        p.rect_filled(rect, radius, blend(SURFACE, SURFACE_2, hover));
    }
    let c = cols_for(w);
    let cy = rect.center().y;

    // journal indicator dot (note or setup present)
    if t.note.is_some() || t.setup.is_some() {
        p.circle_filled(
            pos2(rect.left() + ROW_PAD + 2.0, cy),
            2.6,
            if selected { ACCENT_2 } else { with_alpha(ACCENT_2, 190) },
        );
    }

    // left columns
    let mut x = rect.left() + ROW_PAD + DOT_COL + 2.0;
    p.text(
        pos2(x, cy),
        Align2::LEFT_CENTER,
        dt_short(t.close_time, tz),
        font_mono(10.8),
        MUTED,
    );
    x += COL_TIME;
    p.text(
        pos2(x, cy),
        Align2::LEFT_CENTER,
        fit_text(&p, &t.symbol, font_medium(12.4), COL_SYMBOL - 4.0),
        font_medium(12.4),
        TEXT,
    );
    x += COL_SYMBOL;
    let sc = side_color(t.side);
    badge(&p, pos2(x, cy - 9.5), t.side.label(), sc, with_alpha(sc, 24));

    // right columns
    let mut xr = rect.right() - ROW_PAD - 2.0;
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
            if t.r_multiple.is_some() {
                pnl_color(t.r_multiple.unwrap_or(0.0))
            } else {
                FAINT
            },
        );
        xr -= c.r_w;
    }
    if c.show_hold {
        p.text(
            pos2(xr, cy),
            Align2::RIGHT_CENTER,
            duration(t.duration_secs),
            font_mono(10.8),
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
            volume(t.volume),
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
            [
                pos2(rect.left() + 6.0, rect.bottom() + 0.5),
                pos2(rect.right() - 6.0, rect.bottom() + 0.5),
            ],
            Stroke::new(1.0, with_alpha(BORDER, 46)),
        );
    }
    if resp.has_focus() {
        p.rect_stroke(
            rect.expand(1.0),
            radius,
            Stroke::new(2.0, with_alpha(ACCENT, 118)),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------- trade ticket (detail panel) ----------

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
            ("Volume", format!("{} lots", volume(t.volume)), TEXT),
            (
                "R multiple",
                t.r_multiple.map(r_mult).unwrap_or_else(|| "—".into()),
                if t.r_multiple.is_some() {
                    pnl_color(t.r_multiple.unwrap_or(0.0))
                } else {
                    FAINT
                },
            ),
        ),
        (
            (
                "Pips",
                t.pips.map(|v| format!("{:+.1}", v)).unwrap_or_else(|| "—".into()),
                match t.pips {
                    Some(v) if v >= 0.0 => TEXT,
                    Some(_) => RED,
                    None => FAINT,
                },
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
    let row_h = 38.0;
    let total_h = row_h * rows.len() as f32 + 22.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), total_h), Sense::hover());
    let p = ui.painter_at(rect);
    let col_w = (rect.width() - 12.0) / 2.0;
    for (i, (left, right)) in rows.iter().enumerate() {
        let y = rect.top() + row_h * i as f32;
        if i > 0 {
            p.line_segment(
                [pos2(rect.left(), y), pos2(rect.right(), y)],
                Stroke::new(1.0, with_alpha(BORDER, 130)),
            );
        }
        for (j, (label, value, color)) in [left, right].iter().enumerate() {
            let x = rect.left() + (col_w + 12.0) * j as f32;
            p.text(
                pos2(x, y + 11.0),
                Align2::LEFT_CENTER,
                tracked(label),
                font_medium(9.4),
                FAINT,
            );
            let val = fit_text(&p, value, font_mono(11.8), col_w);
            p.text(pos2(x, y + 26.0), Align2::LEFT_CENTER, val, font_mono(11.8), *color);
        }
    }
    // position id line
    let y = rect.bottom() - 9.0;
    p.text(
        pos2(rect.left(), y),
        Align2::LEFT_CENTER,
        tracked("Position id"),
        font_medium(9.0),
        FAINT,
    );
    let pid = fit_text(&p, &t.position_id, font_mono(9.8), rect.width() - 90.0);
    p.text(
        pos2(rect.right(), y),
        Align2::RIGHT_CENTER,
        pid,
        font_mono(9.8),
        FAINT,
    );
}

fn detail_panel(app: &mut App, ui: &mut Ui, t: &Trade, cur: &str, w: f32, h: f32) {
    card_col_h(ui, w, h, |ui| {
        let mut d_scroll = egui::ScrollArea::vertical()
            .id_salt("detail_scroll")
            .auto_shrink([false, false]);
        if let Some(v) = crate::qa::var("TRADERLOG_SCROLL") {
            if let Ok(off) = v.trim().parse::<f32>() {
                d_scroll = d_scroll.vertical_scroll_offset(off);
            }
        }
        d_scroll.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            // header: symbol + side + close
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(RichText::new(&t.symbol).font(font_bold(20.0)).color(TEXT));
                let sc = side_color(t.side);
                pill(ui, t.side.label(), sc, with_alpha(sc, 26));
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, "Close (Esc)").clicked() {
                        app.selected_trade = None;
                    }
                });
            });
            ui.add_space(2.0);
            ui.label(
                RichText::new(money_signed(t.pnl, cur))
                    .font(font_bold(28.0))
                    .color(pnl_color(t.pnl)),
            );
            ui.label(
                RichText::new(format!("Closed {}", dt_long(t.close_time, app.tz_offset_mins)))
                    .font(font_regular(11.5))
                    .color(MUTED),
            );
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                if let Some(r) = t.r_multiple {
                    let rc = pnl_color(r);
                    pill(ui, &r_mult(r), rc, with_alpha(rc, 26));
                }
                if let Some(p) = t.pips {
                    let pc = if p >= 0.0 { GREEN } else { RED };
                    pill(ui, &format!("{:+.1} pips", p), pc, with_alpha(pc, 22));
                }
                if t.duration_secs > 0 {
                    pill(
                        ui,
                        &format!("held {}", duration(t.duration_secs)),
                        MUTED,
                        SURFACE_2,
                    );
                }
                if !t.source.is_empty() {
                    pill(ui, &t.source, ACCENT_2, with_alpha(ACCENT_2, 22));
                }
            });

            // ---------- journal editor (first, so it is reachable without scrolling) ----------
            ui.add_space(4.0);
            hline(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                section_title(ui, "Journal");
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if !app.meta_status.is_empty() {
                        let ok = !app
                            .meta_status
                            .to_ascii_lowercase()
                            .contains("fail");
                        ui.label(
                            RichText::new(&app.meta_status)
                                .font(font_regular(11.2))
                                .color(if ok { GREEN } else { RED }),
                        );
                    } else {
                        ui.label(
                            RichText::new("Notes for this trade")
                                .font(font_regular(11.0))
                                .color(FAINT),
                        );
                    }
                });
            });
            let fw = ui.available_width();

            field_label(ui, "Setup");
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

            ui.add_space(4.0);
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

            ui.add_space(4.0);
            field_label(ui, "Rating");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let _ = star_rating(ui, &mut app.edit_rating);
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

            ui.add_space(4.0);
            field_label(ui, "Tags");
            text_field(ui, &mut app.edit_tags, "A+ setup, News day", fw);

            ui.add_space(4.0);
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
                if primary_button_sized(ui, "Save notes", 116.0, 34.0, true).clicked() {
                    app.save_selected_meta();
                    if app.meta_status == "Saved" {
                        app.toast("Trade notes saved");
                    }
                }
            });

            ui.add_space(10.0);
            hline(ui);
            ui.add_space(6.0);
            facts_grid(ui, t, app.tz_offset_mins, cur);
            ui.add_space(8.0);
            hline(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if soft_button_sized(ui, "Delete trade", RED, 112.0, 30.0, true).clicked() {
                    app.confirm_delete_trade = Some(t.id);
                }
                ui.label(
                    RichText::new("Removes this trade and its notes")
                        .font(font_regular(11.0))
                        .color(FAINT),
                );
            });
            ui.add_space(6.0);
        });
    });
}
