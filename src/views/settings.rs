//! Settings: account basics, timezone, data (export / reset), about.

use crate::app::App;
use crate::theme::{self, *};
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, Layout, RichText, Sense, Stroke, Ui,
};

const TZ_PRESETS: [(&str, i32); 6] = [
    ("UTC", 0),
    ("PKT +5", 300),
    ("GST +4", 240),
    ("CET +1", 60),
    ("EST -5", -300),
    ("PST -8", -480),
];

pub fn show(app: &mut App, ui: &mut Ui) {
    theme::page_header(ui, "Preferences", "Settings", |ui| {
        ui.label(
            RichText::new("Stored locally")
                .font(font_regular(11.5))
                .color(FAINT),
        );
    });
    ui.add_space(14.0);

    let cur = app.currency.clone();
    let account = app
        .accounts
        .iter()
        .find(|a| a.id == app.account_id)
        .cloned();

    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("settings_scroll")
        .auto_shrink([false, false]);
    if let Ok(v) = std::env::var("TRADERLOG_SCROLL") {
        if let Ok(off) = v.trim().parse::<f32>() {
            scroll = scroll.vertical_scroll_offset(off);
        }
    }
    scroll
        .show(ui, |ui| {
            let avail = ui.available_width();
            let col_w = avail.min(820.0);
            let pad = ((avail - col_w) / 2.0).max(0.0);

            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    ui.spacing_mut().item_spacing.y = 0.0;

                    // ---------- Account ----------
                    card_col(ui, col_w, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        ui.horizontal(|ui| {
                            section_title(ui, "Account");
                            if let Some(a) = &account {
                                if a.is_demo {
                                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                        pill(ui, "DEMO ACCOUNT", ACCENT, with_alpha(ACCENT, 26));
                                    });
                                }
                            }
                        });
                        if let Some(a) = &account {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(
                                    RichText::new(&a.name)
                                        .font(font_medium(13.5))
                                        .color(TEXT),
                                );
                                if !a.broker.is_empty() {
                                    ui.label(
                                        RichText::new(format!("·  {}", a.broker))
                                            .font(font_regular(12.0))
                                            .color(MUTED),
                                    );
                                }
                                ui.label(
                                    RichText::new(format!("·  {}", a.currency))
                                        .font(font_regular(12.0))
                                        .color(MUTED),
                                );
                            });
                        }
                        ui.label(
                            RichText::new(
                                "Starting balance — used for return %, drawdown and the equity curve.",
                            )
                            .font(font_regular(11.5))
                            .color(MUTED),
                        );
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            styled_drag_money(ui, &mut app.balance_edit, &cur);
                            ui.label(
                                RichText::new(format!(
                                    "currently {}",
                                    money(app.initial_balance, &cur)
                                ))
                                .font(font_mono(11.2))
                                .color(MUTED),
                            );
                        });
                    });
                    ui.add_space(12.0);

                    // ---------- Timezone ----------
                    card_col(ui, col_w, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        section_title(ui, "Timezone");
                        ui.label(
                            RichText::new(
                                "Offset from UTC — sets day boundaries for the calendar, journal and hour stats. PKT = +05:00.",
                            )
                            .font(font_regular(11.5))
                            .color(MUTED),
                        );
                        ui.add_space(2.0);
                        let items: Vec<(&str, bool)> = TZ_PRESETS
                            .iter()
                            .map(|(name, mins)| (*name, app.tz_edit == *mins))
                            .collect();
                        if let Some(i) = segmented(ui, &items) {
                            app.tz_edit = TZ_PRESETS[i].1;
                        }
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            styled_drag_tz(ui, &mut app.tz_edit);
                            let pretty = tz_label(app.tz_edit);
                            pill(
                                ui,
                                &format!("UTC{}", pretty),
                                TEXT,
                                with_alpha(SURFACE_2, 255),
                            );
                            ui.label(
                                RichText::new("used everywhere in the app")
                                    .font(font_regular(11.0))
                                    .color(FAINT),
                            );
                        });
                    });
                    ui.add_space(12.0);

                    // ---------- Save row ----------
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if primary_button(ui, "Save changes").clicked() {
                            app.apply_settings();
                        }
                        if !app.settings_status.is_empty() {
                            let ok = !app.settings_status.contains("Failed")
                                && !app.settings_status.contains("failed");
                            ui.label(
                                RichText::new(&app.settings_status)
                                    .font(font_regular(11.8))
                                    .color(if ok { GREEN } else { RED }),
                            );
                        }
                    });
                    ui.add_space(14.0);

                    // ---------- Data ----------
                    card_col(ui, col_w, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        section_title(ui, "Data");
                        ui.label(
                            RichText::new("Everything stays on this PC. Database file:")
                                .font(font_regular(11.8))
                                .color(MUTED),
                        );
                        let path_str = app.db.path.display().to_string();
                        let mut copy_clicked = false;
                        egui::Frame::new()
                            .fill(blend(BG, SURFACE_2, 0.6))
                            .stroke(Stroke::new(1.0, BORDER))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.with_layout(Layout::left_to_right(egui::Align::Center), |ui| {
                                        let txt = fit_text(
                                            ui.painter(),
                                            &path_str,
                                            font_mono(11.2),
                                            (ui.available_width() - 66.0).max(60.0),
                                        );
                                        ui.label(RichText::new(txt).font(font_mono(11.2)).color(TEXT))
                                            .on_hover_text(&path_str);
                                    });
                                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                        if small_button(ui, "Copy", ACCENT).clicked() {
                                            copy_clicked = true;
                                        }
                                    });
                                });
                            });
                        if copy_clicked {
                            ui.ctx().copy_text(path_str.clone());
                        }
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if soft_button(ui, "Export trades to CSV", ACCENT).clicked() {
                                app.export_csv();
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{} trades in this account",
                                    app.trades.len()
                                ))
                                .font(font_regular(11.8))
                                .color(MUTED),
                            );
                        });
                        ui.add_space(4.0);
                        hline(ui);
                        ui.add_space(4.0);

                        // danger zone
                        let radius = CornerRadius::same(12);
                        egui::Frame::new()
                            .fill(blend(SURFACE, RED, 0.06))
                            .stroke(Stroke::new(1.0, with_alpha(RED, 70)))
                            .corner_radius(radius)
                            .inner_margin(egui::Margin::same(14))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 6.0;
                                ui.label(
                                    RichText::new("DANGER ZONE")
                                        .font(font_medium(9.2))
                                        .color(RED),
                                );
                                if !app.confirm_reset {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.set_max_width((ui.available_width() - 170.0).max(200.0));
                                            ui.label(
                                                RichText::new("Reset demo data")
                                                    .font(font_medium(13.0))
                                                    .color(TEXT),
                                            );
                                            ui.label(
                                                RichText::new(
                                                    "Deletes all trades, journal entries and settings, then generates fresh demo data.",
                                                )
                                                .font(font_regular(11.3))
                                                .color(MUTED),
                                            );
                                        });
                                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                            if soft_button(ui, "Reset demo data", RED).clicked() {
                                                app.confirm_reset = true;
                                            }
                                        });
                                    });
                                } else {
                                    ui.label(
                                        RichText::new(
                                            "This deletes every trade, journal entry and setting. Are you sure?",
                                        )
                                        .font(font_medium(12.5))
                                        .color(TEXT),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        if danger_button(ui, "Yes, wipe and regenerate").clicked() {
                                            app.confirm_reset = false;
                                            app.reset_demo();
                                        }
                                        if soft_button(ui, "Cancel", MUTED).clicked() {
                                            app.confirm_reset = false;
                                        }
                                    });
                                }
                            });
                    });
                    ui.add_space(12.0);

                    // ---------- About ----------
                    card_col(ui, col_w, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let (rect, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                            if let Some(tex) = &app.logo {
                                ui.painter().image(
                                    tex.id(),
                                    rect,
                                    egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(
                                    RichText::new("TraderLog")
                                        .font(font_bold(15.0))
                                        .color(TEXT),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "v{}  ·  MIT license",
                                        env!("CARGO_PKG_VERSION")
                                    ))
                                    .font(font_mono(10.5))
                                    .color(MUTED),
                                );
                            });
                        });
                        ui.label(
                            RichText::new(
                                "Local-first trading journal. Pure Rust, one binary, no account, no cloud, no telemetry. Your trades never leave this machine.",
                            )
                            .font(font_regular(12.0))
                            .color(MUTED),
                        );
                        ui.label(
                            RichText::new(
                                "Next: MT5 sync (MQL5 EA spool + HTML/CSV report import) to pull broker history automatically.",
                            )
                            .font(font_regular(11.3))
                            .color(FAINT),
                        );
                    });
                    ui.add_space(12.0);
                });
            });
        });
}

/// Rounded, mono, thousands-grouped money drag control.
fn styled_drag_money(ui: &mut Ui, value: &mut f64, cur: &str) {
    let radius = CornerRadius::same(10);
    egui::Frame::new()
        .fill(FIELD)
        .stroke(Stroke::new(1.0, BORDER_HI))
        .corner_radius(radius)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new(cur).font(font_mono(12.0)).color(MUTED));
            ui.add(
                egui::DragValue::new(value)
                    .speed(100.0)
                    .range(1.0..=1e12)
                    .max_decimals(2)
                    .custom_formatter(|v, _| thousands(v)),
            );
        });
}

/// Rounded mono minutes drag control with a live UTC offset label.
fn styled_drag_tz(ui: &mut Ui, value: &mut i32) {
    egui::Frame::new()
        .fill(FIELD)
        .stroke(Stroke::new(1.0, BORDER_HI))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add(
                egui::DragValue::new(value)
                    .speed(5.0)
                    .range(-720..=840)
                    .suffix(" min"),
            );
        });
}

fn tz_label(mins: i32) -> String {
    let sign = if mins < 0 { '-' } else { '+' };
    let a = mins.abs();
    format!("{}{:02}:{:02}", sign, a / 60, a % 60)
}

