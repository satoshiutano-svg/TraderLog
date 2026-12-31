//! Accounts page: live MT5 connection, shared connect form, and collapsible manual
//! import / folder sync / EA spool / activity log.
//!
//! Design rules: flat 1px borders, 10px card radius, 6px control radius, one accent,
//! green/red reserved for P&L + status, yellow for connecting / warnings.

use crate::app::App;
use crate::live_worker::LiveState;
use crate::metrics;
use crate::mt5;
use crate::theme::{self, *};
use crate::views::connect;
use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, Pos2, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::path::{Path, PathBuf};

pub fn show(app: &mut App, ui: &mut Ui) {
    let mut add_clicked = false;

    theme::page_header(
        ui,
        "Data",
        "Accounts",
        "Live MT5 sync, imports and folder sync.",
        |ui| {
            if soft_button(ui, "Add account", ACCENT).clicked() {
                add_clicked = true;
            }
        },
    );
    if add_clicked {
        app.open_add_account();
    }
    ui.add_space(14.0);

    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("sync_scroll")
        .auto_shrink([false, false]);
    if let Some(v) = crate::qa::var("TRADERLOG_SCROLL") {
        if let Ok(off) = v.trim().parse::<f32>() {
            scroll = scroll.vertical_scroll_offset(off);
        }
    }
    scroll.show(ui, |ui| {
        let avail = ui.available_width();
        let col_w = avail.min(860.0);
        let pad = ((avail - col_w) / 2.0).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(pad);
            ui.vertical(|ui| {
                ui.set_width(col_w);
                ui.spacing_mut().item_spacing.y = 0.0;

                let linked_active = app.is_linked();
                let n_accounts = app.accounts.len();
                let editing_conn = app.conn_show_form;

                if n_accounts == 0 {
                    no_account_card(app, ui, col_w);
                    ui.add_space(12.0);
                    if editing_conn {
                        connection_card(app, ui, col_w, false);
                        ui.add_space(12.0);
                    }
                } else if linked_active {
                    live_card(app, ui, col_w);
                    ui.add_space(12.0);
                    if editing_conn {
                        connection_card(app, ui, col_w, true);
                        ui.add_space(12.0);
                    }
                } else {
                    unlinked_card(app, ui, col_w);
                    ui.add_space(12.0);
                    if editing_conn {
                        connection_card(app, ui, col_w, false);
                        ui.add_space(12.0);
                    }
                }

                if n_accounts >= 2 {
                    accounts_list(app, ui, col_w);
                    ui.add_space(12.0);
                }

                advanced_section(app, ui, col_w);
                ui.add_space(24.0);
            });
        });
    });
}

// ---------- empty state ----------

fn no_account_card(app: &mut App, ui: &mut Ui, w: f32) {
    card_col(ui, w, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let (tile, _) = ui.allocate_exact_size(Vec2::new(36.0, 36.0), Sense::hover());
            let p = ui.painter_at(tile);
            p.rect_filled(tile, CornerRadius::same(R_CTRL), SURFACE_2);
            p.rect_stroke(
                tile,
                CornerRadius::same(R_CTRL),
                Stroke::new(1.0, BORDER),
                StrokeKind::Inside,
            );
            theme::icon(&p, tile.center(), Icon::Wallet, MUTED);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new("No account yet").font(font_medium(15.0)).color(TEXT));
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Connect an MT5 account live, or add one by hand to start journaling.",
                        )
                        .font(font_regular(12.0))
                        .color(MUTED),
                    )
                    .wrap(),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if soft_button(ui, "Add account", ACCENT).clicked() {
                    app.open_add_account();
                }
            });
        });
    });
}

// ---------- unlinked account call-to-action ----------

