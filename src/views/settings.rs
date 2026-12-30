//! Settings: accounts manager, general defaults, live sync shortcut, manual import,
//! appearance and about. Destructive confirms and the reset/delete modals live in App.

use crate::app::{App, Page};
use crate::theme::{self, *};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Layout, Response, RichText, Sense, Stroke,
    StrokeKind, Ui,
};

pub fn show(app: &mut App, ui: &mut Ui) {
    let status = app.settings_status.clone();
    theme::page_header(
        ui,
        "Preferences",
        "Settings",
        "Accounts, sync, data and appearance.",
        |ui| {
            if status.is_empty() {
                ui.label(
                    RichText::new("Stored locally")
                        .font(font_regular(11.5))
                        .color(FAINT),
                );
            } else {
                let (short, failed) = status_summary(&status);
                let col = if failed { RED } else { ACCENT };
                ui.label(RichText::new(&short).font(font_regular(11.5)).color(col))
                    .on_hover_text(&status);
                let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                theme::icon(
                    &ui.painter_at(rect),
                    rect.center(),
                    if failed { Icon::Warning } else { Icon::Check },
                    col,
                );
            }
        },
    );
    ui.add_space(16.0);

    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("settings_scroll")
        .auto_shrink([false, false]);
    if let Ok(v) = std::env::var("TRADERLOG_SCROLL") {
        if let Ok(off) = v.trim().parse::<f32>() {
            scroll = scroll.vertical_scroll_offset(off);
        }
    }
    scroll.show(ui, |ui| {
        let avail = ui.available_width();
        let col_w = avail.min(820.0);
        let pad = ((avail - col_w) / 2.0).max(0.0);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(pad);
            ui.vertical(|ui| {
                ui.set_width(col_w);
                ui.spacing_mut().item_spacing.y = 0.0;

                // ---------- General: accounts + defaults ----------
                theme::eyebrow(ui, "General");
                ui.add_space(8.0);
                accounts_card(app, ui, col_w);
                ui.add_space(12.0);
                prefs_card(app, ui, col_w);

                // ---------- Live sync ----------
                ui.add_space(16.0);
                theme::eyebrow(ui, "Live sync");
                ui.add_space(8.0);
                let linked = app.is_linked();
                let (badge, badge_col) = app.live_badge();
                let status_line = app.live_status_text();
                let mut open_accounts = false;
                let mut disconnect = false;
                card_col(ui, col_w, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    setting_row(
                        ui,
                        "MT5 accounts",
                        "Connect MT5, change password or disconnect",
                        132.0,
                        |ui| {
                            if soft_button(ui, "Open Accounts", ACCENT).clicked() {
                                open_accounts = true;
                            }
                        },
                    );
                    hline(ui);
                    setting_row(ui, "Connection", &status_line, 214.0, |ui| {
                        if linked && ghost_button(ui, "Disconnect").clicked() {
                            disconnect = true;
                        }
                        status_pill(ui, badge, badge_col);
                    });
                });
                if open_accounts {
                    app.page = Page::Sync;
                }
                if disconnect {
                    app.confirm_disconnect = true;
                }

                // ---------- Manual import ----------
                ui.add_space(16.0);
                theme::eyebrow(ui, "Manual import");
                ui.add_space(8.0);
                let mut export = false;
                let mut reset = false;
                card_col(ui, col_w, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    setting_row(
                        ui,
                        "Export CSV",
                        "Writes closed trades of this account to a CSV file in the data folder",
                        120.0,
                        |ui| {
                            if soft_button(ui, "Export CSV", ACCENT).clicked() {
                                export = true;
                            }
                        },
                    );
                    hline(ui);
                    setting_row(
                        ui,
                        "Reset demo data",
                        "Replaces all data in this database with fresh demo data. This cannot be undone.",
                        172.0,
                        |ui| {
                            if soft_button(ui, "Reset demo data", RED).clicked() {
                                reset = true;
                            }
                        },
                    );
                });
                if export {
                    let n = app.trades.len();
                    app.export_csv();
                    if app.settings_status.to_ascii_lowercase().contains("fail") {
                        let msg = app.settings_status.clone();
                        app.toast_error(msg);
                    } else {
                        app.toast(format!(
                            "Exported {n} trade{} to CSV",
                            if n == 1 { "" } else { "s" }
                        ));
                    }
                }
                if reset {
                    app.confirm_reset = true;
                }

                // ---------- Appearance ----------
                ui.add_space(16.0);
                theme::eyebrow(ui, "Appearance");
                ui.add_space(8.0);
                card_col(ui, col_w, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    setting_row(
                        ui,
                        "Reduce motion",
                        "Snaps animations and fades to their end state",
                        46.0,
                        |ui| {
                            let mut on = theme::reduce_motion();
                            let label = if on { "On" } else { "Off" };
                            let resp = theme::checkbox(ui, &mut on, label)
                                .on_hover_text("Toggle reduced motion");
                            if resp.clicked() {
                                theme::set_reduce_motion(on);
                                let _ = app
                                    .db
                                    .set_setting("reduce_motion", if on { "1" } else { "0" });
                            }
                        },
                    );
                    hline(ui);
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Keyboard shortcuts")
                            .font(font_medium(T_BODY))
                            .color(TEXT),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Move around without the mouse")
                            .font(font_regular(11.5))
                            .color(FAINT),
                    );
                    ui.add_space(8.0);
                    shortcut_row(ui, &["Ctrl", "1…6"], "Switch pages");
                    shortcut_row(ui, &["/"], "Search trades");
                    shortcut_row(ui, &["Ctrl", "Enter"], "Save journal entry");
                    shortcut_row(ui, &["F11"], "Toggle fullscreen");
                    shortcut_row(ui, &["Esc"], "Close dialog or leave fullscreen");
                    ui.add_space(4.0);
                });

                // ---------- About ----------
                ui.add_space(16.0);
                theme::eyebrow(ui, "About");
                ui.add_space(8.0);
                let data_path = crate::db::data_dir().display().to_string();
                let mut copy_path = false;
                card_col(ui, col_w, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                        if let Some(tex) = &app.logo {
                            ui.painter().image(
                                tex.id(),
                                rect,
                                egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(RichText::new("TraderLog").font(font_bold(15.0)).color(TEXT));
                            ui.label(
                                RichText::new(format!(
                                    "Version {} · MIT license",
                                    env!("CARGO_PKG_VERSION")
                                ))
                                .font(font_mono(11.0))
                                .color(MUTED),
                            );
                        });
                    });
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Local-first · SQLite · no telemetry")
                            .font(font_medium(12.5))
                            .color(TEXT),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Your trades, journal notes and settings stay on this PC. Nothing is uploaded.",
                        )
                        .font(font_regular(11.5))
                        .color(FAINT),
                    );
                    ui.add_space(12.0);
                    hline(ui);
                    setting_row(
                        ui,
                        "Data folder",
                        "Database, exports and sync files live here",
                        340.0,
                        |ui| {
                            folder_box(ui, &data_path, &mut copy_path);
                        },
                    );
                });
                if copy_path {
                    ui.ctx().copy_text(data_path.clone());
                    app.toast("Data folder path copied");
                }
                ui.add_space(24.0);
            });
        });
    });
}

