//! Shared MT5 connect form (Accounts page, account modal + onboarding wizard).

use crate::app::App;
use crate::live_worker::LiveState;
use crate::theme::*;
use eframe::egui::{self, CornerRadius, RichText, Sense, Stroke, Ui};

pub struct ConnectOutcome {
    pub submitted: bool,
    pub cancelled: bool,
}

/// Inline live-sync progress line: dot + status text ("Signing in…", "Reconnecting to …")
/// and, while reconnecting, the actual network error underneath.
pub fn live_progress(app: &App, ui: &mut Ui) {
    let (label, col) = app.live_badge();
    let text = app.live_status_text();
    let breathing = matches!(
        app.live_state,
        LiveState::Live | LiveState::Connecting | LiveState::Reconnecting
    );
    let _ = label;
    let k = pulse(ui.ctx(), breathing);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
        ui.painter().circle_filled(
            rect.center(),
            3.0,
            with_alpha(col, (255.0 * k) as u8),
        );
        ui.label(RichText::new(text).font(font_regular(12.0)).color(col));
    });
    if app.live_state == LiveState::Reconnecting && !app.live_detail.trim().is_empty() {
        ui.add(
            egui::Label::new(
                RichText::new(app.live_detail.trim())
                    .font(font_regular(11.0))
                    .color(MUTED),
            )
            .wrap(),
        );
    }
}

fn field_error(ui: &mut Ui, msg: &str) {
    ui.label(RichText::new(msg).font(font_regular(11.0)).color(RED));
}

