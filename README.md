# TraderLog

**Local-first trading journal.** Pure Rust, one native desktop binary, your data stays on your PC.

TraderLog is a fast, private alternative to cloud journals like TraderVue, TradeZella and TraderSync —
no account, no subscription, no telemetry, no browser. Open the app, log your trades, see the numbers
that actually improve your trading.

```
┌─ TraderLog ──────────────────────────────────────────────────────────────┐
│  Dashboard   hero P&L · equity curve · KPI tiles · calendar · breakdowns │
│  Trades      filter bar, virtualized table, detail + journal editor      │
│  Journal     two-pane day list + editor, mood, rules checklist, autosave │
│  Reports     summary strip, breakdown tables, R distribution, risk stats │
│  Accounts    live MT5 balance + status, connect form, manual import      │
│  Settings    accounts, starting balance, timezone, export, demo reset    │
└──────────────────────────────────────────────────────────────────────────┘
```

## Features

- **Dashboard** — net P&L, win rate, profit factor, expectancy, max drawdown, avg win/loss, payoff
  ratio, avg R, streaks, best/worst day, volume and costs. Interactive equity curve with hover
  tooltip, month P&L calendar heatmap, breakdown bars (symbol, side, setup, session, weekday, hour,
  hold time, tag) and recent trades.
- **Trades** — every closed trade with filters (result, side, symbol, setup, free-text search across
  symbol/setup/note/tags) and a detail panel where you rate the trade, tag it, pick setup/emotion
  and write a note. Saved to SQLite.
- **Journal** — one entry per day: mood, 5-item rules checklist (`Followed my plan`, `Fixed risk per
  trade`, `No revenge trading`, `No overtrading`, `Journaled my trades`) and free notes. Day list
  shows each day's P&L and trade count.
- **Reports** — full breakdown tables for 8 dimensions, R-multiple histogram, risk & streak stats,
  and an **Insights** tab with plain-language findings: worst/best weekday, session and setup
  (3+ trades per group), trades opened within 30 min after 2+ straight losses, and losers held
  longer than winners.
- **Accounts (live MT5 sync)** — active account card with balance, live status and last sync; connect a MetaTrader 5 account with broker server search
  (2,800+ bundled server names), account number and password (investor / read-only password works,
  optional "Remember password" in GNOME Keyring). A pure-Rust background worker speaks the broker's
  WebTerminal protocol directly over TLS — no MT5 terminal, no Wine, no Go/Python helper — and
  auto-syncs balance + closed deals every 60 s (Sync now for instant refresh). Connects are
  bounded (25 s deadline, TCP/TLS/DNS timeouts, backoff on retry) with live progress phases and a
  Cancel that always stops a pending attempt; refreshes after the first snapshot only request
  newer deals (24 h overlap, duplicates ignored), and keyring reads/writes run off the UI thread.
  Read-only commands only; passwords never touch SQLite or logs. Manual fallback under "Manual sync & import": a
  watched folder for statements and the bundled `TraderLogSync.mq5` EA spool, plus HTML/CSV/JSONL
  import. Re-imports are incremental (deals stored by ticket, positions rebuilt and upserted).
- **Settings** — accounts manager (add / edit / switch / delete: name, broker, MT5 login, server,
  currency, starting balance, demo flag), timezone offset (defaults to the system timezone,
  PKT = +300 min), risk per trade, CSV export, reduce-motion toggle, onboarding replay, and a
  confirm-guarded reset that regenerates the demo data.
- **First-run setup** — a fresh database opens a 4-step wizard instead of an empty app: choose
  Connect MT5 / Explore with demo data / Start blank, then quick setup (currency, timezone,
  starting balance, risk %). You can replay it from Settings anytime.
- **Demo data** — only created when you pick "Explore with demo data" in the wizard or Reset demo
  in Settings: 180 days of realistic trades across 6 symbols (EURUSD, GBPUSD, XAUUSD, US30, BTCUSD,
  NAS100), 5 setups, emotions, tags and some journal entries. Built-in deterministic generator,
  no network needed.

## Stack