fn unlinked_card(app: &mut App, ui: &mut Ui, w: f32) {
    let acc = app.active_account().cloned();
    let mut connect = false;
    card_col(ui, w, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let (tile, _) = ui.allocate_exact_size(Vec2::new(36.0, 36.0), Sense::hover());
            let p = ui.painter_at(tile);
            p.rect_filled(tile, CornerRadius::same(R_CTRL), SURFACE_2);
            p.rect_stroke(
                tile,
                CornerRadius::same(R_CTRL),
                Stroke::new(1.0, BORDER),
                StrokeKind::Inside,
            );
            theme::icon(&p, tile.center(), Icon::Sync, MUTED);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new("Live MT5 sync is off")
                        .font(font_medium(13.5))
                        .color(TEXT),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "This account is tracked locally. Connect it to pull balance and trades automatically.",
                        )
                        .font(font_regular(12.0))
                        .color(MUTED),
                    )
                    .wrap(),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if soft_button(ui, "Connect live", ACCENT).clicked() {
                    connect = true;
                }
            });
        });
    });
    if connect {
        app.conn_show_form = true;
        app.conn_error.clear();
        app.conn_err_field = 0;
        app.conn_password.clear();
        if let Some(a) = acc {
            if app.conn_login.trim().is_empty() {
                app.conn_login = a.login;
            }
            if app.conn_server.trim().is_empty() {
                app.conn_server = a.server;
            }
        }
    }
}

// ---------- all accounts list (2+ accounts) ----------

fn accounts_list(app: &mut App, ui: &mut Ui, w: f32) {
    let counts = app.db.account_trade_counts();
    let accounts = app.accounts.clone();
    let active = app.account_id;
    let mut switch_to: Option<i64> = None;
    let mut edit_id: Option<i64> = None;
    let mut ask_delete: Option<i64> = None;

    card_col(ui, w, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            section_title(ui, "All accounts");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} account{}",
                        accounts.len(),
                        if accounts.len() == 1 { "" } else { "s" }
                    ))
                    .font(font_mono(10.5))
                    .color(FAINT),
                );
            });
        });
        ui.add_space(8.0);
        for (i, a) in accounts.iter().enumerate() {
            if i > 0 {
                hline(ui);
            }
            let selected = a.id == active;
            egui::Frame::new()
                .fill(if selected {
                    blend(SURFACE, ACCENT, 0.08)
                } else {
                    egui::Color32::TRANSPARENT
                })
                .corner_radius(CornerRadius::same(R_CTRL))
                .inner_margin(egui::Margin::symmetric(8, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(
                                    RichText::new(&a.name)
                                        .font(font_medium(13.0))
                                        .color(TEXT),
                                );
                                if selected {
                                    pill(ui, "ACTIVE", ACCENT, with_alpha(ACCENT, 26));
                                }
                                if a.is_demo {
                                    pill(ui, "DEMO", YELLOW, with_alpha(YELLOW, 24));
                                }
                            });
                            let mut parts: Vec<String> = Vec::new();
                            if !a.login.trim().is_empty() {
                                parts.push(format!("login {}", a.login.trim()));
                            }
                            if !a.server.trim().is_empty() {
                                parts.push(a.server.trim().to_string());
                            }
                            if parts.is_empty() && !a.broker.trim().is_empty() {
                                parts.push(a.broker.trim().to_string());
                            }
                            let n = counts.get(&a.id).copied().unwrap_or(0);
                            parts.push(format!(
                                "{} trade{}",
                                n,
                                if n == 1 { "" } else { "s" }
                            ));
                            parts.push(a.currency.clone());
                            ui.label(
                                RichText::new(parts.join("  ·  "))
                                    .font(font_mono(10.5))
                                    .color(FAINT),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if small_button(ui, "Delete", MUTED).clicked() {
                                ask_delete = Some(a.id);
                            }
                            if small_button(ui, "Edit", MUTED).clicked() {
                                edit_id = Some(a.id);
                            }
                            if !selected && small_button(ui, "Switch", ACCENT).clicked() {
                                switch_to = Some(a.id);
                            }
                        });
                    });
                });
        }
    });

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

// ---------- live account card ----------

