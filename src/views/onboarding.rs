//! First-run onboarding wizard: 4 steps, 456px content in a centered 504px card over a 65% scrim.
//!
//! Step 0: how to start (Connect MT5 / Explore demo / Blank journal)
//! Step 1: MT5 connect form (shared with Accounts) + "I'll do this later" + background progress
//! Step 2: quick setup (currency, timezone, starting balance, risk %)
//! Step 3: "You're set." checklist + Open dashboard

use crate::app::{App, OnboardChoice};
use crate::live_worker::LiveState;
use crate::theme::{self, *};
use crate::views::connect;
use eframe::egui::{
    self, CornerRadius, Layout, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};

const CARD_W: f32 = 456.0;

pub fn show(app: &mut App, ctx: &egui::Context) {
    let step = app.onboard_step.min(3);
    theme::modal("onboarding").show(ctx, |ui| {
        ui.set_width(CARD_W);
        ui.spacing_mut().item_spacing.y = 0.0;

        // header: brand + step counter
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::hover());
            let p = ui.painter_at(r);
            p.rect_filled(r, CornerRadius::same(6), ACCENT_SOLID);
            p.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                "T",
                font_bold(12.5),
                egui::Color32::from_rgb(244, 246, 250),
            );
            ui.label(RichText::new("TraderLog").font(font_bold(13.0)).color(TEXT));
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("Step {} of 4", step + 1))
                        .font(font_mono(10.0))
                        .color(FAINT),
                );
            });
        });
        ui.add_space(14.0);

        // progress dots
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for i in 0..4 {
                let w = if i == step { 22.0 } else { 10.0 };
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 4.0), Sense::hover());
                let col = if i == step {
                    ACCENT
                } else if i < step {
                    blend(ACCENT, SURFACE_2, 0.55)
                } else {
                    SURFACE_3
                };
                ui.painter().rect_filled(r, CornerRadius::same(2), col);
            }
        });
        ui.add_space(18.0);

        // Body scrolls if the viewport cannot fit the step (e.g. server suggestions open).
        let body_cap = (ctx.content_rect().height() - 232.0).max(160.0);
        egui::ScrollArea::vertical()
            .id_salt("onboard_body")
            .max_height(body_cap)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(CARD_W);
                match step {
                    0 => step_choice(app, ui),
                    1 => step_connect(app, ui),
                    2 => step_setup(app, ui),
                    _ => step_done(app, ui),
                }
            });

        ui.add_space(16.0);
        if step != 1 && !app.onboard_error.is_empty() {
            ui.add(
                egui::Label::new(
                    RichText::new(&app.onboard_error)
                        .font(font_regular(12.0))
                        .color(RED),
                )
                .wrap(),
            );
            ui.add_space(8.0);
        }

        // footer actions (one primary at most)
        ui.horizontal(|ui| {
            match step {
                0 => {
                    if ghost_button(ui, "Skip setup").clicked() {
                        app.skip_onboarding();
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button_sized(ui, "Continue", 112.0, 34.0, true).clicked() {
                            app.onboard_continue(ctx);
                        }
                    });
                }
                1 => {
                    if ghost_button(ui, "Back").clicked() {
                        app.onboard_back();
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ghost_button(ui, "I'll do this later").clicked() {
                            app.onboard_skip_connect();
                        }
                    });
                }
                2 => {
                    if ghost_button(ui, "Back").clicked() {
                        app.onboard_back();
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button_sized(ui, "Continue", 112.0, 34.0, true).clicked() {
                            app.onboard_continue(ctx);
                        }
                    });
                }
                _ => {
                    if ghost_button(ui, "Back").clicked() {
                        app.onboard_back();
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button_sized(ui, "Open dashboard", 152.0, 34.0, true).clicked()
                        {
                            app.onboard_continue(ctx);
                        }
                    });
                }
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if step != 1 {
                kbd(ui, "Enter");
                ui.label(RichText::new("next").font(font_regular(10.5)).color(FAINT));
                ui.add_space(8.0);
            }
            kbd(ui, "Esc");
            ui.label(RichText::new("skip").font(font_regular(10.5)).color(FAINT));
        });
    });
}

fn heading(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).font(font_medium(20.0)).color(TEXT));
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            RichText::new(subtitle)
                .font(font_regular(12.5))
                .color(MUTED),
        )
        .wrap(),
    );
    ui.add_space(16.0);
}

