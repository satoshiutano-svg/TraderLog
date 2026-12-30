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
cargo test                 # 30+ unit tests: metrics, ingest, db, demo, csv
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
| `src/model.rs` | Plain types: `Side`, `ResultKind`, `Trade`, `Account`, `JournalEntry`, `Filter`, `Period`, `Summary`, `DayPnl`, `EquityPoint`, `CalendarDay`, `BreakdownRow`, `HistBucket`, `Dim`. All `Serialize/Deserialize`. |
| `src/metrics.rs` | Pure functions: `compute`, `equity_curve`, `daily_pnl`, `breakdown`, `r_histogram`, `session_for_utc_hour`, `duration_bucket`, `Dim::key`, `local_dt/local_date_str/local_hour/local_weekday`, `day_start_local_ms`, `Period::from_ms`, `r_multiple`, `now_ms`, `round_to`, `WEEKDAYS`. No I/O. |
| `src/db.rs` | SQLite schema (`SCHEMA`, `user_version = 1`), `data_dir()`, `default_db_path()`, `Db` wrapper: accounts, trades load/upsert, `save_meta`, journal load/save, settings kv, `update_account_balance`, `wipe_all`. Honors `TRADERLOG_DB`. |
| `src/ingest.rs` | MT5 `Deal` struct, `pip_size`, `build_trades(&[Deal], account_id)` (in/out, partial closes, inout reversal), `trades_csv(&[Trade])` RFC4180 export. |
| `src/demo.rs` | Deterministic `generate_demo(now_ms, tz_offset_mins) -> (Account, Vec<Trade>, Vec<JournalEntry>)`, xorshift `Rng`, constants `SETUPS/EMOTIONS/TAGS/MOODS/CHECKLIST`, `INITIAL_BALANCE = 10_000`, `RISK_PER_TRADE = 100`. Position ids `demo-NNNN`. |
| `src/theme.rs` | Palette consts, `setup(ctx)` Visuals, `chip`, `card_frame`, `kpi_card`, `badge`, `hline`, `section_title`, `truncate`, `side_color`, formatting helpers (`thousands`, `money_signed`, `money`, `money_short`, `money_axis`, `pct`, `r_mult`, `price`, `duration`, `dt_short`, `dt_long`, `pnl_color`). |
| `src/charts.rs` | Hand-painted `equity_curve`, `calendar_grid`, `breakdown_bars`, `r_histogram`. |
| `src/app.rs` | `Page` enum, `App` state (filters, buffers, accounts, trades, summary, equity, calendar, journal), `App::new` (theme, DB, seed demo if `seeded` setting missing, load), `reload`, `recompute`, trade/journal/settings actions, sidebar + page routing. |
| `src/views/dashboard.rs` | KPI cards, equity + performance cards, calendar + breakdown cards, recent trades; `page_header`, `period_bar`, `stat_line` shared. |
| `src/views/trades.rs` | Filter chips (result/side/symbol/setup + search), virtualized table (`show_rows`), detail panel with journal editor. |
| `src/views/journal.rs` | 30-day day list with P&L + entry dot; editor: mood chips, checklist, notes, Save. |
| `src/views/reports.rs` | Breakdown tables for Symbol/Setup/Session/Weekday/Hour/Duration/Side/Tag, R histogram, risk & streaks. |
| `src/views/settings.rs` | Account starting balance, timezone offset + presets, Save, DB path, CSV export, two-step reset demo, about. |
| `src/main.rs` | Help/version flags, `NativeOptions` (1440x900, min 1080x680, window icon from `assets/icons/traderlog-128.rgba` via `with_icon`), `run_native` → `app::App`. |
| `scripts/make_icon.py` | Generates the brand icon: `assets/icons/traderlog-{16..1024}.png`, `traderlog.svg`, `traderlog-128.rgba` (Pillow + numpy, 2x supersampled). Rerun after any geometry/colour tweak. |
| `packaging/` | `traderlog.desktop`, `io.traderlog.TraderLog.metainfo.xml`, `copyright`, `changelog.Debian` — installed by `package-deb.sh`. |
| `package-deb.sh` | Regenerates icons, runs `build.sh`, stages `/usr` tree in `target/deb/`, writes `dist/traderlog_<ver>_<arch>.deb` with `fakeroot` + `dpkg-deb`. `/dist/` is gitignored. |