fn live_card(app: &mut App, ui: &mut Ui, w: f32) {
    let acc = app.active_account().cloned();
    let state = app.live_state;
    let detail = app.live_detail.clone();
    let synced = app.live_synced_at;
    let tz = app.tz_offset_mins;
    let now = metrics::now_ms();
    let live_balance = app.live_balance;
    let fallback_balance = app.initial_balance + app.trades.iter().map(|t| t.pnl).sum::<f64>();
    let conn_error = app.conn_error.clone();
    let editing = app.conn_show_form;
    let has_live = app.live.is_some() || state != LiveState::Offline;
    let (badge, badge_col) = app.live_badge();

    let balance = if live_balance > 0.0 { live_balance } else { fallback_balance };

    card_col(ui, w, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let Some(a) = acc.as_ref() else {
            ui.label(
                RichText::new("No account selected. Connect one below.")
                    .font(font_regular(12.0))
                    .color(MUTED),
            );
            return;
        };
        let cur_code = if a.currency.trim().is_empty() {
            "USD".to_string()
        } else {
            a.currency.trim().to_uppercase()
        };
        let sym = theme::currency_symbol(&cur_code);

        // Header: account identity on the left, status pill on the right.
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.set_max_width((ui.available_width() - 150.0).max(220.0));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new(&a.name)
                            .font(font_medium(15.0))
                            .color(TEXT),
                    );
                    if a.is_demo {
                        pill(ui, "DEMO", ACCENT, with_alpha(ACCENT, 26));
                    } else {
                        pill(ui, "REAL", MUTED, SURFACE_2);
                    }
                });
                let mut parts: Vec<String> = Vec::new();
                if !a.login.trim().is_empty() {
                    parts.push(format!("login {}", a.login.trim()));
                }
                if !a.server.trim().is_empty() {
                    parts.push(a.server.trim().to_string());
                }
                if !a.broker.trim().is_empty() {
                    parts.push(a.broker.trim().to_string());
                }
                if !parts.is_empty() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(parts.join(" · "))
                                .font(font_regular(12.0))
                                .color(MUTED),
                        )
                        .wrap(),
                    );
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                theme::status_pill(ui, badge, badge_col);
            });
        });

        // Balance + last sync.
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                theme::eyebrow(ui, "Balance at broker");
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new(theme::money(balance, &sym))
                            .font(font_mono(30.0))
                            .color(TEXT),
                    );
                    pill(ui, &cur_code, MUTED, SURFACE_2);
                });
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    theme::eyebrow(ui, "Last sync");
                    if synced > 0 {
                        ui.label(
                            RichText::new(theme::rel_time(synced, now))
                                .font(font_mono(12.0))
                                .color(MUTED),
                        )
                        .on_hover_text(theme::dt_long(synced, tz));
                    } else {
                        ui.label(
                            RichText::new("Not synced yet")
                                .font(font_mono(12.0))
                                .color(MUTED),
                        );
                    }
                    ui.label(
                        RichText::new("Auto-syncs every 60s · read-only")
                            .font(font_regular(11.0))
                            .color(FAINT),
                    );
                });
            });
        });

        // Status line ("Connecting to FusionMarkets-Live…", "Live · synced 2m ago").
        ui.add_space(12.0);
        connect::live_progress(app, ui);
        if state == LiveState::Connecting {
            ui.add_space(3.0);
            ui.label(
                RichText::new("This usually takes a few seconds.")
                    .font(font_regular(11.0))
                    .color(FAINT),
            );
        }

        // Friendly auth-failure surface.
        if state == LiveState::AuthFailed {
            ui.add_space(12.0);
            auth_failed_banner(ui, &a.server);
        }

        if !conn_error.is_empty() && !editing {
            ui.add_space(8.0);
            ui.add(
                egui::Label::new(
                    RichText::new(&conn_error)
                        .font(font_regular(12.0))
                        .color(RED),
                )
                .wrap(),
            );
        }

        // Actions: at most one primary button; the form takes over while editing.
        ui.add_space(14.0);
        let mut want_sync = false;
        let mut want_change = false;
        let mut want_disconnect = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            match state {
                LiveState::AuthFailed => {
                    if !editing {
                        if primary_button(ui, "Change password").clicked() {
                            want_change = true;
                        }
                    }
                    if soft_button(ui, "Try again", ACCENT).clicked() {
                        want_sync = true;
                    }
                }
                _ => {
                    let sync_label = if state == LiveState::NeedsPassword {
                        "Enter password"
                    } else if state == LiveState::Offline
                        && detail.eq_ignore_ascii_case("disconnected")
                    {
                        "Reconnect"
                    } else {
                        "Sync now"
                    };
                    let clicked = if editing {
                        soft_button(ui, sync_label, ACCENT).clicked()
                    } else {
                        primary_button(ui, sync_label).clicked()
                    };
                    if clicked {
                        want_sync = true;
                    }
                    if !editing && soft_button(ui, "Change password", ACCENT).clicked() {
                        want_change = true;
                    }
                }
            }
            if has_live && soft_button(ui, "Disconnect", MUTED).clicked() {
                want_disconnect = true;
            }
        });

        if want_sync {
            app.sync_now_live(ui.ctx());
        }
        if want_change {
            app.conn_show_form = true;
            if app.conn_login.trim().is_empty() {
                app.conn_login = a.login.clone();
            }
            if app.conn_server.trim().is_empty() {
                app.conn_server = a.server.clone();
            }
            app.conn_password.clear();
            app.conn_error.clear();
        }
        if want_disconnect {
            // App::render_modals draws the central confirm dialog.
            app.confirm_disconnect = true;
        }
    });
}

