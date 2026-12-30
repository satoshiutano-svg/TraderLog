//! Application state and the main window layout (sidebar + pages).

use crate::db::Db;
use crate::demo;
use crate::metrics;
use crate::model::*;
use crate::theme;
use crate::views;
use eframe::egui::{self, Align, Align2, CornerRadius, Layout, RichText, Sense};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Dashboard,
    Trades,
    Journal,
    Reports,
    Settings,
}

pub struct App {
    pub db: Db,
    pub page: Page,
    // global filter state
    pub period: Period,
    pub account_id: i64,
    pub accounts: Vec<Account>,
    pub tz_offset_mins: i32,
    pub initial_balance: f64,
    pub currency: String,
    // data
    pub trades: Vec<Trade>,   // all closed trades of the selected account
    pub filtered: Vec<Trade>, // period-filtered
    pub summary: Summary,
    pub equity: Vec<EquityPoint>,
    pub calendar: Vec<CalendarDay>,
    pub journal: Vec<JournalEntry>,
    pub symbols: Vec<String>,
    pub setups: Vec<String>,
    // dashboard state
    pub cal_year: i32,
    pub cal_month: u32,
    pub dash_dim: Dim,
    // trades page state
    pub t_search: String,
    pub t_symbol: Option<String>,
    pub t_side: Option<Side>,
    pub t_result: Option<ResultKind>,
    pub t_setup: Option<String>,
    pub focus_search: bool,
    pub selected_trade: Option<i64>,
    pub edit_loaded_for: i64,
    pub edit_setup: String,
    pub edit_emotion: String,
    pub edit_rating: i32,
    pub edit_note: String,
    pub edit_tags: String,
    pub meta_status: String,
    // journal page state
    pub j_date: String,
    pub j_loaded_for: String,
    pub j_note: String,
    pub j_mood: String,
    pub j_checklist: Vec<bool>,
    pub journal_status: String,
    // settings page state
    pub tz_edit: i32,
    pub balance_edit: f64,
    pub settings_status: String,
    pub confirm_reset: bool,
    pub dirty: bool,
    /// Embedded brand icon, uploaded once to the GPU.
    pub logo: Option<egui::TextureHandle>,
    // QA screenshot hooks (env: TRADERLOG_SHOT, TRADERLOG_PAGE, TRADERLOG_TRADE)
    pub shot_path: Option<String>,
    pub shot_frames: u32,
    pub shot_requested: bool,
    pub shot_saved: Arc<AtomicBool>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::setup(&cc.egui_ctx);
        let logo = {
            let bytes: &'static [u8] = include_bytes!("../assets/icons/traderlog-64.rgba");
            let img = egui::ColorImage::from_rgba_unmultiplied([64, 64], bytes);
            Some(cc.egui_ctx.load_texture("traderlog-logo", img, egui::TextureOptions::LINEAR))
        };
        let db = Db::open_default().expect("failed to open TraderLog database");
        let now = metrics::now_ms();

        let system_tz = (chrono::Local::now().offset().local_minus_utc() / 60) as i32;
        let tz_saved = db
            .get_setting("tz_offset_mins")
            .and_then(|s| s.parse::<i32>().ok());
        let tz = tz_saved.unwrap_or(system_tz);
        let seeded = db.get_setting("seeded").is_some();

        if !seeded {
            let (mut acc, mut trades, journal) = demo::generate_demo(now, tz);
            if let Ok(id) = db.insert_account(&acc) {
                acc.id = id;
                for t in &mut trades {
                    t.account_id = id;
                    if let Ok(tid) = db.upsert_trade(t) {
                        t.id = tid;
                        if t.setup.is_some()
                            || t.emotion.is_some()
                            || t.rating.is_some()
                            || t.note.is_some()
                            || !t.tags.is_empty()
                        {
                            let _ = db.save_meta(
                                tid,
                                t.setup.as_deref(),
                                t.emotion.as_deref(),
                                t.rating,
                                t.note.as_deref(),
                                &t.tags,
                            );
                        }
                    }
                }
                for j in &journal {
                    let _ = db.save_journal(j);
                }
                let _ = db.set_setting("seeded", "1");
                let _ = db.set_setting("tz_offset_mins", &tz.to_string());
            }
        }

