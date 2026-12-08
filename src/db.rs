//! SQLite 저장소. 파일은 Docker volume(`/data`)에 두어 재배포 후에도 남는다.
use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};

use crate::domain::{Announcement, Item};

pub struct Db {
    conn: Connection,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AnnouncementRow {
    pub key: String,
    pub course: String,
    pub posted_at: String,
    pub method: String,
    pub items: i64,
    pub discarded: i64,
    pub preview: String,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS base_items (key TEXT PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS announcements (
    key TEXT PRIMARY KEY,
    course TEXT NOT NULL,
    posted_at TEXT NOT NULL,
    text TEXT NOT NULL,
    method TEXT NOT NULL,
    items INTEGER NOT NULL,
    discarded INTEGER NOT NULL,
    processed_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS extracted_items (key TEXT PRIMARY KEY, ann_key TEXT NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS done_marks (key TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS hidden_items (key TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS kv (k TEXT PRIMARY KEY, v TEXT NOT NULL);
";

type R<T> = rusqlite::Result<T>;

impl Db {
    pub fn open(path: &str) -> R<Db> {
        let conn = Connection::open(path)?;
        if path != ":memory:" {
            conn.pragma_update(None, "journal_mode", "WAL")?;
        }
        conn.execute_batch(SCHEMA)?;
        Ok(Db { conn })
    }

    pub fn ping(&self) -> bool {
        self.conn
            .query_row("SELECT 1", [], |r| r.get::<_, i64>(0))
            .is_ok()
    }

    pub fn replace_base_items(&mut self, items: &[Item]) -> R<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM base_items", [])?;
        for it in items {
            tx.execute(
                "INSERT OR REPLACE INTO base_items (key, json) VALUES (?1, ?2)",
                params![it.key, serde_json::to_string(it).unwrap_or_default()],
            )?;
        }
        tx.commit()
    }

    fn load_items(&self, sql: &str) -> Vec<Item> {
        let Ok(mut stmt) = self.conn.prepare(sql) else {
            return vec![];
        };
        let rows = stmt.query_map([], |r| r.get::<_, String>(0));
        match rows {
            Ok(rows) => rows
                .flatten()
                .filter_map(|j| serde_json::from_str(&j).ok())
                .collect(),
            Err(_) => vec![],
        }
    }

    pub fn base_items(&self) -> Vec<Item> {
        self.load_items("SELECT json FROM base_items ORDER BY key")
    }

    pub fn extracted_items(&self) -> Vec<Item> {
        self.load_items("SELECT json FROM extracted_items ORDER BY ann_key, key")
    }

    pub fn has_announcement(&self, key: &str) -> bool {
        self.conn
            .query_row("SELECT 1 FROM announcements WHERE key = ?1", [key], |_| {
                Ok(())
            })
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    pub fn save_announcement(
        &mut self,
        ann: &Announcement,
        method: &str,
        discarded: usize,
        items: &[Item],
    ) -> R<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO announcements (key, course, posted_at, text, method, items, discarded)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                ann.key,
                ann.course,
                ann.posted_at.to_rfc3339(),
                ann.text,
                method,
                items.len() as i64,
                discarded as i64
            ],
        )?;
        for it in items {
            tx.execute(
                "INSERT OR REPLACE INTO extracted_items (key, ann_key, json) VALUES (?1, ?2, ?3)",
                params![
                    it.key,
                    ann.key,
                    serde_json::to_string(it).unwrap_or_default()
                ],
            )?;
        }
        tx.commit()
    }

    pub fn recent_announcements(&self, limit: usize) -> Vec<AnnouncementRow> {
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT key, course, posted_at, method, items, discarded, substr(text, 1, 60)
             FROM announcements ORDER BY processed_at DESC, posted_at DESC LIMIT ?1",
        ) else {
            return vec![];
        };
        let rows = stmt.query_map([limit as i64], |r| {
            Ok(AnnouncementRow {
                key: r.get(0)?,
                course: r.get(1)?,
                posted_at: r.get(2)?,
                method: r.get(3)?,
                items: r.get(4)?,
                discarded: r.get(5)?,
                preview: r.get(6)?,
            })
        });
        rows.map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    pub fn set_done(&self, key: &str, done: bool) -> R<()> {
        if done {
            self.conn
                .execute("INSERT OR IGNORE INTO done_marks (key) VALUES (?1)", [key])?;
        } else {
            self.conn
                .execute("DELETE FROM done_marks WHERE key = ?1", [key])?;
        }
        Ok(())
    }

    pub fn hide(&self, key: &str) -> R<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO hidden_items (key) VALUES (?1)",
            [key],
        )?;
        Ok(())
    }

    fn key_set(&self, sql: &str) -> HashSet<String> {
        let Ok(mut stmt) = self.conn.prepare(sql) else {
            return HashSet::new();
        };
        stmt.query_map([], |r| r.get::<_, String>(0))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    pub fn done_keys(&self) -> HashSet<String> {
        self.key_set("SELECT key FROM done_marks")
    }

    pub fn hidden_keys(&self) -> HashSet<String> {
        self.key_set("SELECT key FROM hidden_items")
    }

    pub fn kv_get(&self, k: &str) -> Option<String> {
        self.conn
            .query_row("SELECT v FROM kv WHERE k = ?1", [k], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn kv_set(&self, k: &str, v: &str) -> R<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO kv (k, v) VALUES (?1, ?2)",
            params![k, v],
        )?;
        Ok(())
    }
}