fn auth_failed_banner(ui: &mut Ui, server: &str) {
    egui::Frame::new()
        .fill(blend(SURFACE, RED, 0.07))
        .stroke(Stroke::new(1.0, with_alpha(RED, 90)))
        .corner_radius(CornerRadius::same(R_CTRL))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (r, _) = ui.allocate_exact_size(Vec2::new(18.0, 22.0), Sense::hover());
                theme::icon(ui.painter(), r.center(), Icon::Warning, RED);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let title = if server.trim().is_empty() {
                        "Sign-in failed".to_string()
                    } else {
                        format!("Couldn't sign in to {}", server.trim())
                    };
                    ui.label(RichText::new(title).font(font_medium(13.0)).color(TEXT));
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Check the MT5 account number and investor password, then try again. TraderLog is read-only — it can never place trades.",
                            )
                            .font(font_regular(12.0))
                            .color(MUTED),
                        )
                        .wrap(),
                    );
                });
            });
        });
}

// ---------- connect form / collapsed summary ----------

fn connection_card(app: &mut App, ui: &mut Ui, w: f32, linked: bool) {
    let state = app.live_state;
    card_col(ui, w, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        section_title(
            ui,
            if linked {
                "Update live connection"
            } else {
                "Connect your MT5 account"
            },
        );
        let helper = if linked {
            "Update the password or server for this account. Read-only — TraderLog can never place trades."
        } else {
            "Search your broker's server, then enter your MT5 account number and password. Read-only — TraderLog pulls balance and trade history and can never place an order."
        };
        ui.add(
            egui::Label::new(RichText::new(helper).font(font_regular(12.0)).color(MUTED)).wrap(),
        );
        // The live card directly above already shows the status line while the form is
        // open, so only repeat it when the card itself may be off-screen (none here).
        // NeedsPassword is intentionally left out: the form's password-field error is
        // the cue, and repeating the same sentence twice in one view is noise.
        if linked
            && matches!(
                state,
                LiveState::Connecting | LiveState::Reconnecting | LiveState::AuthFailed
            )
            && !app.conn_show_form
        {
            ui.add_space(2.0);
            connect::live_progress(app, ui);
        }
        ui.add_space(4.0);
        let form_w = ui.available_width().clamp(260.0, 640.0);
        let _ = connect::connect_form(app, ui, form_w, "Connect", true);
    });
}

// ---------- advanced disclosure ----------

fn advanced_section(app: &mut App, ui: &mut Ui, col_w: f32) {
    let open = app.conn_show_advanced;
    let resp = disclosure_header(
        ui,
        col_w,
        open,
        "Advanced · manual import & folder sync",
        "Folder watch, statement import, EA spool and sync activity",
    );
    if resp.clicked() {
        app.conn_show_advanced = !open;
    }
    if !app.conn_show_advanced {
        return;
    }
    ui.add_space(12.0);

    if !app.sync_status.is_empty() {
        status_banner(
            ui,
            col_w,
            app.sync_status_ok,
            app.sync_status_ts,
            &app.sync_status,
            app.tz_offset_mins,
        );
        ui.add_space(12.0);
    }
    folder_card(app, ui, col_w);
    ui.add_space(12.0);
    import_card(app, ui, col_w);
    ui.add_space(12.0);
    ea_card(app, ui, col_w);
    ui.add_space(12.0);
    activity_card(app, ui, col_w);
}

