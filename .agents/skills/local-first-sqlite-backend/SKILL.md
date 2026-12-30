---
name: local-first-sqlite-backend
description: Local-first data layer in Rust with embedded SQLite (rusqlite bundled) — schema, migrations, WAL, upserts, transactions, load-into-memory analytics, pure metric computation and broker/CSV ingestion. Load before designing storage, ingest or business metrics for a desktop app.
---

# Local-first SQLite backend (rusqlite)

A desktop app owns its data: one SQLite file in the user's data dir, no server, no account, no
cloud. `rusqlite = { version = "0.44", features = ["bundled"] }` compiles SQLite into the binary,
so the user installs nothing.

## Data location

```rust
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "windows")] { if let Some(p) = std::env::var_os("APPDATA") { return PathBuf::from(p).join("AppName"); } }
    if let Some(p) = std::env::var_os("XDG_DATA_HOME") { if !p.is_empty() { return PathBuf::from(p).join("appname"); } }
    if let Some(h) = std::env::var_os("HOME") { return PathBuf::from(h).join(".local/share/appname"); }
    PathBuf::from(".appname")
}
```
Also honor an env override (`TRADERLOG_DB=/path/file.db`) so tests, demos and power users can point
at another file. Exports go to `<data_dir>/exports/`.

## Db wrapper

`pub struct Db { pub conn: Connection, pub path: PathBuf }`, `pub type DbResult<T> = Result<T, String>`.
`Db::open(path)`: `create_dir_all(parent)`, `Connection::open`, then
`PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;` and `execute_batch(SCHEMA)` (every statement
`CREATE TABLE IF NOT EXISTS` / `CREATE INDEX IF NOT EXISTS`, end with `PRAGMA user_version = 1;`).
Migrations later: read `PRAGMA user_version` and run `ALTER TABLE` steps in order.

## Schema patterns that age well

- Natural keys + `UNIQUE` for idempotent re-import: e.g. `trades UNIQUE(account_id, position_id)`,
  `deals ticket UNIQUE`. Upsert: `INSERT INTO ... ON CONFLICT(...) DO UPDATE SET ... RETURNING id`
  (SQLite 3.35+, bundled rusqlite supports it).
- Separate raw broker rows (`deals`) from derived domain rows (`trades`); journal/meta in
  `trade_meta` (1:1) and `tags`/`trade_tags` (N:N); daily notes in `journal_entries` (date unique,
  checklist as JSON string); `settings (key,value)` kv table.
- Money/price as `REAL`, timestamps as INTEGER UTC epoch milliseconds, booleans as INTEGER 0/1.
- Multi-statement writes (upsert many, save meta + tags) go in `self.conn.unchecked_transaction()`
  and `tx.commit()`. Use `INSERT OR IGNORE` for tag names.

## Architecture: SQLite for persistence, memory for analytics

- Load accounts, trades (joined with meta + tags), and journal at startup into plain `Vec<T>`.
- All filters/metrics/charts are pure functions over `&[Trade]` in `metrics.rs`, recomputed only
  when data or filter changes (`recompute()`), never per frame and never via SQL aggregates.
- Writes go through `Db` methods and then `reload()`; the DB is the source of truth.
- Row loading: one query for base rows + `HashMap` maps for tags, or grouped queries; avoid N+1.

## Pure metric rules (document conventions in code)

Write down and test every convention, because traders compare numbers across tools:
`net = gross + commission + swap + fee`; win rate excludes breakeven (|pnl| <= 0.005) from the
denominator; profit factor = gross win / |gross loss|; expectancy = net / trades; payoff = avg win /
|avg loss|; R = price move / |entry - sl| (direction-aware); max drawdown on realized equity from
initial balance (track peak, `dd = peak - equity`, `dd_pct = dd / peak`); day/weekday/hour buckets
use a configurable timezone offset (`ms + offset_mins * 60_000` then format as UTC-shifted local);
sessions by UTC hour — Asia 0-6, London 7-11, New York 12-20, After hours 21-23; hold-time buckets
`<5m, 5-15m, 15-30m, 30m-1h, 1-4h, 4h+`. Breakeven trades count in `total_trades` but not in
`wins`/`losses` or win-rate denominator. Streaks computed over closed trades sorted by close time.

## Ingestion (broker / CSV)

- Normalize raw rows into a `Deal` struct (ticket, position_id, time_ms, deal_type, entry, symbol,
  volume, price, profit, commission, swap, fee, sl, tp, magic, comment).
- `build_trades(&[Deal], account_id) -> Vec<Trade>`: group by position_id (fallback ticket), sort by
  time; entry deals open/add volume, `out`/`out_by` deals close; exit price = volume-weighted
  average of out deals; aggregate profit/commission/swap/fee; compute pips `(exit-entry)*dir/pip_size`
  and R multiple; status "closed" when volume in == volume out (handle reversal: leftover open
  becomes a new position). One position = one `Trade` row keyed by `(account_id, position_id)`.
- CSV export: RFC4180 escaping (`"` doubled, wrap fields containing `, " \n \r`), UTC timestamps
  `%Y-%m-%d %H:%M:%S`, empty string for None numbers. Test escaping with commas/quotes in notes.
- Write ingest tests: single entry+exit, scaling in/out, partial fills, reversal, empty position_id
  fallback, and idempotent double import.

## Safety

- Never log or export secrets; DB stays local. `wipe_all()` deletes child tables first and resets
  `sqlite_sequence` for wiped tables (explicit table list).
- Every feature gets at least one DB round-trip test on a temp file in `std::env::temp_dir()`.