## State flow

`App::new` → open DB → seed demo if first run → `reload()` (loads all trades for selected
account, journal, symbols, setups) → `recompute()` (period-filtered trades by close_time, Summary,
equity curve, calendar of all trades in period? -> calendar uses all account trades) .
UI edits mutate buffers; Save calls DB then `reload()`; `dirty` triggers `recompute()` next frame.
Period chip changes set `app.dirty = true`.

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
  `YYYY-MM-DD`. Period presets: Today (local day start), Week (7d), Month (30d), Quarter (90d), All.
- `Period::from_ms(now, tz)` returns `Option<i64>` lower bound on close_time.

## Conventions for changes

- New page: add `Page` variant, sidebar entry (`nav_item` + `nav_icon`), route in `App::update`,
  new file `views/<page>.rs` with `pub fn show(app: &mut App, ui: &mut egui::Ui)`.
- New chart: paint with `Painter` in `charts.rs`; never add `egui_plot`.
- New metric: pure fn in `metrics.rs` + unit test with fixed timestamps; add field to `Summary`
  (serde default-safe) and show it in `stat_line` / `kpi_card`.
- New DB column: bump `PRAGMA user_version` and add migration in `Db::open`, plus round-trip test.
- New ingest format: normalize to `Deal` or directly to `Trade`; dedupe via `upsert_trades`
  (UNIQUE account_id+position_id); test double import.
- Next phase MT5: EA writes deals (JSON/CSV spool) or user imports MT5 HTML/CSV report →
  `ingest::build_trades` → `Db::upsert_trades`; add Settings "Import" + "Sync folder" UI and
  an `imported` badge. Keep all local.

## Traps already hit

- egui 0.38: `eframe::App` uses `fn ui(&mut self, ui, frame)` (no `update`); panels are
  `egui::Panel::left("id").exact_size(w).show(ui, ..)` (no `SidePanel`); styles via
  `ctx.all_styles_mut(..)` (no `ctx.style()`/`set_style`); `CornerRadius::same(u8)`,
  `Margin::same(i8)`, `rect_stroke(..., StrokeKind::Inside)`, `Frame::new()`,
  `ScrollArea::id_salt`. When unsure read `~/.cargo/registry/src/*/egui-0.38.1/src/`.
- Screenshot QA hooks in `App::new`/`App::ui`: env `TRADERLOG_PAGE=dashboard|trades|journal|
  reports|settings`, `TRADERLOG_TRADE=1` (select latest trade), `TRADERLOG_SIZE=WxH`,
  `TRADERLOG_SHOT=/tmp/opencode/x.ppm` (renders 4 frames, saves PPM via `ctx.request_screenshot`,
  closes). Convert: `ffmpeg -y -i x.ppm x.png`. Use these for the unslop-ui-quality audit; there
  are no OS screenshot tools (no gnome-screenshot/scrot/grim/xdotool) on this PC and the GNOME
  D-Bus Screenshot API is AccessDenied.
- `chrono` `Datelike` must be imported for `.year()/.month()`.
- Borrow checker in closures: clone the data (`let syms = app.symbols.clone();`, `let cur = app.currency.clone();`)
  before iterating inside a closure that also mutates `app`.
- Sidebar bottom `with_layout(Layout::bottom_up(Align::LEFT))` adds items bottom-to-top — order is
  deliberate (version, balance, account name, chips, divider, Settings).
- Money formatting: `money()` adds `-` itself; do not double-prefix negatives.