// ---------- step 0: choose how to start ----------

fn step_choice(app: &mut App, ui: &mut Ui) {
    heading(ui, "Welcome to TraderLog", "Local-first trading journal. Pick how to start.");
    let choices = [
        (
            OnboardChoice::Mt5,
            theme::Icon::Accounts,
            "Connect my MT5 account",
            "Read-only live sync.",
        ),
        (
            OnboardChoice::Demo,
            theme::Icon::Spark,
            "Explore with demo data",
            "Sample account to look around.",
        ),
        (
            OnboardChoice::Blank,
            theme::Icon::Journal,
            "Start with a blank journal",
            "Just your trades and notes.",
        ),
    ];
    for (choice, icon_kind, title, desc) in choices {
        let selected = app.onboard_choice == choice;
        if choice_card(ui, icon_kind, title, desc, selected).clicked() {
            app.onboard_choice = choice;
            app.onboard_error.clear();
        }
        ui.add_space(8.0);
    }
}

fn choice_card(
    ui: &mut Ui,
    icon_kind: theme::Icon,
    title: &str,
    desc: &str,
    selected: bool,
) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 68.0), Sense::click());
    let hov = anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let p = ui.painter_at(rect);
    let r = CornerRadius::same(R_CARD);
    let fill = if selected {
        blend(SURFACE_2, ACCENT, 0.07)
    } else {
        blend(SURFACE_2, SURFACE_3, hov * 0.8)
    };
    let stroke = if selected {
        blend(BORDER_HI, ACCENT, 0.55)
    } else {
        blend(BORDER, BORDER_HI, hov)
    };
    p.rect_filled(rect, r, fill);
    p.rect_stroke(rect, r, Stroke::new(1.0, stroke), StrokeKind::Inside);

    // icon tile
    let ir = egui::Rect::from_min_size(egui::pos2(rect.left() + 12.0, rect.top() + 18.0), Vec2::new(32.0, 32.0));
    p.rect_filled(ir, CornerRadius::same(8), if selected { ACCENT_DIM } else { SURFACE });
    p.rect_stroke(ir, CornerRadius::same(8), Stroke::new(1.0, BORDER), StrokeKind::Inside);
    theme::icon(&p, ir.center(), icon_kind, if selected { ACCENT } else { MUTED });

    p.text(
        egui::pos2(rect.left() + 56.0, rect.top() + 23.0),
        egui::Align2::LEFT_CENTER,
        title,
        font_medium(13.0),
        TEXT,
    );
    let desc_galley = p.layout(
        desc.to_string(),
        font_regular(11.5),
        MUTED,
        rect.width() - 56.0 - 46.0,
    );
    p.galley(egui::pos2(rect.left() + 56.0, rect.top() + 34.0), desc_galley, MUTED);

    // radio indicator
    let c = egui::pos2(rect.right() - 22.0, rect.top() + 24.0);
    p.circle_stroke(c, 7.0, Stroke::new(1.4, if selected { ACCENT } else { BORDER_HI }));
    if selected {
        p.circle_filled(c, 3.6, ACCENT);
    }
    if resp.has_focus() {
        p.rect_stroke(
            rect.expand(1.5),
            r,
            Stroke::new(2.0, with_alpha(ACCENT, 118)),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------- step 1: connect MT5 ----------

fn step_connect(app: &mut App, ui: &mut Ui) {
    heading(
        ui,
        "Connect your MT5 account",
        "Read-only live sync with your investor password.",
    );
    if app.is_linked() && app.live_state != LiveState::Offline {
        connect::live_progress(app, ui);
        ui.add_space(10.0);
    }
    let out = connect::connect_form(app, ui, CARD_W, "Connect & continue", false);
    if out.submitted {
        app.onboard_step = 2;
        app.onboard_error.clear();
    }
}

// ---------- step 2: quick setup ----------

fn step_setup(app: &mut App, ui: &mut Ui) {
    heading(
        ui,
        "Quick setup",
        "Defaults for your journal. Change them anytime in Settings.",
    );
    if app.is_linked() && app.live_state != LiveState::Offline {
        connect::live_progress(app, ui);
        ui.add_space(10.0);
    }

    setup_row(ui, "Currency", "3-letter code", |ui| {
        text_field(ui, &mut app.onboard_currency, "USD", 96.0);
    });

    let tz = app.onboard_tz;
    setup_row(ui, "Timezone", "For days and sessions", |ui| {
        // setup_row lays controls out right-to-left: add ">" (+30) first so it lands on the right.
        if chevron_button(ui, false).clicked() {
            app.onboard_tz = (tz + 30).clamp(-720, 840);
        }
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!("UTC{}", tz_label(tz)))
                .font(font_mono(12.5))
                .color(TEXT),
        );
        ui.add_space(2.0);
        if chevron_button(ui, true).clicked() {
            app.onboard_tz = (tz - 30).clamp(-720, 840);
        }
    });

    let sym = theme::currency_symbol(app.onboard_currency.trim());
    setup_row(ui, "Starting balance", "For return % and equity", |ui| {
        ui.scope(|ui| {
            style_drag_value(ui);
            ui.add(
                egui::DragValue::new(&mut app.onboard_balance)
                    .speed(50.0)
                    .range(0.0..=1_000_000_000.0)
                    .fixed_decimals(2)
                    .prefix(sym.clone()),
            );
        });
    });

    setup_row(ui, "Risk per trade", "Shown as context in reports", |ui| {
        ui.scope(|ui| {
            style_drag_value(ui);
            ui.add(
                egui::DragValue::new(&mut app.onboard_risk)
                    .speed(0.1)
                    .range(0.1..=100.0)
                    .fixed_decimals(1)
                    .suffix("%"),
            );
        });
    });
}