        let accounts = db.load_accounts();
        let account_id = accounts.first().map(|a| a.id).unwrap_or(0);
        let (initial_balance, currency) = accounts
            .iter()
            .find(|a| a.id == account_id)
            .map(|a| (a.initial_balance, theme::currency_symbol(&a.currency)))
            .unwrap_or((10_000.0, theme::currency_symbol("USD")));

        let now_local = metrics::local_dt(now, tz);
        use chrono::Datelike;
        let cal_year = now_local.year();
        let cal_month = now_local.month();
        let today = now_local.format("%Y-%m-%d").to_string();

        let mut app = App {
            db,
            page: Page::Dashboard,
            period: Period::Month,
            account_id,
            accounts,
            tz_offset_mins: tz,
            initial_balance,
            currency,
            trades: Vec::new(),
            filtered: Vec::new(),
            summary: Summary::default(),
            equity: Vec::new(),
            calendar: Vec::new(),
            journal: Vec::new(),
            symbols: Vec::new(),
            setups: Vec::new(),
            cal_year,
            cal_month,
            dash_dim: Dim::Symbol,
            t_search: String::new(),
            t_symbol: None,
            t_side: None,
            t_result: None,
            t_setup: None,
            focus_search: false,
            selected_trade: None,
            edit_loaded_for: -1,
            edit_setup: String::new(),
            edit_emotion: String::new(),
            edit_rating: 0,
            edit_note: String::new(),
            edit_tags: String::new(),
            meta_status: String::new(),
            j_date: today,
            j_loaded_for: String::new(),
            j_note: String::new(),
            j_mood: String::new(),
            j_checklist: vec![false; demo::CHECKLIST.len()],
            journal_status: String::new(),
            tz_edit: tz,
            balance_edit: initial_balance,
            settings_status: String::new(),
            confirm_reset: false,
            dirty: true,
            logo,
            shot_path: std::env::var("TRADERLOG_SHOT").ok().filter(|s| !s.trim().is_empty()),
            shot_frames: 0,
            shot_requested: false,
            shot_saved: Arc::new(AtomicBool::new(false)),
        };
        app.reload();
        if let Ok(p) = std::env::var("TRADERLOG_PAGE") {
            app.page = match p.trim().to_ascii_lowercase().as_str() {
                "trades" => Page::Trades,
                "journal" => Page::Journal,
                "reports" => Page::Reports,
                "settings" => Page::Settings,
                _ => Page::Dashboard,
            };
        }
        if std::env::var("TRADERLOG_TRADE").is_ok() {
            if let Some(id) = app
                .trades
                .iter()
                .max_by_key(|t| t.close_time)
                .map(|t| t.id)
            {
                app.select_trade(id);
            }
        }
        app.load_journal_buffers();
        app
    }

    /// Reload trades + journal from SQLite and recompute stats.
    pub fn reload(&mut self) {
        let all = self.db.load_trades();
        self.trades = all
            .into_iter()
            .filter(|t| t.account_id == self.account_id && t.is_closed())
            .collect();
        self.journal = self.db.load_journal();

        let mut syms: Vec<String> = self.trades.iter().map(|t| t.symbol.clone()).collect();
        syms.sort();
        syms.dedup();
        self.symbols = syms;

        let mut setups: Vec<String> = self
            .trades
            .iter()
            .filter_map(|t| t.setup.clone())
            .filter(|s| !s.trim().is_empty())
            .collect();
        setups.sort();
        setups.dedup();
        self.setups = setups;

        self.recompute();
    }

    pub fn recompute(&mut self) {
        let from = self.period.from_ms(metrics::now_ms(), self.tz_offset_mins);
        self.filtered = self
            .trades
            .iter()
            .filter(|t| from.map_or(true, |f| t.close_time >= f))
            .cloned()
            .collect();
        self.summary = metrics::compute(&self.filtered, self.initial_balance, self.tz_offset_mins);
        self.equity = metrics::equity_curve(&self.filtered, self.initial_balance);
        self.calendar = metrics::daily_pnl(&self.trades, self.tz_offset_mins);

        if let Some(id) = self.selected_trade {
            if !self.trades.iter().any(|t| t.id == id) {
                self.selected_trade = None;
            }
        }
    }

    pub fn calendar_map(&self) -> HashMap<String, CalendarDay> {
        self.calendar.iter().map(|c| (c.date.clone(), c.clone())).collect()
    }

    pub fn trade_by_id(&self, id: i64) -> Option<&Trade> {
        self.trades.iter().find(|t| t.id == id)
    }

    pub fn account_name(&self) -> String {
        self.accounts
            .iter()
            .find(|a| a.id == self.account_id)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "Account".into())
    }

    // ---------- trade journal editing ----------

    pub fn select_trade(&mut self, id: i64) {
        self.selected_trade = Some(id);
        self.load_trade_buffers(id);
    }

    pub fn load_trade_buffers(&mut self, id: i64) {
        let Some(t) = self.trade_by_id(id).cloned() else { return };
        self.edit_setup = t.setup.unwrap_or_default();
        self.edit_emotion = t.emotion.unwrap_or_default();
        self.edit_rating = t.rating.unwrap_or(0) as i32;
        self.edit_note = t.note.unwrap_or_default();
        self.edit_tags = t.tags.join(", ");
        self.edit_loaded_for = id;
        self.meta_status.clear();
    }

    pub fn save_selected_meta(&mut self) {
        let Some(id) = self.selected_trade else { return };
        let tags: Vec<String> = self
            .edit_tags
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let setup = Some(self.edit_setup.trim()).filter(|s| !s.is_empty());
        let emotion = Some(self.edit_emotion.trim()).filter(|s| !s.is_empty());
        let note = Some(self.edit_note.trim()).filter(|s| !s.is_empty());
        let rating = if self.edit_rating > 0 {
            Some(self.edit_rating as i64)
        } else {
            None
        };
        match self
            .db
            .save_meta(id, setup, emotion, rating, note, &tags)
        {
            Ok(()) => {
                self.reload();
                self.load_trade_buffers(id);
                self.meta_status = "Saved".into();
            }
            Err(e) => self.meta_status = format!("Save failed: {e}"),
        }
    }

    // ---------- journal page ----------

    pub fn load_journal_buffers(&mut self) {
        let date = self.j_date.clone();
        let existing = self.journal.iter().find(|e| e.date == date);
        if let Some(e) = existing {
            self.j_note = e.note.clone();
            self.j_mood = e.mood.clone().unwrap_or_default();
            self.j_checklist = if e.checklist.len() == demo::CHECKLIST.len() {
                e.checklist.clone()
            } else {
                vec![false; demo::CHECKLIST.len()]
            };
        } else {
            self.j_note.clear();
            self.j_mood.clear();
            self.j_checklist = vec![false; demo::CHECKLIST.len()];
        }
        self.j_loaded_for = date;
        self.journal_status.clear();
    }

    pub fn save_journal_entry(&mut self) {
        let entry = JournalEntry {
            date: self.j_date.clone(),
            note: self.j_note.clone(),
            mood: Some(self.j_mood.clone()).filter(|m| !m.is_empty()),
            checklist: self.j_checklist.clone(),
            updated_at: metrics::now_ms(),
        };
        match self.db.save_journal(&entry) {
            Ok(()) => {
                self.journal = self.db.load_journal();
                self.journal_status = "Saved".into();
            }
            Err(e) => self.journal_status = format!("Save failed: {e}"),
        }
    }

    // ---------- settings ----------

    pub fn apply_settings(&mut self) {
        let tz = self.tz_edit.clamp(-720, 840);
        let bal = self.balance_edit.max(1.0);
        let mut ok = true;
        if let Err(e) = self.db.set_setting("tz_offset_mins", &tz.to_string()) {
            self.settings_status = format!("Failed: {e}");
            ok = false;
        }
        if let Err(e) = self.db.update_account_balance(self.account_id, bal) {
            self.settings_status = format!("Failed: {e}");
            ok = false;
        }
        if ok {
            self.tz_offset_mins = tz;
            self.initial_balance = bal;
            if let Some(a) = self.accounts.iter_mut().find(|a| a.id == self.account_id) {
                a.initial_balance = bal;
            }
            self.recompute();
            self.load_journal_buffers();
            self.settings_status = "Settings saved".into();
        }
    }

    pub fn reset_demo(&mut self) {
        if let Err(e) = self.db.wipe_all() {
            self.settings_status = format!("Reset failed: {e}");
            return;
        }
        let now = metrics::now_ms();
        let (mut acc, mut trades, journal) = demo::generate_demo(now, self.tz_offset_mins);
        match self.db.insert_account(&acc) {
            Ok(id) => {
                acc.id = id;
                for t in &mut trades {
                    t.account_id = id;
                }
                let _ = self.db.upsert_trades(&trades);
                for j in &journal {
                    let _ = self.db.save_journal(j);
                }
                let _ = self.db.set_setting("seeded", "1");
                let _ = self.db.set_setting("tz_offset_mins", &self.tz_offset_mins.to_string());
            }
            Err(e) => {
                self.settings_status = format!("Reset failed: {e}");
                return;
            }
        }
        self.accounts = self.db.load_accounts();
        self.account_id = self.accounts.first().map(|a| a.id).unwrap_or(0);
        self.initial_balance = self.accounts.first().map(|a| a.initial_balance).unwrap_or(10_000.0);
        self.currency = self
            .accounts
            .first()
            .map(|a| theme::currency_symbol(&a.currency))
            .unwrap_or_else(|| theme::currency_symbol("USD"));
        self.balance_edit = self.initial_balance;
        self.selected_trade = None;
        self.reload();
        self.load_journal_buffers();
        self.settings_status = "Demo data regenerated".into();
    }

    pub fn export_csv(&mut self) {
        let dir = crate::db::data_dir().join("exports");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.settings_status = format!("Export failed: {e}");
            return;
        }
        let stamp = metrics::local_dt(metrics::now_ms(), self.tz_offset_mins)
            .format("%Y%m%d-%H%M%S")
            .to_string();
        let path = dir.join(format!("traderlog-trades-{stamp}.csv"));
        let csv = crate::ingest::trades_csv(&self.trades);
        match std::fs::write(&path, csv) {
            Ok(()) => {
                self.settings_status = format!("Exported {} trades to {}", self.trades.len(), path.display());
            }
            Err(e) => self.settings_status = format!("Export failed: {e}"),
        }
    }

    // ---------- window ----------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("sidebar")
            .exact_size(224.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::SIDEBAR)
                    .inner_margin(egui::Margin { left: 14, right: 14, top: 16, bottom: 14 }),
            )
            .show(ui, |ui| {
                // hairline along the right edge of the sidebar
                let r = ui.max_rect();
                ui.painter().line_segment(
                    [
                        egui::pos2(r.right() + 14.0, r.top() - 16.0),
                        egui::pos2(r.right() + 14.0, r.bottom() + 14.0),
                    ],
                    egui::Stroke::new(1.0, theme::with_alpha(theme::BORDER, 210)),
                );

                // brand: real icon + wordmark
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), Sense::hover());
                    if let Some(tex) = &self.logo {
                        ui.painter().image(
                            tex.id(),
                            rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("TraderLog")
                                .font(theme::font_bold(15.5))
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new("Local · Private")
                                .font(theme::font_regular(10.5))
                                .color(theme::FAINT),
                        );
                    });
                });

                ui.add_space(24.0);
                theme::eyebrow(ui, "Workspace");
                ui.add_space(7.0);
                let n_trades = self.trades.len().to_string();
                if nav_item(ui, Page::Dashboard, "Dashboard", self.page == Page::Dashboard, None).clicked() {
                    self.page = Page::Dashboard;
                }
                ui.add_space(3.0);
                if nav_item(ui, Page::Trades, "Trades", self.page == Page::Trades, Some(&n_trades)).clicked() {
                    self.page = Page::Trades;
                }
                ui.add_space(3.0);
                if nav_item(ui, Page::Journal, "Journal", self.page == Page::Journal, None).clicked() {
                    self.page = Page::Journal;
                }
                ui.add_space(16.0);
                theme::eyebrow(ui, "Analysis");
                ui.add_space(7.0);
                if nav_item(ui, Page::Reports, "Reports", self.page == Page::Reports, None).clicked() {
                    self.page = Page::Reports;
                }

                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    // version line
                    let (vr, _) =
                        ui.allocate_exact_size(egui::vec2(ui.available_width(), 16.0), Sense::hover());
                    ui.painter().text(
                        egui::pos2(vr.right(), vr.center().y),
                        Align2::RIGHT_CENTER,
                        format!("v{} · MIT", env!("CARGO_PKG_VERSION")),
                        theme::font_mono(9.5),
                        theme::FAINT,
                    );
                    ui.add_space(4.0);
                    if nav_item(ui, Page::Settings, "Settings", self.page == Page::Settings, None).clicked() {
                        self.page = Page::Settings;
                    }
                    ui.add_space(10.0);
                    self.account_card(ui);
                    if self.accounts.len() > 1 {
                        ui.add_space(8.0);
                        let accs = self.accounts.clone();
                        let mut switch_to: Option<i64> = None;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(5.0, 4.0);
                            for a in &accs {
                                if theme::chip(ui, &a.name, a.id == self.account_id, theme::ACCENT).clicked() {
                                    switch_to = Some(a.id);
                                }
                            }
                        });
                        if let Some(id) = switch_to {
                            self.switch_account(id);
                        }
                    }
                });
            });
    }

    /// Painted account card at the bottom of the sidebar: name, live balance, all-time P&L.
    fn account_card(&self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let h = 98.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), Sense::hover());
        let p = ui.painter_at(rect);
        let radius = CornerRadius::same(14);
        p.rect_filled(rect, radius, theme::SURFACE);
        p.rect_stroke(rect, radius, egui::Stroke::new(1.0, theme::BORDER), egui::StrokeKind::Inside);
        p.line_segment(
            [rect.left_top() + egui::vec2(12.0, 0.5), rect.right_top() + egui::vec2(-12.0, 0.5)],
            egui::Stroke::new(1.0, theme::with_alpha(theme::BORDER_HI, 170)),
        );

        let x = rect.left() + 12.0;
        p.text(
            egui::pos2(x, rect.top() + 15.0),
            Align2::LEFT_CENTER,
            "ACCOUNT",
            theme::font_medium(9.0),
            theme::FAINT,
        );
        let acc = self.accounts.iter().find(|a| a.id == self.account_id);
        if acc.map(|a| a.is_demo).unwrap_or(false) {
            let g = p.layout_no_wrap("DEMO".to_string(), theme::font_medium(8.8), theme::ACCENT);
            let br = egui::Rect::from_min_size(
                egui::pos2(rect.right() - 11.0 - g.size().x - 14.0, rect.top() + 6.0),
                egui::vec2(g.size().x + 14.0, 18.0),
            );
            p.rect_filled(br, CornerRadius::same(6), theme::with_alpha(theme::ACCENT, 28));
            p.galley(egui::pos2(br.left() + 7.0, br.center().y - g.size().y / 2.0), g, theme::ACCENT);
        }
        let name = theme::fit_text(&p, &self.account_name(), theme::font_medium(13.0), w - 24.0);
        p.text(
            egui::pos2(x, rect.top() + 36.0),
            Align2::LEFT_CENTER,
            name,
            theme::font_medium(13.0),
            theme::TEXT,
        );

        let total_pnl: f64 = self.trades.iter().map(|t| t.pnl).sum();
        let balance = self.initial_balance + total_pnl;
        p.text(
            egui::pos2(x, rect.top() + 60.0),
            Align2::LEFT_CENTER,
            theme::money(balance, &self.currency),
            theme::font_mono(16.0),
            theme::TEXT,
        );

        let pct_val = if self.initial_balance > 0.0 {
            total_pnl / self.initial_balance
        } else {
            0.0
        };
        let col = theme::pnl_color(total_pnl);
        let txt = format!(
            "{} ({:+.1}%)",
            theme::money_signed(total_pnl, &self.currency),
            pct_val * 100.0
        );
        theme::pill_at(
            &p,
            egui::pos2(x, rect.top() + 72.0),
            &txt,
            col,
            theme::with_alpha(col, 26),
            theme::font_medium(10.2),
            8.0,
            19.0,
        );
    }

    pub fn switch_account(&mut self, id: i64) {
        if let Some(a) = self.accounts.iter().find(|a| a.id == id).cloned() {
            self.account_id = a.id;
            self.initial_balance = a.initial_balance;
            self.currency = theme::currency_symbol(&a.currency);
            self.balance_edit = a.initial_balance;
            self.selected_trade = None;
            self.t_symbol = None;
            self.t_setup = None;
            self.reload();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.dirty {
            self.dirty = false;
            self.recompute();
        }

        // Keyboard shortcuts: Esc closes the trade detail, / jumps to search, Ctrl+1..5 switches pages.
        if !ui.ctx().egui_wants_keyboard_input() {
            let (esc, slash, page_key) = ui.input(|i| {
                let mut pg = None;
                if i.modifiers.command {
                    pg = if i.key_pressed(egui::Key::Num1) {
                        Some(Page::Dashboard)
                    } else if i.key_pressed(egui::Key::Num2) {
                        Some(Page::Trades)
                    } else if i.key_pressed(egui::Key::Num3) {
                        Some(Page::Journal)
                    } else if i.key_pressed(egui::Key::Num4) {
                        Some(Page::Reports)
                    } else if i.key_pressed(egui::Key::Num5) {
                        Some(Page::Settings)
                    } else {
                        None
                    };
                }
                (
                    i.key_pressed(egui::Key::Escape),
                    i.key_pressed(egui::Key::Slash),
                    pg,
                )
            });
            if let Some(p) = page_key {
                self.page = p;
            }
            if slash {
                self.page = Page::Trades;
                self.focus_search = true;
            }
            if esc && self.page == Page::Trades {
                self.selected_trade = None;
            }
        }

        self.sidebar(ui);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(24, 20)),
            )
            .show(ui, |ui| {
                theme::page_backdrop(ui);
                match self.page {
                    Page::Dashboard => views::dashboard::show(self, ui),
                    Page::Trades => views::trades::show(self, ui),
                    Page::Journal => views::journal::show(self, ui),
                    Page::Reports => views::reports::show(self, ui),
                    Page::Settings => views::settings::show(self, ui),
                }
            });

        // QA hook: render a few frames, grab the framebuffer, save as PPM, then exit.
        if let Some(path) = self.shot_path.clone() {
            self.shot_frames += 1;
            if self.shot_frames == 4 && !self.shot_requested {
                self.shot_requested = true;
                let saved = self.shot_saved.clone();
                ui.ctx().request_screenshot(move |img| {
                    if let Err(e) = write_ppm(&path, &img) {
                        eprintln!("screenshot failed: {e}");
                    }
                    saved.store(true, Ordering::SeqCst);
                });
            }
            if self.shot_requested && self.shot_saved.load(Ordering::SeqCst) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ui.ctx().request_repaint();
            }
        }
    }
}

