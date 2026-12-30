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

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS accounts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  broker TEXT NOT NULL DEFAULT '',
  currency TEXT NOT NULL DEFAULT 'USD',
  initial_balance REAL NOT NULL DEFAULT 10000,
  is_demo INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS deals (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id INTEGER NOT NULL,
  ticket TEXT NOT NULL UNIQUE,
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
  comment TEXT NOT NULL DEFAULT ''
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
  status TEXT NOT NULL DEFAULT 'closed'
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
PRAGMA user_version = 1;
"#;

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
        conn.execute_batch(SCHEMA).map_err(err)?;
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
            .prepare("SELECT id, name, broker, currency, initial_balance, is_demo FROM accounts ORDER BY id")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |r| {
            Ok(Account {
                id: r.get(0)?,
                name: r.get(1)?,
                broker: r.get(2)?,
                currency: r.get(3)?,
                initial_balance: r.get(4)?,
                is_demo: r.get::<_, i64>(5)? != 0,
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
                "INSERT INTO accounts (name, broker, currency, initial_balance, is_demo, created_at) VALUES (?1,?2,?3,?4,?5,?6)",
                params![a.name, a.broker, a.currency, a.initial_balance, a.is_demo as i64, crate::metrics::now_ms()],
            )
            .map_err(err)?;
        Ok(self.conn.last_insert_rowid())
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
                          t.swap, t.fee, t.pnl, t.pips, t.duration_secs, t.r_multiple, t.status,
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
                setup: r.get(21)?,
                emotion: r.get(22)?,
                rating: r.get(23)?,
                note: r.get(24)?,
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
                     duration_secs, r_multiple, status)
                   VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)
                   ON CONFLICT(account_id, position_id) DO UPDATE SET
                     symbol=excluded.symbol, side=excluded.side, open_time=excluded.open_time,
                     close_time=excluded.close_time, volume=excluded.volume, entry_price=excluded.entry_price,
                     exit_price=excluded.exit_price, sl=excluded.sl, tp=excluded.tp,
                     gross_profit=excluded.gross_profit, commission=excluded.commission, swap=excluded.swap,
                     fee=excluded.fee, pnl=excluded.pnl, pips=excluded.pips,
                     duration_secs=excluded.duration_secs, r_multiple=excluded.r_multiple, status=excluded.status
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
                    t.status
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
                 DELETE FROM sqlite_sequence WHERE name IN ('accounts','trades','tags','deals');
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
}