fn style_drag_value(ui: &mut Ui) {
    ui.visuals_mut().widgets.inactive.bg_fill = FIELD;
    ui.visuals_mut().widgets.inactive.weak_bg_fill = FIELD;
    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    ui.visuals_mut().widgets.hovered.bg_fill = SURFACE_2;
    ui.visuals_mut().widgets.hovered.weak_bg_fill = SURFACE_2;
    ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_HI);
    ui.visuals_mut().widgets.active.bg_fill = SURFACE_2;
    ui.visuals_mut().widgets.active.weak_bg_fill = SURFACE_2;
    ui.spacing_mut().interact_size.x = 132.0;
}

fn setup_row(ui: &mut Ui, label: &str, help: &str, add: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(w, 46.0),
        Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.set_width((w - 190.0).max(120.0));
                ui.label(RichText::new(label).font(font_medium(12.8)).color(TEXT));
                ui.label(RichText::new(help).font(font_regular(11.2)).color(FAINT));
            });
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                add(ui);
            });
        },
    );
    ui.add_space(10.0);
}

// ---------- step 3: done ----------

fn step_done(app: &mut App, ui: &mut Ui) {
    heading(ui, "You're set.", "Ready to go. Everything can be changed later.");
    let now_code = app.onboard_currency.clone();
    let sym = theme::currency_symbol(&now_code);
    check_line(ui, "Local only — your journal stays on this device.");
    let account_line = match app.active_account() {
        Some(a) => format!(
            "Account: {} · {}{} ({})",
            a.name,
            sym,
            thousands(a.initial_balance),
            if a.is_demo { "demo" } else { "live" }
        ),
        None => "No account yet — add one in Accounts.".to_string(),
    };
    check_line(ui, &account_line);
    check_line(
        ui,
        &format!(
            "Days in UTC{} · risk {:.1}%",
            tz_label(app.tz_offset_mins),
            app.risk_pct
        ),
    );
    let live_line = if app.is_linked() {
        format!("MT5: {}", app.live_status_text())
    } else if app.onboard_choice == OnboardChoice::Mt5 {
        "MT5 not connected yet.".to_string()
    } else {
        "MT5 sync and CSV import live in Accounts.".to_string()
    };
    check_line(ui, &live_line);
    check_line(ui, "Ctrl+1…6 pages · / search · Ctrl+Enter save · F11 fullscreen");
    ui.add_space(4.0);
}

fn check_line(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 9.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, CornerRadius::same(R_PILL), with_alpha(GREEN, 26));
        theme::icon(&p, rect.center(), theme::Icon::Check, GREEN);
        ui.add(
            egui::Label::new(RichText::new(text).font(font_regular(12.5)).color(TEXT)).wrap(),
        );
    });
    ui.add_space(9.0);
}
