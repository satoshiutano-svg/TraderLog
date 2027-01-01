//! Shared add/edit account modal: pick a method, then connect live MT5 or fill in
//! the manual account form. Used from the Accounts page, sidebar and Settings.

use crate::app::App;
use crate::theme::{self, *};
use crate::views::connect;
use eframe::egui::{self, Align, CornerRadius, Layout, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};

struct Flags {
    close: bool,
    back: bool,
    next_step: Option<u8>,
    save: bool,
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let step = app.add_modal_step;
    let editing = app.acc_form_id != 0;
    let width = match step {
        0 => 500.0,
        1 => 560.0,
        _ => 560.0,
    };
    let mut flags = Flags {
        close: false,
        back: false,
        next_step: None,
        save: false,
    };

    let modal = theme::modal("account_modal").show(ctx, |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 0.0;

        // Header
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let (eyebrow, title, sub) = match step {
                    0 => (
                        "ACCOUNTS",
                        "Add account".to_string(),
                        "Connect live MT5 sync, or track an account by hand.",
                    ),
                    1 => (
                        "CONNECT MT5",
                        if editing {
                            "Update connection".to_string()
                        } else {
                            "Connect live MT5".to_string()
                        },
                        "Read-only sync with your investor password.",
                    ),
                    _ => (
                        "ACCOUNT DETAILS",
                        if editing {
                            "Edit account".to_string()
                        } else {
                            "Add account manually".to_string()
                        },
                        "Separate history, balance and stats per account.",
                    ),
                };
                ui.label(
                    RichText::new(tracked(eyebrow))
                        .font(font_medium(10.0))
                        .color(ACCENT),
                );
                ui.label(RichText::new(title).font(font_medium(18.0)).color(TEXT));
                ui.label(RichText::new(sub).font(font_regular(12.0)).color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                // Always closable: closing while connecting cancels the attempt.
                if close_button(ui).clicked() {
                    flags.close = true;
                }
            });
        });
        ui.add_space(16.0);

        match step {
            0 => choose_step(ui, width, &mut flags),
            1 => connect_step(app, ui, width, editing, &mut flags),
            _ => manual_step(app, ui, width, editing, &mut flags),
        }
    });

    if modal.should_close() {
        flags.close = true;
    }
    if flags.close {
        app.cancel_account_form();
        return;
    }
    if flags.back {
        app.cancel_connect_form();
        app.add_modal_step = if step == 1 && !editing { 0 } else { 2 };
        return;
    }
    if let Some(next) = flags.next_step {
        app.add_modal_step = next;
        return;
    }
    if flags.save {
        app.save_account_form();
    }
}

// ---------- step 0: choose a method ----------

fn choose_step(ui: &mut Ui, width: f32, flags: &mut Flags) {
    ui.spacing_mut().item_spacing.y = 10.0;
    let live = choice_card(
        ui,
        width,
        Icon::Sync,
        "Connect MT5 live",
        "Sign in read-only with your investor password. Balance, trades and history sync automatically.",
        "LIVE SYNC",
    );
    if live.clicked() {
        flags.next_step = Some(1);
    }
    let manual = choice_card(
        ui,
        width,
        Icon::Edit,
        "Add account manually",
        "Enter the balance yourself and import statements or EA files whenever you like.",
        "MANUAL",
    );
    if manual.clicked() {
        flags.next_step = Some(2);
    }
    ui.add_space(4.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ghost_button(ui, "Cancel").clicked() {
            flags.close = true;
        }
    });
}

fn choice_card(
    ui: &mut Ui,
    width: f32,
    icon_kind: Icon,
    title: &str,
    desc: &str,
    tag: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 86.0), Sense::click());
    let hover = theme::anim_bool(ui.ctx(), resp.id.with("hov"), resp.hovered(), 0.12);
    let p = ui.painter_at(rect);
    let r = CornerRadius::same(R_CARD);
    let fill = blend(SURFACE, SURFACE_2, hover);
    let stroke = blend(BORDER, ACCENT, 0.35 + hover * 0.45);
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, Stroke::new(1.0, stroke), StrokeKind::Inside);

    // icon tile
    let tile = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 14.0, rect.top() + 15.0),
        Vec2::splat(34.0),
    );
    p.rect_filled(tile, CornerRadius::same(R_CTRL), SURFACE_2);
    p.rect_stroke(
        tile,
        CornerRadius::same(R_CTRL),
        Stroke::new(1.0, BORDER),
        StrokeKind::Inside,
    );
    theme::icon(
        &p,
        tile.center(),
        icon_kind,
        blend(MUTED, ACCENT, hover),
    );

    let tx = rect.left() + 62.0;
    p.text(
        egui::pos2(tx, rect.top() + 24.0),
        egui::Align2::LEFT_CENTER,
        title,
        font_medium(13.8),
        TEXT,
    );
    let tag_galley = p.layout_no_wrap(tag.to_string(), font_medium(9.5), FAINT);
    p.galley(
        egui::pos2(
            rect.right() - 14.0 - tag_galley.size().x,
            rect.top() + 24.0 - tag_galley.size().y / 2.0,
        ),
        tag_galley,
        blend(FAINT, ACCENT, hover),
    );
    let max_w = (rect.width() - 62.0 - 16.0).max(120.0);
    let g = p.layout(desc.to_string(), font_regular(11.5), MUTED, max_w);
    p.galley(egui::pos2(tx, rect.top() + 40.0), g, MUTED);

    if resp.has_focus() {
        focus_ring_pub(&p, rect, r);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn focus_ring_pub(p: &egui::Painter, rect: egui::Rect, radius: CornerRadius) {
    p.rect_stroke(
        rect.expand(1.5),
        radius,
        Stroke::new(2.0, with_alpha(ACCENT, 118)),
        StrokeKind::Outside,
    );
}

// ---------- step 1: connect MT5 ----------

fn connect_step(app: &mut App, ui: &mut Ui, width: f32, editing: bool, flags: &mut Flags) {
    if editing {
        if let Some(a) = app.active_account().cloned() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let (r, _) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
                theme::icon(&ui.painter_at(r), r.center(), Icon::Shield, MUTED);
                ui.label(
                    RichText::new(format!(
                        "Updates your existing account · {}",
                        a.name
                    ))
                    .font(font_regular(11.5))
                    .color(MUTED),
                );
            });
            ui.add_space(8.0);
        }
    }
    let form_w = (width - 8.0).max(260.0);
    let _ = connect::connect_form(app, ui, form_w, "Connect", false);

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        // Cancel / Back stay available while connecting — they stop the attempt.
        if !editing && ghost_button(ui, "← Choose another method").clicked() {
            flags.back = true;
        } else if editing && ghost_button(ui, "Edit account details").clicked() {
            flags.back = true;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ghost_button(ui, "Cancel").clicked() {
                flags.close = true;
            }
        });
    });
}