| Piece | Choice | Why |
| :--- | :--- | :--- |
| Language | Rust (2021 edition) | speed, one static binary, memory safe |
| UI | `eframe` / `egui` 0.38 (glow) | immediate-mode native GUI, works on Linux + Windows |
| Charts | hand-painted with `egui::Painter` | no plotting dependency, full control of look |
| Storage | `rusqlite` 0.44 (bundled SQLite, WAL) | embedded, single file, zero setup |
| Time | `chrono` 0.4 | date buckets with configurable timezone offset |

## Build & run

```bash
# toolchain (JDK/Node not needed; Rust stable + cargo are enough)
source ~/.local/share/toolchains/global-env/env.sh

cargo run --release          # build + open the window
cargo build --release        # binary at target/release/traderlog
cargo test                   # unit tests: metrics, insights, ingest, db, demo, mt5 parsers
```

Or use the helper scripts:

```bash
./run.sh                     # cargo run --release
./build.sh                   # cargo build --release + report binary path
```

### Install on Linux (.deb)

```bash
./package-deb.sh                                    # icons + release build + dist/traderlog_0.1.4_amd64.deb
sudo apt install ./dist/traderlog_0.1.4_amd64.deb   # binary, icon, menu entry, AppStream metadata
gtk-launch traderlog                                # or pick TraderLog in Applications
```

The package (`Package: traderlog`, `Section: office`, depends only on `libc6` and `libgcc-s1`) installs:

| Path | What |
| :--- | :--- |
| `/usr/bin/traderlog` | release binary (single file, SQLite bundled) |
| `/usr/share/applications/traderlog.desktop` | menu entry (Office → Finance, `StartupWMClass=traderlog`) |
| `/usr/share/icons/hicolor/{16..512}x{16..512}/apps/traderlog.png` + `scalable/apps/traderlog.svg` | app icon |
| `/usr/share/metainfo/io.traderlog.TraderLog.metainfo.xml` | AppStream metadata |
| `/usr/share/doc/traderlog/{copyright,README.md,changelog.Debian.gz}` | docs + MIT license |

Remove with `sudo apt remove traderlog`. Your journal in `~/.local/share/traderlog/` is never touched by
install or remove.

### Branding

The TraderLog icon — a blue gradient tile with a white **T** and a rising mint equity line — is
generated from code by `scripts/make_icon.py` (Pillow + numpy, no design tool or external assets):

- `assets/icons/traderlog-{16,24,32,48,64,128,256,512,1024}.png` — raster sizes (2× supersampled,
  Lanczos downscaled).
- `assets/icons/traderlog.svg` — scalable vector for `hicolor/scalable`.
- `assets/icons/traderlog-128.rgba` — raw 128×128 RGBA embedded into the binary and used as the
  window/taskbar icon (`ViewportBuilder::with_icon` in `src/main.rs`), so the dock icon shows even
  when launched from a terminal.

Palette: tile gradient `#70beff → #2d7cf6 → #144cc4`, monogram white, equity line `#cffbe0 → #6fe6a2`.

Commands:

```
traderlog                open the app
traderlog --version
traderlog --help
TRADERLOG_DB=/path.db traderlog    # custom database file
```

The window opens maximized on every launch (first launch included) — it fills the screen but
keeps the normal title bar and dock. `F11` toggles true fullscreen; un-maximizing or leaving
fullscreen restores the remembered windowed size (`win_w` / `win_h` settings).
`TRADERLOG_SIZE=1200x675` starts windowed at a fixed size instead (used by QA screenshots).

### First-run setup

A fresh database has no `onboarded` setting, so the app opens the setup wizard:

1. **How to start** — Connect my MT5 account · Explore with demo data · Start with a blank journal.
2. **Connect MT5** (only for the MT5 path; "I'll do this later" skips it) — same read-only form as
   the Accounts page: broker server search, account number, investor password, optional name,
   remember-password checkbox. Passwords go to the keyring, never SQLite or logs.
3. **Quick setup** — currency, timezone, starting balance, risk per trade.
4. **You're set** — summary of what is in place + shortcuts.

Finishing (or skipping with Esc / "Skip setup") writes `onboarded=1`. Existing databases that
already have data but no `onboarded` key show the wizard once too.

### Keyboard shortcuts

