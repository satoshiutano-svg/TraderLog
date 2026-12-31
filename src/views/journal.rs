//! Journal page: two-pane day list + editor with autosave, mood and rules checklist.
//! The editor header and action footer stay pinned; only the middle content scrolls.

use crate::app::App;
use crate::demo;
use crate::metrics;
use crate::theme::{self, *};
use chrono::{Datelike, Duration, NaiveDate};
use eframe::egui::{
    self, pos2, vec2, Align2, CornerRadius, Layout, RichText, Sense, Stroke, StrokeKind, Ui,
};
use std::collections::{HashMap, HashSet};

fn snippet_of(note: &str) -> String {
    let line = note
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let mut out: String = line.chars().take(64).collect();
    if line.chars().count() > 64 {
        out.push('…');
    }
    out
}

/// Switch the open day immediately: flush unsaved edits to the old day, then load the new one.
fn switch_day(app: &mut App, date: String) {
    if app.j_date == date {
        return;
    }
    if app.j_dirty || app.journal_snapshot() != app.j_snapshot {
        app.save_journal_entry();
    }
    app.j_date = date;
    app.load_journal_buffers();
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let now_ms = metrics::now_ms();
    let tz = app.tz_offset_mins;
    let today_str = metrics::local_date_str(now_ms, tz);
    let cur = app.currency.clone();
    let mut go_today = false;

    let written = app.journal.len();
    theme::page_header(
        ui,
        "Reflection",
        "Journal",
        "Daily mood, rules and lessons.",
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if icon_button(ui, Icon::Calendar, "Jump to today").clicked() {
                go_today = true;
            }
            ui.label(
                RichText::new(format!("{written} saved"))
                    .font(font_mono(11.0))
                    .color(FAINT),
            )
            .on_hover_text(format!(
                "{} journal entr{} stored locally",
                written,
                if written == 1 { "y" } else { "ies" }
            ));
        },
    );
    if go_today {
        switch_day(app, today_str.clone());
    }
    ui.add_space(12.0);

    let today = match NaiveDate::parse_from_str(&today_str, "%Y-%m-%d") {
        Ok(d) => d,
        Err(_) => return,
    };

    // Entries summary map: date -> (has_mood, snippet)
    let entries: HashMap<String, (bool, String)> = app
        .journal
        .iter()
        .map(|e| {
            (
                e.date.clone(),
                (
                    e.mood.as_deref().map(|m| !m.is_empty()).unwrap_or(false),
                    snippet_of(&e.note),
                ),
            )
        })
        .collect();

    // Build the day list: the last 30 days, then any older dates that have an entry.
    let mut dates: Vec<NaiveDate> = (0..30).map(|back| today - Duration::days(back)).collect();
    let in_window: HashSet<String> = dates
        .iter()
        .map(|d| d.format("%Y-%m-%d").to_string())
        .collect();
    let mut older: Vec<NaiveDate> = app
        .journal
        .iter()
        .filter(|e| !in_window.contains(&e.date))
        .filter_map(|e| NaiveDate::parse_from_str(&e.date, "%Y-%m-%d").ok())
        .filter(|d| *d < today - Duration::days(29))
        .collect();
    older.sort_by(|a, b| b.cmp(a));
    older.dedup();
    dates.extend(older);

    let cal = app.calendar_map();
    let mut days = Vec::with_capacity(dates.len());
    let mut written_recent = 0usize;
    for d in &dates {
        let date = d.format("%Y-%m-%d").to_string();
        let c = cal.get(&date);
        let (has_mood, snippet) = entries.get(&date).cloned().unwrap_or((false, String::new()));
        let has_entry = entries.contains_key(&date);
        if has_entry {
            written_recent += 1;
        }
        let label = if d.year() == today.year() {
            d.format("%a %d %b").to_string()
        } else {
            d.format("%a %d %b %y").to_string()
        };
        days.push((
            date,
            label,
            c.map(|x| x.pnl),
            c.map(|x| x.trades).unwrap_or(0),
            has_entry,
            has_mood,
            snippet,
        ));
    }

    let full_h = ui.available_height().max(180.0);
    let gap = 16.0;
    let full_w = ui.available_width();
    let list_w = (full_w * 0.27).clamp(224.0, 288.0);
    let editor_w = (full_w - list_w - gap).max(280.0);
    let mut new_date: Option<String> = None;

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.horizontal_top(|ui| {
            // ---------- day list ----------
            ui.allocate_ui_with_layout(
                vec2(list_w, full_h),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    card_col_h(ui, list_w, full_h, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.horizontal(|ui| {
                            eyebrow(ui, "Last 30 days");
                            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{written_recent} notes"))
                                        .font(font_regular(10.5))
                                        .color(FAINT),
                                );
                            });
                        });
                        ui.add_space(8.0);
                        egui::ScrollArea::vertical()
                            .id_salt("journal_days")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                for (date, label, pnl, trades, has_entry, has_mood, snippet) in
                                    &days
                                {
                                    let selected = app.j_date == *date;
                                    let (rect, resp) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 52.0),
                                        Sense::click(),
                                    );
                                    let hover = anim_bool(
                                        ui.ctx(),
                                        resp.id.with("day-hov"),
                                        resp.hovered(),
                                        0.12,
                                    );
                                    let p = ui.painter_at(rect);
                                    let radius = CornerRadius::same(R_CTRL);
                                    if selected {
                                        p.rect_filled(rect, radius, ACCENT_DIM);
                                        let bar = egui::Rect::from_min_size(
                                            pos2(rect.left(), rect.top() + 8.0),
                                            vec2(2.0, rect.height() - 16.0),
                                        );
                                        p.rect_filled(bar, CornerRadius::same(1), ACCENT);
                                    } else if hover > 0.01 {
                                        p.rect_filled(
                                            rect,
                                            radius,
                                            blend(SURFACE, SURFACE_2, hover),
                                        );
                                    }

                                    let x = rect.left() + 12.0;
                                    let right = rect.right() - 12.0;
                                    let has_trades = *trades > 0;
                                    let (pnl_txt, pnl_col) = match pnl {
                                        Some(p) if has_trades => {
                                            (money_signed(*p, &cur), pnl_color(*p))
                                        }
                                        _ => ("—".to_string(), FAINT),
                                    };
                                    p.text(
                                        pos2(right, rect.top() + 17.0),
                                        Align2::RIGHT_CENTER,
                                        pnl_txt,
                                        font_mono(11.0),
                                        pnl_col,
                                    );

                                    p.text(
                                        pos2(x, rect.top() + 17.0),
                                        Align2::LEFT_CENTER,
                                        label,
                                        font_medium(12.8),
                                        if selected {
                                            TEXT
                                        } else {
                                            blend(MUTED, TEXT, 0.6 + hover * 0.4)
                                        },
                                    );

                                    // Second line: the note preview gets the full row; a trade
                                    // count only appears on the right when there are trades.
                                    let trades_txt = if has_trades {
                                        Some(format!(
                                            "{} trade{}",
                                            trades,
                                            if *trades == 1 { "" } else { "s" }
                                        ))
                                    } else {
                                        None
                                    };
                                    let trades_w = trades_txt
                                        .as_ref()
                                        .map(|t| {
                                            p.layout_no_wrap(
                                                t.clone(),
                                                font_regular(10.0),
                                                FAINT,
                                            )
                                            .size()
                                            .x
                                                + 10.0
                                        })
                                        .unwrap_or(0.0);
                                    if let Some(t) = &trades_txt {
                                        p.text(
                                            pos2(right, rect.top() + 36.0),
                                            Align2::RIGHT_CENTER,
                                            t,
                                            font_regular(10.0),
                                            FAINT,
                                        );
                                    }
                                    let mut sx = x;
                                    if *has_entry {
                                        if *has_mood {
                                            p.circle_filled(
                                                pos2(sx + 3.0, rect.top() + 36.0),
                                                2.6,
                                                PURPLE,
                                            );
                                            sx += 10.0;
                                        }
                                        let txt = if snippet.is_empty() {
                                            "Entry".to_string()
                                        } else {
                                            snippet.clone()
                                        };
                                        let avail_w = (right - trades_w - sx).max(30.0);
                                        let txt = fit_text(
                                            &p,
                                            &txt,
                                            font_regular(10.8),
                                            avail_w,
                                        );
                                        p.text(
                                            pos2(sx, rect.top() + 36.0),
                                            Align2::LEFT_CENTER,
                                            txt,
                                            font_regular(10.8),
                                            if selected { MUTED } else { FAINT },
                                        );
                                    } else {
                                        p.text(
                                            pos2(sx, rect.top() + 36.0),
                                            Align2::LEFT_CENTER,
                                            "No entry yet",
                                            font_regular(10.8),
                                            FAINT,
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
                                    if resp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        new_date = Some(date.clone());
                                    }
                                }
                            });
                    });
                },
            );

            // ---------- editor ----------
            ui.allocate_ui_with_layout(
                vec2(editor_w, full_h),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    card_col_h(ui, editor_w, full_h, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;

                        // header: date + autosave status (pinned)
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let parsed =
                                    NaiveDate::parse_from_str(&app.j_date, "%Y-%m-%d");
                                let (eyebrow_txt, title) = match parsed {
                                    Ok(d) => (
                                        d.format("%A").to_string(),
                                        d.format("%d %B %Y").to_string(),
                                    ),
                                    Err(_) => ("Entry".to_string(), app.j_date.clone()),
                                };
                                ui.label(
                                    RichText::new(tracked(&eyebrow_txt))
                                        .font(font_medium(10.0))
                                        .color(ACCENT),
                                );
                                ui.label(
                                    RichText::new(&title)
                                        .font(font_medium(20.0))
                                        .color(TEXT),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                let (txt, col, tip) = if app.j_dirty {
                                    (
                                        "Saving…".to_string(),
                                        ACCENT,
                                        "Saves automatically after you pause".to_string(),
                                    )
                                } else if app.j_saved_at_ms > 0 {
                                    (
                                        rel_time(app.j_saved_at_ms, now_ms),
                                        MUTED,
                                        format!("Last saved {}", dt_long(app.j_saved_at_ms, tz)),
                                    )
                                } else if !app.journal_status.is_empty() {
                                    (app.journal_status.clone(), MUTED, String::new())
                                } else {
                                    (
                                        "Not saved".to_string(),
                                        FAINT,
                                        "Entries save automatically after you pause"
                                            .to_string(),
                                    )
                                };
                                ui.label(RichText::new(&txt).font(font_regular(11.0)).color(col))
                                    .on_hover_text(tip);
                                if !app.j_dirty && app.j_saved_at_ms > 0 {
                                    let (r, _) = ui.allocate_exact_size(
                                        vec2(12.0, 12.0),
                                        Sense::hover(),
                                    );
                                    theme::icon(&ui.painter_at(r), r.center(), Icon::Check, GREEN);
                                }
                            });
                        });
                        ui.add_space(6.0);
                        hline(ui);
                        ui.add_space(8.0);

                        // pinned footer height budget
                        let footer_h = 38.0;
                        let scroll_h = (ui.available_height() - footer_h).max(80.0);
                        egui::ScrollArea::vertical()
                            .id_salt("journal_editor")
                            .max_height(scroll_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 6.0;
                                ui.set_width(ui.available_width());

                                // day performance summary (one compact line)
                                match cal.get(&app.j_date) {
                                    Some(c) if c.trades > 0 => {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                                            let pc = pnl_color(c.pnl);
                                            ui.label(
                                                RichText::new(money_signed(c.pnl, &cur))
                                                    .font(font_mono(12.0))
                                                    .color(pc),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} trade{} · {}W / {}L",
                                                    c.trades,
                                                    if c.trades == 1 { "" } else { "s" },
                                                    c.wins,
                                                    c.losses
                                                ))
                                                .font(font_regular(11.5))
                                                .color(MUTED),
                                            );
                                        });
                                    }
                                    _ => {
                                        ui.label(
                                            RichText::new("No trades closed this day")
                                                .font(font_regular(11.5))
                                                .color(FAINT),
                                        );
                                    }
                                }

                                // mood — fixed 4-per-row grid so pills never orphan
                                ui.add_space(2.0);
                                eyebrow(ui, "Mood");
                                ui.add_space(4.0);
                                {
                                    let cols = 4usize;
                                    let gap = 5.0;
                                    let cw = ((ui.available_width() - gap * (cols as f32 - 1.0))
                                        / cols as f32)
                                        .floor()
                                        .max(56.0);
                                    let moods = crate::demo::MOODS;
                                    for row in moods.chunks(cols) {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(gap, gap);
                                            for m in row {
                                                let sel = app.j_mood == *m;
                                                if chip_sized(ui, m, sel, PURPLE, cw).clicked() {
                                                    app.j_mood = if sel {
                                                        String::new()
                                                    } else {
                                                        m.to_string()
                                                    };
                                                }
                                            }
                                        });
                                    }
                                }
                                ui.add_space(4.0);

                                // notes (above the checklist so the editor opens on writing)
                                ui.horizontal(|ui| {
                                    eyebrow(ui, "Notes");
                                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                        let words = app.j_note.split_whitespace().count();
                                        ui.label(
                                            RichText::new(format!(
                                                "{} word{}",
                                                words,
                                                if words == 1 { "" } else { "s" }
                                            ))
                                            .font(font_mono(10.2))
                                            .color(FAINT),
                                        );
                                    });
                                });
                                ui.add_space(4.0);
                                if app.j_note.trim().is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                                        for (label, starter) in [
                                            ("What went well", "What went well:\n- "),
                                            ("What to improve", "What to improve:\n- "),
                                            ("Tomorrow", "Tomorrow's plan:\n- "),
                                        ] {
                                            if chip(ui, label, false, ACCENT).clicked() {
                                                app.j_note = starter.to_string();
                                            }
                                        }
                                    });
                                    ui.add_space(4.0);
                                }
                                let note_rows =
                                    (((full_h - 400.0) / 20.0).round() as usize).clamp(5, 12);
                                let _ = text_area(
                                    ui,
                                    &mut app.j_note,
                                    "What went well? What will you do differently?",
                                    note_rows,
                                );
                                ui.add_space(4.0);

                                // rules checklist (two columns when the editor is wide)
                                if app.j_checklist.len() != demo::CHECKLIST.len() {
                                    app.j_checklist.resize(demo::CHECKLIST.len(), false);
                                }
                                let done = app.j_checklist.iter().filter(|b| **b).count();
                                let total = app.j_checklist.len();
                                ui.horizontal(|ui| {
                                    eyebrow(ui, "Rules");
                                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                        let col = if total > 0 && done == total {
                                            GREEN
                                        } else {
                                            FAINT
                                        };
                                        ui.label(
                                            RichText::new(format!("{done}/{total}"))
                                                .font(font_mono(10.2))
                                                .color(col),
                                        )
                                        .on_hover_text("Rules followed today");
                                    });
                                });
                                let mut checks = app.j_checklist.clone();
                                if ui.available_width() >= 520.0 {
                                    let split = (demo::CHECKLIST.len() + 1) / 2;
                                    ui.columns(2, |cols| {
                                        for (i, item) in demo::CHECKLIST.iter().enumerate() {
                                            let col = if i < split { 0 } else { 1 };
                                            let _ =
                                                checkbox(&mut cols[col], &mut checks[i], item);
                                        }
                                    });
                                } else {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    for (i, item) in demo::CHECKLIST.iter().enumerate() {
                                        let _ = checkbox(ui, &mut checks[i], item);
                                    }
                                    ui.spacing_mut().item_spacing.y = 6.0;
                                }
                                app.j_checklist = checks;
                            });

                        // pinned footer (always visible)
                        ui.add_space(6.0);
                        hline(ui);
                        ui.add_space(6.0);
                        let has_content = !app.j_note.trim().is_empty()
                            || !app.j_mood.is_empty()
                            || app.j_checklist.iter().any(|b| *b)
                            || app.journal.iter().any(|e| e.date == app.j_date);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if soft_button_sized(ui, "Save", ACCENT, 72.0, 32.0, true).clicked()
                            {
                                app.flush_journal();
                                app.toast("Journal saved");
                            }
                            kbd(ui, "Ctrl+Enter");
                            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                let tip = if has_content {
                                    "Clear this entry…"
                                } else {
                                    "Nothing to clear"
                                };
                                if icon_button(ui, Icon::Trash, tip).clicked() && has_content {
                                    app.confirm_clear_journal = true;
                                }
                            });
                        });
                    });
                },
            );
        });
    });

    if let Some(d) = new_date {
        switch_day(app, d);
    }
}