fn disclosure_header(ui: &mut Ui, w: f32, open: bool, title: &str, hint: &str) -> egui::Response {
    let h = 56.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let p = ui.painter_at(rect);
    let hov = anim_bool(ui.ctx(), resp.id.with("hov"), resp.hovered(), 0.14);
    let t = anim_bool(ui.ctx(), resp.id.with("open"), open, 0.16);
    p.rect_filled(
        rect,
        CornerRadius::same(R_CARD),
        blend(SURFACE, SURFACE_2, 0.65 * hov),
    );
    p.rect_stroke(
        rect,
        CornerRadius::same(R_CARD),
        Stroke::new(1.0, blend(BORDER, BORDER_HI, hov)),
        StrokeKind::Inside,
    );

    // Chevron: points right when closed, rotates down when open.
    let c = Pos2::new(rect.left() + 26.0, rect.center().y);
    let angle = -std::f32::consts::FRAC_PI_2 * (1.0 - t);
    let (sa, ca) = angle.sin_cos();
    let rot = |x: f32, y: f32| Pos2::new(c.x + x * ca - y * sa, c.y + x * sa + y * ca);
    let stroke = Stroke::new(1.6, blend(MUTED, TEXT, hov));
    p.line_segment([rot(-4.0, -1.8), rot(0.0, 2.2)], stroke);
    p.line_segment([rot(0.0, 2.2), rot(4.0, -1.8)], stroke);

    p.text(
        Pos2::new(rect.left() + 46.0, rect.center().y - 8.5),
        Align2::LEFT_CENTER,
        title,
        font_medium(13.5),
        TEXT,
    );
    p.text(
        Pos2::new(rect.left() + 46.0, rect.center().y + 9.0),
        Align2::LEFT_CENTER,
        hint,
        font_regular(11.5),
        MUTED,
    );
    p.text(
        Pos2::new(rect.right() - 16.0, rect.center().y),
        Align2::RIGHT_CENTER,
        if open { "Hide" } else { "Show" },
        font_medium(11.5),
        blend(FAINT, TEXT, hov),
    );
    if resp.has_focus() {
        p.rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(R_CARD),
            Stroke::new(2.0, with_alpha(ACCENT, 118)),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn status_banner(ui: &mut Ui, w: f32, ok: bool, ts: i64, text: &str, tz: i32) {
    let color = if ok { GREEN } else { RED };
    let inner_w = (w - 30.0).max(1.0);
    egui::Frame::new()
        .fill(blend(SURFACE, color, 0.07))
        .stroke(Stroke::new(1.0, with_alpha(color, 80)))
        .corner_radius(CornerRadius::same(R_CARD))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (r, _) = ui.allocate_exact_size(Vec2::new(18.0, 20.0), Sense::hover());
                theme::icon(
                    ui.painter(),
                    r.center(),
                    if ok { Icon::Check } else { Icon::Warning },
                    color,
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(
                        egui::Label::new(RichText::new(text).font(font_regular(12.5)).color(TEXT))
                            .wrap(),
                    );
                    if ts > 0 {
                        ui.label(
                            RichText::new(dt_short(ts, tz))
                                .font(font_mono(10.5))
                                .color(FAINT),
                        );
                    }
                });
            });
        });
}

// ---------- manual: folder watch ----------

