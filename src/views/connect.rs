//! Shared MT5 connect form (Accounts page + onboarding wizard).

use crate::app::App;
use crate::theme::*;
use eframe::egui::{self, CornerRadius, RichText, Sense, Stroke, Ui};

pub struct ConnectOutcome {
    pub submitted: bool,
    pub cancelled: bool,
}

/// Inline live-sync progress line: dot + status text ("Connecting to FusionMarkets-Live…").
pub fn live_progress(app: &App, ui: &mut Ui) {
    let (_, col) = app.live_badge();
    let text = app.live_status_text();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 3.0, col);
        ui.label(RichText::new(text).font(font_regular(12.0)).color(col));
    });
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

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;

        field_label(ui, "Broker server");
        let resp = text_field(
            ui,
            &mut app.conn_server,
            "Type to search: Fusion, Exness, IC Markets…",
            w,
        );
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
                                for h in &suggestions {
                                    if select_row(ui, h, false, (w - 16.0).max(120.0)).clicked() {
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
                    text_field(ui, &mut app.conn_login, "e.g. 50123456", login_w);
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    field_label(ui, "Investor password");
                    let shown = app.conn_show_pw;
                    let r = password_field_toggle(
                        ui,
                        &mut app.conn_password,
                        "read-only password",
                        pass_w,
                        &mut app.conn_show_pw,
                    );
                    let _ = (shown, r);
                });
            });
        } else {
            field_label(ui, "MT5 account");
            text_field(ui, &mut app.conn_login, "e.g. 50123456", w);
            ui.add_space(2.0);
            field_label(ui, "Investor password");
            password_field_toggle(
                ui,
                &mut app.conn_password,
                "read-only password",
                w,
                &mut app.conn_show_pw,
            );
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

        if !app.conn_error.is_empty() {
            ui.add(
                egui::Label::new(
                    RichText::new(&app.conn_error)
                        .font(font_regular(12.0))
                        .color(RED),
                )
                .wrap(),
            );
        }

        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if primary_button_sized(ui, primary_label, 152.0, 34.0, true).clicked() {
                want_connect = true;
            }
            if show_cancel {
                if soft_button_sized(ui, "Cancel", MUTED, 84.0, 34.0, true).clicked() {
                    cancel = true;
                }
            }
        });
    });

    if let Some(s) = pick_server {
        app.conn_server = s;
        app.conn_error.clear();
    }
    if cancel {
        app.conn_show_form = false;
        app.conn_error.clear();
        app.conn_password.clear();
        outcome.cancelled = true;
    }
    if want_connect {
        let ctx = ui.ctx().clone();
        app.connect_live(&ctx);
        outcome.submitted = app.conn_error.is_empty();
    }
    outcome
}
