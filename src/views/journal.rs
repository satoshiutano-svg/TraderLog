//! Journal page: day rail with P&L, editorial writing surface, mood + rules checklist.

use crate::app::App;
use crate::demo;
use crate::metrics;
use crate::theme::{self, *};
use chrono::{Duration, NaiveDate};
use eframe::egui::{self, pos2, vec2, Align2, CornerRadius, Layout, RichText, Sense, Stroke, Ui};
use std::collections::HashSet;

struct DayItem {
    date: String,
    label: String,
    weekday: String,
    pnl: Option<f64>,
    trades: i64,
    has_entry: bool,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let today_str = metrics::local_date_str(metrics::now_ms(), app.tz_offset_mins);
    let mut go_today = false;
    let written = app.journal.len();
    theme::page_header(ui, "Reflection", "Journal", |ui| {
        if soft_button(ui, "Today", ACCENT).clicked() {
            go_today = true;
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "{} entr{} saved",
                written,
                if written == 1 { "y" } else { "ies" }
            ))
            .font(font_regular(11.5))
            .color(MUTED),
        );
    });
    if go_today && app.j_date != today_str {
        app.j_date = today_str.clone();
        app.load_journal_buffers();
    }
    ui.add_space(12.0);

    let cur = app.currency.clone();
    let today = match NaiveDate::parse_from_str(
        &metrics::local_date_str(metrics::now_ms(), app.tz_offset_mins),
        "%Y-%m-%d",
    ) {
        Ok(d) => d,
        Err(_) => return,
    };
    let cal = app.calendar_map();
    let entry_dates: HashSet<String> = app.journal.iter().map(|e| e.date.clone()).collect();

    let days: Vec<DayItem> = (0..30)
        .map(|back| {
            let d = today - Duration::days(back);
            let date = d.format("%Y-%m-%d").to_string();
            let c = cal.get(&date);
            DayItem {
                label: d.format("%d %b").to_string(),
                weekday: d.format("%a").to_string(),
                pnl: c.map(|x| x.pnl),
                trades: c.map(|x| x.trades).unwrap_or(0),
                has_entry: entry_dates.contains(&date),
                date,
            }
        })
        .collect();
    let written_recent = days.iter().filter(|d| d.has_entry).count();

    let full_h = ui.available_height().max(180.0);
    let gap = 16.0;
    let list_w = 248.0f32;
    let full_w = ui.available_width();
    let editor_w = (full_w - list_w - gap).max(280.0);
    let mut new_date: Option<String> = None;

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.horizontal_top(|ui| {
            // ---------- day rail ----------
            ui.allocate_ui_with_layout(
                vec2(list_w, full_h),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(list_w);
                    ui.set_height(full_h);
                    ui.horizontal(|ui| {
                        eyebrow(ui, "Last 30 days");
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{} with notes", written_recent))
                                    .font(font_regular(10.5))
                                    .color(FAINT),
                            );
                        });
                    });
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("journal_days")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            for d in &days {
                                let selected = app.j_date == d.date;
                                let (rect, resp) = ui
                                    .allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
                                let hover = ui.ctx().animate_bool_with_time(
                                    resp.id.with("day-hov"),
                                    resp.hovered(),
                                    0.12,
                                );
                                let p = ui.painter_at(rect);
                                let radius = CornerRadius::same(10);
                                if selected {
                                    p.rect_filled(rect, radius, blend(BG, ACCENT, 0.15));
                                    p.rect_stroke(
                                        rect,
                                        radius,
                                        Stroke::new(1.0, blend(BORDER, ACCENT, 0.42)),
                                        egui::StrokeKind::Inside,
                                    );
                                    let bar = egui::Rect::from_center_size(
                                        pos2(rect.left() + 1.5, rect.center().y),
                                        vec2(3.0, 22.0),
                                    );
                                    p.rect_filled(bar, CornerRadius::same(2), ACCENT);
                                } else if hover > 0.01 {
                                    p.rect_filled(rect, radius, blend(BG, SURFACE_2, hover * 0.8));
                                }
                                if d.has_entry {
                                    let dot = pos2(rect.left() + 10.0, rect.center().y);
                                    p.circle_filled(dot, 4.6, with_alpha(ACCENT, 42));
                                    p.circle_filled(dot, 2.3, ACCENT);
                                }
                                let tx = rect.left() + 19.0;
                                p.text(
                                    pos2(tx, rect.top() + 17.0),
                                    Align2::LEFT_CENTER,
                                    &d.label,
                                    font_medium(12.6),
                                    if selected { TEXT } else { blend(MUTED, TEXT, 0.55 + hover * 0.45) },
                                );
                                p.text(
                                    pos2(tx, rect.top() + 36.0),
                                    Align2::LEFT_CENTER,
                                    &d.weekday,
                                    font_regular(10.0),
                                    FAINT,
                                );
                                let (txt, col) = match (d.pnl, d.trades) {
                                    (Some(pnl), n) if n > 0 => (money_signed(pnl, &cur), pnl_color(pnl)),
                                    _ => ("—".to_string(), FAINT),
                                };
                                p.text(
                                    pos2(rect.right() - 11.0, rect.top() + 17.0),
                                    Align2::RIGHT_CENTER,
                                    txt,
                                    font_mono(10.8),
                                    col,
                                );
                                let sub = if d.trades > 0 {
                                    format!("{} trade{}", d.trades, if d.trades == 1 { "" } else { "s" })
                                } else {
                                    "no trades".to_string()
                                };
                                p.text(
                                    pos2(rect.right() - 11.0, rect.top() + 36.0),
                                    Align2::RIGHT_CENTER,
                                    sub,
                                    font_regular(10.0),
                                    FAINT,
                                );
                                if resp.clicked() {
                                    new_date = Some(d.date.clone());
                                } else if resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                            }
                        });
                },
            );

            // ---------- editor ----------
            ui.allocate_ui_with_layout(
                vec2(editor_w, full_h),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    card_col_h(ui, editor_w, full_h, |ui| {
                        let mut ed_scroll = egui::ScrollArea::vertical()
                            .id_salt("journal_editor")
                            .auto_shrink([false, false]);
                        if let Ok(v) = std::env::var("TRADERLOG_SCROLL") {
                            if let Ok(off) = v.trim().parse::<f32>() {
                                ed_scroll = ed_scroll.vertical_scroll_offset(off);
                            }
                        }
                        ed_scroll.show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 6.0;
                                let parsed = NaiveDate::parse_from_str(&app.j_date, "%Y-%m-%d");
                                let (weekday, title) = match parsed {
                                    Ok(d) => (
                                        d.format("%A").to_string().to_uppercase(),
                                        d.format("%d %B %Y").to_string(),
                                    ),
                                    Err(_) => ("ENTRY".to_string(), app.j_date.clone()),
                                };

                                // header row: date + save aligned top-right
                                let mut save_clicked = false;
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.label(
                                            RichText::new(weekday)
                                                .font(font_medium(9.6))
                                                .color(ACCENT),
                                        );
                                        ui.label(
                                            RichText::new(title)
                                                .font(font_medium(21.0))
                                                .color(TEXT),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 10.0;
                                        if primary_button(ui, "Save entry").clicked() {
                                            save_clicked = true;
                                        }
                                        if !app.journal_status.is_empty() {
                                            let ok = !app
                                                .journal_status
                                                .to_ascii_lowercase()
                                                .contains("fail");
                                            ui.label(
                                                RichText::new(&app.journal_status)
                                                    .font(font_regular(11.5))
                                                    .color(if ok { GREEN } else { RED }),
                                            );
                                        }
                                    });
                                });
                                if save_clicked {
                                    app.save_journal_entry();
                                }

                                // day performance summary
                                ui.spacing_mut().item_spacing.y = 4.0;
                                match cal.get(&app.j_date) {
                                    Some(c) if c.trades > 0 => {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            let pc = pnl_color(c.pnl);
                                            pill(ui, &money_signed(c.pnl, &cur), pc, with_alpha(pc, 26));
                                            pill(
                                                ui,
                                                &format!("{} trade{}", c.trades, if c.trades == 1 { "" } else { "s" }),
                                                TEXT,
                                                with_alpha(SURFACE_2, 255),
                                            );
                                            pill(
                                                ui,
                                                &format!("{} W / {} L", c.wins, c.losses),
                                                MUTED,
                                                with_alpha(SURFACE_2, 255),
                                            );
                                        });
                                    }
                                    _ => {
                                        ui.label(
                                            RichText::new("No trades closed on this day — still worth reviewing.")
                                                .font(font_regular(11.8))
                                                .color(MUTED),
                                        );
                                    }
                                }
                                ui.add_space(2.0);
                                hline(ui);
                                ui.add_space(6.0);

                                // mood
                                eyebrow(ui, "Mood");
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                                    for m in demo::MOODS {
                                        let sel = app.j_mood == m;
                                        if chip(ui, m, sel, PURPLE).clicked() {
                                            app.j_mood = if sel { String::new() } else { m.to_string() };
                                        }
                                    }
                                });

                                ui.add_space(8.0);

                                // rules checklist with progress
                                ui.horizontal(|ui| {
                                    eyebrow(ui, "Rules checklist");
                                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                        let done = app.j_checklist.iter().filter(|b| **b).count();
                                        let total = app.j_checklist.len();
                                        let col = if total > 0 && done == total { GREEN } else { MUTED };
                                        ui.label(
                                            RichText::new(format!("{} of {} followed", done, total))
                                                .font(font_mono(10.2))
                                                .color(col),
                                        );
                                    });
                                });
                                for (i, item) in demo::CHECKLIST.iter().enumerate() {
                                    if i < app.j_checklist.len() {
                                        checkbox(ui, &mut app.j_checklist[i], item);
                                    }
                                }

                                ui.add_space(8.0);
                                eyebrow(ui, "Notes");
                                text_area(
                                    ui,
                                    &mut app.j_note,
                                    "What went well? What to fix tomorrow? Market conditions, lessons…",
                                    9,
                                );
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Stored locally in your private journal.")
                                            .font(font_regular(10.5))
                                            .color(FAINT),
                                    );
                                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                        let words = app.j_note.split_whitespace().count();
                                        ui.label(
                                            RichText::new(format!(
                                                "{} word{}",
                                                words,
                                                if words == 1 { "" } else { "s" }
                                            ))
                                            .font(font_mono(10.0))
                                            .color(FAINT),
                                        );
                                    });
                                });
                            });
                    });
                },
            );
        });
    });

    if let Some(d) = new_date {
        app.j_date = d;
        app.load_journal_buffers();
    }
}