| Key | Action |
| :--- | :--- |
| `Ctrl/Cmd+1` … `Ctrl/Cmd+6` | Switch pages: Dashboard, Trades, Journal, Reports, Accounts, Settings |
| `/` | Jump to Trades and focus the search field |
| `Ctrl/Cmd+Enter` | Save the Journal entry immediately (autosave runs 800 ms after you stop typing) |
| `F11` | Toggle fullscreen |
| `Esc` | Exit fullscreen, close the open dialog, close trade detail, or skip onboarding / wizard step |

### UI and QA environment hooks

| Variable | Effect |
| :--- | :--- |
| `TRADERLOG_PAGE=dashboard\|trades\|journal\|reports\|sync\|settings` | Open a page on startup |
| `TRADERLOG_SIZE=WxH` | Fixed windowed size (skips maximize; for QA) |
| `TRADERLOG_SHOT=/path/x.ppm` | Render a few frames, save a PPM screenshot, close |
| `TRADERLOG_SCROLL=<px>` | Scroll the page's main scroll area to an offset |
| `TRADERLOG_TRADE=1` | Select the latest trade on the Trades page |
| `TRADERLOG_IMPORT=/path/file` | Import a statement on startup |
| `TRADERLOG_ACCOUNT_FORM=new\|<id>` | Open the add/edit account form |
| `TRADERLOG_ACCOUNT_MENU=1` | Open the sidebar account switcher |
| `TRADERLOG_ONBOARD_STEP=0..3` | Open onboarding at a given step |
| `TRADERLOG_ONBOARD_CHOICE=mt5\|demo\|blank` | Preselect the onboarding starting choice |
| `TRADERLOG_SKIP_ONBOARD=1` | Force onboarding open (useful on an already-onboarded DB) |
| `TRADERLOG_CONN_OPEN=1` | Open the Accounts connect form |
| `TRADERLOG_CONN_DEMO=1` | Prefill the connect form with demo values (server `fusion`, login, fake password) |
| `TRADERLOG_CONN_SERVER=…`, `TRADERLOG_CONN_LOGIN=…` | Prefill connect form server / login |
| `TRADERLOG_TOAST=1` | Show a sample toast on startup |
| `TRADERLOG_CONFIRM=reset\|delete_account\|delete_trade\|clear_journal\|disconnect` | Open a confirm dialog on startup |
| `TRADERLOG_WAIT_LIVE=1` | In screenshot mode, wait up to 28 s for a live MT5 snapshot |
| `TRADERLOG_HELLO_SERVER=<server>` | Server name for the ignored `hello_probe_from_env` live test |

### Windows build (cross-compile from Linux)

```bash
rustup target add x86_64-pc-windows-gnu     # already installed
cargo build --release --target x86_64-pc-windows-gnu
# needs the mingw-w64 linker: sudo apt install g++-mingw-w64-x86-64
```

The binary lands in `target/x86_64-pc-windows-gnu/release/traderlog.exe`. It stores its database in
`%APPDATA%\TraderLog\traderlog.db`. (Cross-build on this PC is waiting for the mingw package —
see `~/Tools/scripts/setup-rust.sh` step 5.)

## Data

Everything is one SQLite file:

- Linux: `~/.local/share/traderlog/traderlog.db` (or `$XDG_DATA_HOME/traderlog/`)
- Windows: `%APPDATA%\TraderLog\traderlog.db`
- Override: `TRADERLOG_DB=/path/to/file.db`

Schema (`PRAGMA user_version = 2`, v1 databases migrate automatically):

| Table | What |
| :--- | :--- |
| `accounts` | id, name, broker, login, server, currency, initial_balance, is_demo |
| `deals` | raw broker deals, `UNIQUE(account_id, ticket)` — source for rebuilt positions |
| `trades` | one row per position; `UNIQUE(account_id, position_id)`, plus `source` (e.g. `MT5 EA`, `MT5 HTML`) |
| `trade_meta` | setup, emotion, rating, note per trade |
| `tags`, `trade_tags` | many-to-many tags |
| `journal_entries` | date, note, mood, checklist JSON |
| `sync_events` | import/sync activity log shown on the Accounts page |
| `sync_files` | fingerprint (path, size, mtime) of already-imported sync files |
| `settings` | key/value (`onboarded`, `risk_pct`, `win_w`, `win_h`, `reduce_motion`, `tz_offset_mins`, `sync_dir`, `folder_watch`, `server_tz_mins`, `live_balance:<id>`, `live_synced_at:<id>`, …) |