// ---------- General: accounts ----------

fn accounts_card(app: &mut App, ui: &mut Ui, w: f32) {
    let counts = app.db.account_trade_counts();
    let accounts = app.accounts.clone();
    let active = app.account_id;
    let mut add_clicked = false;
    let mut switch_to: Option<i64> = None;
    let mut edit_id: Option<i64> = None;
    let mut ask_delete: Option<i64> = None;

    card_col(ui, w, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                section_title(ui, "Accounts");
                ui.label(
                    RichText::new("Separate history, balance and stats per account.")
                        .font(font_regular(11.5))
                        .color(FAINT),
                );
            });
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if !app.acc_form_open && soft_button(ui, "Add account", ACCENT).clicked() {
                    add_clicked = true;
                }
            });
        });
        ui.add_space(12.0);

        if app.acc_form_open {
            account_form(app, ui);
            ui.add_space(12.0);
        }

        if accounts.is_empty() {
            ui.label(
                RichText::new("No accounts yet. Add one to start importing trades.")
                    .font(font_regular(12.0))
                    .color(FAINT),
            );
            return;
        }

        for a in &accounts {
            let selected = a.id == active;
            egui::Frame::new()
                .fill(if selected {
                    blend(SURFACE_2, ACCENT, 0.10)
                } else {
                    SURFACE_2
                })
                .stroke(Stroke::new(
                    1.0,
                    if selected {
                        blend(BORDER, ACCENT, 0.45)
                    } else {
                        BORDER
                    },
                ))
                .corner_radius(CornerRadius::same(R_CTRL))
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let row_w = ui.available_width();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let info_w = (row_w - 148.0 - 8.0).max(140.0);
                        ui.allocate_ui_with_layout(
                            vec2(info_w, 40.0),
                            Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                let (av, _) =
                                    ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                                let p = ui.painter_at(av);
                                p.circle_filled(
                                    av.center(),
                                    15.0,
                                    if selected { ACCENT_DIM } else { SURFACE_3 },
                                );
                                p.text(
                                    av.center(),
                                    Align2::CENTER_CENTER,
                                    initials(&a.name),
                                    font_medium(10.5),
                                    if selected { ACCENT_2 } else { MUTED },
                                );
                                ui.add_space(2.0);
                                ui.vertical(|ui| {
                                    let col_w = (info_w - 40.0).max(80.0);
                                    ui.set_width(col_w);
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let mut extra = 0.0;
                                        if a.is_demo {
                                            extra += 50.0;
                                        }
                                        if selected {
                                            extra += 62.0;
                                        }
                                        let name_w = (col_w - extra).max(60.0);
                                        let name_txt = fit_text(
                                            ui.painter(),
                                            &a.name,
                                            font_medium(13.0),
                                            name_w,
                                        );
                                        ui.label(
                                            RichText::new(name_txt)
                                                .font(font_medium(13.0))
                                                .color(TEXT),
                                        );
                                        if a.is_demo {
                                            pill(ui, "DEMO", MUTED, SURFACE_3);
                                        }
                                        if selected {
                                            pill(ui, "ACTIVE", ACCENT, with_alpha(ACCENT, 26));
                                        }
                                    });
                                    let mut parts: Vec<String> = Vec::new();
                                    if !a.broker.is_empty() {
                                        parts.push(a.broker.clone());
                                    }
                                    if !a.login.is_empty() {
                                        parts.push(format!("login {}", a.login));
                                    }
                                    if !a.server.is_empty() {
                                        parts.push(a.server.clone());
                                    }
                                    parts.push(a.currency.clone());
                                    let n = counts.get(&a.id).copied().unwrap_or(0);
                                    parts.push(format!(
                                        "{} {}",
                                        n,
                                        if n == 1 { "trade" } else { "trades" }
                                    ));
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(parts.join("  ·  "))
                                                .font(font_mono(11.0))
                                                .color(FAINT),
                                        )
                                        .truncate(),
                                    );
                                });
                            },
                        );
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if icon_button_tinted(ui, Icon::Trash, "Delete account", RED).clicked()
                            {
                                ask_delete = Some(a.id);
                            }
                            if icon_button_tinted(ui, Icon::Edit, "Edit account", MUTED).clicked() {
                                edit_id = Some(a.id);
                            }
                            if !selected && small_button(ui, "Switch", ACCENT).clicked() {
                                switch_to = Some(a.id);
                            }
                        });
                    });
                });
            ui.add_space(8.0);
        }
    });

    if add_clicked {
        app.open_add_account();
    }
    if let Some(id) = switch_to {
        app.switch_account(id);
    }
    if let Some(id) = edit_id {
        app.open_edit_account(id);
    }
    if let Some(id) = ask_delete {
        app.confirm_delete_account = Some(id);
    }
}

