//! Application state and the main window layout (sidebar + pages).

use crate::db::Db;
use crate::demo;
use crate::insights::{self, Insight};
use crate::metrics;
use crate::model::*;
use crate::live_worker::{LiveMsg, LiveStage, LiveState, LiveWorker};
use crate::mt5;
use crate::mt5_live;
use crate::theme;
use crate::views;
use eframe::egui::{self, Align, Align2, CornerRadius, Layout, RichText, Sense};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TradeSort {
    Closed,
    Symbol,
    Pnl,
    R,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Dashboard,
    Trades,
    Journal,
    Reports,
    Sync,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OnboardChoice {
    Undecided,
    Mt5,
    Demo,
    Blank,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastKind {
    Success,
    Error,
    Info,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub born_ms: i64,
}

pub struct App {
    pub db: Db,
    pub page: Page,
    /// egui time (seconds) when the current page was entered, for the fade+rise.
    pub page_anim_start: Option<f64>,
    pub page_anim_prev: Page,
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
    pub insights: Vec<Insight>, // computed from `filtered` in `recompute`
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
    // ---------- MT5 sync ----------
    pub sync_dir: String,
    pub sync_dir_edit: String,
    pub sync_auto: bool,
    /// Broker statement clock offset from UTC, minutes (e.g. 120 for UTC+2).
    pub server_tz_mins: i32,
    pub sync_files: HashMap<String, SyncFile>,
    pub sync_events: Vec<SyncEvent>,
    pub sync_status: String,
    pub sync_status_ok: bool,
    pub sync_status_ts: i64,
    pub sync_now: bool,
    pub last_poll_ms: i64,
    pub folder_total: usize,
    pub folder_pending: usize,
    pub folder_exists: bool,
    pub import_path: String,
    pub import_candidates: Vec<PathBuf>,
    pub detect_dirs: Vec<PathBuf>,
    pub ea_status: String,
    // ---------- live MT5 sync ----------
    pub live: Option<LiveWorker>,
    pub live_account_id: i64,
    pub live_state: LiveState,
    /// Last error / explanation from the worker (shown under "Reconnecting…").
    pub live_detail: String,
    /// True while a refresh is in flight (set by worker "Syncing" or Sync now).
    pub live_syncing: bool,
    /// Current phase of a connect attempt ("Signing in…", "Loading history…").
    pub live_stage: Option<LiveStage>,
    pub live_balance: f64,
    pub live_synced_at: i64,
    pub live_got_snapshot: bool,
    pub live_passwords: HashMap<i64, String>,
    pub live_restart_pending: bool,
    /// Background keyring task results (error toasts) — drained each frame.
    keyring_tx: mpsc::Sender<String>,
    keyring_rx: mpsc::Receiver<String>,
    // connect form
    pub conn_server: String,
    pub conn_login: String,
    pub conn_password: String,
    pub conn_name: String,
    pub conn_remember: bool,
    pub conn_error: String,
    /// Which connect-form field the current error belongs to (0 none, 1 server, 2 login, 3 password).
    pub conn_err_field: u8,
    /// A connect submit is waiting for the live worker to finish signing in.
    pub conn_pending: bool,
    /// Request keyboard focus on the first invalid connect field on the next frame.
    pub conn_focus_pending: bool,
    /// Highlighted row in the broker-server suggestion list.
    pub conn_sugg_idx: usize,
    pub conn_show_form: bool,
    pub conn_show_advanced: bool,
    // ---------- account manager ----------
    pub account_menu_open: bool,
    /// Shared add/edit account modal is open.
    pub acc_form_open: bool,
    /// Modal step: 0 choose (Connect live / Add manually), 1 connect form, 2 manual form.
    pub add_modal_step: u8,
    pub acc_form_err_field: u8,
    /// Request keyboard focus on the first invalid manual-form field.
    pub acc_focus_pending: bool,
    pub acc_form_id: i64,
    pub acc_form_name: String,
    pub acc_form_broker: String,
    pub acc_form_login: String,
    pub acc_form_server: String,
    pub acc_form_currency: String,
    pub acc_form_balance: f64,
    pub acc_form_demo: bool,
    pub acc_form_error: String,
    pub confirm_delete_account: Option<i64>,
    // ---------- UI 10X state ----------
    pub fullscreen: bool,
    pub risk_pct: f64,
    /// Settings-page edit buffer for risk % (applied together with Save changes).
    pub risk_edit: f64,
    // first-run onboarding (4 steps, 0-based)
    pub onboard_open: bool,
    pub onboard_step: usize,
    pub onboard_choice: OnboardChoice,
    pub onboard_error: String,
    pub onboard_currency: String,
    pub onboard_tz: i32,
    pub onboard_balance: f64,
    pub onboard_risk: f64,
    // toasts
    pub toasts: Vec<Toast>,
    // confirm dialogs rendered centrally by App
    pub confirm_delete_trade: Option<i64>,
    pub confirm_clear_journal: bool,
    pub confirm_disconnect: bool,
    // trades filter + cached row indices
    pub t_period: Period,
    pub t_sort: TradeSort,
    pub t_sort_desc: bool,
    /// Row index to reveal on the next Trades frame (keyboard navigation).
    pub t_reveal: Option<usize>,
    trade_rows_cache: Vec<usize>,
    trade_cache_dirty: bool,
    // journal autosave
    pub j_dirty: bool,
    pub j_saved_at_ms: i64,
    j_last_edit_ms: i64,
    pub j_snapshot: String,
    // window size persistence
    win_save_ms: i64,
    win_last: (f32, f32),
    // connect form password visibility
    pub conn_show_pw: bool,
    /// Embedded brand icon, uploaded once to the GPU.
    pub logo: Option<egui::TextureHandle>,
    // QA screenshot hooks (env: TRADERLOG_SHOT, TRADERLOG_PAGE, TRADERLOG_TRADE)
    pub shot_path: Option<String>,
    pub shot_frames: u32,
    pub shot_requested: bool,
    pub shot_saved: Arc<AtomicBool>,
    shot_live_start: Option<std::time::Instant>,
    shot_started: Option<std::time::Instant>,
    shot_cancel_start: Option<std::time::Instant>,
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
        let risk_pct = db
            .get_setting("risk_pct")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(1.0)
            .clamp(0.1, 100.0);
        let onboarded_saved = db.get_setting("onboarded").map(|v| v == "1").unwrap_or(false);
        let reduce_motion_saved = db
            .get_setting("reduce_motion")
            .map(|v| v == "1")
            .unwrap_or(false);
        theme::set_reduce_motion(reduce_motion_saved);

        let accounts = db.load_accounts();
        let saved_acc = db
            .get_setting("active_account")
            .and_then(|s| s.parse::<i64>().ok());
        let account_id = saved_acc
            .filter(|id| accounts.iter().any(|a| a.id == *id))
            .or_else(|| accounts.first().map(|a| a.id))
            .unwrap_or(0);
        let (initial_balance, currency) = accounts
            .iter()
            .find(|a| a.id == account_id)
            .map(|a| (a.initial_balance, theme::currency_symbol(&a.currency)))
            .unwrap_or((10_000.0, theme::currency_symbol("USD")));
        let active_currency_code = accounts
            .iter()
            .find(|a| a.id == account_id)
            .map(|a| a.currency.clone())
            .unwrap_or_else(|| "USD".into());

        let (keyring_tx, keyring_rx) = mpsc::channel::<String>();
        let now_local = metrics::local_dt(now, tz);
        use chrono::Datelike;
        let cal_year = now_local.year();
        let cal_month = now_local.month();
        let today = now_local.format("%Y-%m-%d").to_string();

        let mut app = App {
            db,
            page: Page::Dashboard,
            page_anim_start: None,
            page_anim_prev: Page::Dashboard,
            period: Period::Month,
            account_id,
            accounts,
            tz_offset_mins: tz,
            initial_balance,
            currency,
            trades: Vec::new(),
            filtered: Vec::new(),
            summary: Summary::default(),
            insights: Vec::new(),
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
            sync_dir: String::new(),
            sync_dir_edit: String::new(),
            sync_auto: true,
            server_tz_mins: 0,
            sync_files: HashMap::new(),
            sync_events: Vec::new(),
            sync_status: String::new(),
            sync_status_ok: true,
            sync_status_ts: 0,
            sync_now: false,
            last_poll_ms: 0,
            folder_total: 0,
            folder_pending: 0,
            folder_exists: false,
            import_path: String::new(),
            import_candidates: Vec::new(),
            detect_dirs: Vec::new(),
            ea_status: String::new(),
            live: None,
            live_account_id: 0,
            live_state: LiveState::Offline,
            live_detail: String::new(),
            live_syncing: false,
            live_stage: None,
            live_balance: 0.0,
            live_synced_at: 0,
            live_got_snapshot: false,
            live_passwords: HashMap::new(),
            live_restart_pending: true,
            keyring_tx,
            keyring_rx,
            conn_server: String::new(),
            conn_login: String::new(),
            conn_password: String::new(),
            conn_name: String::new(),
            conn_remember: true,
            conn_error: String::new(),
            conn_err_field: 0,
            conn_pending: false,
            conn_focus_pending: false,
            conn_sugg_idx: 0,
            conn_show_form: false,
            conn_show_advanced: false,
            account_menu_open: false,
            acc_form_open: false,
            add_modal_step: 0,
            acc_form_err_field: 0,
            acc_focus_pending: false,
            acc_form_id: 0,
            acc_form_name: String::new(),
            acc_form_broker: String::new(),
            acc_form_login: String::new(),
            acc_form_server: String::new(),
            acc_form_currency: "USD".into(),
            acc_form_balance: 1000.0,
            acc_form_demo: false,
            acc_form_error: String::new(),
            confirm_delete_account: None,
            // Mirror main.rs: real launches start maximized (not true fullscreen);
            // F11 toggles fullscreen. QA env hooks open windowed.
            fullscreen: false,
            risk_pct,
            risk_edit: risk_pct,
            onboard_open: !onboarded_saved,
            onboard_step: 0,
            onboard_choice: OnboardChoice::Undecided,
            onboard_error: String::new(),
            onboard_currency: active_currency_code.clone(),
            onboard_tz: tz,
            onboard_balance: if initial_balance > 0.0 { initial_balance } else { 10_000.0 },
            onboard_risk: risk_pct,
            toasts: Vec::new(),
            confirm_delete_trade: None,
            confirm_clear_journal: false,
            confirm_disconnect: false,
            t_period: Period::All,
            t_sort: TradeSort::Closed,
            t_sort_desc: true,
            t_reveal: None,
            trade_rows_cache: Vec::new(),
            trade_cache_dirty: true,
            j_dirty: false,
            j_saved_at_ms: 0,
            j_last_edit_ms: 0,
            j_snapshot: String::new(),
            win_save_ms: 0,
            win_last: (0.0, 0.0),
            conn_show_pw: false,
            logo,
            shot_path: crate::qa::var("TRADERLOG_SHOT").filter(|s| !s.trim().is_empty()),
            shot_frames: 0,
            shot_requested: false,
            shot_saved: Arc::new(AtomicBool::new(false)),
            shot_live_start: None,
            shot_started: None,
            shot_cancel_start: None,
        };
        app.reload();
        if crate::qa::is_set("TRADERLOG_SEED_DEMO") {
            // QA hook: seed deterministic demo data into the (temp) DB and skip onboarding.
            app.seed_demo_data();
            app.onboard_open = false;
        }
        if let Some(p) = crate::qa::var("TRADERLOG_PAGE") {
            app.page = match p.trim().to_ascii_lowercase().as_str() {
                "trades" => Page::Trades,
                "journal" => Page::Journal,
                "reports" => Page::Reports,
                "sync" => Page::Sync,
                "settings" => Page::Settings,
                _ => Page::Dashboard,
            };
        }
        if crate::qa::is_set("TRADERLOG_TRADE") {
            if let Some(id) = app
                .trades
                .iter()
                .max_by_key(|t| t.close_time)
                .map(|t| t.id)
            {
                app.select_trade(id);
            }
        }
        app.init_sync();
        if let Some(v) = crate::qa::var("TRADERLOG_ACCOUNT_FORM") {
            let v = v.trim();
            if v == "new" {
                app.open_add_account();
            } else if v == "connect" {
                app.open_add_account_connect();
            } else if v == "manual" {
                app.open_add_account_manual();
            } else if let Ok(id) = v.parse::<i64>() {
                app.open_edit_account(id);
            }
        }
        if crate::qa::is_set("TRADERLOG_ACCOUNT_MENU") {
            app.account_menu_open = true;
        }
        if let Some(p) = crate::qa::var("TRADERLOG_IMPORT") {
            let p = p.trim().to_string();
            if !p.is_empty() {
                app.import_file(Path::new(&p), "Manual", true);
            }
        }
        app.load_journal_buffers();
        // ---------- UI 10X QA hooks (purely additive) ----------
        if crate::qa::is_set("TRADERLOG_SKIP_ONBOARD") {
            app.onboard_open = false;
        }
        if let Some(step) = crate::qa::var("TRADERLOG_ONBOARD_STEP") {
            if let Ok(s) = step.trim().parse::<usize>() {
                app.onboard_open = true;
                app.onboard_step = s.min(3);
                app.onboard_choice = match crate::qa::var("TRADERLOG_ONBOARD_CHOICE")
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "demo" => OnboardChoice::Demo,
                    "blank" => OnboardChoice::Blank,
                    "mt5" => OnboardChoice::Mt5,
                    _ => {
                        if app.onboard_step > 0 {
                            OnboardChoice::Mt5
                        } else {
                            OnboardChoice::Undecided
                        }
                    }
                };
            }
        }
        if crate::qa::is_set("TRADERLOG_CONN_OPEN") {
            app.open_add_account_connect();
        }
        if crate::qa::is_set("TRADERLOG_CONN_DEMO") {
            app.open_add_account_connect();
            if app.conn_server.trim().is_empty() {
                app.conn_server = "fusion".into();
            }
            if app.conn_login.trim().is_empty() {
                app.conn_login = "50123456".into();
            }
            if app.conn_password.is_empty() {
                app.conn_password = "demo-pass".into();
            }
            if app.conn_name.is_empty() {
                app.conn_name = "FusionMarket".into();
            }
        }
        if let Some(v) = crate::qa::var("TRADERLOG_CONN_SERVER") {
            app.conn_server = v;
        }
        if crate::qa::is_set("TRADERLOG_CONN_INLINE") {
            // Inline "Update live connection" card on the Accounts page.
            app.conn_show_form = true;
            if let Some(a) = app.active_account().cloned() {
                app.conn_server = a.server.clone();
                app.conn_login = a.login.clone();
            }
            app.conn_password = "demo-pass".into();
        }
        if let Some(v) = crate::qa::var("TRADERLOG_CONN_ERROR") {
            app.open_add_account_connect();
            match v.trim() {
                "server" => {
                    app.conn_error = "Pick your broker's MT5 server".into();
                    app.conn_err_field = 1;
                }
                "login" => {
                    app.conn_login = "abc".into();
                    app.conn_error = "Account number should be digits only".into();
                    app.conn_err_field = 2;
                }
                _ => {
                    app.conn_error = "Enter your investor password".into();
                    app.conn_err_field = 3;
                }
            }
        }
        if let Some(v) = crate::qa::var("TRADERLOG_ACC_ERROR") {
            app.open_add_account_manual();
            match v.trim() {
                "currency" => {
                    app.acc_form_name = "Exness Real".into();
                    app.acc_form_currency = "US1".into();
                    app.acc_form_error =
                        "Currency should be a short code like USD or EUR".into();
                    app.acc_form_err_field = 2;
                }
                "login" => {
                    app.acc_form_name = "Exness Real".into();
                    app.acc_form_login = "abc".into();
                    app.acc_form_error = "MT5 login must be digits only".into();
                    app.acc_form_err_field = 3;
                }
                _ => {
                    app.acc_form_error = "Account name is required".into();
                    app.acc_form_err_field = 1;
                }
            }
        }
        if let Some(v) = crate::qa::var("TRADERLOG_CONN_LOGIN") {
            app.conn_login = v;
        }
        if let Some(v) = crate::qa::var("TRADERLOG_CONN_PASSWORD") {
            app.conn_password = v;
        }
        if crate::qa::is_set("TRADERLOG_CONN_KEYRING") && app.conn_password.is_empty() {
            // QA hook: prefill the connect form from the system keyring (never logged).
            let raw = app.conn_server.trim().to_string();
            let server = mt5_live::search_servers(&raw, 50)
                .into_iter()
                .find(|s| s.eq_ignore_ascii_case(&raw))
                .unwrap_or(raw);
            let login = app.conn_login.trim().trim_start_matches('#').to_string();
            if let Some(pw) = mt5_live::keyring_get(&login, &server) {
                app.conn_password = pw;
            }
        }
        if crate::qa::is_set("TRADERLOG_CONN_FORGET") {
            // QA hook: do not touch the keyring when testing bad credentials.
            app.conn_remember = false;
        }
        if crate::qa::is_set("TRADERLOG_CONN_SUBMIT") {
            // QA hook: press Connect as soon as the window opens.
            let ctx = cc.egui_ctx.clone();
            app.connect_live(&ctx, true);
        }
        if crate::qa::is_set("TRADERLOG_TOAST") {
            app.toast("Trade notes saved");
        }
        if let Some(kind) = crate::qa::var("TRADERLOG_CONFIRM") {
            match kind.trim().to_ascii_lowercase().as_str() {
                "reset" => app.confirm_reset = true,
                "delete_account" => app.confirm_delete_account = app.account_id.into(),
                "delete_trade" => {
                    app.confirm_delete_trade = app
                        .trades
                        .iter()
                        .max_by_key(|t| t.close_time)
                        .map(|t| t.id);
                }
                "clear_journal" => app.confirm_clear_journal = true,
                "disconnect" => app.confirm_disconnect = true,
                _ => {}
            }
        }
        app
    }

    // ---------- MT5 sync state + actions ----------

    pub fn init_sync(&mut self) {
        let default_dir = mt5::default_sync_dir_for(&self.db.path);
        let dir = self
            .db
            .get_setting("sync_dir")
            .unwrap_or_else(|| default_dir.to_string_lossy().to_string());
        let dir = dir.trim().to_string();
        if !dir.is_empty() {
            let _ = mt5::ensure_dir(Path::new(&dir));
        }
        self.sync_dir = dir.clone();
        self.sync_dir_edit = dir;
        // Folder watching is opt-in; live MT5 sync is the default path.
        self.sync_auto = self.db.get_setting("folder_watch").map(|v| v != "0").unwrap_or(false);
        self.server_tz_mins = self
            .db
            .get_setting("server_tz_mins")
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);
        if self.db.get_setting("sync_dir").is_none() && !self.sync_dir.is_empty() {
            let _ = self.db.set_setting("sync_dir", &self.sync_dir);
        }
        if self.db.get_setting("folder_watch").is_none() {
            let _ = self.db.set_setting("folder_watch", "0");
        }
        self.sync_files = self.db.load_sync_files();
        self.sync_events = self.db.load_sync_events(60);
        self.detect_dirs = mt5::detect_mt5_dirs();
        self.last_poll_ms = 0;
        self.refresh_candidates();
        self.refresh_folder_stats();
    }

    pub fn refresh_candidates(&mut self) {
        self.import_candidates = mt5::recent_import_files(5);
    }

    pub fn refresh_folder_stats(&mut self) {
        let dir = self.sync_dir.trim().to_string();
        let path = Path::new(&dir);
        self.folder_exists = !dir.is_empty() && path.is_dir();
        if !self.folder_exists {
            self.folder_total = 0;
            self.folder_pending = 0;
            return;
        }
        let files = mt5::scan_sync_dir(path);
        self.folder_total = files.len();
        self.folder_pending = files
            .iter()
            .filter(|f| {
                let key = f.path.to_string_lossy().to_string();
                match self.sync_files.get(&key) {
                    Some(sf) => sf.size != f.size || sf.mtime != f.mtime_ms,
                    None => true,
                }
            })
            .count();
    }

    pub fn set_sync_dir(&mut self, dir: &str) {
        let dir = dir.trim().to_string();
        if dir.is_empty() {
            self.sync_status = "Enter a folder path first".into();
            self.sync_status_ok = false;
            self.sync_status_ts = metrics::now_ms();
            return;
        }
        let p = Path::new(&dir);
        if !p.is_dir() {
            if let Err(e) = mt5::ensure_dir(p) {
                self.sync_status = e;
                self.sync_status_ok = false;
                self.sync_status_ts = metrics::now_ms();
                return;
            }
        }
        self.sync_dir = dir.clone();
        self.sync_dir_edit = dir.clone();
        let _ = self.db.set_setting("sync_dir", &dir);
        self.sync_files = self.db.load_sync_files();
        self.last_poll_ms = 0;
        self.sync_status = format!("Watching {}", dir);
        self.sync_status_ok = true;
        self.sync_status_ts = metrics::now_ms();
        self.refresh_folder_stats();
    }

    pub fn set_sync_auto(&mut self, on: bool) {
        self.sync_auto = on;
        let _ = self.db.set_setting("folder_watch", if on { "1" } else { "0" });
        self.last_poll_ms = 0;
    }

    pub fn set_server_tz(&mut self, mins: i32) {
        self.server_tz_mins = mins;
        let _ = self.db.set_setting("server_tz_mins", &mins.to_string());
    }

    fn refresh_after_sync(&mut self) {
        self.sync_files = self.db.load_sync_files();
        self.sync_events = self.db.load_sync_events(60);
        self.reload();
        self.refresh_folder_stats();
    }

    /// Folder sync routes `deals_<login>.csv` to the account with that MT5 login.
    fn target_account_for(&self, path: &Path) -> i64 {
        let name = mt5::file_label(path);
        if let Some(rest) = name.strip_prefix("deals_") {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                if let Some(a) = self.accounts.iter().find(|a| a.login == digits) {
                    return a.id;
                }
            }
        }
        self.account_id
    }

    fn apply_account_hints(&mut self, parsed: &mt5::ParsedImport) {
        let Some(acc) = self.accounts.iter_mut().find(|a| a.id == self.account_id) else { return };
        let mut dirty = false;
        if acc.login.trim().is_empty() && !parsed.hint_login.is_empty() {
            acc.login = parsed.hint_login.clone();
            dirty = true;
        }
        if acc.server.trim().is_empty() && !parsed.hint_server.is_empty() {
            acc.server = parsed.hint_server.clone();
            // A real-server statement flips a freshly seeded demo account to real.
            acc.is_demo = acc.server.to_ascii_lowercase().contains("demo");
            dirty = true;
        }
        if (acc.broker.trim().is_empty() || acc.broker == "TraderLog Demo") && !parsed.hint_broker.is_empty() {
            acc.broker = parsed.hint_broker.clone();
            dirty = true;
        }
        if dirty {
            let updated = acc.clone();
            let _ = self.db.update_account(&updated);
        }
    }

    fn record_sync_error(&mut self, name: &str, path: &Path, target: i64, kind: &str, err: &str, now: i64) {
        if let Some((size, mtime)) = mt5::file_fingerprint(path) {
            let _ = self.db.save_sync_file(&SyncFile {
                path: path.to_string_lossy().to_string(),
                account_id: target,
                size,
                mtime,
                imported_at: now,
                trades: 0,
            });
        }
        let detail = format!("{}: {}", name, err);
        let ev = SyncEvent {
            ts: now,
            account_id: target,
            kind: kind.to_string(),
            source: "Import".into(),
            detail: detail.clone(),
            status: "error".into(),
            ..Default::default()
        };
        let _ = self.db.add_sync_event(&ev);
        self.sync_status = detail;
        self.sync_status_ok = false;
        self.sync_status_ts = now;
        self.refresh_after_sync();
    }

    /// Parse + apply one file. Manual imports target the active account and may
    /// autofill empty login/server fields; folder imports route by file name.
    pub fn import_file(&mut self, path: &Path, kind: &str, allow_hints: bool) -> bool {
        let now = metrics::now_ms();
        let name = mt5::file_label(path);
        let target = if allow_hints && kind == "Manual" {
            self.account_id
        } else {
            self.target_account_for(path)
        };
        if target <= 0 {
            let msg = "Add an account before importing".to_string();
            self.sync_status = msg.clone();
            self.sync_status_ok = false;
            self.sync_status_ts = now;
            let _ = self.db.add_sync_event(&SyncEvent {
                ts: now,
                kind: kind.to_string(),
                source: "Import".into(),
                detail: msg,
                status: "error".into(),
                ..Default::default()
            });
            self.sync_events = self.db.load_sync_events(60);
            return false;
        }
        let parsed = match mt5::parse_file(path, self.server_tz_mins) {
            Ok(p) => p,
            Err(e) => {
                self.record_sync_error(&name, path, target, kind, &e, now);
                return false;
            }
        };
        if allow_hints && kind == "Manual" {
            self.apply_account_hints(&parsed);
        }
        match mt5::apply_import(&self.db, target, &parsed) {
            Ok(out) => {
                let mut parts: Vec<String> = Vec::new();
                if out.new_trades > 0 {
                    parts.push(format!("{} new", out.new_trades));
                }
                if out.updated_trades > 0 {
                    parts.push(format!("{} updated", out.updated_trades));
                }
                if out.new_trades == 0 && out.updated_trades == 0 {
                    if out.deals_stored > 0 {
                        parts.push(format!("{} deals stored, position still open", out.deals_stored));
                    } else {
                        parts.push("nothing new".into());
                    }
                }
                if out.skipped > 0 {
                    parts.push(format!("{} skipped", out.skipped));
                }
                let summary = parts.join(", ");
                if let Some((size, mtime)) = mt5::file_fingerprint(path) {
                    let _ = self.db.save_sync_file(&SyncFile {
                        path: path.to_string_lossy().to_string(),
                        account_id: target,
                        size,
                        mtime,
                        imported_at: now,
                        trades: (out.new_trades + out.updated_trades) as i64,
                    });
                }
                let detail = format!("{} — {}", name, summary);
                let ev = SyncEvent {
                    ts: now,
                    account_id: target,
                    kind: kind.to_string(),
                    source: parsed.format.label().to_string(),
                    detail: detail.clone(),
                    status: "ok".into(),
                    new_trades: out.new_trades as i64,
                    updated_trades: out.updated_trades as i64,
                    deals: out.deals_stored as i64,
                    skipped: out.skipped as i64,
                    ..Default::default()
                };
                let _ = self.db.add_sync_event(&ev);
                self.sync_status = detail;
                self.sync_status_ok = true;
                self.sync_status_ts = now;
                self.refresh_after_sync();
                true
            }
            Err(e) => {
                self.record_sync_error(&name, path, target, kind, &e, now);
                false
            }
        }
    }

    /// Folder sync tick. Runs only for an explicit manual folder sync, or — when the
    /// opt-in folder-watch mode is on — at a gentle 1.5 s cadence. Live MT5 sync is
    /// event-driven through `drain_live`, so an idle app draws no frames.
    pub fn sync_tick(&mut self, ctx: &egui::Context) {
        let now = metrics::now_ms();
        let manual = self.sync_now;
        self.sync_now = false;
        if !manual {
            if !self.sync_auto || self.accounts.is_empty() {
                return;
            }
            let elapsed = now - self.last_poll_ms;
            if elapsed < 0 || elapsed >= 1500 {
                self.last_poll_ms = now;
                self.refresh_folder_stats();
                self.poll_folder("Folder");
            }
            if self.sync_auto && self.folder_exists && !self.sync_dir.trim().is_empty() {
                ctx.request_repaint_after(std::time::Duration::from_millis(1500));
            }
            return;
        }
        self.last_poll_ms = now;
        self.refresh_candidates();
        let dir = self.sync_dir.trim().to_string();
        if self.accounts.is_empty() {
            self.sync_status = "Add an account before syncing".into();
            self.sync_status_ok = false;
            self.sync_status_ts = now;
            self.refresh_folder_stats();
            return;
        }
        if dir.is_empty() || !Path::new(&dir).is_dir() {
            self.sync_status = "Sync folder not found — set or create it first".into();
            self.sync_status_ok = false;
            self.sync_status_ts = now;
            self.refresh_folder_stats();
            return;
        }
        let processed = self.poll_folder("Folder");
        if !processed {
            self.sync_status = format!("Up to date — no new files in {}", dir);
            self.sync_status_ok = true;
            self.sync_status_ts = now;
        }
        self.refresh_folder_stats();
    }

    // ---------- live MT5 sync ----------

    /// Start (or restart) the background live worker for the active account.
    /// Passwords come from the session cache, or the worker loads them from the keyring
    /// on its own thread — the UI thread never touches the keyring here.
    pub fn restart_live(&mut self, ctx: &egui::Context) {
        self.live = None;
        self.live_account_id = 0;
        self.live_state = LiveState::Offline;
        self.live_detail.clear();
        self.live_stage = None;
        self.live_syncing = false;
        self.live_got_snapshot = false;
        let Some(a) = self.accounts.iter().find(|a| a.id == self.account_id).cloned() else {
            self.live_balance = 0.0;
            self.live_synced_at = 0;
            return;
        };
        self.live_balance = self
            .db
            .get_setting(&format!("live_balance:{}", a.id))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        self.live_synced_at = self
            .db
            .get_setting(&format!("live_synced_at:{}", a.id))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if a.login.trim().is_empty() || a.server.trim().is_empty() {
            self.live_detail = "Not linked to MT5 yet".into();
            return;
        }
        let pw = self.live_passwords.get(&a.id).cloned();
        // Resume from the newest stored deal so reconnects/restarts fetch only newer deals.
        let history_from = self
            .db
            .max_deal_time_ms(a.id)
            .map(|ms| (ms.max(0) / 1000) as u32);
        self.live_account_id = a.id;
        self.live_state = LiveState::Connecting;
        match LiveWorker::spawn(
            a.server.clone(),
            a.login.clone(),
            pw,
            history_from,
            ctx.clone(),
            60,
        ) {
            Ok(w) => self.live = Some(w),
            Err(e) => {
                let msg = format!("Couldn't start live sync: {e}");
                self.live_account_id = 0;
                self.live_state = LiveState::Offline;
                self.live_detail = msg.clone();
                if self.conn_pending {
                    self.conn_pending = false;
                    self.conn_err_field = 0;
                    self.conn_focus_pending = true;
                    self.conn_error = msg.clone();
                }
                self.toast_error(msg);
            }
        }
    }

    /// Drain worker messages and background keyring results without blocking. Only
    /// called while the UI paints, and the worker wakes egui on every message.
    pub fn drain_live(&mut self, ctx: &egui::Context) {
        let _ = ctx;
        while let Ok(note) = self.keyring_rx.try_recv() {
            self.toast_error(note);
        }
        let mut msgs = Vec::new();
        if let Some(w) = &self.live {
            while let Ok(m) = w.rx.try_recv() {
                msgs.push(m);
            }
        }
        for m in msgs {
            match m {
                LiveMsg::Stage(stage) => {
                    self.live_stage = Some(stage);
                }
                LiveMsg::Syncing => {
                    self.live_syncing = true;
                }
                LiveMsg::State { state, detail } => {
                    let prev = self.live_state;
                    self.live_state = state;
                    self.live_detail = detail.clone();
                    match state {
                        LiveState::Live => {
                            self.live_stage = None;
                        }
                        LiveState::Connecting => {
                            self.live_stage = None;
                            self.live_syncing = false;
                        }
                        LiveState::NeedsPassword => {
                            self.live_stage = None;
                            self.live_syncing = false;
                            if self.conn_pending {
                                self.conn_pending = false;
                                self.conn_err_field = 3;
                                self.conn_error = "Enter your investor password".into();
                            } else {
                                self.open_password_prompt(if detail.trim().is_empty() {
                                    None
                                } else {
                                    Some(detail.as_str())
                                });
                            }
                            if !detail.trim().is_empty() {
                                self.toast_error(detail.clone());
                            }
                        }
                        LiveState::AuthFailed => {
                            self.live_stage = None;
                            self.live_syncing = false;
                            if prev != LiveState::AuthFailed {
                                if self.conn_pending {
                                    self.conn_pending = false;
                                    self.conn_err_field = 3;
                                    self.conn_focus_pending = true;
                                    self.conn_error =
                                        "Couldn't sign in — check your investor password".into();
                                }
                                self.toast_error(
                                    "MT5 sign-in failed — check your investor password",
                                );
                            }
                        }
                        LiveState::Reconnecting => {
                            self.live_stage = None;
                            self.live_syncing = false;
                            if self.conn_pending {
                                // Unlock the connect modal: don't make the user wait for a
                                // background retry loop that may take minutes.
                                self.conn_pending = false;
                                self.conn_err_field = 0;
                                self.conn_focus_pending = true;
                                let msg = if detail.trim().is_empty() {
                                    "Couldn't reach the MT5 server".to_string()
                                } else {
                                    detail.clone()
                                };
                                self.conn_error = msg;
                                // Short toast; the full explanation stays inline in the form.
                                self.toast_error("Couldn't reach the MT5 server");
                            }
                        }
                        LiveState::Offline => {
                            self.live_stage = None;
                            self.live_syncing = false;
                            if prev != LiveState::Offline {
                                if self.conn_pending {
                                    self.conn_pending = false;
                                    self.conn_err_field = 0;
                                    self.conn_focus_pending = true;
                                    let msg = if detail.trim().is_empty() {
                                        "Couldn't reach the MT5 server".to_string()
                                    } else {
                                        detail.clone()
                                    };
                                    self.conn_error = msg.clone();
                                    self.toast_error(msg);
                                } else if !detail.trim().is_empty() {
                                    // Worker panicked or stopped unexpectedly.
                                    self.toast_error(detail.clone());
                                }
                            }
                        }
                    }
                }
                LiveMsg::Snapshot {
                    account,
                    deals,
                    endpoint: _,
                } => {
                    self.live_syncing = false;
                    self.live_stage = None;
                    self.live_state = LiveState::Live;
                    self.apply_live_snapshot(account, deals);
                }
            }
        }
    }

    /// Prefill the inline connect form for the active account with a password prompt.
    fn open_password_prompt(&mut self, detail: Option<&str>) {
        self.conn_show_form = true;
        if let Some(a) = self.accounts.iter().find(|a| a.id == self.account_id).cloned() {
            self.conn_server = a.server.clone();
            self.conn_login = a.login.clone();
        }
        self.conn_password.clear();
        match detail {
            Some(msg) => {
                self.conn_error = msg.to_string();
                self.conn_err_field = 0;
            }
            None => {
                self.conn_error = "Enter your password to start live sync".into();
                self.conn_err_field = 3;
            }
        }
        self.conn_focus_pending = true;
    }

    fn apply_live_snapshot(&mut self, info: mt5_live::LiveAccountInfo, deals: Vec<mt5_live::LiveDeal>) {
        let id = self.live_account_id;
        if id == 0 || !self.accounts.iter().any(|a| a.id == id) {
            return;
        }
        let now = metrics::now_ms();
        // Onboarding: show the real broker balance in the quick-setup step if the user
        // has not typed their own number yet.
        if self.onboard_open
            && info.balance > 0.0
            && (self.onboard_balance - 10_000.0).abs() < 0.005
        {
            self.onboard_balance = info.balance;
        }
        self.live_got_snapshot = true;
        self.live_balance = info.balance;
        self.live_synced_at = now;
        let _ = self
            .db
            .set_setting(&format!("live_balance:{id}"), &format!("{:.2}", info.balance));
        let _ = self
            .db
            .set_setting(&format!("live_synced_at:{id}"), &now.to_string());

        let ingest: Vec<crate::ingest::Deal> = deals.iter().map(|d| d.to_ingest_deal()).collect();
        let mut new_trades = 0usize;
        let mut updated_trades = 0usize;
        if !ingest.is_empty() {
            let parsed = mt5::ParsedImport {
                format: mt5::SourceFormat::Live,
                deals: ingest,
                ..Default::default()
            };
            match mt5::apply_import(&self.db, id, &parsed) {
                Ok(out) => {
                    new_trades = out.new_trades;
                    updated_trades = out.updated_trades;
                    if new_trades + updated_trades > 0 {
                        let detail = format!(
                            "Live sync — {} new, {} updated ({} deals)",
                            new_trades,
                            updated_trades,
                            parsed.deals.len()
                        );
                        let ev = SyncEvent {
                            ts: now,
                            account_id: id,
                            kind: "Live".into(),
                            source: "MT5 live".into(),
                            detail: detail.clone(),
                            status: "ok".into(),
                            new_trades: new_trades as i64,
                            updated_trades: updated_trades as i64,
                            deals: out.deals_stored as i64,
                            skipped: out.skipped as i64,
                            ..Default::default()
                        };
                        let _ = self.db.add_sync_event(&ev);
                        self.sync_events = self.db.load_sync_events(60);
                        self.sync_status = detail;
                        self.sync_status_ok = true;
                        self.sync_status_ts = now;
                    }
                }
                Err(e) => {
                    self.sync_status = format!("Live sync failed: {e}");
                    self.sync_status_ok = false;
                    self.sync_status_ts = now;
                }
            }
        }
        let trades_changed = new_trades + updated_trades > 0;

        // Refresh account metadata from the broker (currency, demo/real, company).
        // Only compute net closed P&L once, via SQL, when the starting balance is first derived.
        let initial_key = format!("live_initial_set:{id}");
        let need_initial = self.db.get_setting(&initial_key).is_none();
        let net = if need_initial {
            self.db.account_closed_pnl(id)
        } else {
            0.0
        };
        let mut changed = false;
        let mut initial_changed = false;
        if let Some(acc) = self.accounts.iter_mut().find(|a| a.id == id) {
            if !info.currency.is_empty() && !info.currency.eq_ignore_ascii_case(&acc.currency) {
                acc.currency = info.currency.to_ascii_uppercase();
                changed = true;
            }
            if acc.is_demo != info.is_demo() {
                acc.is_demo = info.is_demo();
                changed = true;
            }
            if !info.company.is_empty() && acc.broker != info.company {
                acc.broker = info.company.clone();
                changed = true;
            }
            if need_initial {
                let initial = (info.balance - net).max(0.0);
                if (acc.initial_balance - initial).abs() > 0.005 {
                    acc.initial_balance = initial;
                    changed = true;
                    initial_changed = true;
                }
                let _ = self.db.set_setting(&initial_key, "1");
            }
            if changed {
                let updated = acc.clone();
                let _ = self.db.update_account(&updated);
            }
        }
        self.accounts = self.db.load_accounts();
        let active = id == self.account_id;
        if active && trades_changed {
            if let Some(a) = self.accounts.iter().find(|a| a.id == id) {
                self.initial_balance = a.initial_balance;
                self.balance_edit = a.initial_balance;
                self.currency = theme::currency_symbol(&a.currency);
            }
            self.reload();
        } else if active && (changed || initial_changed) {
            if let Some(a) = self.accounts.iter().find(|a| a.id == id) {
                self.currency = theme::currency_symbol(&a.currency);
                if initial_changed {
                    self.initial_balance = a.initial_balance;
                    self.balance_edit = a.initial_balance;
                }
            }
            self.recompute();
        }

        // Finish a pending connect only once real data has arrived — that is the moment
        // the account is actually usable, not when the button was clicked.
        if self.conn_pending && id == self.account_id {
            self.conn_pending = false;
            self.conn_show_form = false;
            self.conn_password.clear();
            self.conn_server.clear();
            self.conn_login.clear();
            self.conn_name.clear();
            self.conn_error.clear();
            self.conn_err_field = 0;
            if self.acc_form_open && self.add_modal_step == 1 {
                self.acc_form_open = false;
                self.add_modal_step = 0;
            }
            if self.page != Page::Sync {
                self.page = Page::Sync;
            }
            let server = self
                .active_account()
                .map(|a| a.server.clone())
                .unwrap_or_default();
            let msg = if new_trades > 0 {
                format!(
                    "Connected to {server} · {} new trade{}",
                    new_trades,
                    if new_trades == 1 { "" } else { "s" }
                )
            } else {
                format!("Connected to {server} · synced")
            };
            self.toast(msg);
        }
    }

    /// Save or remove a keyring entry on a short-lived background thread so Secret
    /// Service latency never freezes the window. Failures arrive as error toasts.
    fn spawn_keyring_task(
        &mut self,
        ctx: &egui::Context,
        label: &'static str,
        login: String,
        server: String,
        password: Option<String>,
    ) {
        let tx = self.keyring_tx.clone();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("traderlog-keyring".into())
            .spawn(move || {
                let res = match password {
                    Some(pw) => mt5_live::keyring_set(&login, &server, &pw),
                    None => mt5_live::keyring_remove(&login, &server),
                };
                if let Err(e) = res {
                    if tx.send(format!("{label}: {e}")).is_ok() {
                        ctx.request_repaint();
                    }
                }
            });
        if let Err(e) = spawned {
            self.toast_error(format!("{label}: could not start keyring task: {e}"));
        }
    }

    /// Connect (or update) a live MT5 account from the Accounts page form.
    pub fn connect_live(&mut self, ctx: &egui::Context, keep_open: bool) {
        if self.conn_pending {
            return;
        }
        self.conn_sugg_idx = 0;
        let raw_server = self.conn_server.trim().to_string();
        let login = self
            .conn_login
            .trim()
            .trim_start_matches('#')
            .to_string();
        let password = self.conn_password.clone();
        let raw_name = self.conn_name.trim().to_string();
        self.conn_error.clear();
        self.conn_err_field = 0;
        if raw_server.is_empty() {
            self.conn_error = "Pick your broker's MT5 server".into();
            self.conn_err_field = 1;
            self.conn_focus_pending = true;
            return;
        }
        if login.is_empty() || !login.chars().all(|c| c.is_ascii_digit()) {
            self.conn_error = "Account number should be digits only".into();
            self.conn_err_field = 2;
            self.conn_focus_pending = true;
            return;
        }
        if password.is_empty() {
            self.conn_error = "Enter your investor password".into();
            self.conn_err_field = 3;
            self.conn_focus_pending = true;
            return;
        }
        let server = mt5_live::search_servers(&raw_server, 50)
            .into_iter()
            .find(|s| s.eq_ignore_ascii_case(&raw_server))
            .unwrap_or(raw_server);
        let is_demo = server.to_ascii_lowercase().contains("demo");
        let existing = self
            .accounts
            .iter()
            .find(|a| a.login.eq_ignore_ascii_case(&login) && a.server.eq_ignore_ascii_case(&server))
            .cloned();
        let id = match existing {
            Some(mut a) => {
                if !raw_name.is_empty() && a.name != raw_name {
                    a.name = raw_name;
                    let _ = self.db.update_account(&a);
                }
                a.id
            }
            None => {
                let name = if raw_name.is_empty() {
                    format!("MT5 {login}")
                } else {
                    raw_name
                };
                let acc = Account {
                    id: 0,
                    name,
                    broker: String::new(),
                    login: login.clone(),
                    server: server.clone(),
                    currency: "USD".into(),
                    initial_balance: 0.0,
                    is_demo,
                };
                match self.db.insert_account(&acc) {
                    Ok(id) => id,
                    Err(e) => {
                        self.conn_error = format!("Could not save account: {e}");
                        self.conn_err_field = 0;
                        return;
                    }
                }
            }
        };
        self.accounts = self.db.load_accounts();
        // Keyring save/delete runs off the UI thread; failures become toasts.
        if self.conn_remember {
            self.spawn_keyring_task(
                ctx,
                "Password not saved",
                login.clone(),
                server.clone(),
                Some(password.clone()),
            );
        } else {
            self.spawn_keyring_task(
                ctx,
                "Saved password not removed",
                login.clone(),
                server.clone(),
                None,
            );
        }
        self.live_passwords.insert(id, password);
        self.conn_error.clear();
        self.conn_err_field = 0;
        if self.account_id == id {
            self.live_restart_pending = true;
        } else {
            self.switch_account(id);
        }
        self.conn_pending = keep_open;
        self.restart_live(ctx);
        self.live_restart_pending = false;
        if keep_open {
            // Stay in the form while the worker signs in; drain_live closes it on the
            // first snapshot, or surfaces the failure inline and unlocks it. If the
            // worker could not spawn, restart_live already cleared conn_pending and
            // filled conn_error, so the form stays open with the error visible.
            self.conn_show_form = true;
            self.conn_pending = self.live.is_some() && self.conn_pending;
        } else {
            self.conn_pending = false;
            self.conn_password.clear();
            self.conn_server.clear();
            self.conn_login.clear();
            self.conn_name.clear();
            self.conn_show_form = false;
        }
    }

    /// Cancel the connect form. If a connect attempt has not produced a snapshot yet
    /// (pending, failed and retrying, or waiting for a password), stop its worker so it
    /// doesn't keep retrying unseen. An already-synced live session keeps running.
    pub fn cancel_connect_form(&mut self) {
        self.conn_pending = false;
        self.conn_show_form = false;
        self.conn_error.clear();
        self.conn_err_field = 0;
        self.conn_password.clear();
        self.conn_focus_pending = false;
        self.conn_sugg_idx = 0;
        if self.live.is_some() && !self.live_got_snapshot {
            self.live = None;
            self.live_state = LiveState::Offline;
            self.live_detail = "Connection cancelled".into();
            self.live_stage = None;
            self.live_syncing = false;
        }
    }

    /// Stop live sync and forget the saved password for the active account.
    pub fn disconnect_live(&mut self, ctx: &egui::Context) {
        if let Some(a) = self.accounts.iter().find(|a| a.id == self.account_id).cloned() {
            self.spawn_keyring_task(
                ctx,
                "Saved password not removed",
                a.login.clone(),
                a.server.clone(),
                None,
            );
            self.live_passwords.remove(&a.id);
        }
        self.live = None;
        self.live_got_snapshot = false;
        self.live_state = LiveState::Offline;
        self.live_detail = "Disconnected".into();
        self.live_stage = None;
        self.live_syncing = false;
        self.conn_show_form = false;
        self.conn_pending = false;
        self.conn_error.clear();
        self.conn_err_field = 0;
    }

    /// Ask the worker for an immediate refresh (or start a new attempt / open the form
    /// when we need a password).
    pub fn sync_now_live(&mut self, ctx: &egui::Context) {
        if self.live_state == LiveState::NeedsPassword {
            self.open_password_prompt(None);
            return;
        }
        if self.live.is_none() || self.live_state == LiveState::Offline {
            if self.is_linked() {
                self.restart_live(ctx);
            } else {
                self.conn_show_form = true;
                if let Some(a) = self.accounts.iter().find(|a| a.id == self.account_id).cloned() {
                    if self.conn_login.trim().is_empty() {
                        self.conn_login = a.login;
                    }
                    if self.conn_server.trim().is_empty() {
                        self.conn_server = a.server;
                    }
                }
                self.conn_error = "Enter your password to start live sync".into();
                self.conn_err_field = 0;
            }
            return;
        }
        if let Some(w) = &self.live {
            w.request_sync();
        }
        if self.live_state == LiveState::AuthFailed {
            self.live_state = LiveState::Connecting;
            self.live_detail.clear();
            self.live_stage = Some(LiveStage::FindingServer);
        }
        self.live_syncing = matches!(self.live_state, LiveState::Live | LiveState::Connecting);
    }

    fn poll_folder(&mut self, kind: &str) -> bool {
        let dir = self.sync_dir.trim().to_string();
        if dir.is_empty() || self.accounts.is_empty() {
            return false;
        }
        let files = mt5::scan_sync_dir(Path::new(&dir));
        let mut any = false;
        for f in files {
            let key = f.path.to_string_lossy().to_string();
            let unchanged = match self.sync_files.get(&key) {
                Some(sf) => sf.size == f.size && sf.mtime == f.mtime_ms,
                None => false,
            };
            if unchanged {
                continue;
            }
            self.import_file(&f.path, kind, false);
            any = true;
        }
        any
    }

    pub fn save_ea_file(&mut self) {
        let dir = self
            .db
            .path
            .parent()
            .map(|p| p.join("mq5"))
            .unwrap_or_else(|| std::path::PathBuf::from("mq5"));
        match std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(dir.join("TraderLogSync.mq5"), mt5::EA_SOURCE))
        {
            Ok(()) => self.ea_status = format!("Saved {}", dir.join("TraderLogSync.mq5").display()),
            Err(e) => self.ea_status = format!("Could not save EA: {e}"),
        }
    }

    pub fn copy_ea_source(&mut self, ctx: &egui::Context) {
        ctx.copy_text(mt5::EA_SOURCE.to_string());
        self.ea_status = "Copied — paste into MetaEditor".into();
    }

    pub fn clear_sync_events(&mut self) {
        let _ = self.db.clear_sync_events();
        self.sync_events = self.db.load_sync_events(60);
    }

    // ---------- account manager ----------

    pub fn open_add_account(&mut self) {
        self.account_menu_open = false;
        self.acc_form_open = true;
        self.add_modal_step = 0;
        self.acc_form_id = 0;
        self.acc_form_name.clear();
        self.acc_form_broker.clear();
        self.acc_form_login.clear();
        self.acc_form_server.clear();
        self.acc_form_currency = "USD".into();
        self.acc_form_balance = 1000.0;
        self.acc_form_demo = false;
        self.acc_form_error.clear();
        self.acc_form_err_field = 0;
        self.conn_server.clear();
        self.conn_login.clear();
        self.conn_password.clear();
        self.conn_name.clear();
        self.conn_error.clear();
        self.conn_err_field = 0;
        self.conn_pending = false;
        self.conn_focus_pending = false;
        self.conn_sugg_idx = 0;
        self.acc_focus_pending = false;
        self.conn_show_form = false;
        self.confirm_delete_account = None;
    }

    /// Open the account modal straight on the live-connect step.
    pub fn open_add_account_connect(&mut self) {
        self.open_add_account();
        self.add_modal_step = 1;
    }

    /// Open the account modal straight on the manual form.
    pub fn open_add_account_manual(&mut self) {
        self.open_add_account();
        self.add_modal_step = 2;
    }

    pub fn open_edit_account(&mut self, id: i64) {
        if let Some(a) = self.accounts.iter().find(|a| a.id == id).cloned() {
            self.account_menu_open = false;
            self.acc_form_open = true;
            self.add_modal_step = 2;
            self.acc_form_id = a.id;
            self.acc_form_name = a.name;
            self.acc_form_broker = a.broker;
            self.acc_form_login = a.login;
            self.acc_form_server = a.server;
            self.acc_form_currency = a.currency;
            self.acc_form_balance = a.initial_balance;
            self.acc_form_demo = a.is_demo;
            self.acc_form_error.clear();
            self.acc_form_err_field = 0;
            self.confirm_delete_account = None;
        }
    }

    pub fn cancel_account_form(&mut self) {
        self.acc_form_open = false;
        self.add_modal_step = 0;
        self.acc_form_error.clear();
        self.acc_form_err_field = 0;
        self.acc_focus_pending = false;
        // Closing/backing out while a connect attempt is pending stops that attempt.
        self.cancel_connect_form();
    }

    pub fn save_account_form(&mut self) {
        let was_new = self.acc_form_id == 0;
        let name = self.acc_form_name.trim().to_string();
        self.acc_form_error.clear();
        self.acc_form_err_field = 0;
        if name.is_empty() {
            self.acc_form_error = "Account name is required".into();
            self.acc_form_err_field = 1;
            self.acc_focus_pending = true;
            return;
        }
        let mut cur = self.acc_form_currency.trim().to_ascii_uppercase();
        if cur.is_empty() {
            cur = "USD".into();
        }
        if !(2..=5).contains(&cur.len()) || !cur.chars().all(|c| c.is_ascii_alphabetic()) {
            self.acc_form_error = "Currency should be a short code like USD or EUR".into();
            self.acc_form_err_field = 2;
            self.acc_focus_pending = true;
            return;
        }
        let login = self.acc_form_login.trim().to_string();
        if !login.is_empty() && !login.chars().all(|c| c.is_ascii_digit()) {
            self.acc_form_error = "MT5 login must be digits only".into();
            self.acc_form_err_field = 3;
            self.acc_focus_pending = true;
            return;
        }
        if !self.acc_form_balance.is_finite() || self.acc_form_balance < 0.0 {
            self.acc_form_error = "Starting balance can't be negative".into();
            self.acc_form_err_field = 4;
            self.acc_focus_pending = true;
            return;
        }
        let acc = Account {
            id: self.acc_form_id,
            name,
            broker: self.acc_form_broker.trim().to_string(),
            login,
            server: self.acc_form_server.trim().to_string(),
            currency: cur,
            initial_balance: self.acc_form_balance.max(0.0),
            is_demo: self.acc_form_demo,
        };
        let res = if acc.id == 0 {
            self.db.insert_account(&acc)
        } else {
            self.db.update_account(&acc).map(|_| acc.id)
        };
        match res {
            Ok(id) => {
                self.accounts = self.db.load_accounts();
                self.acc_form_open = false;
                self.add_modal_step = 0;
                self.acc_form_error.clear();
                self.acc_form_err_field = 0;
                self.settings_status = if was_new {
                    "Account created".into()
                } else {
                    "Account updated".into()
                };
                if was_new {
                    self.switch_account(id);
                    self.toast("Account added");
                } else {
                    self.toast("Account updated");
                }
                if !was_new && id == self.account_id {
                    if let Some(a) = self.accounts.iter().find(|a| a.id == id).cloned() {
                        self.initial_balance = a.initial_balance;
                        self.currency = theme::currency_symbol(&a.currency);
                        self.balance_edit = a.initial_balance;
                        self.recompute();
                    }
                    self.live_restart_pending = true;
                }
            }
            Err(e) => self.acc_form_error = format!("Could not save account: {e}"),
        }
    }

    pub fn delete_account(&mut self, id: i64) {
        if self.accounts.len() <= 1 && self.account_id == id {
            // Allow deleting the last account too; the UI shows an "add account" state.
        }
        match self.db.delete_account(id) {
            Ok(()) => {
                self.confirm_delete_account = None;
                if self.acc_form_id == id {
                    self.acc_form_open = false;
                    self.add_modal_step = 0;
                }
                self.accounts = self.db.load_accounts();
                self.settings_status = "Account deleted".into();
                if self.accounts.iter().any(|a| a.id == self.account_id) {
                    self.reload();
                } else if let Some(first) = self.accounts.first().map(|a| a.id) {
                    self.switch_account(first);
                } else {
                    self.account_id = 0;
                    self.initial_balance = 0.0;
                    self.balance_edit = 0.0;
                    self.currency = theme::currency_symbol("USD");
                    self.selected_trade = None;
                    self.trades.clear();
                    self.filtered.clear();
                    self.summary = Summary::default();
                    self.equity.clear();
                    self.calendar.clear();
                    self.journal = self.db.load_journal();
                }
                self.refresh_after_sync();
                self.live_restart_pending = true;
            }
            Err(e) => self.settings_status = format!("Delete failed: {e}"),
        }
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
        self.trade_cache_dirty = true;
        let from = self.period.from_ms(metrics::now_ms(), self.tz_offset_mins);
        self.filtered = self
            .trades
            .iter()
            .filter(|t| from.map_or(true, |f| t.close_time >= f))
            .cloned()
            .collect();
        self.summary = metrics::compute(&self.filtered, self.initial_balance, self.tz_offset_mins);
        self.insights = insights::compute(&self.filtered, self.tz_offset_mins);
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

    pub fn active_account(&self) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == self.account_id)
    }

    pub fn is_linked(&self) -> bool {
        self.active_account()
            .map(|a| !a.login.trim().is_empty() && !a.server.trim().is_empty())
            .unwrap_or(false)
    }

    /// Short status label + colour for pills (Accounts page, sidebar card).
    pub fn live_badge(&self) -> (&'static str, egui::Color32) {
        if !self.is_linked() {
            return ("LOCAL", theme::FAINT);
        }
        match self.live_state {
            LiveState::Live => {
                if self.live_syncing {
                    ("SYNCING", theme::ACCENT)
                } else {
                    ("LIVE", theme::GREEN)
                }
            }
            LiveState::Connecting | LiveState::Reconnecting => ("CONNECTING", theme::YELLOW),
            LiveState::AuthFailed => ("AUTH FAILED", theme::RED),
            LiveState::NeedsPassword => ("PASSWORD", theme::YELLOW),
            LiveState::Offline => ("OFFLINE", theme::FAINT),
        }
    }

    /// Human sentence for the current live-sync state ("Signing in…", "Reconnecting to …").
    pub fn live_status_text(&self) -> String {
        let Some(a) = self.active_account() else {
            return "No account yet".into();
        };
        match self.live_state {
            LiveState::Live => {
                if self.live_syncing {
                    format!("Syncing with {}…", a.server)
                } else if self.live_synced_at > 0 {
                    format!(
                        "Live · synced {}",
                        theme::rel_time(self.live_synced_at, metrics::now_ms())
                    )
                } else {
                    "Live sync on".into()
                }
            }
            LiveState::Connecting => match self.live_stage {
                Some(stage) => stage.label().to_string(),
                None => format!("Connecting to {}…", a.server),
            },
            LiveState::Reconnecting => match self.live_stage {
                Some(stage) => format!("Reconnecting — {}", stage.label()),
                None => format!("Reconnecting to {}…", a.server),
            },
            LiveState::AuthFailed => "Sign-in failed — check your password".into(),
            LiveState::NeedsPassword => "Enter your password to go live".into(),
            LiveState::Offline => {
                if !self.is_linked() {
                    "Local journal".into()
                } else if self.live_detail.eq_ignore_ascii_case("disconnected") {
                    "Disconnected".into()
                } else if !self.live_detail.trim().is_empty()
                    && !self.live_detail.eq_ignore_ascii_case("not linked to mt5 yet")
                {
                    self.live_detail.clone()
                } else {
                    "Offline".into()
                }
            }
        }
    }

    // ---------- toasts ----------

    fn push_toast(&mut self, text: String, kind: ToastKind) {
        self.toasts.push(Toast {
            text,
            kind,
            born_ms: metrics::now_ms(),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }
    pub fn toast(&mut self, text: impl Into<String>) {
        self.push_toast(text.into(), ToastKind::Success);
    }
    pub fn toast_info(&mut self, text: impl Into<String>) {
        self.push_toast(text.into(), ToastKind::Info);
    }
    pub fn toast_error(&mut self, text: impl Into<String>) {
        self.push_toast(text.into(), ToastKind::Error);
    }

    // ---------- cached trades filter ----------

    pub fn invalidate_trades(&mut self) {
        self.trade_cache_dirty = true;
    }

    /// Filtered + sorted (newest close first) indices into `self.trades`.
    /// Cached until filters/data change; call `invalidate_trades()` after editing any `t_*` filter.
    pub fn trade_rows(&mut self) -> &[usize] {
        if self.trade_cache_dirty {
            let now = metrics::now_ms();
            let from = self.t_period.from_ms(now, self.tz_offset_mins);
            let q = self.t_search.trim().to_ascii_lowercase();
            let mut idxs: Vec<usize> = self
                .trades
                .iter()
                .enumerate()
                .filter(|(_, t)| {
                    if let Some(f) = from {
                        if t.close_time < f {
                            return false;
                        }
                    }
                    if let Some(sym) = &self.t_symbol {
                        if &t.symbol != sym {
                            return false;
                        }
                    }
                    if let Some(sd) = self.t_side {
                        if t.side != sd {
                            return false;
                        }
                    }
                    if let Some(r) = self.t_result {
                        if t.result() != r {
                            return false;
                        }
                    }
                    if let Some(su) = &self.t_setup {
                        if t.setup.as_deref() != Some(su.as_str()) {
                            return false;
                        }
                    }
                    if !q.is_empty() {
                        let hay = format!(
                            "{} {} {} {} {}",
                            t.symbol,
                            t.setup.clone().unwrap_or_default(),
                            t.emotion.clone().unwrap_or_default(),
                            t.note.clone().unwrap_or_default(),
                            t.tags.join(" ")
                        )
                        .to_ascii_lowercase();
                        if !hay.contains(&q) {
                            return false;
                        }
                    }
                    true
                })
                .map(|(i, _)| i)
                .collect();
            let sort = self.t_sort;
            let desc = self.t_sort_desc;
            idxs.sort_by(|&a, &b| {
                let ta = &self.trades[a];
                let tb = &self.trades[b];
                let asc = |o: std::cmp::Ordering| if desc { o.reverse() } else { o };
                match sort {
                    TradeSort::Closed => asc(ta.close_time.cmp(&tb.close_time)),
                    TradeSort::Symbol => asc(
                        ta.symbol
                            .to_ascii_lowercase()
                            .cmp(&tb.symbol.to_ascii_lowercase())
                            .then(ta.close_time.cmp(&tb.close_time)),
                    ),
                    TradeSort::Pnl => asc(
                        ta.pnl
                            .partial_cmp(&tb.pnl)
                            .unwrap_or(std::cmp::Ordering::Equal)
                            .then(ta.close_time.cmp(&tb.close_time)),
                    ),
                    TradeSort::R => match (ta.r_multiple, tb.r_multiple) {
                        (Some(x), Some(y)) => asc(
                            x.partial_cmp(&y)
                                .unwrap_or(std::cmp::Ordering::Equal)
                                .then(ta.close_time.cmp(&tb.close_time)),
                        ),
                        // Trades without a stop loss always stay at the bottom.
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        (None, None) => asc(ta.close_time.cmp(&tb.close_time)),
                    },
                }
            });
            self.trade_rows_cache = idxs;
            self.trade_cache_dirty = false;
        }
        &self.trade_rows_cache
    }

    pub fn delete_trade_confirmed(&mut self, id: i64) {
        match self.db.delete_trade(id) {
            Ok(()) => {
                if self.selected_trade == Some(id) {
                    self.selected_trade = None;
                    self.edit_loaded_for = -1;
                }
                self.reload();
                self.toast("Trade deleted");
            }
            Err(e) => self.toast_error(format!("Could not delete trade: {e}")),
        }
    }

    // ---------- onboarding ----------

    pub fn open_onboarding(&mut self, step: usize) {
        self.onboard_open = true;
        self.onboard_step = step.min(3);
        self.onboard_error.clear();
        self.conn_error.clear();
        self.conn_password.clear();
        self.confirm_reset = false;
        self.confirm_delete_account = None;
        self.confirm_delete_trade = None;
        self.confirm_clear_journal = false;
        self.confirm_disconnect = false;
        self.account_menu_open = false;
        if step == 0 {
            self.onboard_choice = OnboardChoice::Undecided;
            let acc_info = self
                .active_account()
                .map(|a| (a.currency.clone(), a.initial_balance));
            self.onboard_currency = acc_info
                .as_ref()
                .map(|(c, _)| c.clone())
                .unwrap_or_else(|| "USD".into());
            self.onboard_balance = acc_info
                .as_ref()
                .map(|(_, b)| *b)
                .filter(|b| *b > 0.0)
                .unwrap_or(10_000.0);
            self.onboard_tz = self.tz_offset_mins;
            self.onboard_risk = self.risk_pct;
        }
    }

    pub fn skip_onboarding(&mut self) {
        let _ = self.db.set_setting("onboarded", "1");
        self.onboard_open = false;
        self.onboard_error.clear();
        self.conn_error.clear();
        self.conn_password.clear();
        self.conn_show_form = false;
    }

    pub fn finish_onboarding(&mut self) {
        let _ = self.db.set_setting("onboarded", "1");
        self.onboard_open = false;
        self.onboard_error.clear();
        self.page = Page::Dashboard;
        self.toast("You're all set — welcome to TraderLog");
    }

    pub fn onboard_back(&mut self) {
        self.onboard_error.clear();
        match self.onboard_step {
            3 => self.onboard_step = 2,
            2 => {
                if self.onboard_choice == OnboardChoice::Mt5 {
                    self.onboard_step = 1;
                } else {
                    self.onboard_step = 0;
                }
            }
            1 => self.onboard_step = 0,
            _ => {}
        }
    }

    pub fn onboard_skip_connect(&mut self) {
        self.conn_error.clear();
        self.conn_password.clear();
        self.onboard_error.clear();
        self.onboard_step = 2;
    }

    /// Enter / primary action for the current onboarding step.
    pub fn onboard_continue(&mut self, ctx: &egui::Context) {
        self.onboard_error.clear();
        match self.onboard_step {
            0 => match self.onboard_choice {
                OnboardChoice::Undecided => {
                    self.onboard_error = "Choose how you want to start".into()
                }
                OnboardChoice::Mt5 => self.onboard_step = 1,
                OnboardChoice::Demo => {
                    self.seed_demo_data();
                    self.onboard_step = 2;
                }
                OnboardChoice::Blank => self.onboard_step = 2,
            },
            1 => {
                let ctx = ctx.clone();
                self.connect_live(&ctx, false);
                if self.conn_error.is_empty() {
                    self.onboard_step = 2;
                } else {
                    self.onboard_error = self.conn_error.clone();
                }
            }
            2 => match self.onboard_apply_setup() {
                Ok(()) => self.onboard_step = 3,
                Err(e) => self.onboard_error = e,
            },
            _ => self.finish_onboarding(),
        }
    }

    /// Generate the demo account + trades + journal and make it active.
    pub fn seed_demo_data(&mut self) {
        let _ = self.db.wipe_all();
        let now = metrics::now_ms();
        let (mut acc, mut trades, journal) = demo::generate_demo(now, self.tz_offset_mins);
        if let Ok(id) = self.db.insert_account(&acc) {
            acc.id = id;
            for t in &mut trades {
                t.account_id = id;
                if let Ok(tid) = self.db.upsert_trade(t) {
                    t.id = tid;
                    if t.setup.is_some()
                        || t.emotion.is_some()
                        || t.rating.is_some()
                        || t.note.is_some()
                        || !t.tags.is_empty()
                    {
                        let _ = self.db.save_meta(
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
                let _ = self.db.save_journal(j);
            }
            let _ = self.db.set_setting("seeded", "1");
            let _ = self.db.set_setting("tz_offset_mins", &self.tz_offset_mins.to_string());
            let _ = self.db.set_setting("active_account", &id.to_string());
        }
        self.accounts = self.db.load_accounts();
        self.account_id = self.accounts.first().map(|a| a.id).unwrap_or(0);
        if let Some(a) = self.accounts.first() {
            self.initial_balance = a.initial_balance;
            self.balance_edit = a.initial_balance;
            self.currency = theme::currency_symbol(&a.currency);
            self.onboard_currency = a.currency.clone();
            self.onboard_balance = a.initial_balance;
        }
        self.selected_trade = None;
        self.reload();
        self.load_journal_buffers();
        self.init_sync();
    }

    /// Save step 3 (currency, timezone, starting balance, risk %) on Next.
    pub fn onboard_apply_setup(&mut self) -> Result<(), String> {
        let code = self.onboard_currency.trim().to_ascii_uppercase();
        if code.len() < 3 || code.len() > 5 || !code.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err("Currency should be a 3-letter code, e.g. USD".into());
        }
        let bal = self.onboard_balance;
        if !(bal.is_finite() && bal > 0.0) {
            return Err("Starting balance should be greater than zero".into());
        }
        if !(self.onboard_risk.is_finite()) {
            return Err("Risk per trade should be a number".into());
        }
        let risk = self.onboard_risk.clamp(0.1, 100.0);
        let tz = self.onboard_tz.clamp(-720, 840);
        let active_id = self.account_id;
        let mut accounts = self.db.load_accounts();
        if let Some(a) = accounts.iter_mut().find(|a| a.id == active_id) {
            a.currency = code.clone();
            a.initial_balance = bal;
            self.db
                .update_account(a)
                .map_err(|e| format!("Could not save account: {e}"))?;
        } else {
            let acc = Account {
                name: "My Account".into(),
                currency: code.clone(),
                initial_balance: bal,
                is_demo: self.onboard_choice == OnboardChoice::Demo,
                ..Default::default()
            };
            let id = self
                .db
                .insert_account(&acc)
                .map_err(|e| format!("Could not create account: {e}"))?;
            self.db
                .set_setting("active_account", &id.to_string())
                .map_err(|e| e.to_string())?;
        }
        self.db
            .set_setting("tz_offset_mins", &tz.to_string())
            .map_err(|e| e.to_string())?;
        self.db
            .set_setting("risk_pct", &format!("{risk}"))
            .map_err(|e| e.to_string())?;
        self.tz_offset_mins = tz;
        self.tz_edit = tz;
        self.risk_pct = risk;
        self.risk_edit = risk;
        self.onboard_tz = tz;
        self.onboard_risk = risk;
        self.accounts = self.db.load_accounts();
        let saved_active = self
            .db
            .get_setting("active_account")
            .and_then(|s| s.parse::<i64>().ok());
        self.account_id = saved_active
            .filter(|id| self.accounts.iter().any(|a| a.id == *id))
            .or_else(|| self.accounts.first().map(|a| a.id))
            .unwrap_or(active_id);
        if let Some(a) = self.accounts.iter().find(|a| a.id == self.account_id) {
            self.initial_balance = a.initial_balance;
            self.balance_edit = a.initial_balance;
            self.currency = theme::currency_symbol(&a.currency);
            self.onboard_currency = a.currency.clone();
            self.onboard_balance = a.initial_balance;
        }
        self.reload();
        self.load_journal_buffers();
        Ok(())
    }

    /// Toggle fullscreen through the viewport command.
    pub fn set_fullscreen(&mut self, ctx: &egui::Context, on: bool) {
        self.fullscreen = on;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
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
        let existing = self.journal.iter().find(|e| e.date == date).cloned();
        if let Some(e) = &existing {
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
        self.j_dirty = false;
        self.j_saved_at_ms = existing.map(|e| e.updated_at).unwrap_or(0);
        self.j_snapshot = self.journal_snapshot();
    }

    pub fn journal_snapshot(&self) -> String {
        format!("{}\u{1f}{}\u{1f}{:?}", self.j_note, self.j_mood, self.j_checklist)
    }

    /// Save the journal buffer for the loaded date. Also used by autosave.
    pub fn save_journal_entry(&mut self) {
        let date = if self.j_loaded_for.is_empty() {
            self.j_date.clone()
        } else {
            self.j_loaded_for.clone()
        };
        let entry = JournalEntry {
            date,
            note: self.j_note.clone(),
            mood: Some(self.j_mood.clone()).filter(|m| !m.is_empty()),
            checklist: self.j_checklist.clone(),
            updated_at: metrics::now_ms(),
        };
        // Don't create an empty journal row when a brand-new day is edited then cleared.
        let has_content = !self.j_note.trim().is_empty()
            || !self.j_mood.is_empty()
            || self.j_checklist.iter().any(|b| *b);
        let exists = self.journal.iter().any(|e| e.date == entry.date);
        if !has_content && !exists {
            self.j_dirty = false;
            self.j_saved_at_ms = 0;
            self.j_snapshot = self.journal_snapshot();
            self.journal_status.clear();
            return;
        }
        match self.db.save_journal(&entry) {
            Ok(()) => {
                self.journal = self.db.load_journal();
                self.journal_status = "Saved".into();
                self.j_saved_at_ms = entry.updated_at;
                self.j_dirty = false;
                self.j_snapshot = self.journal_snapshot();
            }
            Err(e) => self.journal_status = format!("Save failed: {e}"),
        }
    }

    /// Debounced autosave + date switching; call once per frame before drawing the page.
    pub fn journal_tick(&mut self, ctx: &egui::Context) {
        let now = metrics::now_ms();
        if self.j_loaded_for != self.j_date {
            if self.j_dirty {
                self.save_journal_entry();
            }
            self.load_journal_buffers();
        }
        let snap = self.journal_snapshot();
        if snap != self.j_snapshot {
            self.j_snapshot = snap;
            self.j_dirty = true;
            self.j_last_edit_ms = now;
        }
        if self.j_dirty {
            let elapsed = (now - self.j_last_edit_ms).max(0);
            if elapsed >= 800 {
                self.save_journal_entry();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis((800 - elapsed) as u64));
            }
        }
    }

    pub fn flush_journal(&mut self) {
        if self.j_dirty {
            self.save_journal_entry();
        }
    }

    pub fn clear_journal_entry(&mut self) {
        let date = if self.j_loaded_for.is_empty() { self.j_date.clone() } else { self.j_loaded_for.clone() };
        match self.db.delete_journal(&date) {
            Ok(()) => {
                self.journal = self.db.load_journal();
                self.j_note.clear();
                self.j_mood.clear();
                self.j_checklist = vec![false; demo::CHECKLIST.len()];
                self.j_loaded_for = date;
                self.j_saved_at_ms = 0;
                self.j_dirty = false;
                self.j_snapshot = self.journal_snapshot();
                self.journal_status.clear();
                self.toast("Journal entry cleared");
            }
            Err(e) => self.toast_error(format!("Could not clear entry: {e}")),
        }
    }

    // ---------- settings ----------

    pub fn apply_settings(&mut self) {
        let tz = self.tz_edit.clamp(-720, 840);
        let bal = self.balance_edit.max(1.0);
        let risk = self.risk_edit.clamp(0.1, 100.0);
        let mut ok = true;
        if let Err(e) = self.db.set_setting("tz_offset_mins", &tz.to_string()) {
            self.settings_status = format!("Failed: {e}");
            ok = false;
        }
        if let Err(e) = self
            .db
            .set_setting("risk_pct", &format!("{risk}"))
        {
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
            self.risk_pct = risk;
            self.risk_edit = risk;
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
                let _ = self.db.set_setting("onboarded", "1");
                let _ = self.db.set_setting("tz_offset_mins", &self.tz_offset_mins.to_string());
                let _ = self
                    .db
                    .set_setting("risk_pct", &format!("{:.1}", self.risk_pct));
                self.risk_edit = self.risk_pct;
            }
            Err(e) => {
                self.settings_status = format!("Reset failed: {e}");
                return;
            }
        }
        self.accounts = self.db.load_accounts();
        self.account_id = self.accounts.first().map(|a| a.id).unwrap_or(0);
        let _ = self.db.set_setting("active_account", &self.account_id.to_string());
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
        self.init_sync();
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
                    .inner_margin(egui::Margin { left: 14, right: 14, top: 16, bottom: 12 }),
            )
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // hairline along the right edge of the sidebar
                let r = ui.max_rect();
                ui.painter().line_segment(
                    [
                        egui::pos2(r.right() + 14.0, r.top() - 16.0),
                        egui::pos2(r.right() + 14.0, r.bottom() + 12.0),
                    ],
                    egui::Stroke::new(1.0, theme::with_alpha(theme::BORDER, 210)),
                );

                // brand: real icon + wordmark
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), Sense::hover());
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
                                .font(theme::font_bold(15.0))
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new("Local · Private")
                                .font(theme::font_regular(10.5))
                                .color(theme::FAINT),
                        );
                    });
                });

                ui.add_space(18.0);
                let mut go: Option<Page> = None;

                theme::eyebrow(ui, "Workspace");
                ui.add_space(6.0);
                let n_trades = self.trades.len().to_string();
                let n_journal = self.journal.len().to_string();
                if sidebar_nav(
                    ui,
                    theme::Icon::Dashboard,
                    "Dashboard",
                    self.page == Page::Dashboard,
                    None,
                    "Dashboard  ·  Ctrl+1",
                )
                .clicked()
                {
                    go = Some(Page::Dashboard);
                }
                if sidebar_nav(
                    ui,
                    theme::Icon::Trades,
                    "Trades",
                    self.page == Page::Trades,
                    Some((n_trades.as_str(), theme::FAINT)),
                    "Trades  ·  Ctrl+2",
                )
                .clicked()
                {
                    go = Some(Page::Trades);
                }
                if sidebar_nav(
                    ui,
                    theme::Icon::Journal,
                    "Journal",
                    self.page == Page::Journal,
                    Some((n_journal.as_str(), theme::FAINT)),
                    "Journal  ·  Ctrl+3",
                )
                .clicked()
                {
                    go = Some(Page::Journal);
                }

                ui.add_space(12.0);
                theme::eyebrow(ui, "Analysis");
                ui.add_space(6.0);
                if sidebar_nav(
                    ui,
                    theme::Icon::Reports,
                    "Reports",
                    self.page == Page::Reports,
                    None,
                    "Reports  ·  Ctrl+4",
                )
                .clicked()
                {
                    go = Some(Page::Reports);
                }

                ui.add_space(12.0);
                theme::eyebrow(ui, "Data");
                ui.add_space(6.0);
                let (live_lbl, live_col) = self.live_badge();
                // Dot only; the full state is in the tooltip and on the Accounts page.
                let sync_trailing = if live_lbl == "LOCAL" {
                    None
                } else {
                    Some(("", live_col))
                };
                let sync_tip = format!("Accounts & MT5 sync ({live_lbl})  ·  Ctrl+5");
                if sidebar_nav(
                    ui,
                    theme::Icon::Accounts,
                    "Accounts",
                    self.page == Page::Sync,
                    sync_trailing,
                    &sync_tip,
                )
                .clicked()
                {
                    go = Some(Page::Sync);
                }
                if sidebar_nav(
                    ui,
                    theme::Icon::Settings,
                    "Settings",
                    self.page == Page::Settings,
                    None,
                    "Settings  ·  Ctrl+6",
                )
                .clicked()
                {
                    go = Some(Page::Settings);
                }
                if let Some(p) = go {
                    self.page = p;
                }

                let mut card_rect: Option<egui::Rect> = None;
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    // version line
                    let (vr, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 16.0),
                        Sense::hover(),
                    );
                    ui.painter().text(
                        egui::pos2(vr.center().x, vr.center().y),
                        Align2::CENTER_CENTER,
                        format!("v{} · MIT", env!("CARGO_PKG_VERSION")),
                        theme::font_mono(9.5),
                        theme::FAINT,
                    );
                    ui.add_space(8.0);
                    let (rect, clicked) = self.account_card(ui);
                    card_rect = Some(rect);
                    if clicked {
                        self.account_menu_open = !self.account_menu_open;
                    }
                });
                if self.account_menu_open {
                    if let Some(rect) = card_rect {
                        self.account_switcher(ui, rect);
                    }
                }
            });
    }

    /// Painted, clickable account card at the bottom of the sidebar.
    /// avatar dot · name · demo badge · balance · tiny live status dot.
    fn account_card(&mut self, ui: &mut egui::Ui) -> (egui::Rect, bool) {
        let w = ui.available_width();
        let h = 68.0;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::click());
        let p = ui.painter_at(rect);
        let radius = CornerRadius::same(theme::R_CARD);
        let hover = theme::anim_bool(ui.ctx(), resp.id.with("acc-hov"), resp.hovered(), 0.12);
        let open = if self.account_menu_open { 1.0 } else { 0.0 };
        let hi = hover.max(open);
        let border = theme::blend(theme::BORDER, theme::BORDER_HI, hi);
        p.rect_filled(
            rect,
            radius,
            theme::blend(theme::SURFACE, theme::SURFACE_2, hi * 0.7),
        );
        p.rect_stroke(rect, radius, egui::Stroke::new(1.0, border), egui::StrokeKind::Inside);

        let x = rect.left() + 11.0;
        let acc = self.active_account().cloned();
        let chev_x = rect.right() - 13.0;

        // avatar dot with initials
        let av = egui::Rect::from_min_size(egui::pos2(x, rect.top() + 9.0), egui::vec2(26.0, 26.0));
        p.circle_filled(av.center(), 13.0, theme::ACCENT_DIM);
        let nm = acc
            .as_ref()
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "No account".into());
        let ini = theme::initials(&nm);
        p.text(
            av.center(),
            Align2::CENTER_CENTER,
            ini,
            theme::font_medium(9.8),
            theme::ACCENT_2,
        );

        // chevron
        let ch_col = theme::blend(theme::FAINT, theme::TEXT, hi);
        p.line_segment(
            [
                egui::pos2(chev_x - 3.5, rect.top() + 17.5),
                egui::pos2(chev_x, rect.top() + 21.0),
            ],
            egui::Stroke::new(1.5, ch_col),
        );
        p.line_segment(
            [
                egui::pos2(chev_x, rect.top() + 21.0),
                egui::pos2(chev_x + 3.5, rect.top() + 17.5),
            ],
            egui::Stroke::new(1.5, ch_col),
        );

        // name + subline (login · currency)
        let text_x = x + 34.0;
        let name_w = (chev_x - 20.0 - text_x).max(30.0);
        let name = theme::fit_text(&p, &nm, theme::font_medium(12.6), name_w);
        p.text(
            egui::pos2(text_x, rect.top() + 16.5),
            Align2::LEFT_CENTER,
            name,
            theme::font_medium(12.6),
            if acc.is_some() { theme::TEXT } else { theme::MUTED },
        );
        let sub = match &acc {
            Some(a) if !a.login.is_empty() => format!("{} · {}", a.login, a.currency),
            Some(a) => format!("{} · local", a.currency),
            None => "Click to add one".into(),
        };
        let sub = theme::fit_text(&p, &sub, theme::font_mono(9.2), name_w);
        p.text(
            egui::pos2(text_x, rect.top() + 29.0),
            Align2::LEFT_CENTER,
            sub,
            theme::font_mono(9.2),
            theme::FAINT,
        );

        if let Some(a) = &acc {
            // tiny live status dot (tooltip on the card explains it)
            let (_, dot_col) = self.live_badge();
            let breathing = self.is_linked()
                && matches!(
                    self.live_state,
                    LiveState::Live | LiveState::Connecting | LiveState::Reconnecting
                );
            let k = theme::pulse(ui.ctx(), breathing);
            p.circle_filled(
                egui::pos2(chev_x - 14.0, rect.top() + 17.5),
                3.0,
                theme::with_alpha(dot_col, (255.0 * k) as u8),
            );

            // balance, right aligned on the second row
            let total_pnl: f64 = self.trades.iter().map(|t| t.pnl).sum();
            let balance = self.initial_balance + total_pnl;
            p.text(
                egui::pos2(rect.right() - 11.0, rect.top() + 51.0),
                Align2::RIGHT_CENTER,
                theme::money(balance, &self.currency),
                theme::font_mono(13.2),
                theme::TEXT,
            );
            // DEMO badge left on the second row
            if a.is_demo {
                let g = p.layout_no_wrap("DEMO".to_string(), theme::font_medium(8.6), theme::ACCENT_2);
                let bw = g.size().x + 12.0;
                let br = egui::Rect::from_min_size(
                    egui::pos2(x, rect.top() + 42.0),
                    egui::vec2(bw, 18.0),
                );
                p.rect_filled(br, CornerRadius::same(theme::R_PILL), theme::with_alpha(theme::ACCENT, 26));
                p.galley(
                    egui::pos2(br.left() + 6.0, br.center().y - g.size().y / 2.0),
                    g,
                    theme::ACCENT_2,
                );
            }
        } else {
            p.text(
                egui::pos2(x, rect.top() + 51.0),
                Align2::LEFT_CENTER,
                "Click to get started",
                theme::font_regular(11.0),
                theme::FAINT,
            );
        }
        let tip = match &acc {
            Some(a) => format!(
                "{} · {}\nClick to switch accounts",
                if a.is_demo { "Demo account" } else { "Account" },
                self.live_status_text()
            ),
            None => "Add your first account".into(),
        };
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
        (rect, resp.clicked())
    }

    /// Floating account switcher anchored above the sidebar account card.
    fn account_switcher(&mut self, ui: &mut egui::Ui, anchor: egui::Rect) {
        let ctx = ui.ctx().clone();
        let active = self.account_id;
        let accounts = self.accounts.clone();
        let row_h = 46.0;
        let add_h = 38.0;
        let pad = 8.0;
        let h = pad * 2.0 + 26.0 + accounts.len() as f32 * (row_h + 4.0) + add_h;
        let w = anchor.width().max(186.0);
        let screen = ctx.content_rect();
        let x = anchor.left().clamp(8.0, (screen.right() - 8.0 - w).max(8.0));
        let y = (anchor.top() - h - 8.0)
            .clamp(8.0, (screen.bottom() - 8.0 - h).max(8.0));
        let mut close = false;
        let mut action: Option<i64> = None;
        let area = egui::Area::new(egui::Id::unique("account_switcher"))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .fixed_pos(egui::pos2(x, y));
        let resp = area.show(&ctx, |ui| {
            egui::Frame::new()
                .fill(theme::SURFACE_2)
                .stroke(egui::Stroke::new(1.0, theme::BORDER_HI))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(pad as i8))
                .show(ui, |ui| {
                    ui.set_width(w - pad * 2.0);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    theme::eyebrow(ui, "Switch account");
                    ui.add_space(2.0);
                    for a in &accounts {
                        let selected = a.id == active;
                        let (rect, r) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), row_h),
                            Sense::click(),
                        );
                        let p = ui.painter_at(rect);
                        let rr = CornerRadius::same(6);
                        if selected {
                            p.rect_filled(rect, rr, theme::SURFACE_3);
                        } else if r.hovered() {
                            p.rect_filled(rect, rr, theme::SURFACE_3);
                        }
                        p.circle_filled(
                            egui::pos2(rect.left() + 13.0, rect.center().y),
                            3.5,
                            if selected { theme::ACCENT } else { theme::FAINT },
                        );
                        let name_w = rect.width() - 32.0 - if selected { 54.0 } else { 4.0 };
                        let name = theme::fit_text(&p, &a.name, theme::font_medium(12.5), name_w);
                        p.text(
                            egui::pos2(rect.left() + 26.0, rect.center().y - 7.5),
                            Align2::LEFT_CENTER,
                            name,
                            theme::font_medium(12.5),
                            theme::TEXT,
                        );
                        let sub = if !a.login.is_empty() {
                            format!("{} · {}", a.login, a.currency)
                        } else if !a.broker.is_empty() {
                            format!("{} · {}", a.broker, a.currency)
                        } else {
                            a.currency.clone()
                        };
                        let sub = theme::fit_text(&p, &sub, theme::font_mono(9.6), rect.width() - 82.0);
                        p.text(
                            egui::pos2(rect.left() + 26.0, rect.center().y + 8.0),
                            Align2::LEFT_CENTER,
                            sub,
                            theme::font_mono(9.6),
                            theme::FAINT,
                        );
                        if selected {
                            p.text(
                                egui::pos2(rect.right() - 11.0, rect.center().y),
                                Align2::RIGHT_CENTER,
                                "ACTIVE",
                                theme::font_medium(8.4),
                                theme::ACCENT,
                            );
                        }
                        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            action = Some(a.id);
                            close = true;
                        }
                    }
                    ui.add_space(2.0);
                    let (rect, r) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), add_h),
                        Sense::click(),
                    );
                    let p = ui.painter_at(rect);
                    if r.hovered() {
                        p.rect_filled(rect, CornerRadius::same(6), theme::SURFACE_3);
                    }
                    p.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "+  Add account",
                        theme::font_medium(11.8),
                        theme::ACCENT,
                    );
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        action = Some(-1);
                        close = true;
                    }
                });
        });
        if !close && ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                let inside = resp.response.rect.contains(pos) || anchor.contains(pos);
                if !inside {
                    close = true;
                }
            } else {
                close = true;
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if close {
            self.account_menu_open = false;
        }
        match action {
            Some(-1) => {
                self.open_add_account();
            }
            Some(id) if id != active => self.switch_account(id),
            _ => {}
        }
    }

    // ---------- window size memory ----------

    fn track_window(&mut self, ctx: &egui::Context) {
        if self.shot_path.is_some() || crate::qa::is_set("TRADERLOG_SIZE") {
            return;
        }
        let (rect, maximized, fullscreen) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.inner_rect, vp.maximized, vp.fullscreen)
        });
        if let Some(fs) = fullscreen {
            if fs != self.fullscreen {
                self.fullscreen = fs;
            }
        }
        if maximized.unwrap_or(false) || self.fullscreen {
            return;
        }
        let Some(r) = rect else { return };
        let w = r.width().round();
        let h = r.height().round();
        if w < 1080.0 || h < 680.0 {
            return;
        }
        if self.win_last.0 == 0.0 {
            self.win_last = (w, h);
            self.win_save_ms = metrics::now_ms();
            return;
        }
        if (w - self.win_last.0).abs() < 2.0 && (h - self.win_last.1).abs() < 2.0 {
            return;
        }
        let now = metrics::now_ms();
        if self.win_save_ms == 0 {
            self.win_save_ms = now;
            return;
        }
        if now - self.win_save_ms >= 1000 {
            let _ = self.db.set_setting("win_w", &format!("{w:.0}"));
            let _ = self.db.set_setting("win_h", &format!("{h:.0}"));
            self.win_last = (w, h);
            self.win_save_ms = now;
        } else {
            let wait = (1000 - (now - self.win_save_ms)).clamp(50, 1000) as u64;
            ctx.request_repaint_after(std::time::Duration::from_millis(wait));
        }
    }

    // ---------- central confirm modals ----------

    fn render_modals(&mut self, ctx: &egui::Context) {
        use theme::Confirm;
        if self.acc_form_open {
            views::account_modal::show(self, ctx);
        }
        if self.confirm_reset {
            let r = theme::confirm_modal(
                ctx,
                "confirm_reset",
                "Reset demo data?",
                "This replaces every account, trade and journal note in this database with a fresh demo account. This cannot be undone.",
                "Reset data",
                true,
            );
            match r {
                Confirm::Confirmed => {
                    self.confirm_reset = false;
                    self.reset_demo();
                    self.toast("Demo data reset");
                }
                Confirm::Cancelled => self.confirm_reset = false,
                Confirm::None => {}
            }
            return;
        }
        if let Some(id) = self.confirm_delete_account {
            let name = self
                .accounts
                .iter()
                .find(|a| a.id == id)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| "this account".into());
            let n = self
                .trades
                .iter()
                .filter(|t| t.account_id == id)
                .count();
            let body = format!(
                "Deletes {name} and its {n} trade{} from this device. This cannot be undone.",
                if n == 1 { "" } else { "s" }
            );
            let r = theme::confirm_modal(
                ctx,
                "confirm_delete_account",
                "Delete account?",
                &body,
                "Delete account",
                true,
            );
            match r {
                Confirm::Confirmed => {
                    self.confirm_delete_account = None;
                    self.delete_account(id);
                    self.toast("Account deleted");
                }
                Confirm::Cancelled => self.confirm_delete_account = None,
                Confirm::None => {}
            }
            return;
        }
        if let Some(id) = self.confirm_delete_trade {
            let label = self
                .trade_by_id(id)
                .map(|t| {
                    format!(
                        "{} {} · {}",
                        t.symbol,
                        match t.side {
                            Side::Long => "Long",
                            Side::Short => "Short",
                        },
                        theme::dt_short(t.close_time, self.tz_offset_mins)
                    )
                })
                .unwrap_or_else(|| "This trade".into());
            let body = format!(
                "{label} and its journal notes will be removed from your journal. This cannot be undone."
            );
            let r = theme::confirm_modal(
                ctx,
                "confirm_delete_trade",
                "Delete this trade?",
                &body,
                "Delete trade",
                true,
            );
            match r {
                Confirm::Confirmed => {
                    self.confirm_delete_trade = None;
                    self.delete_trade_confirmed(id);
                }
                Confirm::Cancelled => self.confirm_delete_trade = None,
                Confirm::None => {}
            }
            return;
        }
        if self.confirm_clear_journal {
            let date = self.j_loaded_for.clone();
            let body = format!(
                "Your reflection for {date} will be deleted. This cannot be undone."
            );
            let r = theme::confirm_modal(
                ctx,
                "confirm_clear_journal",
                "Clear this journal entry?",
                &body,
                "Clear entry",
                true,
            );
            match r {
                Confirm::Confirmed => {
                    self.confirm_clear_journal = false;
                    self.clear_journal_entry();
                }
                Confirm::Cancelled => self.confirm_clear_journal = false,
                Confirm::None => {}
            }
            return;
        }
        if self.confirm_disconnect {
            let name = self
                .active_account()
                .map(|a| a.name.clone())
                .unwrap_or_else(|| "this account".into());
            let body = format!(
                "Stops live MT5 sync for {name} and removes the saved password from your keyring. Imported trades stay in your journal."
            );
            let r = theme::confirm_modal(
                ctx,
                "confirm_disconnect",
                "Disconnect live sync?",
                &body,
                "Disconnect",
                true,
            );
            match r {
                Confirm::Confirmed => {
                    self.confirm_disconnect = false;
                    self.disconnect_live(&ctx);
                    self.toast("Live sync disconnected");
                }
                Confirm::Cancelled => self.confirm_disconnect = false,
                Confirm::None => {}
            }
        }
    }

    // ---------- toasts ----------

    fn render_toasts(&mut self, ctx: &egui::Context) {
        let now = metrics::now_ms();
        self.toasts.retain(|t| now - t.born_ms < 3200);
        if self.toasts.is_empty() {
            return;
        }
        let mut dismiss: Option<usize> = None;
        let toasts_snapshot: Vec<(String, ToastKind, i64)> = self
            .toasts
            .iter()
            .map(|t| (t.text.clone(), t.kind, t.born_ms))
            .collect();
        egui::Area::new(egui::Id::unique("toasts"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-20.0, -20.0))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for (i, (text, kind, born)) in toasts_snapshot.iter().enumerate().rev() {
                        let (icon_kind, col) = match kind {
                            ToastKind::Success => (theme::Icon::Check, theme::GREEN),
                            ToastKind::Error => (theme::Icon::Warning, theme::RED),
                            ToastKind::Info => (theme::Icon::Spark, theme::ACCENT),
                        };
                        let age = (now - *born) as f32;
                        let a_in = theme::ease_out((age / 160.0).clamp(0.0, 1.0));
                        let a_out = theme::ease_out(((3200.0 - age) / 220.0).clamp(0.0, 1.0));
                        let alpha = a_in.min(a_out);
                        let rise = (1.0 - a_in) * 6.0;
                        let resp = ui
                            .scope(|ui| {
                                ui.set_opacity(alpha);
                                ui.add_space(rise);
                                egui::Frame::new()
                                    .fill(theme::SURFACE_3)
                                    .stroke(egui::Stroke::new(1.0, theme::BORDER_HI))
                                    .corner_radius(CornerRadius::same(theme::R_CARD))
                                    .inner_margin(egui::Margin::symmetric(12, 10))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 8.0;
                                            let (r, _) = ui.allocate_exact_size(
                                                egui::vec2(16.0, 16.0),
                                                Sense::hover(),
                                            );
                                            theme::icon(
                                                &ui.painter_at(r),
                                                r.center(),
                                                icon_kind,
                                                col,
                                            );
                                            ui.label(
                                                RichText::new(text)
                                                    .font(theme::font_regular(12.5))
                                                    .color(theme::TEXT),
                                            );
                                        });
                                    })
                                    .response
                            })
                            .inner;
                        if resp.interact(Sense::click()).clicked() {
                            dismiss = Some(i);
                        }
                    }
                });
            });
        if let Some(i) = dismiss {
            if i < self.toasts.len() {
                self.toasts.remove(i);
            }
        }
        if !self.toasts.is_empty() {
            let oldest = self.toasts.iter().map(|t| t.born_ms).min().unwrap_or(now);
            let left = (oldest + 3200 - now).clamp(16, 400) as u64;
            ctx.request_repaint_after(std::time::Duration::from_millis(left));
        }
    }

    pub fn switch_account(&mut self, id: i64) {
        if let Some(a) = self.accounts.iter().find(|a| a.id == id).cloned() {
            if self.j_dirty {
                self.save_journal_entry();
            }
            self.account_id = a.id;
            let _ = self.db.set_setting("active_account", &a.id.to_string());
            self.initial_balance = a.initial_balance;
            self.currency = theme::currency_symbol(&a.currency);
            self.balance_edit = a.initial_balance;
            self.selected_trade = None;
            self.t_symbol = None;
            self.t_setup = None;
            self.reload();
            self.load_journal_buffers();
            self.refresh_folder_stats();
            self.conn_show_form = false;
            self.conn_error.clear();
            self.conn_err_field = 0;
            self.conn_pending = false;
            self.conn_focus_pending = false;
            self.live_restart_pending = true;
        }
    }

    /// Move the Trades selection by `delta` rows (J/K and arrow keys) and queue auto-scroll.
    pub fn nav_trade(&mut self, delta: i32) {
        let rows: Vec<usize> = self.trade_rows().to_vec();
        if rows.is_empty() {
            return;
        }
        let cur = self
            .selected_trade
            .and_then(|id| rows.iter().position(|&i| self.trades[i].id == id));
        let next = match cur {
            Some(i) => (i as i32 + delta).clamp(0, rows.len() as i32 - 1) as usize,
            None => {
                if delta > 0 {
                    0
                } else {
                    rows.len() - 1
                }
            }
        };
        let id = self.trades[rows[next]].id;
        self.select_trade(id);
        self.t_reveal = Some(next);
    }

    /// Click on a Trades column header: same column flips direction, new column sorts.
    pub fn toggle_trade_sort(&mut self, col: TradeSort) {
        if self.t_sort == col {
            self.t_sort_desc = !self.t_sort_desc;
        } else {
            self.t_sort = col;
            self.t_sort_desc = !matches!(col, TradeSort::Symbol);
        }
        self.t_reveal = None;
        self.invalidate_trades();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // Never lose a journal edit that is still inside the autosave debounce window.
        if self.j_dirty {
            self.save_journal_entry();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.track_window(&ctx);
        if self.dirty {
            self.dirty = false;
            self.recompute();
        }
        if self.live_restart_pending {
            self.live_restart_pending = false;
            self.restart_live(&ctx);
        }
        self.drain_live(&ctx);
        // QA hook: cancel a pending connect after N ms (screenshot of the cancel state).
        if let Some(ms) = crate::qa::var("TRADERLOG_CONN_CANCEL_MS") {
            if self.conn_pending {
                let ms = ms.trim().parse::<u64>().unwrap_or(600);
                let start = *self
                    .shot_cancel_start
                    .get_or_insert_with(std::time::Instant::now);
                if start.elapsed() >= std::time::Duration::from_millis(ms) {
                    self.shot_cancel_start = None;
                    if self.acc_form_open {
                        self.cancel_account_form();
                    } else {
                        self.cancel_connect_form();
                    }
                }
            } else {
                self.shot_cancel_start = None;
            }
        }
        self.sync_tick(&ctx);
        self.journal_tick(&ctx);

        let modal_open = self.onboard_open
            || self.acc_form_open
            || self.confirm_reset
            || self.confirm_delete_account.is_some()
            || self.confirm_delete_trade.is_some()
            || self.confirm_clear_journal
            || self.confirm_disconnect;

        // F11 toggles fullscreen anywhere.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F11)) {
            let on = !self.fullscreen;
            self.set_fullscreen(&ctx, on);
        }

        // Ctrl/Cmd+Enter saves the journal from anywhere on the Journal page.
        if !modal_open
            && self.page == Page::Journal
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter))
        {
            self.flush_journal();
            self.toast("Journal saved");
        }

        // Track page changes for the entrance fade+rise.
        if self.page != self.page_anim_prev {
            self.page_anim_prev = self.page;
            self.page_anim_start = Some(ctx.input(|i| i.time));
        }

        // J/K and Up/Down step through the visible trade list.
        if !modal_open
            && self.page == Page::Trades
            && !ctx.egui_wants_keyboard_input()
        {
            let down = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::J))
                || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
            let up = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::K))
                || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
            if down {
                self.nav_trade(1);
            } else if up {
                self.nav_trade(-1);
            }
        }

        // Ctrl/Cmd+1..6 switches pages (also works while typing in a field).
        if !modal_open {
            let keys = [
                (egui::Key::Num1, Page::Dashboard),
                (egui::Key::Num2, Page::Trades),
                (egui::Key::Num3, Page::Journal),
                (egui::Key::Num4, Page::Reports),
                (egui::Key::Num5, Page::Sync),
                (egui::Key::Num6, Page::Settings),
            ];
            for (key, page) in keys {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
                    self.page = page;
                }
            }
        }

        if self.onboard_open {
            // Onboarding: Esc = Skip; Enter = Next only when no text field has focus
            // (so Enter in login/password/server fields never submits early).
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.skip_onboarding();
            } else if self.onboard_step != 1
                && !ctx.egui_wants_keyboard_input()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            {
                self.onboard_continue(&ctx);
            }
        } else if !modal_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            // Esc: exit fullscreen first, otherwise close the trade detail when no modal is open.
            if self.fullscreen {
                self.set_fullscreen(&ctx, false);
            } else if !ctx.egui_wants_keyboard_input() && self.page == Page::Trades {
                self.selected_trade = None;
            }
        }
        // Confirm modals handle Esc inside theme::confirm_modal.

        // "/" jumps to Trades and focuses the search field.
        if !modal_open
            && !ctx.egui_wants_keyboard_input()
            && ctx.input(|i| i.key_pressed(egui::Key::Slash))
        {
            self.page = Page::Trades;
            self.focus_search = true;
        }

        self.sidebar(ui);
        let (page_alpha, page_rise) = if let Some(start) = self.page_anim_start {
            let now = ctx.input(|i| i.time);
            let t = ((now - start) / 0.18) as f32;
            if theme::reduce_motion() || t >= 1.0 {
                self.page_anim_start = None;
                (1.0, 0.0)
            } else {
                ctx.request_repaint();
                let e = theme::ease_out(t);
                (e, (1.0 - e) * 8.0)
            }
        } else {
            (1.0, 0.0)
        };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(24, 20)),
            )
            .show(ui, |ui| {
                ui.add_space(page_rise);
                ui.set_opacity(page_alpha);
                match self.page {
                    Page::Dashboard => views::dashboard::show(self, ui),
                    Page::Trades => views::trades::show(self, ui),
                    Page::Journal => views::journal::show(self, ui),
                    Page::Reports => views::reports::show(self, ui),
                    Page::Sync => views::sync::show(self, ui),
                    Page::Settings => views::settings::show(self, ui),
                }
            });

        if self.onboard_open {
            views::onboarding::show(self, &ctx);
        } else {
            self.render_modals(&ctx);
        }
        self.render_toasts(&ctx);

        // QA hook: render a few frames, grab the framebuffer, save as PPM, then exit.
        if let Some(path) = self.shot_path.clone() {
            if !self.live_got_snapshot && crate::qa::is_set("TRADERLOG_WAIT_LIVE") {
                let start = *self
                    .shot_live_start
                    .get_or_insert_with(std::time::Instant::now);
                if start.elapsed() < std::time::Duration::from_secs(28) {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
            }
            if let Some(want) = crate::qa::var("TRADERLOG_WAIT_LIVE_STATE") {
                let ready = match want.trim().to_ascii_lowercase().as_str() {
                    "live" => self.live_got_snapshot,
                    "auth" => self.live_state == LiveState::AuthFailed,
                    "reconnecting" => self.live_state == LiveState::Reconnecting,
                    "needs_password" => self.live_state == LiveState::NeedsPassword,
                    "cancelled" => self.live_detail == "Connection cancelled",
                    "failed" => {
                        !self.conn_pending
                            && matches!(
                                self.live_state,
                                LiveState::AuthFailed
                                    | LiveState::Reconnecting
                                    | LiveState::Offline
                                    | LiveState::NeedsPassword
                            )
                    }
                    _ => true,
                };
                if !ready {
                    let start = *self
                        .shot_live_start
                        .get_or_insert_with(std::time::Instant::now);
                    if start.elapsed() < std::time::Duration::from_secs(35) {
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                        return;
                    }
                }
            }
            self.shot_frames += 1;
            let started = *self
                .shot_started
                .get_or_insert_with(std::time::Instant::now);
            // Let egui finish its modal/area fade-in and toast entrance before capturing.
            let settled = self.shot_frames >= 10
                && started.elapsed() >= std::time::Duration::from_millis(420);
            if settled && !self.shot_requested {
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
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(16));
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

fn sidebar_nav(
    ui: &mut egui::Ui,
    icon_kind: theme::Icon,
    label: &str,
    selected: bool,
    trailing: Option<(&str, egui::Color32)>,
    tip: &str,
) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), Sense::click());
    let hover = theme::anim_bool(ui.ctx(), resp.id.with("nav-hov"), resp.hovered(), 0.12);
    let sel = theme::anim_bool(ui.ctx(), resp.id.with("nav-sel"), selected, 0.16);
    let p = ui.painter_at(rect);
    let r = CornerRadius::same(theme::R_CTRL);
    let base = theme::blend(theme::SIDEBAR, theme::SURFACE, hover * 0.85);
    let fill = theme::blend(base, theme::SURFACE, sel);
    if sel > 0.01 || hover > 0.01 {
        p.rect_filled(rect, r, fill);
    }
    if sel > 0.01 {
        p.rect_stroke(
            rect,
            r,
            egui::Stroke::new(1.0, theme::with_alpha(theme::BORDER, (sel * 255.0) as u8)),
            egui::StrokeKind::Inside,
        );
        // 3px accent bar on the left edge, fading in with the selection.
        let bar = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.top() + 8.0),
            egui::vec2(3.0, rect.height() - 16.0),
        );
        p.rect_filled(
            bar,
            CornerRadius::same(2),
            theme::with_alpha(theme::ACCENT, (sel * 255.0) as u8),
        );
    }
    let icon_col = theme::blend(
        theme::blend(theme::FAINT, theme::TEXT, hover * 0.8),
        theme::ACCENT,
        sel,
    );
    let text_col = theme::blend(theme::blend(theme::MUTED, theme::TEXT, hover), theme::TEXT, sel);
    theme::icon(&p, egui::pos2(rect.left() + 22.0, rect.center().y), icon_kind, icon_col);
    p.text(
        egui::pos2(rect.left() + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::font_medium(12.8),
        text_col,
    );
    if let Some((t, col)) = trailing {
        let c = theme::blend(theme::blend(col, theme::FAINT, 0.35), col, sel);
        if t.is_empty() {
            let live_dot = col == theme::GREEN || col == theme::YELLOW || col == theme::ACCENT;
            let k = theme::pulse(ui.ctx(), live_dot);
            p.circle_filled(
                egui::pos2(rect.right() - 14.0, rect.center().y),
                3.0,
                theme::with_alpha(c, (255.0 * k) as u8),
            );
        } else {
            let clipped = theme::fit_text(&p, t, theme::font_mono(9.6), 70.0);
            p.text(
                egui::pos2(rect.right() - 10.0, rect.center().y),
                Align2::RIGHT_CENTER,
                clipped,
                theme::font_mono(9.6),
                c,
            );
        }
    }
    if resp.has_focus() {
        p.rect_stroke(
            rect.expand(1.5),
            r,
            egui::Stroke::new(2.0, theme::with_alpha(theme::ACCENT, 118)),
            egui::StrokeKind::Outside,
        );
    }
    ui.add_space(2.0);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip)
}