The app loads trades into memory at startup, filters/metrics are pure Rust and recomputed on change.
SQLite is persistence only.

## MT5 sync

No TraderLog server, no cloud, no telemetry. Live sync talks straight from this PC to your broker's MT5 WebTerminal over TLS; manual sync reads files from disk.

0. **Live sync (default)** — Accounts → search the broker server → account number + password →
   Connect. The worker resolves the broker's web-terminal host, logs in with read-only commands
   (account + deal history), imports the deals with the same engine as file imports, then pings
   to stay alive and refreshes every 60 s. Status, balance and last sync show on the card.

1. **Expert Advisor spool (live)** — save `assets/mq5/TraderLogSync.mq5` from the MT5 Sync page (or
   copy its source into MetaEditor), compile it, attach it to one chart per account and allow algo
   trading. On attach it backfills history, then appends every new deal (entries and exits) to
   `Common\Files\TraderLog\deals_<login>.csv` in UTC. Point the sync folder at that directory — or
   at `Common\Files` itself, since the watcher also reads one level of subfolders. TraderLog polls
   every ~2 s, skips unchanged files by size/mtime, stores deals by ticket, rebuilds positions FIFO
   and upserts them.
2. **Statement import (manual)** — export from MT5 (`Toolbox → History → Report` HTML, or deals /
   positions CSV) or MT4 and drop it in the sync folder or import it from the page. Supported:
   MT5 HTML statement (positions table preferred, deals table fallback), MT5 deals CSV, MT4/MT5
   positions CSV, TraderLog CSV export, and JSONL/JSON deal spools. UTF-16 and BOM files, quoted
   fields and `;` / `,` / tab delimiters are handled.
3. **Clock** — statement timestamps are broker server time: pick the broker's UTC offset on the
   import card (UTC+0 … UTC+3). EA spool files are always UTC and are never shifted.
4. **Accounts** — files named `deals_<login>.csv` go to the account whose MT5 login matches; all
   other imports go to the active account. Importing a statement fills empty login/server/broker
   fields from the report header. Re-importing a statement updates positions in place and keeps
   your journal notes, setup, emotion, rating and tags.
5. **Uninstalling the EA** — remove it from the chart and delete the spool file; nothing else is
   touched.

### Metric conventions

- `net = gross profit + commission + swap + fee` (MT5 profits are already net of nothing else;
  commissions/swaps are usually negative).
- Win rate = wins ÷ (wins + losses); breakeven trades (|pnl| ≤ 0.005) excluded from win rate but
  counted in total trades.
- Profit factor = gross win ÷ |gross loss|. Payoff = avg win ÷ |avg loss|.
- Expectancy = net P&L ÷ trades.
- R multiple = price move ÷ |entry − stop loss| (for longs and shorts).
- Max drawdown from the realized equity curve starting at `initial_balance`.
- Day buckets, weekday and local-hour stats use the configured timezone offset (default = system
  timezone; PKT = +300). Sessions use **UTC entry hour**: Asia 0–6, London 7–11, New York 12–20,
  After hours 21–23.
- Hold-time buckets: `< 5m`, `5–15m`, `15–30m`, `30m–1h`, `1–4h`, `4h+`.

## Roadmap

- **Done — MT5 sync**: pure-Rust live MT5 WebTerminal sync (auto + Sync now), local folder sync,
  MQL5 EA deal spool + HTML/CSV/JSONL importers, multi-account manager and sync activity log.
- **Done — insight engine**: Reports → Insights highlights worst/best weekday, session and setup,
  trades after 2+ straight losses, and losers held longer than winners ("you lose most on Fridays
  after 2 losses").
- **Next ideas**: what-if / evaluator simulation, playbooks, trade replay, multi-account comparison
  dashboard.

## License

MIT — see [LICENSE](LICENSE).
