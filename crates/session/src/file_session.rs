//! Хранилище сессии grammers в JSON-файле (уточнение ADR 0007).
//!
//! `SqliteSession` тянет `libsql`, а он встраивает вторую копию SQLite и
//! конфликтует с `rusqlite` при линковке — на Android это неприемлемо.
//! Здесь состояние сессии лежит в файле рядом с базой приложения: те же
//! поля, что у `SessionData`, только без второго движка. Ключ авторизации
//! по-прежнему вне репозитория и только в приватном каталоге приложения.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use grammers_session::types::{DcOption, PeerId, PeerInfo, UpdateState, UpdatesState};
use grammers_session::{BoxFuture, Session, SessionData};
use serde::{Deserialize, Serialize};

/// Как часто сбрасывать состояние на диск: сессия меняется на каждом апдейте,
/// писать файл каждый раз незачем.
const SAVE_EVERY: Duration = Duration::from_secs(2);

#[derive(Debug, thiserror::Error)]
pub enum FileSessionError {
    #[error("сессия: файл: {0}")]
    Io(#[from] std::io::Error),
    #[error("сессия: разбор: {0}")]
    Json(#[from] serde_json::Error),
    #[error("сессия: замок отравлен")]
    Poisoned,
}

/// То, что лежит на диске. `Vec<(PeerId, PeerInfo)>` вместо словаря:
/// у JSON ключом может быть только строка.
#[derive(Default, Serialize, Deserialize)]
struct Persisted {
    #[serde(default)]
    home_dc: i32,
    #[serde(default)]
    dc_options: Vec<DcOption>,
    #[serde(default)]
    peers: Vec<(PeerId, PeerInfo)>,
    #[serde(default)]
    updates: UpdatesState,
}

pub struct FileSession {
    path: PathBuf,
    data: Mutex<SessionData>,
    saved_at: Mutex<Instant>,
}

impl FileSession {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, FileSessionError> {
        let path = path.as_ref().to_path_buf();
        let default = SessionData::default();
        let data = match std::fs::read(&path) {
            Ok(bytes) if !bytes.is_empty() => {
                let saved: Persisted = serde_json::from_slice(&bytes)?;
                SessionData {
                    home_dc: if saved.home_dc == 0 {
                        default.home_dc
                    } else {
                        saved.home_dc
                    },
                    dc_options: saved.dc_options.into_iter().map(|d| (d.id, d)).collect(),
                    peer_infos: saved.peers.into_iter().collect(),
                    updates_state: saved.updates,
                }
            }
            Ok(_) => default,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => default,
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            path,
            data: Mutex::new(data),
            saved_at: Mutex::new(Instant::now() - SAVE_EVERY),
        })
    }

    /// Записать состояние прямо сейчас: вызывается после входа и пачками
    /// событий, чтобы код не пришлось запрашивать заново после перезапуска.
    pub fn flush(&self) -> Result<(), FileSessionError> {
        let data = self.lock()?;
        self.write(&data)
    }

    fn lock(&self) -> Result<MutexGuard<'_, SessionData>, FileSessionError> {
        self.data.lock().map_err(|_| FileSessionError::Poisoned)
    }

    fn write(&self, data: &SessionData) -> Result<(), FileSessionError> {
        let saved = Persisted {
            home_dc: data.home_dc,
            dc_options: data.dc_options.values().cloned().collect(),
            peers: data
                .peer_infos
                .iter()
                .map(|(id, info)| (*id, info.clone()))
                .collect(),
            updates: data.updates_state.clone(),
        };
        let bytes = serde_json::to_vec(&saved)?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Через временный файл: оборванная запись не должна убить сессию.
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, &bytes)?;
        std::fs::rename(&tmp, &self.path)?;
        if let Ok(mut last) = self.saved_at.lock() {
            *last = Instant::now();
        }
        Ok(())
    }

    /// Дешёвая запись: не чаще раза в `SAVE_EVERY`.
    fn write_throttled(&self, data: &SessionData) {
        let due = match self.saved_at.lock() {
            Ok(last) => last.elapsed() >= SAVE_EVERY,
            Err(_) => true,
        };
        if due {
            let _ = self.write(data);
        }
    }
}

impl Session for FileSession {
    type Error = FileSessionError;

