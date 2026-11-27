//! Хранилище временных рядов признаков: SQLite (ADR 0002).
//!
//! Запрещено хранить сырой текст и имена чатов — только признаки и метаданные.

use profile_core::WindowFeatures;
use rusqlite::Connection;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("schema error: {0}")]
    Schema(#[from] profile_core::SchemaError),
}

pub struct FeatureStore {
    conn: Connection,
}

impl FeatureStore {
    pub fn open(conn: Connection) -> Result<Self, StoreError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS window_features (
                schema_version INTEGER NOT NULL,
                window_start   INTEGER NOT NULL,
                window_end     INTEGER NOT NULL,
                json           TEXT NOT NULL,
                PRIMARY KEY (window_start, window_end)
            );",
        )?;
        Ok(Self { conn })
    }

    pub fn put(&self, f: &WindowFeatures) -> Result<(), StoreError> {
        let json = serde_json::to_string(f)?;
        self.conn.execute(
            "INSERT INTO window_features (schema_version, window_start, window_end, json)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(window_start, window_end) DO UPDATE SET json = excluded.json",
            rusqlite::params![f.schema_version, f.window.0, f.window.1, json],
        )?;
        Ok(())
    }

    /// Окна в интервале [start, end).
    pub fn range(&self, start: i64, end: i64) -> Result<Vec<WindowFeatures>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT json FROM window_features
             WHERE window_start >= ?1 AND window_start < ?2 ORDER BY window_start",
        )?;
        let rows = stmt.query_map(rusqlite::params![start, end], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let f: WindowFeatures = serde_json::from_str(&row?)?;
            out.push(f.validate()?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use profile_core::BehaviorFeatures;

    fn sample(start: i64) -> WindowFeatures {
        WindowFeatures {
            window: (start, start + 3_600),
            behavior: BehaviorFeatures {
                messages_per_day: start as f64,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn put_and_read_roundtrip() {
        let store = FeatureStore::open(Connection::open_in_memory().unwrap()).unwrap();
        store.put(&sample(0)).unwrap();
        store.put(&sample(3_600)).unwrap();
        let got = store.range(0, 10_000).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].behavior.messages_per_day, 3_600.0);
    }

    #[test]
    fn put_upserts_same_window() {
        let store = FeatureStore::open(Connection::open_in_memory().unwrap()).unwrap();
        store.put(&sample(0)).unwrap();
        store.put(&sample(0)).unwrap();
        assert_eq!(store.range(0, 10).unwrap().len(), 1);
    }

    #[test]
    fn range_is_half_open() {
        let store = FeatureStore::open(Connection::open_in_memory().unwrap()).unwrap();
        store.put(&sample(3_600)).unwrap();
        assert!(store.range(0, 3_600).unwrap().is_empty());
        assert_eq!(store.range(3_600, 7_200).unwrap().len(), 1);
    }
}
