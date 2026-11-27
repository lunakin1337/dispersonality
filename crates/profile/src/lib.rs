//! Хранилище временных рядов признаков: SQLite (ADR 0002, 0008).
//!
//! Запрещено хранить сырой текст и имена чатов — только признаки и метаданные.
//! Схема версируется через `PRAGMA user_version`: 0 — до ADR 0008
//! (PK по границам окна, окна разных чатов схлопывались), 1 — v3
//! (PK `(chat_id_hash, window_start, window_end)`).

use profile_core::WindowFeatures;
use rusqlite::Connection;

/// Версия схемы БД. 0 — структура до ADR 0008 (без `chat_id_hash`),
/// 1 — v3 (PK `(chat_id_hash, window_start, window_end)`),
/// 2 — добавлен opt-out по чату (ADR 0005).
const DB_USER_VERSION: i32 = 2;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("schema error: {0}")]
    Schema(#[from] profile_core::SchemaError),
    #[error("окно без chat_id_hash: личность окна обязательна (ADR 0008)")]
    MissingChatIdentity,
}

pub struct FeatureStore {
    conn: Connection,
}

/// Текущая структура таблицы: окна разных чатов живут раздельно даже при
/// одинаковых границах.
const SCHEMA_V3: &str = "CREATE TABLE window_features (
    schema_version INTEGER NOT NULL,
    chat_id_hash   INTEGER NOT NULL,
    window_start   INTEGER NOT NULL,
    window_end     INTEGER NOT NULL,
    json           TEXT NOT NULL,
    PRIMARY KEY (chat_id_hash, window_start, window_end)
);";