fn account_form(app: &mut App, ui: &mut Ui) {
    let editing = app.acc_form_id != 0;
    egui::Frame::new()
        .fill(SURFACE_2)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(R_CTRL))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            theme::eyebrow(ui, if editing { "Edit account" } else { "New account" });
            ui.add_space(10.0);

            let w = ui.available_width();
            let gap = SP12;
            let half = ((w - gap) / 2.0).floor().max(120.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                form_field(
                    ui,
                    "Account name",
                    &mut app.acc_form_name,
                    "e.g. Exness Real",
                    half,
                );
                form_field(ui, "Broker", &mut app.acc_form_broker, "e.g. Exness", half);
            });
            ui.add_space(10.0);

            let login_w = 200.0_f32.min((w - gap - 160.0).max(120.0));
            let server_w = (w - login_w - gap).max(160.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                form_field(
                    ui,
                    "MT5 login (optional)",
                    &mut app.acc_form_login,
                    "digits on the account",
                    login_w,
                );
                form_field(
                    ui,
                    "MT5 server (optional)",
                    &mut app.acc_form_server,
                    "e.g. Exness-MT5Real8",
                    server_w,
                );
            });
            ui.add_space(10.0);

            let cur_w = 100.0;
            let bal_w = 196.0;
            let demo_w = (w - cur_w - bal_w - gap * 2.0).max(160.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                form_field(ui, "Currency", &mut app.acc_form_currency, "USD", cur_w);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    theme::field_label(ui, "Starting balance");
                    let sym = theme::currency_symbol(&app.acc_form_currency);
                    styled_drag_money(ui, &mut app.acc_form_balance, &sym, bal_w, 36.0);
                });
                ui.vertical(|ui| {
                    ui.set_width(demo_w);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    theme::field_label(ui, "Account type");
                    checkbox(ui, &mut app.acc_form_demo, "Demo account");
                });
            });

            if !app.acc_form_error.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(&app.acc_form_error)
                        .font(font_regular(11.5))
                        .color(RED),
                );
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if primary_button(ui, if editing { "Save account" } else { "Create account" })
                    .clicked()
                {
                    app.save_account_form();
                }
                if soft_button(ui, "Cancel", MUTED).clicked() {
                    app.cancel_account_form();
                }
            });
        });
}