    fn home_dc_id(&self) -> Result<i32, FileSessionError> {
        Ok(self.lock()?.home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), FileSessionError>> {
        let result = (|| {
            let mut data = self.lock()?;
            data.home_dc = dc_id;
            self.write(&data)
        })();
        Box::pin(async move { result })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, FileSessionError> {
        Ok(self
            .lock()?
            .dc_options
            .get(&dc_id)
            .cloned()
            .or_else(|| SessionData::default().dc_options.get(&dc_id).cloned()))
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), FileSessionError>> {
        let result = self.lock().map(|mut data| {
            data.dc_options.insert(dc_option.id, dc_option.clone());
            self.write_throttled(&data);
        });
        Box::pin(async move { result })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, FileSessionError>> {
        let result = self.lock().map(|data| data.peer_infos.get(&peer).cloned());
        Box::pin(async move { result })
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), FileSessionError>> {
        let result = self.lock().map(|mut data| {
            let merged = match data.peer_infos.get(&peer.id()) {
                Some(existing) => {
                    let mut existing = existing.clone();
                    existing.extend_info(&peer);
                    existing
                }
                None => peer,
            };
            data.peer_infos.insert(merged.id(), merged);
            self.write_throttled(&data);
        });
        Box::pin(async move { result })
    }

    fn cache_peers(&self, peers: Vec<PeerInfo>) -> BoxFuture<'_, Result<(), FileSessionError>> {
        let result = self.lock().map(|mut data| {
            for peer in peers {
                let merged = match data.peer_infos.get(&peer.id()) {
                    Some(existing) => {
                        let mut existing = existing.clone();
                        existing.extend_info(&peer);
                        existing
                    }
                    None => peer,
                };
                data.peer_infos.insert(merged.id(), merged);
            }
            self.write_throttled(&data);
        });
        Box::pin(async move { result })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, FileSessionError>> {
        let result = self.lock().map(|data| data.updates_state.clone());
        Box::pin(async move { result })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), FileSessionError>> {
        let result = self.lock().map(|mut data| {
            let state = &mut data.updates_state;
            match update {
                UpdateState::All(all) => *state = all,
                UpdateState::Primary { pts, date, seq } => {
                    state.pts = pts;
                    state.date = date;
                    state.seq = seq;
                }
                UpdateState::Secondary { qts } => state.qts = qts,
                UpdateState::Channel { id, pts } => {
                    match state.channels.iter_mut().find(|channel| channel.id == id) {
                        Some(channel) => channel.pts = pts,
                        None => state
                            .channels
                            .push(grammers_session::types::ChannelState { id, pts }),
                    }
                }
            }
            self.write_throttled(&data);
        });
        Box::pin(async move { result })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_session::types::PeerAuth;

    fn temp_path(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("file-session-{}-{}", std::process::id(), name));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("session.json")
    }

    #[test]
    fn fresh_session_starts_from_defaults() {
        let path = temp_path("fresh");
        let session = FileSession::open(&path).unwrap();
        assert_eq!(
            session.home_dc_id().unwrap(),
            SessionData::default().home_dc
        );
        assert!(
            session.dc_option(2).unwrap().is_some(),
            "базовые DC известны"
        );
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn home_dc_and_updates_survive_reopen() {
        let path = temp_path("reopen");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        {
            let session = FileSession::open(&path).unwrap();
            runtime.block_on(async {
                session.set_home_dc_id(4).await.unwrap();
            });
            session.flush().unwrap();
        }
        let reopened = FileSession::open(&path).unwrap();
        assert_eq!(reopened.home_dc_id().unwrap(), 4);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn auth_key_survives_reopen() {
        let path = temp_path("authkey");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        {
            let session = FileSession::open(&path).unwrap();
            let mut option = session.dc_option(2).unwrap().expect("DC 2 известен");
            option.auth_key = Some([7u8; 256]);
            runtime.block_on(async {
                session.set_dc_option(&option).await.unwrap();
                session.set_home_dc_id(2).await.unwrap();
            });
            session.flush().unwrap();
        }
        let reopened = FileSession::open(&path).unwrap();
        let option = reopened.dc_option(2).unwrap().expect("DC 2 на месте");
        assert_eq!(
            option.auth_key,
            Some([7u8; 256]),
            "ключ авторизации обязан переживать запись в файл"
        );
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn channel_update_creates_then_moves_state() {
        let path = temp_path("channel");
        let session = FileSession::open(&path).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async {
            let first = UpdateState::Channel { id: 7, pts: 10 };
            session.set_update_state(first).await.unwrap();
            let second = UpdateState::Channel { id: 7, pts: 25 };
            session.set_update_state(second).await.unwrap();
            let state = session.updates_state().await.unwrap();
            assert_eq!(state.channels.len(), 1, "канал не дублируется");
            assert_eq!(state.channels[0].pts, 25);
        });
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn cached_peer_is_read_back() {
        let path = temp_path("peer");
        let session = FileSession::open(&path).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let peer = PeerInfo::User {
            id: 42,
            auth: Some(PeerAuth::from_hash(1234)),
            bot: Some(false),
            is_self: Some(false),
        };
        runtime.block_on(async {
            session.cache_peer(peer).await.unwrap();
            let back = session.peer(PeerId::user_unchecked(42)).await.unwrap();
            assert!(back.is_some(), "кэш пиров переживает запись");
        });
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
