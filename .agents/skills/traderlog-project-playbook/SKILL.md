---
name: traderlog-project-playbook
description: TraderLog project playbook — repo layout, how each module works, exact build/test commands, metric conventions, UI/theme contracts, DB schema and where to add MT5 sync or new features. Load before changing any code in ~/Development/traderlog.
---

# TraderLog project playbook

Local-first trading journal, pure Rust single binary, native egui window, SQLite storage.
Repo: `~/Development/traderlog` (single crate `traderlog`).

## Commands

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cd ~/Development/traderlog
cargo test                 # unit tests: metrics, ingest, db, demo, mt5 parsers
cargo check
cargo build --release      # target/release/traderlog
./run.sh                   # cargo run --release
TRADERLOG_DB=/tmp/opencode/x.db ./target/release/traderlog   # isolated smoke test
```

Windows cross-build: `cargo build --release --target x86_64-pc-windows-gnu` (needs mingw linker;
see `~/Tools/scripts/setup-rust.sh` step 5). Do not push; no remote/commit policy changes without
Ulfat's OK.

## Module map

| File | Responsibility |
| :--- | :--- |
| `src/model.rs` | Plain types: `Side`, `ResultKind`, `Trade` (incl. `source` tag), `Account` (incl. `login`, `server`), `SyncEvent`, `SyncFile`, `JournalEntry`, `Filter`, `Period` (`Today`/`Week`/`Month`/`Quarter`/`Year`/`All`; `Period::ALL` = `[Week, Month, Quarter, Year, All]`, labels `1W/1M/3M/1Y/All`, `title()`, `days()`), `Summary`, `DayPnl`, `EquityPoint`, `CalendarDay`, `BreakdownRow`, `HistBucket`, `Dim`. All `Serialize/Deserialize`; UI-only structs use `#[serde(skip)]`/`Default`. |
| `src/metrics.rs` | Pure functions: `compute`, `equity_curve`, `daily_pnl`, `breakdown`, `r_histogram`, `session_for_utc_hour`, `duration_bucket`, `Dim::key`, `local_dt/local_date_str/local_hour/local_weekday`, `day_start_local_ms`, `Period::from_ms`, `r_multiple`, `now_ms`, `round_to`, `WEEKDAYS`. No I/O. |
| `src/insights.rs` | Pure insight engine: `compute(&[Trade], tz_offset_mins) -> Vec<Insight>`; `Insight`, `InsightKind`, `InsightTone`, `InsightBody`; thresholds `MIN_GROUP_TRADES=3`, `AFTER_LOSS_WINDOW_MINS=30`, `HOLD_RATIO=1.3`; deterministic order (weekday, session, setup, after-loss, hold-losers). No I/O. |
| `src/db.rs` | SQLite schema (`SCHEMA` + `MIGRATE_V1_V2`, `user_version = 2`), `data_dir()`, `default_db_path()`, `Db` wrapper: account CRUD (`insert/update/delete_account`, `account_trade_counts`), deal store (`insert_deals` prepared stmt in one tx + HashSet key dedupe, `load_deals`, `max_deal_time_ms`), `account_closed_pnl` (SQL SUM over closed trades), trades load/upsert, `trade_id_for_position`, `delete_trade`, `save_meta`, journal (`delete_journal`), settings kv (+ `peek_setting(path, key)` read-only lookup for window restore), sync log/file tables, `wipe_all`. Honors `TRADERLOG_DB`. Schema unchanged (no new columns/tables). |
| `src/ingest.rs` | MT5 `Deal` struct, `pip_size`, `build_trades(&[Deal], account_id)` (in/out, partial closes, inout reversal), `trades_csv(&[Trade])` RFC4180 export. |
| `src/mt5.rs` | Pure local sync layer: `SourceFormat`, `ParsedImport`, `decode_text` (UTF-8/UTF-16/BOM), delimiter detection + quote-aware CSV, `parse_content`/`parse_file` for MT5 HTML statements, deals CSV, EA spool CSV (`time_utc`, never shifted), generic positions CSV (MT4/MT5), TraderLog CSV round-trip, JSONL/JSON spools; FIFO pairing when no position id; `apply_import(&Db, account_id, &parsed)`; folder helpers `scan_sync_dir` (root + one subfolder level, so pointing at `Common/Files` finds `TraderLog/deals_<login>.csv`), `file_fingerprint`, `detect_mt5_dirs` (Wine/Bottles prefixes → `Common/Files`), `recent_import_files`, `default_sync_dir_for`, `EA_SOURCE = include_str!("../assets/mq5/TraderLogSync.mq5")`. No SQL, no network. |
| `src/demo.rs` | Deterministic `generate_demo(now_ms, tz_offset_mins) -> (Account, Vec<Trade>, Vec<JournalEntry>)`, xorshift `Rng`, constants `SETUPS/EMOTIONS/TAGS/MOODS/CHECKLIST`, `INITIAL_BALANCE = 10_000`, `RISK_PER_TRADE = 100`. Position ids `demo-NNNN`. |
| `src/theme.rs` | "Graphite" design system: tokens `BG #0D0E11`, `SIDEBAR #101114`, `SURFACE #15171B`, `SURFACE_2 #1B1E23`, `SURFACE_3 #23272E`, `FIELD #0F1114`, `BORDER #24282F`, `BORDER_HI #363C46`, `TEXT #E8EAEE`, `MUTED #989FAA`, `FAINT #7A818C`, `ACCENT #5C8DF0`, `ACCENT_SOLID #2F63C9`, `ACCENT_DIM #1C2842`, `ACCENT_2 #74A0F5`, `GREEN #3EBB8A`, `RED #E26464`, `YELLOW #D6A452`, `PURPLE #968AD6`; radii `R_CARD=10`/`R_CTRL=6`/`R_PILL=99`, `PAD=16`; type scale 11/12/13/15/20/28-32 via `font_regular/medium/bold/mono`; spacing `SP4..SP32` (4/8/12/16/24/32). `setup(ctx)` visuals, `set_reduce_motion`/`anim_bool` (120-180ms ease-out, snaps when reduce-motion on), `Icon` enum + `icon()` 16px stroke icons. Flat frames `card_frame`/`card_col`/`card_col_h`, `modal` (65% scrim, radius 12) + `confirm_modal(id,title,body,confirm_label,danger) -> Confirm{Confirmed,Cancelled,None}` (Esc cancels), `page_header(ui, eyebrow, title, subtitle, right)` (eyebrow 11 uppercase + 20px title + one-line helper + right actions, max ONE primary), `eyebrow`, `section_title`, `hline`, buttons (`primary_button`/`primary_button_full`/`primary_button_sized`, `soft_button*`, `danger_button*`, `ghost_button`, `icon_button`, `chevron_button`, `close_button`, `kbd`), `chip`, `segmented`, `text_field`, `text_area`, `password_field`/`password_field_toggle`, `checkbox`, `star_rating`, `select_row`, `field_label`, `helper_text`, `empty_state`, `stat_line`, `badge`, `status_pill`, `pill`/`pill_at`, formatting helpers (`thousands`, `money_signed`, `money`, `money_short`, `money_axis`, `pct`, `r_mult`, `price`, `price2`, `volume`, `duration`, `dt_short`, `dt_long`, `rel_time`, `tz_label`, `initials`, `currency_symbol`, `pnl_color`, `side_color`, `with_alpha`, `blend`, `fit_size`/`fit_text`). No glow, no drop shadows, no gradients; one accent; green/red only for P&L/win-loss/direction/status. |
| `src/charts.rs` | Hand-painted flat charts: `equity_curve` (2px line, subtle area fade, crosshair tooltip), `calendar_grid` (heat cells, today ring), `breakdown_bars`, `r_histogram`, `daily_pnl_bars`. No halo/glow strokes. |
| `src/mt5_live.rs` | Pure-Rust live MT5 WebTerminal client: AES-256-CBC zero-IV frame codec, login/account/history payload parsers, `LiveSession` (HELLO/login/account/history/ping/logout; read-only cmds 0/28/3/5). Bounded connect: `CONNECT_DEADLINE` = 25 s, `resolve_server_until(server, deadline)` (known servers instant; unknown probes capped 6 s/probe within deadline), `LiveSession::open_until(endpoint, stop, deadline)` (DNS on helper thread, `TcpStream::connect_timeout` 8 s/addr, `native-tls` handshake ≤10 s, then `tungstenite::client` over `MaybeTlsStream::NativeTls`), `login_until/account_info_until/history_until(…, deadline)`; plain `open/login/account_info/history/resolve_server` wrap the 25 s deadline for tests. `search_servers` uses `OnceLock<Vec<ServerEntry>>` (pre-lowercased names, ranking prefix 0 / broker 1 / contains 2). Keyring helpers `keyring_set/get/lookup/remove/delete` (service `traderlog-mt5`, user `login@server`). Tests incl. ignored live tests. |
| `src/live_worker.rs` | Background live-sync thread: `LiveWorker::spawn(server, login, password: Option<String>, history_from: Option<u32>, egui::Context, refresh_secs) -> Result<Self, String>` (password `None` → worker reads keyring on its own helper thread with 8 s cap). `LiveState::{Offline, Connecting, Live, Reconnecting, AuthFailed, NeedsPassword}`, `LiveStage::{FindingServer, OpeningConnection, SigningIn, LoadingAccount, LoadingHistory}` (labels end in `…`), `LiveMsg::{State{state, detail}, Stage, Syncing, Snapshot}`, `LiveCmd::{SyncNow, Stop}`. One bounded attempt (25 s deadline) sends stages; auth/server-not-found → `AuthFailed` and parks on `cmd_rx.recv()` until SyncNow/Stop (no timers, no repeat toasts); network errors → `Reconnecting` with retry backoff 1→2→…→30 s; first fetch full `(0,0)`, later fetches/reconnects ask from `highwater - 24h` (`history_range`/`advance_history`, highwater = max `LiveDeal.time_sec`), ping every 25 s, refresh 60 s (`Syncing` → `Snapshot`). `run` returns bool (expected exit: stop or NeedsPassword); spawn wrapper `catch_unwind` + unexpected-exit guard sends `State{Offline, "Sync stopped unexpectedly — try again"}` unless stopped. Wakes egui via `ctx.request_repaint()` only on messages. QA hooks: `TRADERLOG_QA_WORKER_FAIL=spawn|panic|exit`. |
| `src/app.rs` | `Page` enum (Dashboard/Trades/Journal/Reports/Sync(=Accounts)/Settings), `ToastKind`/`Toast`, `OnboardChoice`. `App` state: filters (`t_search/symbol/side/result/setup/t_period`) + cached `trade_rows(&mut self) -> &[usize]` / `invalidate_trades()`, buffers, accounts, trades, summary, equity, calendar, journal (`j_date`, `j_loaded_for`, `j_note/j_mood/j_checklist`, `j_dirty`, `j_saved_at_ms`; autosave 800 ms via `journal_tick(ctx)`, `flush_journal()`, `save_journal_entry()`, `clear_journal_entry()`), onboarding (`onboard_open/step/choice/error`, `onboard_currency/tz/balance/risk`, `open_onboarding`, `skip_onboarding`, `finish_onboarding`, `onboard_back`, `onboard_skip_connect`, `onboard_continue`, `onboard_apply_setup`, `seed_demo_data`), toasts (`toast`/`toast_info`/`toast_error`, `render_toasts`), central confirm flags (`confirm_reset`, `confirm_delete_account`, `confirm_delete_trade`, `confirm_clear_journal`, `confirm_disconnect`; rendered by `render_modals(ctx)` with `theme::confirm_modal`; views only set flags), live worker state + connect form (`conn_*`, `conn_show_pw`), account-manager form. `App::new` (no auto demo-seed; fresh DB opens onboarding; loads `risk_pct`, `onboarded`, `reduce_motion`), `track_window(ctx)` (saves `win_w`/`win_h` when unmaximized, debounced 1 s, skipped under `TRADERLOG_SIZE`/`TRADERLOG_SHOT`), shortcut handling (F11, Ctrl+1..6, Ctrl+Enter, `/`, Esc) via `consume_key`, `journal_tick`, `render_toasts`, `render_modals`, `init_sync`, `import_file`/`sync_tick`/`poll_folder`/`save_ea_file`/`copy_ea_source`, live helpers (`restart_live` (worker spawn; pw from `live_passwords` or worker keyring; `history_from` from `db.max_deal_time_ms`; spawn failure → toast + unlock pending form), `drain_live` (drains worker msgs + `keyring_rx` toasts; `Stage`→`live_stage`; `Syncing`→`live_syncing`; `NeedsPassword`→inline form / `open_password_prompt`; `AuthFailed`→field 3 error + focus, toast once on transition; `Reconnecting`/`Offline`→unlock `conn_pending`, field 0, inline error + toast; `Snapshot`→`apply_live_snapshot`), `apply_live_snapshot` (increments `live_got_snapshot`; `apply_import`; net P&L via `db.account_closed_pnl` only when `live_initial_set:<id>` missing; `reload()` only when trades changed else `recompute()` on metadata change), `spawn_keyring_task` (background set/remove, errors → toast via `keyring_tx`/`keyring_rx`), `connect_live`, `cancel_connect_form` (clears form + pending; drops worker with `!live_got_snapshot` → Offline "Connection cancelled"), `disconnect_live(ctx)`, `sync_now_live(ctx)` (NeedsPassword→prompt; no worker/Offline→`restart_live` or form; else `request_sync`, AuthFailed→Connecting + `FindingServer` + `live_syncing`), `active_account`, `is_linked`, `live_badge` (Live+syncing SYNCING/ACCENT else LIVE/GREEN; Connecting|Reconnecting CONNECTING/YELLOW; AuthFailed AUTH FAILED/RED; NeedsPassword PASSWORD/YELLOW; Offline OFFLINE/FAINT), `live_status_text` (stage labels, detail for Offline), account CRUD helpers, sidebar (groups WORKSPACE/ANALYSIS/DATA, icons, count/status badges, active SURFACE pill + 3px ACCENT bar) + compact account card + flat switcher, page routing. |
| `src/views/dashboard.rs` | Hero (net P&L, return %, equity curve, period segmented 1W/1M/3M/1Y/All), KPI tiles, calendar heatmap + breakdowns, performance/daily P&L, recent trades, today's journal prompt, empty states; shared `page_header(app, ui, eyebrow, title)` + `period_bar` used by Reports. Chart points cached. |
| `src/views/trades.rs` | Responsive filter toolbar (wide >= 780px: single row search + 5 selects + reset when active; narrow: search + period + `Filters · n` popover + active chips), cached rows from `app.trade_rows()` (call `app.invalidate_trades()` after mutating any `t_*` filter), clickable sortable headers (`App::t_sort`/`t_sort_desc`, `toggle_trade_sort`), J/K / Up/Down nav (`App::nav_trade` + `t_reveal` auto-scroll), virtualized table, detail panel (facts, setup/emotion/rating/tags/note save, delete via `app.confirm_delete_trade = Some(id)` flag). |
| `src/views/journal.rs` | Two-pane day list + editor: date heading, autosave status (`Saved Ns ago` via `j_dirty`/`j_saved_at_ms`), template chips, mood, checklist, notes; "Save now" + `Ctrl+Enter`, "Clear entry" sets `app.confirm_clear_journal = true`. No title field (DB schema has none). |
| `src/views/reports.rs` | Header with period + Export CSV (secondary, calls `app.export_csv()`), summary strip, section tabs (Overview / Breakdowns / Risk / Insights), breakdown tables (8 dimensions), R histogram, risk & streak stats, insight cards from `app.insights` (2-col >= 600 inner width, 112-high cards, tone pill EDGE/LEAK/PATTERN, empty state); uses `dashboard::page_header`. |
| `src/views/sync.rs` | Accounts hub (sidebar label "Accounts"): header "Add account" opens the shared account modal; empty state, linked live card (balance, status pill via `app.live_badge()`, last sync, Sync now / Change password / Disconnect setting `app.confirm_disconnect`), unlinked "Live MT5 sync is off" card, "All accounts" list (Switch/Edit/Delete) when 2+ accounts, inline update form when `conn_show_form`, collapsible "Advanced · manual import & folder sync" (folder, import, EA, activity cards). |
| `src/views/connect.rs` | Shared MT5 connect form: server live-search dropdown (`mt5_live::search_servers`) with keyboard nav (`conn_sugg_idx`, Up/Down/Enter), account number, password show/hide (`conn_show_pw`), optional name, remember checkbox, per-field errors (`conn_err_field` 1 server / 2 login / 3 password, red borders, `conn_focus_pending`), "updates existing account" hint, Enter submits, `primary_button_loading` while `conn_pending`, Connect/Cancel (Cancel → `app.cancel_connect_form()`), `live_progress` line under the buttons while pending; returns `ConnectOutcome{submitted, cancelled}`. `live_progress` shows dot + status + (Reconnecting) `live_detail` under it. `connect_live(ctx, keep_open)` keeps the form/modal open until the live snapshot arrives. Used by the account modal (step 1), inline Accounts card and onboarding step 1. |
| `src/views/account_modal.rs` | Shared add/edit account modal (`App::acc_form_open`, `add_modal_step` 0 choose / 1 connect / 2 manual): step 0 two choice cards, step 1 `connect::connect_form` (Cancel/Back/close/Esc/backdrop all cancel; while `conn_pending` close/X/Cancel/Back stay enabled and call `cancel_connect_form`/`cancel_account_form`), step 2 manual fields (name, broker, login, server, currency, click-and-type starting balance via `settings::money_input` — hidden with "Set by MT5 sync" when login/server are filled — demo) with per-field validation (`acc_form_err_field` 1 name / 2 currency / 3 login / 4 balance, `acc_focus_pending`), Enter saves, Esc/backdrop closes; closing/Back while connecting cancels the pending attempt. Opened from Accounts hub, sidebar "+ Add account" and Settings. |
| `src/views/onboarding.rs` | 4-step first-run wizard in a modal (65% scrim, 504px card, progress indicator): 0 choice (Connect MT5 / Explore demo / Blank), 1 connect form (skip → step 2), 2 quick setup (currency, timezone, click-and-type starting balance), 3 "You're set." summary. Enter next / Esc skip handled in `App::ui`. |
| `src/views/settings.rs` | Grouped sections: General (timezone stepper — auto-saves via `App::apply_timezone()`, onboarding replay, accounts manager rows with Add/Edit opening the shared account modal, delete via `app.confirm_delete_account`), Live sync (status, Open Accounts, Disconnect flag), Manual import (Export CSV, Reset demo via `app.confirm_reset`), Appearance (reduce motion), About (version, MIT, data folder). |
| `src/main.rs` | Help/version flags, `NativeOptions`: maximized by default (`with_maximized(true)` unless `TRADERLOG_SIZE`/`TRADERLOG_SHOT`, which open windowed for QA), restores windowed size from `win_w`/`win_h` settings via `db::peek_setting` (honors `TRADERLOG_DB`) when un-maximized, `F11` toggles true fullscreen, `TRADERLOG_SIZE=WxH` override, windowed default 1440x900, min 1080x680, window icon from `assets/icons/traderlog-128.rgba` via `with_icon`; `run_native` → `app::App`. |
| `src/qa.rs` | QA env gate: `qa::var(name)` / `qa::is_set(name)` read env vars only when built with `--features qa-hooks` (default: `None`/`false`), so release/`.deb` binaries ship no active dev hooks. Unit test covers both feature states. |
| `scripts/make_icon.py` | Generates the brand icon: `assets/icons/traderlog-{16..1024}.png`, `traderlog.svg`, `traderlog-128.rgba` (Pillow + numpy, 2x supersampled). Rerun after any geometry/colour tweak. |
| `packaging/` | `traderlog.desktop`, `io.traderlog.TraderLog.metainfo.xml`, `copyright`, `changelog.Debian` — installed by `package-deb.sh`. |
| `package-deb.sh` | Regenerates icons, runs `build.sh`, stages `/usr` tree in `target/deb/`, writes `dist/traderlog_<ver>_<arch>.deb` with `fakeroot` + `dpkg-deb`. `/dist/` is gitignored. |

## State flow

`App::new` → open DB → load settings (`onboarded`, `risk_pct`, `reduce_motion`) → `reload()`
(loads trades for active account, journal, symbols, setups; invalidates trade cache) →
`recompute()` (period-filtered trades by close_time, Summary, equity curve, calendar).
No demo data is auto-seeded: `onboarding` (`onboarded` missing/false) opens on the next frame; the
"Explore with demo data" choice / "Reset demo data" call `seed_demo_data()` / `reset_demo()`.
UI edits mutate buffers; Save calls DB then `reload()`; `dirty` triggers `recompute()` next frame.
Period chip changes set `app.period` and `app.dirty = true`. Trades page reads cached
`app.trade_rows()`; after mutating `t_search/t_symbol/t_side/t_result/t_setup/t_period` call
`app.invalidate_trades()`. `App::ui` order each frame: `track_window`, recompute, live restart/drain,
`sync_tick`, `journal_tick`, shortcuts, sidebar, central panel, onboarding or confirm modals, toasts,
screenshot hook.

### Settings keys (DB, UI-relevant)

`onboarded` (`1` after wizard finish/skip), `risk_pct`, `win_w`, `win_h`, `reduce_motion` (`1`/`0`),
`active_account`, `seeded`, `tz_offset_mins`, `sync_dir`, `folder_watch`, `server_tz_mins`,
`live_balance:<id>`, `live_synced_at:<id>`, `live_initial_set:<id>`. Keyring holds passwords only.

### Keyboard shortcuts

`Ctrl/Cmd+1..6` pages · `/` opens Trades and focuses search · `Ctrl/Cmd+Enter` saves journal ·
`F11` toggles fullscreen · `Esc` exits fullscreen, or closes the topmost modal / onboarding (skip) /
trade detail. Onboarding: `Enter` next, `Esc` skip. Handled in `App::ui` with
`ctx.input_mut(|i| i.consume_key(...))`; confirm modals handle their own Esc inside
`theme::confirm_modal`.

## Metric conventions (do not silently change)

- `net = sum(pnl)` where `pnl = gross_profit + commission + swap + fee` (ingest computes this).
- Win `pnl > 0.005`, loss `pnl < -0.005`, else breakeven. Win rate = wins / (wins + losses).
- PF = gross_win / |gross_loss| (None if no losses). Expectancy = net / trades (None if empty).
- Payoff = avg win / |avg loss|. Avg R over trades with `r_multiple` (None if none).
- Equity curve starts at `initial_balance`, one point per closed trade sorted by close_time.
  Max DD from peak: `dd = peak - equity`, `max_dd_pct = dd / peak` at the max dd point.
- Day / weekday / hour stats bucket on **local** time (`tz_offset_mins`, applied as `ms + off*60_000`
  then UTC getters). Sessions bucket on **UTC** entry hour: Asia 0-6, London 7-11, New York 12-20,
  After hours 21-23. Duration buckets: `< 5m, 5-15m, 15-30m, 30m-1h, 1-4h, 4h+`.
- Calendar covers all trades of the account (not period-filtered); `calendar_map()` keys
  `YYYY-MM-DD`. Period presets: Today (local day start), Week (7d), Month (30d), Quarter (90d),
  Year (364d), All (unbounded). `Period::from_ms(now, tz)` returns `Option<i64>` lower bound on
  close_time (`None` for All).

## Conventions for changes

- New page: add `Page` variant, sidebar entry (`sidebar_nav`) in the right group
  (WORKSPACE / ANALYSIS / DATA), route in `App::ui`, shortcut if it fits the 1..6 scheme, new file
  `views/<page>.rs` with `pub fn show(app: &mut App, ui: &mut egui::Ui)` and `theme::page_header`.
- UI rules: use only `theme::*` tokens/helpers; one accent (ACCENT) per view, green/red only for
  P&L / win-loss / direction / status, flat 1px borders, no shadows/glow/gradients, radii 10/6/99,
  spacing on the 4/8/12/16/24/32 scale, type scale 11/12/13/15/20/28-32, mono/tabular numerals
  for numbers, 16px `theme::icon` icons (labels or tooltips), focus rings on custom controls,
  motion only through `theme::anim_bool` (120-180 ms ease-out; reduce-motion snaps). Confirmations
  for destructive actions go through the central flags on `App` (`confirm_reset`,
  `confirm_delete_account`, `confirm_delete_trade`, `confirm_clear_journal`, `confirm_disconnect`)
  — never draw a second confirm modal inside a view. Feedback via `app.toast(...)`.
- New chart: paint with `Painter` in `charts.rs`; never add `egui_plot`.
- New metric: pure fn in `metrics.rs` + unit test with fixed timestamps; add field to `Summary`
  (serde default-safe) and show it in `stat_line` / `kpi_card`.
- New DB column: bump `PRAGMA user_version` and add migration in `Db::open`, plus round-trip test.
- New ingest format: normalize to `Deal` or directly to `Trade`; dedupe via `upsert_trades`
  (UNIQUE account_id+position_id); test double import.
- MT5 sync: parsers + `apply_import` live in `src/mt5.rs` (pure, tested); `App` wraps them
  in `import_file`/`sync_tick`; live MT5 lives in `src/mt5_live.rs` + `src/live_worker.rs` and
  feeds `ParsedImport { format: SourceFormat::Live, deals }` into `apply_import`; UI is
  `views/sync.rs` (Accounts page) + accounts manager in `views/settings.rs`.
  New formats go through `SourceFormat` + `ParsedImport` (deals and/or direct trades) and must add
  parser tests in `src/mt5.rs`. EA source lives in `assets/mq5/TraderLogSync.mq5`, embedded via
  `include_str!`. No new crates / no Go / no Wine / no MT5 terminal for live sync (approved):
  `aes`, `cbc`, `getrandom`, `tungstenite` (native-tls), `ureq` (native-tls, explicit
  `TlsProvider::NativeTls`), `keyring` (sync-secret-service, crypto-rust), all built `--offline`.
  Password in keyring only; never log or store it in SQLite. Extra live sync needs: `mt5_live.rs`
  parsers (`LiveAccountInfo`, `LiveDeal` record offsets in playbook history), `LiveSession`
  resolves the server's WebTerminal host via bundled assets; `ureq` without native-tls provider set
  fails at runtime.

## Traps already hit

- egui 0.38: `eframe::App` uses `fn ui(&mut self, ui, frame)` (no `update`); panels are
  `egui::Panel::left("id").exact_size(w).show(ui, ..)` (no `SidePanel`); styles via
  `ctx.all_styles_mut(..)` (no `ctx.style()`/`set_style`); `CornerRadius::same(u8)`,
  `Margin::same(i8)`, `rect_stroke(..., StrokeKind::Inside)`, `Frame::new()`,
  `ScrollArea::id_salt`. When unsure read `~/.cargo/registry/src/*/egui-0.38.1/src/`.
- QA hooks are gated in `src/qa.rs` (`qa::var` / `qa::is_set`): they only read `TRADERLOG_*`
  env vars when the crate is built with `--features qa-hooks` (`cargo build --release --offline
  --features qa-hooks` / `cargo run --features qa-hooks`). Default release and `.deb` builds
  ignore every QA var; `TRADERLOG_DB` is a real setting and always works.
- Screenshot QA hooks in `App::new`/`App::ui`: env `TRADERLOG_PAGE=dashboard|trades|journal|
  reports|sync|settings`, `TRADERLOG_REPORT_TAB=overview|breakdowns|risk|insights` (open a Reports
  tab), `TRADERLOG_SEED_DEMO=1` (seed deterministic demo data into the temp DB and skip the
  wizard), `TRADERLOG_TRADE=1` (select latest trade), `TRADERLOG_IMPORT=/path/file`
  (import a statement on startup, current account), `TRADERLOG_ACCOUNT_FORM=new|connect|manual|<account_id>`
  (open the shared account modal: choose / connect step / manual step / edit), `TRADERLOG_ACCOUNT_MENU=1` (open the sidebar account switcher),
  `TRADERLOG_SCROLL=<px>` (scroll main page area), `TRADERLOG_TOAST=1` (sample toast),
  `TRADERLOG_CONFIRM=reset|delete_account|delete_trade|clear_journal|disconnect` (open a confirm
  dialog),
  `TRADERLOG_ONBOARD_STEP=0..3` + `TRADERLOG_ONBOARD_CHOICE=mt5|demo|blank` (onboarding shots),
  `TRADERLOG_SKIP_ONBOARD=1` (force wizard open even when `onboarded=1`), `TRADERLOG_CONN_OPEN=1`
  (open the account modal on the connect step), `TRADERLOG_CONN_DEMO=1` / `TRADERLOG_CONN_SERVER` /
  `TRADERLOG_CONN_LOGIN` (prefill connect form), `TRADERLOG_CONN_INLINE=1` (open the inline
  "Update live connection" card on Accounts), `TRADERLOG_CONN_ERROR=server|login|password`
  (prefill connect field errors), `TRADERLOG_CONN_PASSWORD` (prefill password directly), `TRADERLOG_CONN_KEYRING=1`
  (prefill password from keyring), `TRADERLOG_CONN_SUBMIT=1` (press Connect at startup), `TRADERLOG_CONN_FORGET=1` (uncheck "Remember
  password" — always use it when testing wrong passwords so the real keyring entry is untouched),
  `TRADERLOG_CONN_CANCEL_MS=<ms>` (cancel the pending connect after N ms),
  `TRADERLOG_WAIT_LIVE_STATE=live|auth|reconnecting|needs_password|cancelled|failed`
  (wait up to 35 s for that state before the shot), `TRADERLOG_QA_WORKER_FAIL=spawn|panic|exit`
  (simulate worker failure), `TRADERLOG_ACC_ERROR=name|currency|login` (prefill manual form
  field errors), `TRADERLOG_SIZE=WxH`,
  `TRADERLOG_SHOT=/tmp/opencode/x.ppm` (renders 4 frames, saves PPM via `ctx.request_screenshot`,
  closes). Convert: `ffmpeg -y -i x.ppm x.png`. For page screenshots on a fresh temp DB, either set
  `onboarded=1` (and `seeded=1` for data) in the temp copy or pass `TRADERLOG_SKIP_ONBOARD` only when
  testing the wizard. Use these for the unslop-ui-quality audit; there
  are no OS screenshot tools (no gnome-screenshot/scrot/grim/xdotool) on this PC and the GNOME
  D-Bus Screenshot API is AccessDenied.
- `chrono` `Datelike` must be imported for `.year()/.month()`.
- Borrow checker in closures: clone the data (`let syms = app.symbols.clone();`, `let cur = app.currency.clone();`)
  before iterating inside a closure that also mutates `app`.
- Sidebar sets `item_spacing.y = 0` and uses explicit `add_space` gaps; the bottom
  `with_layout(Layout::bottom_up(Align::LEFT))` holds version + compact 68px clickable account card
  (flat 1px border, no shadow; switcher popup is an `egui::Area` anchored above the card).
  Sidebar groups: WORKSPACE (Dashboard, Trades, Journal), ANALYSIS (Reports), DATA (Accounts,
  Settings); active row = SURFACE pill + 1px BORDER + 3px ACCENT left bar; hover is animated via
  `anim_bool`; nav never relies on egui selection state, only `self.page == Page::…` — do not
  introduce a second `selectable_label` highlight for the same item (that caused "Trades looks
  highlighted while another page is active").
- egui 0.38 has no `ctx.screen_rect()` / `InputState::screen_rect()`; use `ctx.content_rect()`.
- `theme::checkbox` mutates `&mut bool` and returns `Response` (no bool return).
- MT5 history quirk (MetaQuotes web terminal): send read-only `CMD_INIT_TRADING` (4) before the
  first HISTORY (5); the first HISTORY request after login is often dropped, so `history()`
  retries once on a 1.5 s timeout. Empty history can come back as status 1 with no payload —
  parse the payload regardless (treat as 0 deals), never fail on status alone.
- Speed rule: never call `ctx.request_repaint_after` unconditionally from a per-frame tick. Live
  MT5 sync is event-driven (`LiveWorker` calls `ctx.request_repaint()` only when it sends a message;
  `drain_live` runs each frame). Folder watching is opt-in (`folder_watch` setting / `sync_auto`
  field) and only then polls at 1.5 s; manual folder sync runs on click. Journal autosave and
  window-size debounce only schedule a repaint while a save is pending; toasts schedule one only
  while visible. Idle app draws no frames (worker pings every 25 s, refreshes every 60 s).
- `init_sync` creates the default sync folder next to the DB (`default_sync_dir_for`); hidden
  "Manual sync & import" section on Accounts page holds folder/import/EA/activity cards. Folder
  imports skip files whose size+mtime match `sync_files`; errors are recorded once per fingerprint
  so a bad file isn't retried in a loop. Legacy `sync_auto` setting is ignored; `folder_watch` is
  the key.
- Live worker lifecycle: `App::live_restart_pending` triggers `restart_live(ctx)` at the top of
  `ui()` (boot, `switch_account`, account deleted/edited, connect). Password comes from
  `live_passwords` (session) or keyring; missing password -> Offline + prefilled connect form.
  `apply_live_snapshot` writes `live_balance:<id>` / `live_synced_at:<id>`, imports deals via
  `apply_import`, sets account currency/demo/broker from the broker, and initializes
  `initial_balance = balance - net closed P&L` once (setting `live_initial_set:<id>`).
- Live server discovery: `resolve_server` returns the bundled verified host for known servers
  (`webterminals.json` exact entry / broker pattern) with **no HTTPS probe** — the probe took
  7–8 s on slow links and made connects flake. Only unknown servers get the guessed-host probe;
  probe failures are `LiveError::Network` (worker retries) not `ServerNotFound`.
- Fusion Markets: `webterminals.json` maps `FusionMarkets-Demo` -> `mt5-demo.fusionmarkets.com`
  and `FusionMarkets-Live` -> `mt5-1.fusionmarkets.com` (from their MT5 WebTrader iframe; their
  `/terminal` page confirms `__terminal_params.servers` = `FusionMarkets-Demo` / `FusionMarkets-Live`).
  Other Fusion servers (AU / International) were not mapped yet — add after reading their
  `/terminal` page. Their page is slow (4-7 s), so never probe known servers on connect.
- Handshake-only probe (no credentials): `TRADERLOG_HELLO_SERVER=FusionMarkets-Demo
  cargo test --offline hello_probe_from_env -- --ignored --nocapture` opens WSS + HELLO and
  prints the server id. Both Fusion hosts pass (server_id 5830).
- Screenshot hook `TRADERLOG_WAIT_LIVE=1`: in screenshot mode waits for a live snapshot from the
  current session (deadline 28 s from first frame) before capturing; use with a temp DB and keyring-stored password
  (`mt5_live::tests::keyring_set_from_env` ignored test reads `TRADERLOG_KEYRING_LOGIN/SERVER/PASSWORD`).
- Money formatting: `money()` adds `-` itself; do not double-prefix negatives.
- DB migration must be idempotent: `MIGRATE_V1_V2` adds `accounts.login`, `accounts.server`
  and `trades.source` only via `has_column()` checks in `Db::open` (a half-migrated DB keeps
  `user_version = 1` after manual ALTERs; never blindly `ALTER TABLE ADD COLUMN`). Set
  `PRAGMA user_version = 2` outside the migration batch after it commits. Test reopens a DB
  forced back to `user_version = 1`.
- Keyring live test: `cargo test --offline mt5_live::tests::keyring_set_from_env -- --ignored`
  reads `TRADERLOG_KEYRING_LOGIN/SERVER/PASSWORD` and stores the demo login for screenshot
  runs; delete the entry when done (use the test or `keyring_delete`). For live screenshots use
  a temp DB copy made with SQLite backup (not `cp`: WAL mode), set `active_account`, clear
  `live_*:<id>` settings, and pass `TRADERLOG_WAIT_LIVE=1`.