fn form_field(ui: &mut Ui, label: &str, value: &mut String, hint: &str, width: f32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        theme::field_label(ui, label);
        text_field(ui, value, hint, width);
    });
}

// ---------- General: defaults ----------

fn prefs_card(app: &mut App, ui: &mut Ui, w: f32) {
    let sym = app.currency.clone();
    let mut save = false;
    let mut onboarding = false;
    card_col(ui, w, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        setting_row(
            ui,
            "Timezone",
            "Used for days, sessions and report boundaries",
            222.0,
            |ui| {
                tz_stepper(ui, &mut app.tz_edit);
                let txt = format!("UTC{}", tz_label(app.tz_edit));
                pill(ui, &txt, TEXT, SURFACE_2);
            },
        );
        hline(ui);
        setting_row(
            ui,
            "Starting balance",
            "Used for return % and equity curve",
            190.0,
            |ui| {
                styled_drag_money(ui, &mut app.balance_edit, &sym, 190.0, 44.0);
            },
        );
        hline(ui);
        setting_row(
            ui,
            "Risk per trade",
            "Your normal risk, shown as context in reports",
            120.0,
            |ui| {
                let _ = risk_control(ui, &mut app.risk_edit);
            },
        );
        hline(ui);
        setting_row(
            ui,
            "Save changes",
            "Applies timezone, risk and starting balance",
            150.0,
            |ui| {
                if primary_button(ui, "Save changes").clicked() {
                    save = true;
                }
            },
        );
        hline(ui);
        setting_row(
            ui,
            "Onboarding",
            "Replay the 4-step first-run setup",
            186.0,
            |ui| {
                if soft_button(ui, "Show onboarding again", MUTED).clicked() {
                    onboarding = true;
                }
            },
        );
    });
    if save {
        app.risk_edit = app.risk_edit.clamp(0.1, 100.0);
        app.apply_settings();
        let st = app.settings_status.clone();
        if st.to_ascii_lowercase().contains("fail") {
            app.toast_error(st);
        } else {
            app.toast(st);
        }
    }
    if onboarding {
        app.open_onboarding(0);
    }
}

