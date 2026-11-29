//! Живая сессия grammers (ADR 0001, 0005) — за фича-флагом `live-session`.
//!
//! Здесь единственное место, где появляется сеть. Все сетевые функции
//! не покрыты юнит-тестами: проверка — только на запасном аккаунте.

use crate::chat::{ChatMessage, ChatRow};
use crate::{hash_id, normalize_with};
use profile_core::{AttachmentKind, MessageEvent};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use grammers_client::client::{LoginToken, UpdateStream};
use grammers_client::message::Message;
use grammers_client::sender::UpdatesConfiguration;
use grammers_client::session::types::{PeerId, PeerRef};
use grammers_client::session::updates::UpdatesLike;
use grammers_client::update::Update;
use grammers_client::{Client, InvocationError, SenderPool, SignInError};

/// Имя файла сессии по умолчанию (в `.gitignore`, это секрет).
pub const DEFAULT_SESSION_FILE: &str = "dispersonality.session";

/// Непрочитанные из сырого диалога: в папке — сумма по её чатам, у сообщества
/// счётчика нет.
fn unread_of(raw: &grammers_client::tl::enums::Dialog) -> i32 {
    use grammers_client::tl::enums::Dialog;
    match raw {
        Dialog::Dialog(dialog) => dialog.unread_count,
        Dialog::Folder(folder) => {
            folder.unread_unmuted_messages_count + folder.unread_muted_messages_count
        }
        Dialog::Community(_) => 0,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LiveError {
    #[error("нет переменной окружения {0}")]
    MissingEnv(&'static str),
    #[error("TELEGRAM_API_ID должен быть числом, получено `{0}`")]
    BadApiId(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("telegram: {0}")]
    Telegram(String),
    #[error("сессия защищена паролем — автоматический вход невозможен, нужен пароль облака")]
    PasswordRequired,
    #[error("код подтверждения не введён")]
    NoCode,
    #[error("чат не найден среди загруженных диалогов")]
    UnknownChat,
    #[error("пустое сообщение не отправляется")]
    EmptyMessage,
}

impl From<InvocationError> for LiveError {
    fn from(e: InvocationError) -> Self {
        LiveError::Telegram(e.to_string())
    }
}

impl From<Box<dyn std::error::Error + Send + Sync>> for LiveError {
    fn from(e: Box<dyn std::error::Error + Send + Sync>) -> Self {
        LiveError::Telegram(e.to_string())
    }
}

impl From<crate::file_session::FileSessionError> for LiveError {
    fn from(e: crate::file_session::FileSessionError) -> Self {
        LiveError::Telegram(e.to_string())
    }
}

#[derive(Clone)]
pub struct LiveConfig {
    pub api_id: i32,
    pub api_hash: String,
    pub phone: String,
    pub session_path: PathBuf,
}

impl LiveConfig {
    /// Чистая сборка конфига — тестируется без окружения.
    pub fn from_values(
        api_id: &str,
        api_hash: &str,
        phone: &str,
        session_path: impl Into<PathBuf>,
    ) -> Result<Self, LiveError> {
        let api_id = api_id
            .trim()
            .parse::<i32>()
            .map_err(|_| LiveError::BadApiId(api_id.to_string()))?;
        let api_hash = api_hash.trim().to_string();
        if api_hash.is_empty() {
            return Err(LiveError::MissingEnv("TELEGRAM_API_HASH"));
        }
        let phone = phone.trim().to_string();
        if phone.is_empty() {
            return Err(LiveError::MissingEnv("TELEGRAM_PHONE"));
        }
        Ok(Self {
            api_id,
            api_hash,
            phone,
            session_path: session_path.into(),
        })
    }

    /// Секреты — только из окружения (Vault), никогда из файлов.
    pub fn from_env(session_path: impl Into<PathBuf>) -> Result<Self, LiveError> {
        let var = |key: &'static str| std::env::var(key).map_err(|_| LiveError::MissingEnv(key));
        Self::from_values(
            &var("TELEGRAM_API_ID")?,
            &var("TELEGRAM_API_HASH")?,
            &var("TELEGRAM_PHONE")?,
            session_path,
        )
    }

    /// Конфиг только для проверки соединения: нужен один `api_id`.
    pub fn api_only(api_id: &str, session_path: impl Into<PathBuf>) -> Result<Self, LiveError> {
        let api_id = api_id
            .trim()
            .parse::<i32>()
            .map_err(|_| LiveError::BadApiId(api_id.to_string()))?;
        Ok(Self {
            api_id,
            api_hash: String::new(),
            phone: String::new(),
            session_path: session_path.into(),
        })
    }
}

/// Стабильный ключ пира для псевдонимизации: вид пира + сырой id.
pub fn peer_key(id: PeerId) -> String {
    format!("{:?}:{}", id.kind(), id.bare_id_unchecked())
}

/// Короткий стабильный хеш ключа для имени файла кэша: без спецсимволов и
/// без утечки самого ключа в имя.
fn short_hash(key: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in key.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// Есть ли у пира фотография вообще (пустое фото = ничего не качаем).
fn has_photo(peer: &grammers_client::peer::Peer) -> bool {
    use grammers_client::peer::Peer;
    match peer {
        Peer::User(user) => user.photo().is_some(),
        Peer::Group(group) => group.photo().is_some(),
        Peer::Channel(channel) => channel.photo().is_some(),
        Peer::Community(community) => community.photo().is_some(),
    }
}

pub struct LiveSession {
    client: Client,
    store: Arc<crate::file_session::FileSession>,
    updates: Option<tokio::sync::mpsc::Receiver<UpdatesLike>>,
    phone: String,
    api_hash: String,
    peers: HashMap<String, PeerRef>,
}

impl LiveSession {
    /// Открыть сессию из файла и поднять пул отправителя.
    pub async fn open(config: &LiveConfig) -> Result<Self, LiveError> {
        let session = Arc::new(crate::file_session::FileSession::open(
            &config.session_path,
        )?);
        let SenderPool {
            runner,
            handle,
            updates,
        } = SenderPool::new(session.clone(), config.api_id);
        tokio::spawn(runner.run());
        Ok(Self {
            client: Client::new(handle),
            store: session,
            updates: Some(updates),
            phone: config.phone.clone(),
            api_hash: config.api_hash.clone(),
            peers: HashMap::new(),
        })
    }

    /// Сбросить состояние сессии на диск немедленно: после входа это важно,
    /// иначе код придётся запрашивать заново.
    pub fn flush(&self) -> Result<(), LiveError> {
        self.store.flush()?;
        Ok(())
    }

    pub async fn is_authorized(&self) -> Result<bool, LiveError> {
        Ok(self.client.is_authorized().await?)
    }

    /// Список диалогов с текстом последнего сообщения (ADR 0016).
    /// Заодно заполняет карту «ключ → PeerRef»: без неё историю и отправку
    /// не сделать, а разбирать ключ обратно в пир — хрупко.
    pub async fn chats(
        &mut self,
        limit: usize,
        avatar_dir: Option<&std::path::Path>,
    ) -> Result<Vec<ChatRow>, LiveError> {
        use grammers_client::peer::Peer;
        let mut rows = Vec::new();
        let mut dialogs = self.client.iter_dialogs();
        while rows.len() < limit {
            let Some(dialog) = dialogs.next().await? else {
                break;
            };
            let peer = dialog.peer().clone();
            let key = peer_key(peer.id());
            self.peers.insert(key.clone(), dialog.peer_ref());
            let title = match &peer {
                Peer::Community(community) => community.title().to_string(),
                Peer::Channel(channel) => channel.title().to_string(),
                Peer::Group(group) => group.title().unwrap_or_default().to_string(),
                Peer::User(user) => user.first_name().unwrap_or_default().to_string(),
            };
            let avatar = match avatar_dir {
                Some(dir) if has_photo(&peer) => {
                    self.avatar_for(dialog.peer_ref(), &key, dir).await
                }
                _ => String::new(),
            };
            let title = if title.is_empty() { key.clone() } else { title };
            let (last_text, last_when) = match dialog.last_message.as_ref() {
                Some(message) => (message.text().to_string(), message.date().as_second()),
                None => (String::new(), 0),
            };
            rows.push(ChatRow {
                key,
                title,
                last_text,
                last_when,
                unread: unread_of(&dialog.raw),
                avatar,
            });
        }
        Ok(rows)
    }

    /// Скачать фотографию профиля в кэш. Имя файла — хеш ключа, так что
    /// второй список показывается уже без сети. Ошибки не валят список:
    /// без картинки останется буква.
    async fn avatar_for(
        &self,
        peer: grammers_session::types::PeerRef,
        key: &str,
        dir: &std::path::Path,
    ) -> String {
        let path = dir.join(format!("{}.jpg", short_hash(key)));
        if path.exists() {
            return path.display().to_string();
        }
        let mut photos = self.client.iter_profile_photos(peer);
        match photos.next().await {
            Ok(Some(photo)) => {
                let _ = tokio::fs::create_dir_all(dir).await;
                match self.client.download_media(&photo, &path).await {
                    Ok(()) => path.display().to_string(),
                    Err(_) => String::new(),
                }
            }
            _ => String::new(),
        }
    }

    /// История открытого диалога: старые сверху, чтобы пузыри шли как в чате.
    pub async fn history(
        &mut self,
        key: &str,
        limit: usize,
    ) -> Result<Vec<ChatMessage>, LiveError> {
        let peer = *self.peers.get(key).ok_or(LiveError::UnknownChat)?;
        let mut messages = self.client.iter_messages(peer).limit(limit);
        let mut out = Vec::new();
        while let Some(message) = messages.next().await? {
            out.push(chat_message(&message));
        }
        out.reverse();
        Ok(out)
    }

    /// Отправить текст в чат. Пустую строку не шлём: Telegram ответит ошибкой.
    pub async fn send_text(&mut self, key: &str, text: &str) -> Result<ChatMessage, LiveError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(LiveError::EmptyMessage);
        }
        let peer = *self.peers.get(key).ok_or(LiveError::UnknownChat)?;
        let message = self.client.send_message(peer, trimmed).await?;
        Ok(chat_message(&message))
    }

    /// Отметить диалог прочитанным: счётчик гаснет и у остальных клиентов.
    /// Вызывается при открытии чата — как в любом мессенджере.
    pub async fn mark_read(&mut self, key: &str) -> Result<(), LiveError> {
        let peer = *self.peers.get(key).ok_or(LiveError::UnknownChat)?;
        self.client.mark_as_read(peer).await?;
        Ok(())
    }

    /// Проверка живого соединения без логина: MTProto-хендшейк и RPC.
    pub async fn nearest_dc(&self) -> Result<String, LiveError> {
        use grammers_client::tl;
        match self
            .client
            .invoke(&tl::functions::help::GetNearestDc {})
            .await?
        {
            tl::enums::NearestDc::Dc(dc) => Ok(format!(
                "{}: текущий DC {}, ближайший DC {}",
                dc.country, dc.this_dc, dc.nearest_dc
            )),
        }
    }

    /// Вход: код запрашивается у Telegram и передаётся извне (stdin/UI).
    /// `read_code` вызывается только если сессия не авторизована.
    /// Шаг входа для UI: Telegram присылает код, наружу уходит токен.
    pub async fn request_login_code(&self) -> Result<LoginToken, LiveError> {
        Ok(self
            .client
            .request_login_code(&self.phone, &self.api_hash)
            .await?)
    }

    /// Шаг входа для UI: проверка кода, после успеха сессия уже сохранена.
    pub async fn submit_login_code(&self, token: &LoginToken, code: &str) -> Result<(), LiveError> {
        match self.client.sign_in(token, code.trim()).await {
            Ok(_user) => Ok(()),
            Err(SignInError::PasswordRequired(_)) => Err(LiveError::PasswordRequired),
            Err(e) => Err(LiveError::Telegram(e.to_string())),
        }
    }

    pub async fn ensure_login(
        &self,
        read_code: impl Fn() -> Option<String>,
    ) -> Result<(), LiveError> {
        if self.is_authorized().await? {
            return Ok(());
        }
        let token = self.request_login_code().await?;
        let code = read_code().ok_or(LiveError::NoCode)?;
        self.submit_login_code(&token, &code).await
    }

    /// Поток обновлений с закрытием пропусков (пиры должны быть в кеше сессии).
    pub async fn stream(&mut self) -> Result<UpdateStream, LiveError> {
        let updates = self
            .updates
            .take()
            .ok_or_else(|| LiveError::Telegram("поток обновлений уже занят".to_string()))?;
        let config = UpdatesConfiguration { catch_up: true };
        Ok(self.client.stream_updates(updates, config).await?)
    }

    /// Ближайшее обновление-сообщение, уже нормализованное в `MessageEvent`.
    pub async fn next_event(stream: &mut UpdateStream) -> Result<Option<MessageEvent>, LiveError> {
        loop {
            match stream.next().await? {
                Update::NewMessage(m) => {
                    if let Some(event) = event_from_message(&m) {
                        return Ok(Some(event));
                    }
                }
                _ => continue,
            }
        }
    }
}

/// Итог второго шага входа.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginState {
    /// Код принят, сессия уже на диске.
    Authorized,
    /// Включён пароль 2FA — этот шаг интерфейс пока не поддерживает.
    PasswordRequired,
}

/// Пошаговый вход и поток событий для интерфейса (ADR 0011).
///
/// Наружу не выходят граммерсовые типы, внутри ничего не блокируется:
/// сколько ждать очередного события, решает вызывающий.
pub struct LiveFlow {
    session: LiveSession,
    token: Option<LoginToken>,
    stream: Option<UpdateStream>,
}

impl LiveFlow {
    pub async fn open(config: &LiveConfig) -> Result<Self, LiveError> {
        Ok(Self {
            session: LiveSession::open(config).await?,
            token: None,
            stream: None,
        })
    }

    pub async fn is_authorized(&self) -> Result<bool, LiveError> {
        self.session.is_authorized().await
    }

    /// Первый шаг: Telegram присылает код в приложение.
    pub async fn request_code(&mut self) -> Result<(), LiveError> {
        self.token = Some(self.session.request_login_code().await?);
        Ok(())
    }

    /// Второй шаг: проверка кода. Токен остаётся, чтобы можно было
    /// повторить ввод, если код не подошёл.
    pub async fn submit_code(&mut self, code: &str) -> Result<LoginState, LiveError> {
        let token = self.token.as_ref().ok_or(LiveError::NoCode)?;
        match self.session.submit_login_code(token, code).await {
            Ok(()) => {
                self.session.flush()?;
                self.token = None;
                Ok(LoginState::Authorized)
            }
            Err(LiveError::PasswordRequired) => Ok(LoginState::PasswordRequired),
            Err(e) => Err(e),
        }
    }

    /// Ближайшее сообщение или `None`, если за `timeout` ничего не пришло.
    pub async fn next_event(
        &mut self,
        timeout: Duration,
    ) -> Result<Option<MessageEvent>, LiveError> {
        if self.stream.is_none() {
            self.stream = Some(self.session.stream().await?);
        }
        let stream = match self.stream.as_mut() {
            Some(stream) => stream,
            None => return Ok(None),
        };
        match tokio::time::timeout(timeout, LiveSession::next_event(stream)).await {
            Ok(result) => result,
            Err(_) => Ok(None),
        }
    }

    /// Сбросить кэш пиров и состояние апдейтов на диск.
    pub fn flush(&self) -> Result<(), LiveError> {
        self.session.flush()
    }

    /// Список диалогов для экрана чатов (ADR 0016).
    pub async fn chats(
        &mut self,
        limit: usize,
        avatar_dir: Option<&std::path::Path>,
    ) -> Result<Vec<ChatRow>, LiveError> {
        self.session.chats(limit, avatar_dir).await
    }

    /// История открытого диалога.
    pub async fn history(
        &mut self,
        key: &str,
        limit: usize,
    ) -> Result<Vec<ChatMessage>, LiveError> {
        self.session.history(key, limit).await
    }

    /// Отправка текста в открытый диалог.
    pub async fn send_text(&mut self, key: &str, text: &str) -> Result<ChatMessage, LiveError> {
        self.session.send_text(key, text).await
    }

    /// Отметить диалог прочитанным при открытии.
    pub async fn mark_read(&mut self, key: &str) -> Result<(), LiveError> {
        self.session.mark_read(key).await
    }
}

/// Сообщение grammers → событие без текста. `None` для сообщений без
/// отправителя и сервисных.
pub fn event_from_message(m: &Message) -> Option<MessageEvent> {
    let sender = m.sender_id()?;
    normalize_with(
        m.text(),
        hash_id(&peer_key(m.peer_id())),
        i64::from(m.id()),
        hash_id(&peer_key(sender)),
        m.date().as_second(),
        m.outgoing(),
        AttachmentKind::None,
    )
    .ok()
}

/// Сообщение grammers → строка диалога для интерфейса (ADR 0016).
pub fn chat_message(m: &Message) -> ChatMessage {
    ChatMessage {
        id: m.id(),
        outgoing: m.outgoing(),
        when: m.date().as_second(),
        text: m.text().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_parses_values() {
        let cfg = LiveConfig::from_values("12345", "abc", "+70000000000", "s.db").unwrap();
        assert_eq!(cfg.api_id, 12_345);
        assert_eq!(cfg.session_path, PathBuf::from("s.db"));
    }

    #[test]
    fn config_rejects_non_numeric_api_id() {
        assert!(matches!(
            LiveConfig::from_values("12ab", "h", "+7", "s.db"),
            Err(LiveError::BadApiId(_))
        ));
    }

    #[test]
    fn config_requires_hash_and_phone() {
        assert!(matches!(
            LiveConfig::from_values("1", "  ", "+7", "s.db"),
            Err(LiveError::MissingEnv("TELEGRAM_API_HASH"))
        ));
        assert!(matches!(
            LiveConfig::from_values("1", "h", "", "s.db"),
            Err(LiveError::MissingEnv("TELEGRAM_PHONE"))
        ));
    }

    #[test]
    fn peer_key_is_stable_for_same_peer() {
        let a = peer_key(PeerId::user_unchecked(111));
        let b = peer_key(PeerId::user_unchecked(111));
        let c = peer_key(PeerId::user_unchecked(222));
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn peer_keys_differ_between_kinds_with_same_id() {
        assert_ne!(
            peer_key(PeerId::user_unchecked(5)),
            peer_key(PeerId::channel_unchecked(5))
        );
    }

    #[test]
    fn short_hash_is_stable_hex_and_hides_key() {
        let a = short_hash("user:111");
        assert_eq!(a, short_hash("user:111"));
        assert_ne!(a, short_hash("user:222"));
        assert_eq!(a.len(), 16);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(!a.contains(':'));
    }

    #[test]
    fn folder_unread_is_sum_of_unmuted_and_muted() {
        use grammers_client::tl::{enums, enums::Dialog, types};
        let mut folder = types::DialogFolder {
            pinned: false,
            folder: enums::Folder::Folder(types::Folder {
                autofill_new_broadcasts: false,
                autofill_public_groups: false,
                autofill_new_correspondents: false,
                id: 1,
                title: "работа".to_string(),
                photo: None,
            }),
            peer: enums::Peer::User(types::PeerUser { user_id: 7 }),
            top_message: 10,
            unread_muted_peers_count: 1,
            unread_unmuted_peers_count: 1,
            unread_muted_messages_count: 2,
            unread_unmuted_messages_count: 5,
        };
        assert_eq!(unread_of(&Dialog::Folder(folder.clone())), 7);
        folder.unread_muted_messages_count = 0;
        folder.unread_unmuted_messages_count = 0;
        assert_eq!(unread_of(&Dialog::Folder(folder)), 0);
    }
}
