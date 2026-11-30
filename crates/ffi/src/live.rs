//! Живая сессия Telegram на телефоне (ADR 0005, 0011) — за фича-флагом
//! `live-session`.
//!
//! Вызовы блокирующие: Kotlin зовёт их из рабочего потока, а не с UI.
//! Наружу уходят `LiveChat` и `LiveMessage` — клиентский путь ADR 0016:
//! текст живёт в памяти процесса и не пишется ни на диск, ни в сеть.

use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use session::live::{LiveConfig, LiveFlow};

use crate::FfiError;

/// Предел на размер списка чатов и истории — чтобы один вызов не висел.
const MAX_CHATS: u32 = 200;

/// Как часто сбрасываем состояние сессии на диск, в событиях.
const FLUSH_EVERY: u32 = 20;

/// Строка списка чатов для экрана мессенджера (ADR 0016).
#[derive(Debug, Clone, uniffi::Record)]
pub struct LiveChat {
    pub key: String,
    pub title: String,
    pub last_text: String,
    pub last_when: i64,
    /// Непрочитанные в чате, 0 — всё прочитано.
    pub unread: i32,
    /// Путь к скачанной фотографии профиля; пусто — буква.
    pub avatar: String,
    /// Вид пира: `user`, `group`, `channel`, `community`.
    pub kind: String,
    /// Открытый @username без собаки; пусто, если нет.
    pub username: String,
}

/// Сообщение диалога для экрана мессенджера (ADR 0016).
#[derive(Debug, Clone, uniffi::Record)]
pub struct LiveMessage {
    pub id: i32,
    pub outgoing: bool,
    /// Время отправки в секундах unix.
    pub when_unix: i64,
    pub text: String,
    /// У сообщения есть фото — можно запросить `livePhoto`.
    pub has_photo: bool,
}

/// Скачанная фотография профиля чата.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LiveAvatar {
    pub key: String,
    pub path: String,
}

struct Live {
    runtime: tokio::runtime::Runtime,
    flow: LiveFlow,
    seen: u32,
}

static LIVE: OnceLock<Mutex<Option<Live>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<Live>> {
    LIVE.get_or_init(|| Mutex::new(None))
}

fn lock() -> Result<MutexGuard<'static, Option<Live>>, FfiError> {
    slot()
        .lock()
        .map_err(|_| FfiError::new("живая сессия: замок отравлен"))
}

fn opened(guard: &mut Option<Live>) -> Result<&mut Live, FfiError> {
    guard
        .as_mut()
        .ok_or_else(|| FfiError::new("живая сессия не открыта"))
}

/// Открыть сессию и запросить код: Telegram пришлёт его в приложение.
/// Возвращает `authorized`, если вход уже был и код не нужен.
#[uniffi::export]
pub fn live_begin(
    api_id: u32,
    api_hash: String,
    phone: String,
    session_path: String,
) -> Result<String, FfiError> {
    open_live(api_id, api_hash, phone, session_path, true)
}

/// Открыть сохранённую сессию без запроса кода (ADR 0017).
///
/// Возвращает `"authorized"`, если ключ с диска ещё жив, и `"code_needed"`,
/// если Telegram его не принял. Код здесь не запрашивается никогда: его
/// просит только пользователь кнопкой через `liveBegin`.
#[uniffi::export]
pub fn live_open(
    api_id: u32,
    api_hash: String,
    phone: String,
    session_path: String,
) -> Result<String, FfiError> {
    open_live(api_id, api_hash, phone, session_path, false)
}

fn open_live(
    api_id: u32,
    api_hash: String,
    phone: String,
    session_path: String,
    request_code: bool,
) -> Result<String, FfiError> {
    let config = LiveConfig::from_values(&api_id.to_string(), &api_hash, &phone, &session_path)
        .map_err(FfiError::new)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(FfiError::new)?;
    let mut flow = runtime
        .block_on(LiveFlow::open(&config))
        .map_err(FfiError::new)?;
    let authorized = runtime
        .block_on(flow.is_authorized())
        .map_err(FfiError::new)?;
    let state = if authorized {
        "authorized"
    } else if request_code {
        runtime
            .block_on(flow.request_code())
            .map_err(FfiError::new)?;
        "code_sent"
    } else {
        "code_needed"
    };
    if authorized {
        // Ключ жив: сразу фиксируем актуальное состояние на диск.
        let _ = flow.flush();
    }
    *lock()? = Some(Live {
        runtime,
        flow,
        seen: 0,
    });
    Ok(state.to_string())
}

/// Второй шаг входа: `authorized` или `password_required` (пароль 2FA
/// интерфейс пока не поддерживает).
#[uniffi::export]
pub fn live_submit_code(code: String) -> Result<String, FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    let state = live
        .runtime
        .block_on(live.flow.submit_code(&code))
        .map_err(FfiError::new)?;
    Ok(match state {
        session::live::LoginState::Authorized => "authorized",
        session::live::LoginState::PasswordRequired => "password_required",
    }
    .to_string())
}

#[uniffi::export]
pub fn live_authorized() -> Result<bool, FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    live.runtime
        .block_on(live.flow.is_authorized())
        .map_err(FfiError::new)
}

/// Ждём следующее сообщение кусками: пока интерфейсу нужен замок сессии
/// (список чатов, история, отправка), `live_next` отдаёт его за ~100 мс.
const WAIT_SLICE: Duration = Duration::from_millis(100);