// ---------- step 2: manual add/edit form ----------

fn manual_step(app: &mut App, ui: &mut Ui, width: f32, editing: bool, flags: &mut Flags) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let err_field = app.acc_form_err_field;
    let err_msg = app.acc_form_error.clone();
    let gap = 12.0;
    let half = ((width - gap) / 2.0).floor().max(140.0);

    // Row 1: name + broker
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            field_label(ui, "Account name");
            let r = text_field_state(
                ui,
                &mut app.acc_form_name,
                "e.g. Exness Real",
                half,
                err_field == 1,
            );
            if err_field == 1 {
                field_error(ui, &err_msg);
                if app.acc_focus_pending {
                    r.request_focus();
                    app.acc_focus_pending = false;
                }
            }
        });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            field_label(ui, "Broker (optional)");
            text_field_state(
                ui,
                &mut app.acc_form_broker,
                "e.g. Exness",
                half,
                false,
            );
        });
    });
    ui.add_space(10.0);

    // Row 2: MT5 login + server
    let login_w = 190.0_f32.min((width - gap - 150.0).max(120.0));
    let server_w = (width - login_w - gap).max(140.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            field_label(ui, "MT5 login (optional)");
            let r = text_field_state(
                ui,
                &mut app.acc_form_login,
                "digits on the account",
                login_w,
                err_field == 3,
            );
            if err_field == 3 {
                field_error(ui, &err_msg);
                if app.acc_focus_pending {
                    r.request_focus();
                    app.acc_focus_pending = false;
                }
            }
        });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            field_label(ui, "MT5 server (optional)");
            text_field_state(
                ui,
                &mut app.acc_form_server,
                "e.g. Exness-MT5Real8",
                server_w,
                false,
            );
        });
    });
    ui.add_space(10.0);

    // Row 3: currency + starting balance + demo
    let cur_w = 92.0;
    let bal_w = 184.0;
    let demo_w = (width - cur_w - bal_w - gap * 2.0).max(140.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            field_label(ui, "Currency");
            let r = text_field_state(
                ui,
                &mut app.acc_form_currency,
                "USD",
                cur_w,
                err_field == 2,
            );
            if err_field == 2 {
                field_error(ui, &err_msg);
                if app.acc_focus_pending {
                    r.request_focus();
                    app.acc_focus_pending = false;
                }
            }
        });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            field_label(ui, "Starting balance");
            let code = app.acc_form_currency.trim().to_ascii_uppercase();
            let sym = match code.as_str() {
                "EUR" => "€",
                "GBP" => "£",
                "JPY" | "CNY" => "¥",
                "INR" => "₹",
                "PKR" => "Rs ",
                "USD" | "AUD" | "CAD" | "NZD" | "SGD" | "HKD" => "$",
                // Unknown or half-typed codes: keep a neutral symbol instead of echoing the raw text.
                _ => "$",
            };
            let linked = !app.acc_form_login.trim().is_empty()
                || !app.acc_form_server.trim().is_empty();
            if linked {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Set by MT5 sync")
                        .font(font_regular(11.5))
                        .color(FAINT),
                );
            } else {
                crate::views::settings::money_input(
                    ui,
                    &mut app.acc_form_balance,
                    &sym,
                    bal_w,
                    34.0,
                );
            }
            if err_field == 4 {
                field_error(ui, &err_msg);
            }
        });
        ui.vertical(|ui| {
            ui.set_width(demo_w);
            ui.spacing_mut().item_spacing.y = 4.0;
            field_label(ui, "Account type");
            ui.add_space(4.0);
            checkbox(ui, &mut app.acc_form_demo, "Demo account");
        });
    });

    if err_field == 0 && !err_msg.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new(&err_msg).font(font_regular(11.5)).color(RED));
    }

    ui.add_space(14.0);
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if primary_button_sized(
            ui,
            if editing { "Save account" } else { "Create account" },
            140.0,
            34.0,
            true,
        )
        .clicked()
            || enter
        {
            flags.save = true;
        }
        if soft_button_sized(ui, "Cancel", MUTED, 82.0, 32.0, true).clicked() {
            flags.close = true;
        }
        if !editing {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ghost_button(ui, "← Back").clicked() {
                    flags.back = true;
                }
            });
        }
    });
}

fn field_error(ui: &mut Ui, msg: &str) {
    ui.label(
        RichText::new(msg)
            .font(font_regular(11.0))
            .color(RED),
    );
}