// ---------- shared row helpers ----------

/// Label + helper on the left, right-aligned control on the right. Min height 44px.
fn setting_row(ui: &mut Ui, label: &str, help: &str, control_w: f32, add: impl FnOnce(&mut Ui)) {
    let total = ui.available_width();
    let gap = SP16;
    let left_w = (total - control_w - gap).max(140.0);
    ui.allocate_ui_with_layout(
        vec2(total, 44.0),
        Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_height(44.0);
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(
                vec2(left_w, 44.0),
                Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.set_width(left_w);
                        ui.label(RichText::new(label).font(font_medium(13.0)).color(TEXT));
                        if !help.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(help).font(font_regular(11.5)).color(FAINT),
                                )
                                .wrap(),
                            );
                        }
                    });
                },
            );
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                add(ui);
            });
        },
    );
}

fn shortcut_row(ui: &mut Ui, keys: &[&str], label: &str) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(w, 30.0),
        Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(
                RichText::new(label)
                    .font(font_regular(12.5))
                    .color(MUTED),
            );
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for k in keys.iter().rev() {
                    kbd(ui, k);
                }
            });
        },
    );
}

fn icon_button_tinted(ui: &mut Ui, kind: Icon, tooltip: &str, tint: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let hover = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let p = ui.painter_at(rect);
    let r = CornerRadius::same(R_CTRL);
    let fill = if hover > 0.01 {
        blend(SURFACE_2, tint, 0.10 * hover)
    } else {
        SURFACE_2
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(
        rect,
        r,
        Stroke::new(1.0, blend(BORDER, tint, 0.35 * hover)),
        StrokeKind::Inside,
    );
    theme::icon(
        &p,
        rect.center(),
        kind,
        blend(tint, Color32::WHITE, 0.15 * hover),
    );
    if resp.has_focus() {
        p.rect_stroke(
            rect.expand(1.5),
            r,
            Stroke::new(2.0, with_alpha(ACCENT, 118)),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

fn step_button(ui: &mut Ui, left: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 24.0), Sense::click());
    let hover = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let p = ui.painter_at(rect);
    if hover > 0.01 {
        p.rect_filled(rect, CornerRadius::same(4), blend(FIELD, SURFACE_3, hover));
    }
    theme::icon(
        &p,
        rect.center(),
        if left {
            Icon::ChevronLeft
        } else {
            Icon::ChevronRight
        },
        blend(MUTED, TEXT, hover),
    );
    if resp.has_focus() {
        p.rect_stroke(
            rect.expand(1.0),
            CornerRadius::same(4),
            Stroke::new(2.0, with_alpha(ACCENT, 118)),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// UTC offset pill is drawn by the caller to the left; this is the stepper + drag field.
fn tz_stepper(ui: &mut Ui, tz: &mut i32) {
    ui.allocate_ui_with_layout(
        vec2(130.0, 44.0),
        Layout::left_to_right(egui::Align::Center),
        |ui| {
            egui::Frame::new()
                .fill(FIELD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::same(R_CTRL))
                .inner_margin(egui::Margin::symmetric(4, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if step_button(ui, true)
                            .on_hover_text("30 minutes earlier")
                            .clicked()
                        {
                            *tz = (*tz - 30).clamp(-720, 840);
                        }
                        frameless_drag(ui, |ui| {
                            ui.spacing_mut().interact_size.x = 74.0;
                            ui.add(
                                egui::DragValue::new(tz)
                                    .speed(5.0)
                                    .range(-720..=840)
                                    .suffix(" min"),
                            );
                        });
                        if step_button(ui, false)
                            .on_hover_text("30 minutes later")
                            .clicked()
                        {
                            *tz = (*tz + 30).clamp(-720, 840);
                        }
                    });
                });
        },
    );
}

fn risk_control(ui: &mut Ui, value: &mut f64) -> bool {
    let mut changed = false;
    ui.allocate_ui_with_layout(
        vec2(120.0, 44.0),
        Layout::left_to_right(egui::Align::Center),
        |ui| {
            egui::Frame::new()
                .fill(FIELD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::same(R_CTRL))
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.set_width(100.0);
                    ui.horizontal(|ui| {
                        frameless_drag(ui, |ui| {
                            ui.spacing_mut().interact_size.x = 96.0;
                            let r = ui.add(
                                egui::DragValue::new(value)
                                    .speed(0.1)
                                    .range(0.1..=100.0)
                                    .max_decimals(1)
                                    .suffix("%"),
                            );
                            changed = r.changed();
                        });
                    });
                });
        },
    );
    changed
}

/// Flat mono money drag control (currency symbol + frameless DragValue in one field box).
fn styled_drag_money(ui: &mut Ui, value: &mut f64, cur: &str, width: f32, row_h: f32) {
    ui.allocate_ui_with_layout(
        vec2(width, row_h),
        Layout::left_to_right(egui::Align::Center),
        |ui| {
            egui::Frame::new()
                .fill(FIELD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::same(R_CTRL))
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    let inner = (width - 20.0).max(80.0);
                    ui.set_width(inner);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(RichText::new(cur).font(font_mono(12.0)).color(MUTED));
                        frameless_drag(ui, |ui| {
                            ui.spacing_mut().interact_size.x = (inner - 32.0).max(60.0);
                            ui.add(
                                egui::DragValue::new(value)
                                    .speed(100.0)
                                    .range(1.0..=1e12)
                                    .max_decimals(2)
                                    .custom_formatter(|v, _| thousands(v)),
                            );
                        });
                    });
                });
        },
    );
}