fn folder_card(app: &mut App, ui: &mut Ui, w: f32) {
    let ctx = ui.ctx().clone();
    card_col(ui, w, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            section_title(ui, "Live folder sync");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if app.sync_auto {
                    if !app.folder_exists {
                        pill(ui, "FOLDER MISSING", YELLOW, with_alpha(YELLOW, 24));
                    } else if app.folder_pending > 0 {
                        pill(
                            ui,
                            &format!("{} WAITING", app.folder_pending),
                            YELLOW,
                            with_alpha(YELLOW, 24),
                        );
                    } else {
                        pill(ui, "WATCHING", GREEN, with_alpha(GREEN, 22));
                    }
                } else {
                    pill(ui, "PAUSED", FAINT, SURFACE_2);
                }
            });
        });
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Point this at a folder where MT5 statements or the EA spool file land. New or changed CSV, HTML and JSONL files are imported automatically — nothing leaves this PC.",
                )
                .font(font_regular(12.0))
                .color(MUTED),
            )
            .wrap(),
        );

        let field_w = (ui.available_width() - 236.0).max(160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            text_field(ui, &mut app.sync_dir_edit, "Path to sync folder", field_w);
            if soft_button(ui, "Use folder", ACCENT).clicked() {
                let d = app.sync_dir_edit.clone();
                app.set_sync_dir(&d);
            }
            if soft_button(ui, "Scan now", ACCENT).clicked() {
                let d = app.sync_dir_edit.trim().to_string();
                if d != app.sync_dir {
                    app.set_sync_dir(&d);
                }
                app.sync_now = true;
                app.sync_tick(&ctx);
            }
        });

        if !app.folder_exists {
            let mut target: Option<String> = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let msg = if app.sync_dir_edit.trim().is_empty() {
                    "No sync folder set."
                } else {
                    "That folder doesn't exist yet."
                };
                ui.label(RichText::new(msg).font(font_regular(12.0)).color(YELLOW));
                if !app.sync_dir_edit.trim().is_empty()
                    && small_button(ui, "Create folder", ACCENT).clicked()
                {
                    target = Some(app.sync_dir_edit.trim().to_string());
                }
            });
            if let Some(d) = target {
                app.set_sync_dir(&d);
            }
        } else {
            let files_word = if app.folder_total == 1 { "file" } else { "files" };
            let stats = if app.folder_total == 0 {
                "Folder is empty — drop an MT5 report or EA spool file here.".to_string()
            } else if app.folder_pending == 0 {
                format!("{} {} in folder · all imported", app.folder_total, files_word)
            } else {
                format!(
                    "{} {} in folder · {} waiting to import",
                    app.folder_total, files_word, app.folder_pending
                )
            };
            ui.label(
                RichText::new(stats)
                    .font(font_regular(12.0))
                    .color(if app.folder_pending > 0 { YELLOW } else { FAINT }),
            );
            let mut auto = app.sync_auto;
            checkbox(ui, &mut auto, "Auto-sync new files every couple of seconds");
            if auto != app.sync_auto {
                app.set_sync_auto(auto);
            }
        }

        if !app.detect_dirs.is_empty() {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                ui.label(
                    RichText::new("Detected MT5 folders:")
                        .font(font_regular(11.5))
                        .color(FAINT),
                );
                let dirs = app.detect_dirs.clone();
                for d in dirs {
                    let full = d.to_string_lossy().to_string();
                    let label = short_dir(&d);
                    let selected = app.sync_dir == full;
                    if chip(ui, &label, selected, ACCENT)
                        .on_hover_text(full.clone())
                        .clicked()
                    {
                        app.sync_dir_edit = full.clone();
                        app.set_sync_dir(&full);
                    }
                }
            });
        }
    });
}

// ---------- manual: statement import ----------