/// Broker server live search + account number + password + name + remember + helper/error + Connect.
/// `width` is the content width available; `show_cancel` adds a Cancel button next to Connect.
pub fn connect_form(
    app: &mut App,
    ui: &mut Ui,
    width: f32,
    primary_label: &str,
    show_cancel: bool,
) -> ConnectOutcome {
    let mut outcome = ConnectOutcome {
        submitted: false,
        cancelled: false,
    };
    let mut pick_server: Option<String> = None;
    let mut want_connect = false;
    let mut cancel = false;
    let w = width.max(260.0);
    let err_field = app.conn_err_field;
    let err_msg = app.conn_error.clone();
    let mut resp_server: Option<egui::Response> = None;
    let mut resp_login: Option<egui::Response> = None;
    let mut resp_pass: Option<egui::Response> = None;

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;

        field_label(ui, "Broker server");
        let resp = text_field_state(
            ui,
            &mut app.conn_server,
            "Type to search: Fusion, Exness, IC Markets…",
            w,
            err_field == 1,
        );
        resp_server = Some(resp.clone());
        if err_field == 1 && !err_msg.is_empty() {
            field_error(ui, &err_msg);
        }
        let focused = resp.has_focus();
        let q = app.conn_server.trim().to_string();
        if q.is_empty() {
            helper_text(ui, "Type to search 2,800+ broker servers.");
        } else {
            let hits: Vec<String> = crate::mt5_live::search_servers(&q, 12);
            let exact = hits.iter().any(|h| h.eq_ignore_ascii_case(&q));
            let suggestions: Vec<String> = hits
                .iter()
                .filter(|h| !h.eq_ignore_ascii_case(&q))
                .take(6)
                .cloned()
                .collect();
            if !suggestions.is_empty() && (focused || !exact) {
                // Keyboard navigation: Up/Down moves the highlight, Enter picks it.
                let len = suggestions.len();
                let intercept = focused && !exact;
                let mut idx = app.conn_sugg_idx.min(len - 1);
                if intercept {
                    if ui.input_mut(|i| {
                        i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
                    }) {
                        idx = (idx + 1) % len;
                        app.conn_sugg_idx = idx;
                    }
                    if ui.input_mut(|i| {
                        i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
                    }) {
                        idx = if idx == 0 { len - 1 } else { idx - 1 };
                        app.conn_sugg_idx = idx;
                    }
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
                    {
                        pick_server = Some(suggestions[idx].clone());
                    }
                }
                // Live-search dropdown
                egui::Frame::new()
                    .fill(SURFACE_2)
                    .stroke(Stroke::new(1.0, BORDER_HI))
                    .corner_radius(CornerRadius::same(R_CTRL))
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        // Capped height: the list scrolls instead of pushing the form off-screen.
                        egui::ScrollArea::vertical()
                            .id_salt("conn_server_suggest")
                            .max_height(104.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                for (i, h) in suggestions.iter().enumerate() {
                                    let sel = intercept && i == idx;
                                    if select_row(ui, h, sel, (w - 16.0).max(120.0)).clicked() {
                                        pick_server = Some(h.clone());
                                    }
                                }
                            });
                    });
            } else if !exact {
                ui.label(
                    RichText::new("No matching server — check the server name in MetaTrader 5.")
                        .font(font_regular(11.5))
                        .color(YELLOW),
                );
            }
        }

        ui.add_space(2.0);
        if w >= 430.0 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let login_w = (w * 0.40).clamp(150.0, 210.0);
                let pass_w = (w - login_w - 12.0).max(150.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    field_label(ui, "MT5 account");
                    let r = text_field_state(
                        ui,
                        &mut app.conn_login,
                        "e.g. 50123456",
                        login_w,
                        err_field == 2,
                    );
                    resp_login = Some(r);
                    if err_field == 2 && !err_msg.is_empty() {
                        field_error(ui, &err_msg);
                    }
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    field_label(ui, "Investor password");
                    let r = password_field_toggle_state(
                        ui,
                        &mut app.conn_password,
                        "read-only password",
                        pass_w,
                        &mut app.conn_show_pw,
                        err_field == 3,
                    );
                    resp_pass = Some(r);
                    if err_field == 3 && !err_msg.is_empty() {
                        field_error(ui, &err_msg);
                    }
                });
            });
        } else {
            field_label(ui, "MT5 account");
            let r = text_field_state(
                ui,
                &mut app.conn_login,
                "e.g. 50123456",
                w,
                err_field == 2,
            );
            resp_login = Some(r);
            if err_field == 2 && !err_msg.is_empty() {
                field_error(ui, &err_msg);
            }
            ui.add_space(2.0);
            field_label(ui, "Investor password");
            let r = password_field_toggle_state(
                ui,
                &mut app.conn_password,
                "read-only password",
                w,
                &mut app.conn_show_pw,
                err_field == 3,
            );
            resp_pass = Some(r);
            if err_field == 3 && !err_msg.is_empty() {
                field_error(ui, &err_msg);
            }
        }

        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let name_w = (w * 0.52).clamp(150.0, 250.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                field_label(ui, "Name (optional)");
                text_field(ui, &mut app.conn_name, "e.g. FusionMarket Live", name_w);
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                field_label(ui, " ");
                ui.allocate_ui_with_layout(
                    egui::vec2((w - name_w - 12.0).max(120.0), 30.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        checkbox(ui, &mut app.conn_remember, "Remember password");
                    },
                );
            });
        });

        // If these credentials match an account we already know, say so before connecting.
        let sl = app.conn_login.trim().trim_start_matches('#');
        let srv = app.conn_server.trim();
        if !sl.is_empty() && sl.chars().all(|c| c.is_ascii_digit()) {
            if let Some(a) = app
                .accounts
                .iter()
                .find(|a| a.login == sl && (srv.is_empty() || a.server.eq_ignore_ascii_case(srv)))
                .cloned()
            {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (r, _) = ui.allocate_exact_size(egui::vec2(15.0, 16.0), Sense::hover());
                    icon(&ui.painter_at(r), r.center(), Icon::Shield, ACCENT);
                    ui.label(
                        RichText::new(format!("Updates your existing account · {}", a.name))
                            .font(font_regular(11.5))
                            .color(MUTED),
                    );
                });
            }
        }

        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Read-only access via your investor password. Passwords stay in the system keyring, never the database or logs.",
                )
                .font(font_regular(11.0))
                .color(FAINT),
            )
            .wrap(),
        );

        if err_field == 0 && !err_msg.is_empty() {
            ui.add(
                egui::Label::new(
                    RichText::new(&err_msg)
                        .font(font_regular(12.0))
                        .color(RED),
                )
                .wrap(),
            );
        }

        ui.add_space(2.0);
        if !app.conn_pending {
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            if enter {
                want_connect = true;
            }
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if app.conn_pending {
                primary_button_loading(ui, "Connecting…", 152.0, 34.0);
            } else if primary_button_sized(ui, primary_label, 152.0, 34.0, true).clicked() {
                want_connect = true;
            }
            if show_cancel {
                if soft_button_sized(ui, "Cancel", MUTED, 84.0, 34.0, true).clicked() {
                    cancel = true;
                }
            }
        });
        if app.conn_pending {
            ui.add_space(4.0);
            live_progress(app, ui);
        }
    });

    if app.conn_focus_pending {
        let target = match err_field {
            1 => resp_server,
            2 => resp_login,
            3 => resp_pass,
            _ => None,
        };
        if let Some(r) = target {
            r.request_focus();
        }
        app.conn_focus_pending = false;
    }

    if let Some(s) = pick_server {
        app.conn_server = s;
        app.conn_sugg_idx = 0;
        if app.conn_err_field == 1 {
            app.conn_error.clear();
            app.conn_err_field = 0;
        }
    }
    if cancel {
        // Stops a pending connect attempt (if any) and closes the form.
        app.cancel_connect_form();
        outcome.cancelled = true;
    }
    if want_connect && !app.conn_pending {
        let ctx = ui.ctx().clone();
        // In onboarding the wizard advances to setup, so close the form on submit; the
        // modal and inline editor stay open until the live worker confirms (or fails).
        let keep_open = !app.onboard_open;
        app.connect_live(&ctx, keep_open);
        outcome.submitted = app.conn_error.is_empty();
    }
    outcome
}