/// Save a framebuffer capture as a binary PPM (P6); convert with ffmpeg to PNG.
fn write_ppm(path: &str, img: &egui::ColorImage) -> std::io::Result<()> {
    use std::io::Write;
    let [w, h] = img.resolution();
    let raw = img.as_raw();
    let mut out = Vec::with_capacity(32 + w * h * 3);
    out.extend_from_slice(format!("P6\n{} {}\n255\n", w, h).as_bytes());
    for px in raw.chunks_exact(4) {
        out.extend_from_slice(&px[..3]);
    }
    let mut f = std::fs::File::create(path)?;
    f.write_all(&out)
}

fn nav_item(
    ui: &mut egui::Ui,
    page: Page,
    label: &str,
    selected: bool,
    trailing: Option<&str>,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("nav-hov"), resp.hovered(), 0.14);
    let p = ui.painter_at(rect);
    let r = CornerRadius::same(10);
    if selected {
        p.rect_filled(rect, r, theme::blend(theme::SIDEBAR, theme::ACCENT, 0.15));
        p.rect_stroke(
            rect,
            r,
            egui::Stroke::new(1.0, theme::blend(theme::BORDER, theme::ACCENT, 0.42)),
            egui::StrokeKind::Inside,
        );
        // glowing accent bar on the left edge
        let bar = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 1.0, rect.center().y),
            egui::vec2(3.0, 18.0),
        );
        p.rect_filled(bar.expand(2.5), CornerRadius::same(4), theme::with_alpha(theme::ACCENT, 46));
        p.rect_filled(bar, CornerRadius::same(2), theme::ACCENT);
    } else if hover > 0.01 {
        p.rect_filled(rect, r, theme::blend(theme::SIDEBAR, theme::SURFACE_2, hover));
    }
    let icon_col = if selected {
        theme::ACCENT
    } else {
        theme::blend(theme::MUTED, theme::TEXT, hover * 0.8)
    };
    let text_col = if selected {
        theme::TEXT
    } else {
        theme::blend(theme::MUTED, theme::TEXT, hover)
    };
    nav_icon(&p, egui::pos2(rect.left() + 21.0, rect.center().y), page, icon_col);
    p.text(
        egui::pos2(rect.left() + 39.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::font_medium(12.8),
        text_col,
    );
    if let Some(t) = trailing {
        p.text(
            egui::pos2(rect.right() - 11.0, rect.center().y),
            Align2::RIGHT_CENTER,
            t,
            theme::font_mono(9.8),
            theme::FAINT,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn nav_icon(p: &egui::Painter, c: egui::Pos2, page: Page, color: egui::Color32) {
    let s = egui::Stroke::new(1.6, color);
    match page {
        Page::Dashboard => {
            for (dx, dy) in [(-5.5, -5.5), (1.5, -5.5), (-5.5, 1.5), (1.5, 1.5)] {
                let r = egui::Rect::from_min_size(egui::pos2(c.x + dx, c.y + dy), egui::vec2(4.5, 4.5));
                p.rect_stroke(r, CornerRadius::same(1), s, egui::StrokeKind::Inside);
            }
        }
        Page::Trades => {
            for dy in [-5.0, 0.0, 5.0] {
                p.line_segment([egui::pos2(c.x - 6.0, c.y + dy), egui::pos2(c.x + 6.0, c.y + dy)], s);
            }
        }
        Page::Journal => {
            let r = egui::Rect::from_center_size(c, egui::vec2(12.0, 13.0));
            p.rect_stroke(r, CornerRadius::same(2), s, egui::StrokeKind::Inside);
            p.line_segment([egui::pos2(c.x - 3.5, c.y - 2.0), egui::pos2(c.x + 3.5, c.y - 2.0)], s);
            p.line_segment([egui::pos2(c.x - 3.5, c.y + 2.0), egui::pos2(c.x + 3.5, c.y + 2.0)], s);
        }
        Page::Reports => {
            p.line_segment([egui::pos2(c.x - 5.0, c.y + 5.5), egui::pos2(c.x - 5.0, c.y + 1.0)], s);
            p.line_segment([egui::pos2(c.x, c.y + 5.5), egui::pos2(c.x, c.y - 5.5)], s);
            p.line_segment([egui::pos2(c.x + 5.0, c.y + 5.5), egui::pos2(c.x + 5.0, c.y - 2.0)], s);
        }
        Page::Settings => {
            p.line_segment([egui::pos2(c.x - 6.0, c.y - 3.5), egui::pos2(c.x + 6.0, c.y - 3.5)], s);
            p.circle_filled(egui::pos2(c.x - 2.0, c.y - 3.5), 2.2, color);
            p.line_segment([egui::pos2(c.x - 6.0, c.y + 3.5), egui::pos2(c.x + 6.0, c.y + 3.5)], s);
            p.circle_filled(egui::pos2(c.x + 2.5, c.y + 3.5), 2.2, color);
        }
    }
}
