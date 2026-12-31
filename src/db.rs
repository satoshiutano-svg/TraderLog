//! SQLite storage (embedded, WAL mode) — the whole journal is one local file.

use crate::model::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub type DbResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Where the app keeps its data (Linux: ~/.local/share/traderlog, Windows: %APPDATA%/TraderLog).
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(p) = std::env::var_os("APPDATA") {
            return PathBuf::from(p).join("TraderLog");
        }
    }
    if let Some(p) = std::env::var_os("XDG_DATA_HOME") {
        if !p.is_empty() {
            return PathBuf::from(p).join("traderlog");
        }
    }
    if let Some(h) = std::env::var_os("HOME") {
        return PathBuf::from(h).join(".local/share/traderlog");
    }
    PathBuf::from(".traderlog")
}

pub fn default_db_path() -> PathBuf {
    data_dir().join("traderlog.db")
}

/// Read a single setting without opening the full app database (used at window
/// creation to restore the last normal window size). Read-only, never creates a file.
pub fn peek_setting(path: &Path, key: &str) -> Option<String> {
    let conn = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        params![key],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
}

/// Current schema (user_version = 2). All statements are idempotent so a
/// fresh DB and an already-migrated DB can both run it safely.
const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS accounts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  broker TEXT NOT NULL DEFAULT '',
  login TEXT NOT NULL DEFAULT '',
  server TEXT NOT NULL DEFAULT '',
  currency TEXT NOT NULL DEFAULT 'USD',
  initial_balance REAL NOT NULL DEFAULT 10000,
  is_demo INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS deals (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id INTEGER NOT NULL,
  ticket TEXT NOT NULL,
  position_id TEXT NOT NULL DEFAULT '',
  order_id TEXT NOT NULL DEFAULT '',
  time_ms INTEGER NOT NULL,
  deal_type TEXT NOT NULL,
  entry TEXT NOT NULL,
  symbol TEXT NOT NULL,
  volume REAL NOT NULL,
  price REAL NOT NULL,
  profit REAL NOT NULL DEFAULT 0,
  commission REAL NOT NULL DEFAULT 0,
  swap REAL NOT NULL DEFAULT 0,
  fee REAL NOT NULL DEFAULT 0,
  sl REAL,
  tp REAL,
  magic INTEGER NOT NULL DEFAULT 0,
  comment TEXT NOT NULL DEFAULT '',
  UNIQUE(account_id, ticket)
);
CREATE TABLE IF NOT EXISTS trades (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id INTEGER NOT NULL,
  position_id TEXT NOT NULL DEFAULT '',
  symbol TEXT NOT NULL,
  side TEXT NOT NULL,
  open_time INTEGER NOT NULL,
  close_time INTEGER NOT NULL DEFAULT 0,
  volume REAL NOT NULL,
  entry_price REAL NOT NULL,
  exit_price REAL NOT NULL DEFAULT 0,
  sl REAL,
  tp REAL,
  gross_profit REAL NOT NULL DEFAULT 0,
  commission REAL NOT NULL DEFAULT 0,
  swap REAL NOT NULL DEFAULT 0,
  fee REAL NOT NULL DEFAULT 0,
  pnl REAL NOT NULL DEFAULT 0,
  pips REAL,
  duration_secs INTEGER NOT NULL DEFAULT 0,
  r_multiple REAL,
  status TEXT NOT NULL DEFAULT 'closed',
  source TEXT NOT NULL DEFAULT ''
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_trades_pos ON trades(account_id, position_id);
CREATE INDEX IF NOT EXISTS idx_trades_close ON trades(close_time);
CREATE TABLE IF NOT EXISTS trade_meta (
  trade_id INTEGER PRIMARY KEY,
  setup TEXT,
  emotion TEXT,
  rating INTEGER,
  note TEXT
);
CREATE TABLE IF NOT EXISTS tags (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS trade_tags (
  trade_id INTEGER NOT NULL,
  tag_id INTEGER NOT NULL,
  PRIMARY KEY (trade_id, tag_id)
);
CREATE TABLE IF NOT EXISTS journal_entries (
  date TEXT PRIMARY KEY,
  note TEXT NOT NULL DEFAULT '',
  mood TEXT,
  checklist TEXT NOT NULL DEFAULT '[]',
  updated_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sync_events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  ts INTEGER NOT NULL,
  account_id INTEGER NOT NULL DEFAULT 0,
  kind TEXT NOT NULL DEFAULT '',
  source TEXT NOT NULL DEFAULT '',
  detail TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'ok',
  new_trades INTEGER NOT NULL DEFAULT 0,
  updated_trades INTEGER NOT NULL DEFAULT 0,
  deals INTEGER NOT NULL DEFAULT 0,
  skipped INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS sync_files (
  path TEXT PRIMARY KEY,
  account_id INTEGER NOT NULL,
  size INTEGER NOT NULL DEFAULT 0,
  mtime INTEGER NOT NULL DEFAULT 0,
  imported_at INTEGER NOT NULL DEFAULT 0,
  trades INTEGER NOT NULL DEFAULT 0
);
"#;

/// v1 → v2 tables: per-account deal tickets + sync tables. The additive columns
/// (`accounts.login`, `accounts.server`, `trades.source`) are added conditionally in
/// `Db::open` so a half-migrated database opens cleanly.
const MIGRATE_V1_V2: &str = r#"
BEGIN;
DROP TABLE IF EXISTS deals;
CREATE TABLE deals (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id INTEGER NOT NULL,
  ticket TEXT NOT NULL,
  position_id TEXT NOT NULL DEFAULT '',
  order_id TEXT NOT NULL DEFAULT '',
  time_ms INTEGER NOT NULL,
  deal_type TEXT NOT NULL,
  entry TEXT NOT NULL,
  symbol TEXT NOT NULL,
  volume REAL NOT NULL,
  price REAL NOT NULL,
  profit REAL NOT NULL DEFAULT 0,
  commission REAL NOT NULL DEFAULT 0,
  swap REAL NOT NULL DEFAULT 0,
  fee REAL NOT NULL DEFAULT 0,
  sl REAL,
  tp REAL,
  magic INTEGER NOT NULL DEFAULT 0,
  comment TEXT NOT NULL DEFAULT '',
  UNIQUE(account_id, ticket)
);
CREATE TABLE IF NOT EXISTS sync_events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  ts INTEGER NOT NULL,
  account_id INTEGER NOT NULL DEFAULT 0,
  kind TEXT NOT NULL DEFAULT '',
  source TEXT NOT NULL DEFAULT '',
  detail TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'ok',
  new_trades INTEGER NOT NULL DEFAULT 0,
  updated_trades INTEGER NOT NULL DEFAULT 0,
  deals INTEGER NOT NULL DEFAULT 0,
  skipped INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS sync_files (
  path TEXT PRIMARY KEY,
  account_id INTEGER NOT NULL,
  size INTEGER NOT NULL DEFAULT 0,
  mtime INTEGER NOT NULL DEFAULT 0,
  imported_at INTEGER NOT NULL DEFAULT 0,
  trades INTEGER NOT NULL DEFAULT 0
);
PRAGMA user_version = 2;
COMMIT;
"#;

/// True if `table` already has column `col` (used for idempotent migrations).
fn has_column(conn: &Connection, table: &str, col: &str) -> bool {
    let sql = format!("PRAGMA table_info({table})");
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return false;
    };
    let Ok(mut rows) = stmt.query([]) else {
        return false;
    };
    loop {
        match rows.next() {
            Ok(Some(row)) => {
                if row.get::<_, String>(1).map(|s| s == col).unwrap_or(false) {
                    return true;
                }
            }
            _ => return false,
        }
    }
}

pub struct Db {
    pub conn: Connection,
    pub path: PathBuf,
}

impl Db {
    pub fn open(path: impl AsRef<Path>) -> DbResult<Db> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(err)?;
            }
        }
        let conn = Connection::open(&path).map_err(err)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")
            .map_err(err)?;
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap_or(0);
        if version == 1 {
            for (table, col, ddl) in [
                ("accounts", "login", "ALTER TABLE accounts ADD COLUMN login TEXT NOT NULL DEFAULT '';"),
                ("accounts", "server", "ALTER TABLE accounts ADD COLUMN server TEXT NOT NULL DEFAULT '';"),
                ("trades", "source", "ALTER TABLE trades ADD COLUMN source TEXT NOT NULL DEFAULT '';"),
            ] {
                if !has_column(&conn, table, col) {
                    conn.execute_batch(ddl).map_err(err)?;
                }
            }
            conn.execute_batch(MIGRATE_V1_V2).map_err(err)?;
            conn.execute_batch("PRAGMA user_version = 2;").map_err(err)?;
        } else if version == 0 {
            conn.execute_batch(SCHEMA).map_err(err)?;
            conn.execute_batch("PRAGMA user_version = 2;").map_err(err)?;
        } else {
            // Already on v2+: make sure any additive table exists, never touch data.
            conn.execute_batch(SCHEMA).map_err(err)?;
        }
        Ok(Db { conn, path })
    }

    pub fn open_default() -> DbResult<Db> {
        if let Some(p) = std::env::var_os("TRADERLOG_DB") {
            if !p.is_empty() {
                return Db::open(p);
            }
        }
        Db::open(default_db_path())
    }

    // ---------- accounts ----------

    pub fn load_accounts(&self) -> Vec<Account> {
        let mut stmt = match self
            .conn
            .prepare("SELECT id, name, broker, login, server, currency, initial_balance, is_demo FROM accounts ORDER BY id")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |r| {
            Ok(Account {
                id: r.get(0)?,
                name: r.get(1)?,
                broker: r.get(2)?,
                login: r.get(3)?,
                server: r.get(4)?,
                currency: r.get(5)?,
                initial_balance: r.get(6)?,
                is_demo: r.get::<_, i64>(7)? != 0,
            })
        });
        match rows {
            Ok(it) => it.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn insert_account(&self, a: &Account) -> DbResult<i64> {
        self.conn
            .execute(
                "INSERT INTO accounts (name, broker, login, server, currency, initial_balance, is_demo, created_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    a.name,
                    a.broker,
                    a.login,
                    a.server,
                    a.currency,
                    a.initial_balance,
                    a.is_demo as i64,
                    crate::metrics::now_ms()
                ],
            )
            .map_err(err)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_account(&self, a: &Account) -> DbResult<()> {
        self.conn
            .execute(
                "UPDATE accounts SET name=?1, broker=?2, login=?3, server=?4, currency=?5,
                   initial_balance=?6, is_demo=?7 WHERE id=?8",
                params![
                    a.name,
                    a.broker,
                    a.login,
                    a.server,
                    a.currency,
                    a.initial_balance,
                    a.is_demo as i64,
                    a.id
                ],
            )
            .map_err(err)?;
        Ok(())
    }

    pub fn update_account_balance(&self, account_id: i64, initial_balance: f64) -> DbResult<()> {
        self.conn
            .execute(
                "UPDATE accounts SET initial_balance = ?1 WHERE id = ?2",
                params![initial_balance, account_id],
            )
            .map_err(err)?;
        Ok(())
    }

    /// Delete an account and every row that belongs to it (journal entries are global).
    pub fn delete_account(&self, account_id: i64) -> DbResult<()> {
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        tx.execute(
            "DELETE FROM trade_tags WHERE trade_id IN (SELECT id FROM trades WHERE account_id = ?1)",
            params![account_id],
        )
        .map_err(err)?;
        tx.execute(
            "DELETE FROM trade_meta WHERE trade_id IN (SELECT id FROM trades WHERE account_id = ?1)",
            params![account_id],
        )
        .map_err(err)?;
        tx.execute("DELETE FROM trades WHERE account_id = ?1", params![account_id])
            .map_err(err)?;
        tx.execute("DELETE FROM deals WHERE account_id = ?1", params![account_id])
            .map_err(err)?;
        tx.execute("DELETE FROM sync_files WHERE account_id = ?1", params![account_id])
            .map_err(err)?;
        tx.execute("DELETE FROM sync_events WHERE account_id = ?1", params![account_id])
            .map_err(err)?;
        tx.execute("DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM trade_tags)", [])
            .map_err(err)?;
        tx.execute("DELETE FROM accounts WHERE id = ?1", params![account_id])
            .map_err(err)?;
        tx.commit().map_err(err)
    }

    /// Closed-trade count per account id.
    pub fn account_trade_counts(&self) -> HashMap<i64, i64> {
        let mut out = HashMap::new();
        if let Ok(mut stmt) = self
            .conn
            .prepare("SELECT account_id, COUNT(*) FROM trades WHERE status='closed' GROUP BY account_id")
        {
            if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
                for (id, n) in rows.flatten() {
                    out.insert(id, n);
                }
            }
        }
        out
    }

    // ---------- trades ----------

    pub fn load_trades(&self) -> Vec<Trade> {
        let mut tags_map: HashMap<i64, Vec<String>> = HashMap::new();
        if let Ok(mut stmt) = self.conn.prepare(
            "SELECT tt.trade_id, tg.name FROM trade_tags tt JOIN tags tg ON tg.id = tt.tag_id ORDER BY tg.name",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) {
                for row in rows.flatten() {
                    tags_map.entry(row.0).or_default().push(row.1);
                }
            }
        }

        let sql = "SELECT t.id, t.account_id, t.position_id, t.symbol, t.side, t.open_time, t.close_time,
                          t.volume, t.entry_price, t.exit_price, t.sl, t.tp, t.gross_profit, t.commission,
                          t.swap, t.fee, t.pnl, t.pips, t.duration_secs, t.r_multiple, t.status, t.source,
                          m.setup, m.emotion, m.rating, m.note
                   FROM trades t LEFT JOIN trade_meta m ON m.trade_id = t.id
                   ORDER BY t.open_time, t.id";
        let mut stmt = match self.conn.prepare(sql) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let mapped = stmt.query_map([], |r| {
            let id: i64 = r.get(0)?;
            Ok(Trade {
                id,
                account_id: r.get(1)?,
                position_id: r.get(2)?,
                symbol: r.get(3)?,
                side: Side::parse(&r.get::<_, String>(4)?),
                open_time: r.get(5)?,
                close_time: r.get(6)?,
                volume: r.get(7)?,
                entry_price: r.get(8)?,
                exit_price: r.get(9)?,
                sl: r.get(10)?,
                tp: r.get(11)?,
                gross_profit: r.get(12)?,
                commission: r.get(13)?,
                swap: r.get(14)?,
                fee: r.get(15)?,
                pnl: r.get(16)?,
                pips: r.get(17)?,
                duration_secs: r.get(18)?,
                r_multiple: r.get(19)?,
                status: r.get(20)?,
                source: r.get(21)?,
                setup: r.get(22)?,
                emotion: r.get(23)?,
                rating: r.get(24)?,
                note: r.get(25)?,
                tags: Vec::new(),
            })
        });
        let mut out: Vec<Trade> = match mapped {
            Ok(it) => it.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        };
        for t in &mut out {
            if let Some(tags) = tags_map.get(&t.id) {
                t.tags = tags.clone();
            }
        }
        out
    }

    pub fn upsert_trade(&self, t: &Trade) -> DbResult<i64> {
        let sql = "INSERT INTO trades (account_id, position_id, symbol, side, open_time, close_time, volume,
                     entry_price, exit_price, sl, tp, gross_profit, commission, swap, fee, pnl, pips,
                     duration_secs, r_multiple, status, source)
                   VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21)
                   ON CONFLICT(account_id, position_id) DO UPDATE SET
                     symbol=excluded.symbol, side=excluded.side, open_time=excluded.open_time,
                     close_time=excluded.close_time, volume=excluded.volume, entry_price=excluded.entry_price,
                     exit_price=excluded.exit_price, sl=excluded.sl, tp=excluded.tp,
                     gross_profit=excluded.gross_profit, commission=excluded.commission, swap=excluded.swap,
                     fee=excluded.fee, pnl=excluded.pnl, pips=excluded.pips,
                     duration_secs=excluded.duration_secs, r_multiple=excluded.r_multiple, status=excluded.status,
                     source=CASE WHEN excluded.source <> '' THEN excluded.source ELSE trades.source END
                   RETURNING id";
        self.conn
            .query_row(
                sql,
                params![
                    t.account_id,
                    t.position_id,
                    t.symbol,
                    t.side.as_str(),
                    t.open_time,
                    t.close_time,
                    t.volume,
                    t.entry_price,
                    t.exit_price,
                    t.sl,
                    t.tp,
                    t.gross_profit,
                    t.commission,
                    t.swap,
                    t.fee,
                    t.pnl,
                    t.pips,
                    t.duration_secs,
                    t.r_multiple,
                    t.status,
                    t.source
                ],
                |r| r.get::<_, i64>(0),
            )
            .map_err(err)
    }

    pub fn upsert_trades(&self, trades: &[Trade]) -> DbResult<()> {
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        for t in trades {
            self.upsert_trade(t)?;
        }
        tx.commit().map_err(err)
    }

    /// Row id of a trade by its broker position id (used to attach imported journal meta).
    pub fn trade_id_for_position(&self, account_id: i64, position_id: &str) -> Option<i64> {
        self.conn
            .query_row(
                "SELECT id FROM trades WHERE account_id = ?1 AND position_id = ?2",
                params![account_id, position_id],
                |r| r.get::<_, i64>(0),
            )
            .ok()
    }

    /// Position ids already stored for an account.
    pub fn position_ids(&self, account_id: i64) -> DbResult<std::collections::HashSet<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT position_id FROM trades WHERE account_id = ?1")
            .map_err(err)?;
        let rows = stmt
            .query_map(params![account_id], |r| r.get::<_, String>(0))
            .map_err(err)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    // ---------- deals (MT5 raw history, source of truth for spool sync) ----------

    /// Newest deal time stored for an account (Unix milliseconds), if any. Used to ask
    /// the live worker for only newer deals instead of the full history every refresh.
    pub fn max_deal_time_ms(&self, account_id: i64) -> Option<i64> {
        self.conn
            .query_row(
                "SELECT MAX(time_ms) FROM deals WHERE account_id = ?1",
                params![account_id],
                |r| r.get::<_, Option<i64>>(0),
            )
            .ok()
            .flatten()
    }

    /// Sum of realized P&L over the account's closed trades (same rule as
    /// `Trade::is_closed`: status "closed" and a non-zero close time).
    pub fn account_closed_pnl(&self, account_id: i64) -> f64 {
        self.conn
            .query_row(
                "SELECT COALESCE(SUM(pnl), 0.0) FROM trades
                 WHERE account_id = ?1 AND status = 'closed' AND close_time > 0",
                params![account_id],
                |r| r.get::<_, f64>(0),
            )
            .unwrap_or(0.0)
    }

    pub fn load_deals(&self, account_id: i64) -> Vec<crate::ingest::Deal> {
        use crate::ingest::Deal;
        let mut out = Vec::new();
        let mut stmt = match self.conn.prepare(
            "SELECT ticket, position_id, order_id, time_ms, deal_type, entry, symbol, volume, price,
                    profit, commission, swap, fee, sl, tp, magic, comment
             FROM deals WHERE account_id = ?1 ORDER BY time_ms, id",
        ) {
            Ok(s) => s,
            Err(_) => return out,
        };
        let rows = stmt.query_map(params![account_id], |r| {
            Ok(Deal {
                ticket: r.get(0)?,
                position_id: r.get(1)?,
                order_id: r.get(2)?,
                time_ms: r.get(3)?,
                deal_type: r.get(4)?,
                entry: r.get(5)?,
                symbol: r.get(6)?,
                volume: r.get(7)?,
                price: r.get(8)?,
                profit: r.get(9)?,
                commission: r.get(10)?,
                swap: r.get(11)?,
                fee: r.get(12)?,
                sl: r.get(13)?,
                tp: r.get(14)?,
                magic: r.get(15)?,
                comment: r.get(16)?,
            })
        });
        if let Ok(it) = rows {
            out.extend(it.filter_map(|r| r.ok()));
        }
        out
    }

    /// Insert raw deals, ignoring tickets already stored for this account.
    /// Returns `(new_deals, position_keys_touched)` where a position key is the
    /// position id (or the deal ticket when the broker left position id empty).
    pub fn insert_deals(
        &self,
        account_id: i64,
        deals: &[crate::ingest::Deal],
    ) -> DbResult<(usize, Vec<String>)> {
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        let mut inserted = 0usize;
        let mut keys: Vec<String> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR IGNORE INTO deals (account_id, ticket, position_id, order_id, time_ms,
                       deal_type, entry, symbol, volume, price, profit, commission, swap, fee, sl, tp,
                       magic, comment)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
                )
                .map_err(err)?;
            for d in deals {
                let n = stmt
                    .execute(params![
                        account_id,
                        d.ticket,
                        d.position_id,
                        d.order_id,
                        d.time_ms,
                        d.deal_type,
                        d.entry,
                        d.symbol,
                        d.volume,
                        d.price,
                        d.profit,
                        d.commission,
                        d.swap,
                        d.fee,
                        d.sl,
                        d.tp,
                        d.magic,
                        d.comment
                    ])
                    .map_err(err)?;
                if n > 0 {
                    inserted += 1;
                    let key = if d.position_id.is_empty() {
                        d.ticket.clone()
                    } else {
                        d.position_id.clone()
                    };
                    if seen.insert(key.clone()) {
                        keys.push(key);
                    }
                }
            }
        }
        tx.commit().map_err(err)?;
        Ok((inserted, keys))
    }

    // ---------- sync log + file fingerprints ----------

    pub fn add_sync_event(&self, e: &SyncEvent) -> DbResult<()> {
        self.conn
            .execute(
                "INSERT INTO sync_events (ts, account_id, kind, source, detail, status, new_trades,
                   updated_trades, deals, skipped)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![
                    e.ts,
                    e.account_id,
                    e.kind,
                    e.source,
                    e.detail,
                    e.status,
                    e.new_trades,
                    e.updated_trades,
                    e.deals,
                    e.skipped
                ],
            )
            .map_err(err)?;
        Ok(())
    }

    pub fn load_sync_events(&self, limit: usize) -> Vec<SyncEvent> {
        let mut out = Vec::new();
        let mut stmt = match self.conn.prepare(
            "SELECT id, ts, account_id, kind, source, detail, status, new_trades, updated_trades,
                    deals, skipped
             FROM sync_events ORDER BY id DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return out,
        };
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(SyncEvent {
                id: r.get(0)?,
                ts: r.get(1)?,
                account_id: r.get(2)?,
                kind: r.get(3)?,
                source: r.get(4)?,
                detail: r.get(5)?,
                status: r.get(6)?,
                new_trades: r.get(7)?,
                updated_trades: r.get(8)?,
                deals: r.get(9)?,
                skipped: r.get(10)?,
            })
        });
        if let Ok(it) = rows {
            out.extend(it.filter_map(|r| r.ok()));
        }
        out
    }

    pub fn clear_sync_events(&self) -> DbResult<()> {
        self.conn
            .execute("DELETE FROM sync_events", [])
            .map_err(err)?;
        Ok(())
    }

    pub fn load_sync_files(&self) -> HashMap<String, SyncFile> {
        let mut out = HashMap::new();
        let mut stmt = match self.conn.prepare(
            "SELECT path, account_id, size, mtime, imported_at, trades FROM sync_files",
        ) {
            Ok(s) => s,
            Err(_) => return out,
        };
        let rows = stmt.query_map([], |r| {
            Ok(SyncFile {
                path: r.get(0)?,
                account_id: r.get(1)?,
                size: r.get(2)?,
                mtime: r.get(3)?,
                imported_at: r.get(4)?,
                trades: r.get(5)?,
            })
        });
        if let Ok(it) = rows {
            for f in it.flatten() {
                out.insert(f.path.clone(), f);
            }
        }
        out
    }

    pub fn save_sync_file(&self, f: &SyncFile) -> DbResult<()> {
        self.conn
            .execute(
                "INSERT INTO sync_files (path, account_id, size, mtime, imported_at, trades)
                 VALUES (?1,?2,?3,?4,?5,?6)
                 ON CONFLICT(path) DO UPDATE SET account_id=excluded.account_id, size=excluded.size,
                   mtime=excluded.mtime, imported_at=excluded.imported_at, trades=excluded.trades",
                params![f.path, f.account_id, f.size, f.mtime, f.imported_at, f.trades],
            )
            .map_err(err)?;
        Ok(())
    }

    // ---------- journal layer ----------

    pub fn save_meta(
        &self,
        trade_id: i64,
        setup: Option<&str>,
        emotion: Option<&str>,
        rating: Option<i64>,
        note: Option<&str>,
        tags: &[String],
    ) -> DbResult<()> {
        let clean_setup = setup.map(str::trim).filter(|s| !s.is_empty());
        let clean_emotion = emotion.map(str::trim).filter(|s| !s.is_empty());
        let clean_note = note.map(str::trim).filter(|s| !s.is_empty());

        let tx = self.conn.unchecked_transaction().map_err(err)?;
        tx.execute(
            "INSERT INTO trade_meta (trade_id, setup, emotion, rating, note) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(trade_id) DO UPDATE SET setup=excluded.setup, emotion=excluded.emotion,
               rating=excluded.rating, note=excluded.note",
            params![trade_id, clean_setup, clean_emotion, rating, clean_note],
        )
        .map_err(err)?;
        tx.execute("DELETE FROM trade_tags WHERE trade_id = ?1", params![trade_id])
            .map_err(err)?;
        let mut seen: Vec<String> = Vec::new();
        for raw in tags {
            let name = raw.trim();
            if name.is_empty() || seen.iter().any(|s| s.eq_ignore_ascii_case(name)) {
                continue;
            }
            seen.push(name.to_string());
            tx.execute("INSERT OR IGNORE INTO tags (name) VALUES (?1)", params![name])
                .map_err(err)?;
            let tag_id: i64 = tx
                .query_row("SELECT id FROM tags WHERE name = ?1", params![name], |r| r.get(0))
                .map_err(err)?;
            tx.execute(
                "INSERT OR IGNORE INTO trade_tags (trade_id, tag_id) VALUES (?1, ?2)",
                params![trade_id, tag_id],
            )
            .map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    pub fn load_journal(&self) -> Vec<JournalEntry> {
        let mut out = Vec::new();
        let mut stmt = match self
            .conn
            .prepare("SELECT date, note, mood, checklist, updated_at FROM journal_entries ORDER BY date DESC")
        {
            Ok(s) => s,
            Err(_) => return out,
        };
        let rows = stmt.query_map([], |r| {
            let checklist_txt: String = r.get(3)?;
            Ok(JournalEntry {
                date: r.get(0)?,
                note: r.get(1)?,
                mood: r.get(2)?,
                checklist: serde_json::from_str::<Vec<bool>>(&checklist_txt).unwrap_or_default(),
                updated_at: r.get(4)?,
            })
        });
        if let Ok(it) = rows {
            out.extend(it.filter_map(|r| r.ok()));
        }
        out
    }

    pub fn save_journal(&self, e: &JournalEntry) -> DbResult<()> {
        let checklist = serde_json::to_string(&e.checklist).unwrap_or_else(|_| "[]".into());
        self.conn
            .execute(
                "INSERT INTO journal_entries (date, note, mood, checklist, updated_at) VALUES (?1,?2,?3,?4,?5)
                 ON CONFLICT(date) DO UPDATE SET note=excluded.note, mood=excluded.mood,
                   checklist=excluded.checklist, updated_at=excluded.updated_at",
                params![e.date, e.note, e.mood, checklist, e.updated_at],
            )
            .map_err(err)?;
        Ok(())
    }

    /// Delete a single trade (and its journal metadata / tag links).
    pub fn delete_trade(&self, trade_id: i64) -> DbResult<()> {
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        tx.execute("DELETE FROM trade_tags WHERE trade_id = ?1", params![trade_id])
            .map_err(err)?;
        tx.execute("DELETE FROM trade_meta WHERE trade_id = ?1", params![trade_id])
            .map_err(err)?;
        tx.execute("DELETE FROM trades WHERE id = ?1", params![trade_id])
            .map_err(err)?;
        tx.execute("DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM trade_tags)", [])
            .map_err(err)?;
        tx.commit().map_err(err)
    }

    /// Remove one journal entry (used by "Clear entry").
    pub fn delete_journal(&self, date: &str) -> DbResult<()> {
        self.conn
            .execute("DELETE FROM journal_entries WHERE date = ?1", params![date])
            .map_err(err)?;
        Ok(())
    }

    // ---------- settings ----------

    pub fn get_setting(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key = ?1", params![key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> DbResult<()> {
        self.conn
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(err)?;
        Ok(())
    }

    /// Delete all rows (used by "Reset demo data").
    pub fn wipe_all(&self) -> DbResult<()> {
        self.conn
            .execute_batch(
                "DELETE FROM trade_tags; DELETE FROM tags; DELETE FROM trade_meta; DELETE FROM trades;
                 DELETE FROM deals; DELETE FROM journal_entries; DELETE FROM accounts;
                 DELETE FROM sync_events; DELETE FROM sync_files;
                 DELETE FROM sqlite_sequence WHERE name IN ('accounts','trades','tags','deals','sync_events');
                 DELETE FROM settings;",
            )
            .map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_db(name: &str) -> Db {
        let p = std::env::temp_dir().join(format!("traderlog_test_{}_{}.db", name, std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).expect("open db")
    }

    fn sample_trade(pos: &str) -> Trade {
        Trade {
            account_id: 1,
            position_id: pos.into(),
            symbol: "EURUSD".into(),
            side: Side::Long,
            open_time: 1_767_225_600_000,
            close_time: 1_767_229_200_000,
            volume: 0.1,
            entry_price: 1.1,
            exit_price: 1.102,
            pnl: 20.0,
            status: "closed".into(),
            ..Default::default()
        }
    }

    #[test]
    fn trade_roundtrip_upsert_and_meta() {
        let db = tmp_db("roundtrip");
        let id = db.upsert_trade(&sample_trade("p1")).unwrap();
        let id2 = db.upsert_trade(&sample_trade("p1")).unwrap();
        assert_eq!(id, id2, "upsert must keep the same row");
        assert_eq!(db.load_trades().len(), 1);

        db.save_meta(id, Some(" ORB "), Some("Calm"), Some(4), Some(" nice entry "), &["A+".into(), "News".into(), "a+".into()]).unwrap();
        let trades = db.load_trades();
        assert_eq!(trades.len(), 1);
        let t = &trades[0];
        assert_eq!(t.setup.as_deref(), Some("ORB"));
        assert_eq!(t.emotion.as_deref(), Some("Calm"));
        assert_eq!(t.rating, Some(4));
        assert_eq!(t.note.as_deref(), Some("nice entry"));
        assert_eq!(t.tags, vec!["A+".to_string(), "News".to_string()]);

        // overwrite meta and tags
        db.save_meta(id, None, None, None, None, &["Only".into()]).unwrap();
        let t2 = &db.load_trades()[0];
        assert!(t2.setup.is_none());
        assert_eq!(t2.tags, vec!["Only".to_string()]);

        let _ = std::fs::remove_file(&db.path);
    }

    #[test]
    fn journal_and_settings_roundtrip() {
        let db = tmp_db("journal");
        let e = JournalEntry {
            date: "2026-12-29".into(),
            note: "Good discipline today".into(),
            mood: Some("Focused".into()),
            checklist: vec![true, false, true],
            updated_at: 123,
        };
        db.save_journal(&e).unwrap();
        let list = db.load_journal();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].checklist, vec![true, false, true]);
        assert_eq!(list[0].mood.as_deref(), Some("Focused"));

        db.set_setting("tz_offset_mins", "300").unwrap();
        assert_eq!(db.get_setting("tz_offset_mins").as_deref(), Some("300"));
        db.set_setting("tz_offset_mins", "0").unwrap();
        assert_eq!(db.get_setting("tz_offset_mins").as_deref(), Some("0"));
        assert!(db.get_setting("missing").is_none());

        db.wipe_all().unwrap();
        assert!(db.load_trades().is_empty());
        assert!(db.load_journal().is_empty());
        let _ = std::fs::remove_file(&db.path);
    }

    #[test]
    fn delete_trade_journal_and_peek_setting() {
        let db = tmp_db("deletes");
        let id = db.upsert_trade(&sample_trade("p1")).unwrap();
        db.save_meta(id, Some("ORB"), Some("Calm"), Some(4), Some("note"), &["A+".into()]).unwrap();
        db.delete_trade(id).unwrap();
        assert!(db.load_trades().is_empty());
        let tags: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM tags", [], |r| r.get(0))
            .unwrap();
        assert_eq!(tags, 0, "orphan tags are cleaned up");

        db.save_journal(&JournalEntry {
            date: "2026-12-30".into(),
            note: "x".into(),
            mood: None,
            checklist: vec![],
            updated_at: 1,
        })
        .unwrap();
        db.delete_journal("2026-12-30").unwrap();
        assert!(db.load_journal().is_empty());

        db.set_setting("win_w", "1440").unwrap();
        assert_eq!(peek_setting(&db.path, "win_w").as_deref(), Some("1440"));
        assert_eq!(peek_setting(&db.path, "missing"), None);
        assert_eq!(peek_setting(&db.path.with_file_name("nope_missing.db"), "win_w"), None);
        let _ = std::fs::remove_file(&db.path);
    }

    #[test]
    fn migrates_v1_database_and_keeps_data() {
        let p = std::env::temp_dir().join(format!("traderlog_test_mig_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        {
            let conn = Connection::open(&p).unwrap();
            conn.execute_batch(
                "CREATE TABLE accounts (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
                   broker TEXT NOT NULL DEFAULT '', currency TEXT NOT NULL DEFAULT 'USD',
                   initial_balance REAL NOT NULL DEFAULT 10000, is_demo INTEGER NOT NULL DEFAULT 0,
                   created_at INTEGER NOT NULL DEFAULT 0);
                 CREATE TABLE deals (id INTEGER PRIMARY KEY AUTOINCREMENT, account_id INTEGER NOT NULL,
                   ticket TEXT NOT NULL UNIQUE, position_id TEXT NOT NULL DEFAULT '',
                   order_id TEXT NOT NULL DEFAULT '', time_ms INTEGER NOT NULL, deal_type TEXT NOT NULL,
                   entry TEXT NOT NULL, symbol TEXT NOT NULL, volume REAL NOT NULL, price REAL NOT NULL,
                   profit REAL NOT NULL DEFAULT 0, commission REAL NOT NULL DEFAULT 0,
                   swap REAL NOT NULL DEFAULT 0, fee REAL NOT NULL DEFAULT 0, sl REAL, tp REAL,
                   magic INTEGER NOT NULL DEFAULT 0, comment TEXT NOT NULL DEFAULT '');
                 CREATE TABLE trades (id INTEGER PRIMARY KEY AUTOINCREMENT, account_id INTEGER NOT NULL,
                   position_id TEXT NOT NULL DEFAULT '', symbol TEXT NOT NULL, side TEXT NOT NULL,
                   open_time INTEGER NOT NULL, close_time INTEGER NOT NULL DEFAULT 0,
                   volume REAL NOT NULL, entry_price REAL NOT NULL, exit_price REAL NOT NULL DEFAULT 0,
                   sl REAL, tp REAL, gross_profit REAL NOT NULL DEFAULT 0,
                   commission REAL NOT NULL DEFAULT 0, swap REAL NOT NULL DEFAULT 0,
                   fee REAL NOT NULL DEFAULT 0, pnl REAL NOT NULL DEFAULT 0, pips REAL,
                   duration_secs INTEGER NOT NULL DEFAULT 0, r_multiple REAL,
                   status TEXT NOT NULL DEFAULT 'closed');
                 CREATE UNIQUE INDEX idx_trades_pos ON trades(account_id, position_id);
                 CREATE TABLE trade_meta (trade_id INTEGER PRIMARY KEY, setup TEXT, emotion TEXT,
                   rating INTEGER, note TEXT);
                 CREATE TABLE tags (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE);
                 CREATE TABLE trade_tags (trade_id INTEGER NOT NULL, tag_id INTEGER NOT NULL,
                   PRIMARY KEY (trade_id, tag_id));
                 CREATE TABLE journal_entries (date TEXT PRIMARY KEY, note TEXT NOT NULL DEFAULT '',
                   mood TEXT, checklist TEXT NOT NULL DEFAULT '[]',
                   updated_at INTEGER NOT NULL DEFAULT 0);
                 CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO accounts (name, broker, currency, initial_balance, is_demo)
                   VALUES ('Old Account', 'Broker', 'USD', 5000, 0);
                 INSERT INTO trades (account_id, position_id, symbol, side, open_time, close_time,
                   volume, entry_price, exit_price, pnl, status)
                   VALUES (1, 'p1', 'EURUSD', 'long', 1000, 2000, 0.1, 1.1, 1.11, 100, 'closed');
                 INSERT INTO trade_meta (trade_id, setup, note) VALUES (1, 'ORB', 'kept');
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let db = Db::open(&p).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 2);
        let accounts = db.load_accounts();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].name, "Old Account");
        assert_eq!(accounts[0].login, "");
        let trades = db.load_trades();
        assert_eq!(trades.len(), 1);
        assert_eq!(trades[0].setup.as_deref(), Some("ORB"));
        assert_eq!(trades[0].source, "");
        // new per-account ticket uniqueness works (same ticket on two accounts)
        let deals = vec![
            crate::ingest::Deal {
                ticket: "77".into(),
                position_id: "p9".into(),
                time_ms: 1,
                deal_type: "buy".into(),
                entry: "in".into(),
                symbol: "XAUUSD".into(),
                volume: 0.1,
                price: 1.0,
                ..Default::default()
            },
        ];
        db.insert_deals(1, &deals).unwrap();
        let mut d2 = deals.clone();
        d2[0].position_id = "p10".into();
        db.insert_deals(2, &d2).unwrap();
        assert_eq!(db.load_deals(1).len(), 1);
        assert_eq!(db.load_deals(2).len(), 1);
        // A database whose columns were added but version stayed 1 must reopen cleanly.
        db.conn.execute_batch("PRAGMA user_version = 1;").unwrap();
        drop(db);
        let db = Db::open(&p).unwrap();
        let v2: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v2, 2);
        assert_eq!(db.load_accounts().len(), 1);
        drop(db);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn account_crud_deals_and_sync_log() {
        let db = tmp_db("accounts");
        let a = Account {
            name: "Exness Live".into(),
            broker: "Exness".into(),
            login: "123456".into(),
            server: "Exness-MT5Real8".into(),
            currency: "USD".into(),
            initial_balance: 1000.0,
            is_demo: false,
            ..Default::default()
        };
        let id = db.insert_account(&a).unwrap();
        let mut loaded = db.load_accounts();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].login, "123456");
        assert_eq!(loaded[0].server, "Exness-MT5Real8");
        let mut upd = loaded.remove(0);
        upd.name = "Renamed".into();
        upd.initial_balance = 2500.0;
        db.update_account(&upd).unwrap();
        assert_eq!(db.load_accounts()[0].name, "Renamed");
        assert_eq!(db.load_accounts()[0].initial_balance, 2500.0);

        let trades = vec![sample_trade("p1"), sample_trade("p2")];
        let tr: Vec<Trade> = trades
            .into_iter()
            .map(|mut t| {
                t.account_id = id;
                t
            })
            .collect();
        db.upsert_trades(&tr).unwrap();
        assert_eq!(db.account_trade_counts().get(&id).copied(), Some(2));

        let deals: Vec<crate::ingest::Deal> = vec![
            crate::ingest::Deal {
                ticket: "1".into(),
                position_id: "pos1".into(),
                time_ms: 100,
                deal_type: "buy".into(),
                entry: "in".into(),
                symbol: "EURUSD".into(),
                volume: 0.1,
                price: 1.1,
                ..Default::default()
            },
            crate::ingest::Deal {
                ticket: "2".into(),
                position_id: "pos1".into(),
                time_ms: 200,
                deal_type: "sell".into(),
                entry: "out".into(),
                symbol: "EURUSD".into(),
                volume: 0.1,
                price: 1.11,
                profit: 100.0,
                ..Default::default()
            },
        ];
        let (n, keys) = db.insert_deals(id, &deals).unwrap();
        assert_eq!(n, 2);
        assert_eq!(keys, vec!["pos1".to_string()]);
        let (n2, keys2) = db.insert_deals(id, &deals).unwrap();
        assert_eq!(n2, 0);
        assert!(keys2.is_empty());

        let ev = SyncEvent {
            ts: 123,
            account_id: id,
            kind: "Manual".into(),
            source: "MT5 deals CSV".into(),
            detail: "deals.csv".into(),
            status: "ok".into(),
            new_trades: 1,
            ..Default::default()
        };
        db.add_sync_event(&ev).unwrap();
        let evs = db.load_sync_events(10);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].new_trades, 1);
        assert_eq!(evs[0].detail, "deals.csv");
        db.clear_sync_events().unwrap();
        assert!(db.load_sync_events(10).is_empty());

        db.delete_account(id).unwrap();
        assert!(db.load_accounts().is_empty());
        assert!(db.load_trades().is_empty());
        assert!(db.load_deals(id).is_empty());
        assert!(db.load_sync_events(10).is_empty());
        let _ = std::fs::remove_file(&db.path);
    }

    #[test]
    fn account_pnl_sums_only_closed_trades_and_tracks_newest_deal() {
        let db = tmp_db("pnl_highwater");
        let a = Account {
            name: "Live".into(),
            ..Default::default()
        };
        let id = db.insert_account(&a).unwrap();
        let other = db.insert_account(&a).unwrap();
        // Empty account sums to zero; no deals yet.
        assert_eq!(db.account_closed_pnl(id), 0.0);
        assert_eq!(db.max_deal_time_ms(id), None);

        let mut t1 = sample_trade("p1");
        t1.account_id = id;
        t1.pnl = 35.5;
        let mut t2 = sample_trade("p2");
        t2.account_id = id;
        t2.pnl = -10.25;
        let mut open = sample_trade("p3");
        open.account_id = id;
        open.status = "open".into();
        open.close_time = 0;
        open.pnl = 999.0;
        let mut foreign = sample_trade("p4");
        foreign.account_id = other;
        foreign.pnl = 500.0;
        db.upsert_trades(&[t1, t2, open, foreign]).unwrap();
        assert!((db.account_closed_pnl(id) - 25.25).abs() < 1e-9);

        let deals: Vec<crate::ingest::Deal> = vec![
            crate::ingest::Deal {
                ticket: "d1".into(),
                time_ms: 1_700_000_000_000,
                ..Default::default()
            },
            crate::ingest::Deal {
                ticket: "d2".into(),
                time_ms: 1_700_000_600_000,
                ..Default::default()
            },
        ];
        db.insert_deals(id, &deals).unwrap();
        assert_eq!(db.max_deal_time_ms(id), Some(1_700_000_600_000));
        assert_eq!(db.max_deal_time_ms(other), None);
        let path = db.path.clone();
        drop(db);
        let _ = std::fs::remove_file(&path);
    }
}