fn import_card(app: &mut App, ui: &mut Ui, w: f32) {
    let tz = app.tz_offset_mins;
    card_col(ui, w, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            section_title(ui, "Import a statement");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if small_button(ui, "Refresh list", MUTED).clicked() {
                    app.refresh_candidates();
                }
            });
        });
        ui.add(
            egui::Label::new(
                RichText::new(
                    "MetaTrader 5 → Toolbox → History → right-click → Report (HTML), or export deals / positions to CSV. MT4 statements and TraderLog CSV exports work too.",
                )
                .font(font_regular(12.0))
                .color(MUTED),
            )
            .wrap(),
        );

        let field_w = (ui.available_width() - 140.0).max(160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            text_field(
                ui,
                &mut app.import_path,
                "Full path to an HTML statement, CSV or JSONL file",
                field_w,
            );
            if soft_button(ui, "Import file", ACCENT).clicked() {
                let p = app.import_path.trim().to_string();
                if p.is_empty() {
                    app.sync_status = "Enter a file path or pick a recent file below".into();
                    app.sync_status_ok = false;
                    app.sync_status_ts = metrics::now_ms();
                } else {
                    app.import_file(Path::new(&p), "Manual", true);
                }
            }
        });

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
            ui.label(
                RichText::new("Statement clock")
                    .font(font_medium(12.0))
                    .color(MUTED),
            );
            let items = [("UTC+0", 0), ("UTC+1", 60), ("UTC+2", 120), ("UTC+3", 180)];
            let seg: Vec<(&str, bool)> = items
                .iter()
                .map(|(l, m)| (*l, app.server_tz_mins == *m))
                .collect();
            if let Some(i) = segmented(ui, &seg) {
                app.set_server_tz(items[i].1);
            }
            ui.label(
                RichText::new("Broker server time in statements · EA spool is UTC")
                    .font(font_regular(11.0))
                    .color(FAINT),
            );
        });

        ui.add_space(2.0);
        hline(ui);
        ui.add_space(2.0);
        eyebrow(ui, "Recent files in Downloads & Desktop");

        if app.import_candidates.is_empty() {
            ui.label(
                RichText::new("No CSV, HTML or JSONL files found there yet.")
                    .font(font_regular(12.0))
                    .color(FAINT),
            );
            return;
        }

        let cands = app.import_candidates.clone();
        let mut chosen: Option<PathBuf> = None;
        for p in cands {
            let name = mt5::file_label(&p);
            let parent = p
                .parent()
                .map(|x| shorten_home(&x.display().to_string()))
                .unwrap_or_default();
            let meta = match mt5::file_fingerprint(&p) {
                Some((size, mtime)) => format!(
                    "{} · {} · {}",
                    parent,
                    human_size(size),
                    dt_short(mtime, tz)
                ),
                None => parent,
            };

            let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
            let hov = anim_bool(ui.ctx(), r.id.with("hov"), r.hovered(), 0.14);
            let pnt = ui.painter_at(rect);
            if hov > 0.01 {
                pnt.rect_filled(rect, CornerRadius::same(R_CTRL), blend(SURFACE, SURFACE_2, hov));
            }
            let txt_w = (rect.width() - 100.0).max(80.0);
            let name_txt = fit_text(&pnt, &name, font_medium(12.5), txt_w);
            pnt.text(
                Pos2::new(rect.left() + 10.0, rect.center().y - 8.0),
                Align2::LEFT_CENTER,
                name_txt,
                font_medium(12.5),
                TEXT,
            );
            let sub = fit_text(&pnt, &meta, font_mono(10.5), txt_w);
            pnt.text(
                Pos2::new(rect.left() + 10.0, rect.center().y + 8.0),
                Align2::LEFT_CENTER,
                sub,
                font_mono(10.5),
                FAINT,
            );
            pnt.text(
                Pos2::new(rect.right() - 10.0, rect.center().y),
                Align2::RIGHT_CENTER,
                "IMPORT",
                font_medium(10.5),
                blend(FAINT, ACCENT, hov),
            );
            let r = r
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("Import {}", p.display()));
            if r.clicked() {
                chosen = Some(p);
            }
        }
        if let Some(p) = chosen {
            app.import_path = p.to_string_lossy().to_string();
            app.import_file(&p, "Manual", true);
        }
    });
}

// ---------- manual: EA spool ----------

fn ea_card(app: &mut App, ui: &mut Ui, w: f32) {
    let ctx = ui.ctx().clone();
    card_col(ui, w, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            section_title(ui, "Always-on sync (MQL5 Expert Advisor)");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                pill(ui, "OPTIONAL", FAINT, SURFACE_2);
            });
        });
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Attach TraderLogSync.mq5 to one chart per account. It appends every new deal — entries and exits — to deals_<login>.csv in UTC, with no network access. TraderLog picks it up from the sync folder above; files named deals_<login>.csv are routed to the account with that MT5 login.",
                )
                .font(font_regular(12.0))
                .color(MUTED),
            )
            .wrap(),
        );

        let steps = [
            "Open MetaEditor → File → New → Expert Advisor, or save the EA file below into MQL5\\Experts.",
            "Paste the source, press F7 to compile, attach it to any chart and allow algo trading.",
            "It spools to Common\\Files\\TraderLog\\deals_<login>.csv — pick that folder above, or copy the CSV into your sync folder.",
        ];
        for (i, txt) in steps.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (r, _) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::hover());
                ui.painter()
                    .circle_filled(r.center(), 9.0, with_alpha(ACCENT, 30));
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    font_medium(10.0),
                    ACCENT,
                );
                ui.add(
                    egui::Label::new(RichText::new(*txt).font(font_regular(12.0)).color(MUTED))
                        .wrap(),
                );
            });
        }

        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
            if soft_button(ui, "Copy EA source", ACCENT).clicked() {
                app.copy_ea_source(&ctx);
            }
            if soft_button(ui, "Save EA file", ACCENT).clicked() {
                app.save_ea_file();
            }
            if !app.ea_status.is_empty() {
                let ok = !app.ea_status.starts_with("Could not");
                ui.label(
                    RichText::new(&app.ea_status)
                        .font(font_regular(11.0))
                        .color(if ok { GREEN } else { RED }),
                );
            }
        });
    });
}