impl FeatureStore {
    pub fn open(conn: Connection) -> Result<Self, StoreError> {
        let uv: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if uv > DB_USER_VERSION {
            // БД из более новой версии программы: старый код писать в неё не должен.
            return Err(StoreError::Sqlite(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT),
                Some(format!(
                    "db user_version {uv} новее поддерживаемой {DB_USER_VERSION}"
                )),
            )));
        }
        if uv == 0 {
            let has_old: bool = conn
                .query_row(
                    "SELECT count(*) > 0 FROM sqlite_master
                     WHERE type = 'table' AND name = 'window_features'",
                    [],
                    |r| r.get(0),
                )
                .map_err(StoreError::Sqlite)?;
            if has_old {
                // Миграция v2 -> v3: строки старой схемы не переносятся
                // (ADR 0008 п.5) — в них нет личности окна и распределений.
                conn.execute_batch(
                    "ALTER TABLE window_features RENAME TO window_features_v2;
                     PRAGMA user_version = 1;",
                )?;
                conn.execute_batch(SCHEMA_V3)?;
                conn.execute_batch("DROP TABLE window_features_v2;")?;
            } else {
                conn.execute_batch(SCHEMA_V3)?;
                conn.execute_batch("PRAGMA user_version = 1;")?;
            }
        }
        if uv < 2 {
            // Opt-out по чату (ADR 0005): таблица отдельная, окна в неё не
            // пишутся вовсе, а при включении флага старые удаляются.
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS chat_optout (
                     chat_id_hash INTEGER PRIMARY KEY,
                     opted_out    INTEGER NOT NULL
                 );",
            )?;
            conn.execute_batch("PRAGMA user_version = 2;")?;
        }
        Ok(Self { conn })
    }

    pub fn put(&self, f: &WindowFeatures) -> Result<(), StoreError> {
        if f.chat_id_hash == 0 {
            return Err(StoreError::MissingChatIdentity);
        }
        let json = serde_json::to_string(f)?;
        self.conn.execute(
            "INSERT INTO window_features
                 (schema_version, chat_id_hash, window_start, window_end, json)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(chat_id_hash, window_start, window_end)
             DO UPDATE SET json = excluded.json",
            rusqlite::params![
                f.schema_version,
                f.chat_id_hash as i64,
                f.window.0,
                f.window.1,
                json
            ],
        )?;
        Ok(())
    }

    /// Включить/выключить чат (ADR 0005). При включении окна чата удаляются:
    /// opt-out должен убирать уже собранное, а не только прекращать сбор.
    pub fn set_optout(&self, chat_id_hash: u64, enabled: bool) -> Result<(), StoreError> {
        if chat_id_hash == 0 {
            return Err(StoreError::MissingChatIdentity);
        }
        self.conn.execute(
            "INSERT INTO chat_optout (chat_id_hash, opted_out) VALUES (?1, ?2)
             ON CONFLICT(chat_id_hash) DO UPDATE SET opted_out = excluded.opted_out",
            rusqlite::params![chat_id_hash as i64, enabled as i32],
        )?;
        if enabled {
            self.conn.execute(
                "DELETE FROM window_features WHERE chat_id_hash = ?1",
                rusqlite::params![chat_id_hash as i64],
            )?;
        }
        Ok(())
    }

    /// Хеши личностей, выключенных пользователем.
    pub fn opted_out(&self) -> Result<Vec<u64>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT chat_id_hash FROM chat_optout WHERE opted_out = 1")?;
        let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r? as u64);
        }
        Ok(out)
    }

    /// Окна одного чата в интервале [start, end).
    pub fn range(
        &self,
        chat_id_hash: u64,
        start: i64,
        end: i64,
    ) -> Result<Vec<WindowFeatures>, StoreError> {
        if chat_id_hash == 0 {
            return Err(StoreError::MissingChatIdentity);
        }
        let mut stmt = self.conn.prepare(
            "SELECT json FROM window_features
             WHERE chat_id_hash = ?1 AND window_start >= ?2 AND window_start < ?3
             ORDER BY window_start",
        )?;
        let rows = stmt.query_map(rusqlite::params![chat_id_hash as i64, start, end], |row| {
            row.get::<_, String>(0)
        })?;
        let mut out = Vec::new();
        for row in rows {
            let f: WindowFeatures = serde_json::from_str(&row?)?;
            out.push(f.validate()?);
        }
        Ok(out)
    }

    /// Список личностей (хешей чатов), у которых есть сохранённые окна.
    pub fn chats(&self) -> Result<Vec<u64>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT chat_id_hash FROM window_features ORDER BY chat_id_hash")?;
        let rows = stmt.query_map([], |row| row.get::<_, i64>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row? as u64);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use profile_core::BehaviorFeatures;

    fn sample(chat: u64, start: i64) -> WindowFeatures {
        WindowFeatures {
            chat_id_hash: chat,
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
        store.put(&sample(7, 0)).unwrap();
        store.put(&sample(7, 3_600)).unwrap();
        let got = store.range(7, 0, 10_000).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].behavior.messages_per_day, 3_600.0);
        assert_eq!(store.chats().unwrap(), vec![7]);
    }

    #[test]
    fn put_upserts_same_window_same_chat() {
        let store = FeatureStore::open(Connection::open_in_memory().unwrap()).unwrap();
        store.put(&sample(7, 0)).unwrap();
        store.put(&sample(7, 0)).unwrap();
        assert_eq!(store.range(7, 0, 10).unwrap().len(), 1);
    }

    #[test]
    fn same_window_different_chats_stay_separate() {
        // Репро коллизии из отчёта: два чата, одинаковые границы окна.
        let store = FeatureStore::open(Connection::open_in_memory().unwrap()).unwrap();
        store.put(&sample(7, 0)).unwrap();
        store.put(&sample(8, 0)).unwrap();
        assert_eq!(store.range(7, 0, 10_000).unwrap().len(), 1);
        assert_eq!(store.range(8, 0, 10_000).unwrap().len(), 1);
        assert_eq!(store.chats().unwrap(), vec![7, 8]);
    }

    #[test]
    fn range_is_half_open() {
        let store = FeatureStore::open(Connection::open_in_memory().unwrap()).unwrap();
        store.put(&sample(7, 3_600)).unwrap();
        assert!(store.range(7, 0, 3_600).unwrap().is_empty());
        assert_eq!(store.range(7, 3_600, 7_200).unwrap().len(), 1);
    }

    #[test]
    fn rejects_zero_chat_identity() {
        let store = FeatureStore::open(Connection::open_in_memory().unwrap()).unwrap();
        assert!(matches!(
            store.put(&sample(0, 0)),
            Err(StoreError::MissingChatIdentity)
        ));
        assert!(matches!(
            store.range(0, 0, 10),
            Err(StoreError::MissingChatIdentity)
        ));
    }

    #[test]
    fn optout_deletes_windows_and_is_listed() {
        let store = FeatureStore::open(Connection::open_in_memory().unwrap()).unwrap();
        store.put(&sample(7, 0)).unwrap();
        store.put(&sample(8, 0)).unwrap();
        assert!(store.opted_out().unwrap().is_empty());

        store.set_optout(7, true).unwrap();
        assert_eq!(store.opted_out().unwrap(), vec![7]);
        // окна выключенного чата удалены, соседний не тронут
        assert!(store.range(7, 0, 10_000).unwrap().is_empty());
        assert_eq!(store.range(8, 0, 10_000).unwrap().len(), 1);

        // выключение можно снять, окна при этом не возвращаются
        store.set_optout(7, false).unwrap();
        assert!(store.opted_out().unwrap().is_empty());
        assert!(store.range(7, 0, 10_000).unwrap().is_empty());

        // нулевая личность недопустима и здесь
        assert!(matches!(
            store.set_optout(0, true),
            Err(StoreError::MissingChatIdentity)
        ));
    }

    #[test]
    fn migration_renames_v2_table_and_starts_fresh() {
        let conn = Connection::open_in_memory().unwrap();
        // БД в старой схеме: PK по границам, без личности окна.
        conn.execute_batch(
            "CREATE TABLE window_features (
                schema_version INTEGER NOT NULL,
                window_start   INTEGER NOT NULL,
                window_end     INTEGER NOT NULL,
                json           TEXT NOT NULL,
                PRIMARY KEY (window_start, window_end));
             INSERT INTO window_features VALUES (2, 0, 3600, '{\"v\":2}');
             INSERT INTO window_features VALUES (2, 3600, 7200, '{\"v\":2b}');",
        )
        .unwrap();
        let store = FeatureStore::open(conn).unwrap();
        // v2-строки не переносятся, но не падают; новая запись живёт в v3.
        store.put(&sample(7, 0)).unwrap();
        assert_eq!(store.range(7, 0, 10_000).unwrap().len(), 1);
        let uv: i32 = store
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(uv, DB_USER_VERSION);
        let old_left: bool = store
            .conn
            .query_row(
                "SELECT count(*) > 0 FROM sqlite_master WHERE name LIKE 'window_features_v2%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!old_left);
    }

    #[test]
    fn newer_db_is_rejected() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA user_version = 99;").unwrap();
        assert!(FeatureStore::open(conn).is_err());
    }
}