/// Read-only data-folder path with a Copy action.
fn folder_box(ui: &mut Ui, path: &str, copy_clicked: &mut bool) {
    ui.allocate_ui_with_layout(
        vec2(340.0, 44.0),
        Layout::left_to_right(egui::Align::Center),
        |ui| {
            egui::Frame::new()
                .fill(FIELD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::same(R_CTRL))
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.set_width(320.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let max_w = (ui.available_width() - 68.0).max(60.0);
                        let shown = fit_text(ui.painter(), path, font_mono(11.5), max_w);
                        ui.label(RichText::new(shown).font(font_mono(11.5)).color(TEXT))
                            .on_hover_text(path);
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            if small_button(ui, "Copy", ACCENT).clicked() {
                                *copy_clicked = true;
                            }
                        });
                    });
                });
        },
    );
}

/// Scope where DragValue paints no button box of its own (the parent frame is the field).
fn frameless_drag(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.bg_fill = Color32::TRANSPARENT;
            w.weak_bg_fill = Color32::TRANSPARENT;
            w.bg_stroke = Stroke::NONE;
        }
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Button, font_mono(12.5));
        add(ui);
    });
}

fn tz_label(mins: i32) -> String {
    let sign = if mins < 0 { '-' } else { '+' };
    let a = mins.abs();
    format!("{}{:02}:{:02}", sign, a / 60, a % 60)
}

fn status_summary(status: &str) -> (String, bool) {
    let low = status.to_ascii_lowercase();
    if low.contains("fail") || low.contains("could not") {
        return ("Action failed".into(), true);
    }
    let short = if status == "Settings saved" || status == "Risk per trade saved" {
        "Saved".to_string()
    } else if status == "Demo data regenerated" {
        "Demo data reset".to_string()
    } else if status.starts_with("Exported") {
        "CSV exported".to_string()
    } else if status.chars().count() > 34 {
        let mut s: String = status.chars().take(33).collect();
        s.push('…');
        s
    } else {
        status.to_string()
    };
    (short, false)
}