static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Отпустить сессию: ожидающий `live_next` вернётся в пределах куска.
#[uniffi::export]
pub fn live_pause() {
    PAUSED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Снова слушать обновления.
#[uniffi::export]
pub fn live_resume() {
    PAUSED.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// Подождать следующее сообщение. `false` — за отведённое время ничего
/// не пришло, это норма для тихого аккаунта. Текст события не выходит:
/// интерфейсу достаточно знать, что пора перечитать чат.
#[uniffi::export]
pub fn live_next(timeout_ms: u32) -> Result<bool, FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    let timeout = Duration::from_millis(timeout_ms.clamp(100, 60_000) as u64);
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Ok(false);
        }
        let slice = left.min(WAIT_SLICE);
        let arrived = live
            .runtime
            .block_on(live.flow.next_event(slice))
            .map_err(FfiError::new)?;
        if !arrived {
            if PAUSED.load(std::sync::atomic::Ordering::Relaxed) {
                return Ok(false);
            }
            continue;
        }
        live.seen = live.seen.wrapping_add(1);
        // Раз в 20 событий фиксируем состояние сессии: тогда ключ и pts
        // переживают внезапное убийство процесса.
        if live.seen % FLUSH_EVERY == 0 {
            let _ = live.flow.flush();
        }
        return Ok(true);
    }
}

/// Открыта ли живая сессия в этом процессе (её держит экран или сервис).
#[uniffi::export]
pub fn live_opened() -> bool {
    lock().map(|guard| guard.is_some()).unwrap_or(false)
}

/// Список диалогов с последним сообщением — первый экран мессенджера.
#[uniffi::export]
pub fn live_chats(limit: u32, avatar_dir: String) -> Result<Vec<LiveChat>, FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    // Пустая строка — не качаем фотографии вовсе (экономия трафика).
    let dir = if avatar_dir.trim().is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(avatar_dir.trim()))
    };
    let rows = live
        .runtime
        .block_on(
            live.flow
                .chats(limit.clamp(1, MAX_CHATS) as usize, dir.as_deref()),
        )
        .map_err(FfiError::new)?;
    Ok(rows
        .into_iter()
        .map(|row| LiveChat {
            key: row.key,
            title: row.title,
            last_text: row.last_text,
            last_when: row.last_when,
            unread: row.unread,
            avatar: row.avatar,
            kind: row.kind,
            username: row.username,
        })
        .collect())
}

/// Догрузить фотографии профилей пачкой: вызывать после показа списка.
#[uniffi::export]
pub fn live_avatars(keys: Vec<String>, dir: String) -> Result<Vec<LiveAvatar>, FfiError> {
    if dir.trim().is_empty() || keys.is_empty() {
        return Ok(Vec::new());
    }
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    let path = std::path::PathBuf::from(dir.trim());
    let found = live.runtime.block_on(live.flow.avatar_fetch(&keys, &path));
    Ok(found
        .into_iter()
        .map(|(key, path)| LiveAvatar { key, path })
        .collect())
}

/// Скачать фото сообщения в кэш и вернуть путь к файлу.
#[uniffi::export]
pub fn live_photo(key: String, message_id: i32, dir: String) -> Result<String, FfiError> {
    if dir.trim().is_empty() {
        return Err(FfiError::new("нет папки для фото"));
    }
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    let path = std::path::PathBuf::from(dir.trim());
    live.runtime
        .block_on(live.flow.photo(&key, message_id, &path))
        .map_err(FfiError::new)
}

/// Удалить сообщение из чата.
#[uniffi::export]
pub fn live_delete(key: String, message_id: i32) -> Result<(), FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    live.runtime
        .block_on(live.flow.delete_message(&key, message_id))
        .map_err(FfiError::new)
}

/// История открытого диалога: старые сообщения сверху.
#[uniffi::export]
pub fn live_history(key: String, limit: u32) -> Result<Vec<LiveMessage>, FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    let messages = live
        .runtime
        .block_on(live.flow.history(&key, limit.clamp(1, MAX_CHATS) as usize))
        .map_err(FfiError::new)?;
    Ok(messages.into_iter().map(message_record).collect())
}

/// Отправить текст в чат и вернуть отправленное сообщение.
#[uniffi::export]
pub fn live_send(key: String, text: String) -> Result<LiveMessage, FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    let sent = live
        .runtime
        .block_on(live.flow.send_text(&key, &text))
        .map_err(FfiError::new)?;
    Ok(message_record(sent))
}

/// Отметить диалог прочитанным (открыли чат). Ошибка не критична: счётчик
/// всё равно гасится на экране.
#[uniffi::export]
pub fn live_mark_read(key: String) -> Result<(), FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    live.runtime
        .block_on(live.flow.mark_read(&key))
        .map_err(FfiError::new)
}

fn message_record(message: session::chat::ChatMessage) -> LiveMessage {
    LiveMessage {
        id: message.id,
        outgoing: message.outgoing,
        when_unix: message.when,
        text: message.text,
        has_photo: message.has_photo,
    }
}

/// Закрыть сессию: состояние сбрасывается на диск.
#[uniffi::export]
pub fn live_close() {
    let mut guard = match slot().lock() {
        Ok(guard) => guard,
        Err(_) => return,
    };
    if let Some(live) = guard.take() {
        let _ = live.flow.flush();
    }
}