// ---------- manual: sync activity ----------

fn activity_card(app: &mut App, ui: &mut Ui, w: f32) {
    let tz = app.tz_offset_mins;
    let accounts = app.accounts.clone();
    card_col(ui, w, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            section_title(ui, "Sync activity");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !app.sync_events.is_empty() && small_button(ui, "Clear log", MUTED).clicked() {
                    app.clear_sync_events();
                }
            });
        });
        if app.sync_events.is_empty() {
            ui.label(
                RichText::new(
                    "No imports yet. Import a statement above, or let folder sync pick up an EA spool file.",
                )
                .font(font_regular(12.0))
                .color(FAINT),
            );
            return;
        }

        let events = app.sync_events.clone();
        let max_rows = 8;
        for (i, ev) in events.iter().take(max_rows).enumerate() {
            if i > 0 {
                ui.add_space(3.0);
                soft_hline(ui);
                ui.add_space(3.0);
            }
            let ok = ev.status.eq_ignore_ascii_case("ok");
            let col = if ok { GREEN } else { RED };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (r, _) = ui.allocate_exact_size(Vec2::new(8.0, 18.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 3.2, col);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add(
                        egui::Label::new(
                            RichText::new(&ev.detail)
                                .font(font_regular(12.5))
                                .color(if ok { TEXT } else { blend(TEXT, RED, 0.35) }),
                        )
                        .wrap(),
                    );
                    let acc_name = accounts
                        .iter()
                        .find(|a| a.id == ev.account_id)
                        .map(|a| a.name.clone())
                        .unwrap_or_else(|| "—".into());
                    let kind = if ev.kind.is_empty() { "Sync" } else { ev.kind.as_str() };
                    let source = if ev.source.is_empty() { "—" } else { ev.source.as_str() };
                    let status_txt = if ev.status.is_empty() {
                        if ok { "OK" } else { "FAILED" }
                    } else {
                        ev.status.as_str()
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 2.0);
                        ui.label(
                            RichText::new(status_txt.to_uppercase())
                                .font(font_medium(10.5))
                                .color(col),
                        );
                        let meta = format!(
                            "· {} · {} · {} · {}",
                            kind,
                            acc_name,
                            source,
                            dt_short(ev.ts, tz)
                        );
                        ui.label(RichText::new(meta).font(font_mono(10.5)).color(FAINT));
                    });
                });
            });
        }
        if events.len() > max_rows {
            ui.label(
                RichText::new(format!("+ {} older events", events.len() - max_rows))
                    .font(font_regular(11.0))
                    .color(FAINT),
            );
        }
    });
}

fn soft_hline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(0), with_alpha(BORDER, 170));
}

// ---------- small shared helpers ----------

fn short_dir(p: &Path) -> String {
    let comps: Vec<String> = p
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().to_string()),
            _ => None,
        })
        .collect();
    let n = comps.len();
    if n >= 3 {
        format!("{}/{}/{}", comps[n - 3], comps[n - 2], comps[n - 1])
    } else {
        comps.join("/")
    }
}

fn shorten_home(s: &str) -> String {
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            if let Some(rest) = s.strip_prefix(&home) {
                return format!("~{}", rest);
            }
        }
    }
    s.to_string()
}

fn human_size(bytes: i64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{} B", bytes)
    }
}
