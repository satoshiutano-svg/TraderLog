# TraderLog

**Local-first trading journal.** Pure Rust, one native desktop binary, your data stays on your PC.

TraderLog is a fast, private alternative to cloud journals like TraderVue, TradeZella and TraderSync —
no account, no subscription, no telemetry, no browser. Open the app, log your trades, see the numbers
that actually improve your trading.

```
┌─ TraderLog ──────────────────────────────────────────────────────────────┐
│  Dashboard   KPI cards · equity curve · P&L calendar · breakdowns        │
│  Trades      filter, search, virtualized table, journal + meta editor    │
│  Journal     daily notes, mood, 5-point rules checklist                  │
│  Reports     by symbol / setup / session / weekday / hour / hold time,   │
│              R-multiple distribution, risk & streak stats                │
│  Settings    starting balance, timezone, CSV export, demo reset          │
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
- **Reports** — full breakdown tables for 8 dimensions, R-multiple histogram, risk & streak stats.
- **Settings** — starting balance (drives return %, drawdown, equity curve), timezone offset
  (defaults to the system timezone, PKT = +300 min), CSV export, and a two-step reset that
  regenerates the demo data.
- **Demo data** — first launch seeds 180 days of realistic trades across 6 symbols (EURUSD, GBPUSD,
  XAUUSD, US30, BTCUSD, NAS100), 5 setups, emotions, tags and some journal entries so the app is
  never empty. Built-in deterministic generator, no network needed.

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
cargo test                   # unit tests: metrics, ingest, db, demo
```

Or use the helper scripts:

```bash
./run.sh                     # cargo run --release
./build.sh                   # cargo build --release + report binary path
```

### Install on Linux (.deb)

```bash
./package-deb.sh                                    # icons + release build + dist/traderlog_0.1.0_amd64.deb
sudo apt install ./dist/traderlog_0.1.0_amd64.deb   # binary, icon, menu entry, AppStream metadata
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

Schema (`PRAGMA user_version = 1`):

| Table | What |
| :--- | :--- |
| `accounts` | id, name, broker, currency, initial_balance, is_demo |
| `deals` | raw broker deals (MT5 ticket unique) — ready for the sync layer |
| `trades` | one row per closed position; `UNIQUE(account_id, position_id)`, upsert on re-import |
| `trade_meta` | setup, emotion, rating, note per trade |
| `tags`, `trade_tags` | many-to-many tags |
| `journal_entries` | date, note, mood, checklist JSON |
| `settings` | key/value (seeded flag, tz offset) |

The app loads trades into memory at startup, filters/metrics are pure Rust and recomputed on change.
SQLite is persistence only.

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

- **Phase 2 — MT5 sync**: MQL5 Expert Advisor writes deal events to a spool file (and/or exports the
  MT5 HTML/CSV report); TraderLog ingests deals with `ingest::build_trades` (handles partial fills,
  in/out, reversal, multi-deal positions) and upserts by position id.
- **v2 ideas**: what-if / evaluator simulation, insight engine ("you lose most on Fridays after
  2 losses"), playbooks, trade replay, multi-account dashboards.

## License

MIT — see [LICENSE](LICENSE).
