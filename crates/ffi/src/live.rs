//! Живая сессия Telegram на телефоне (ADR 0005, 0011) — за фича-флагом
//! `live-session`.
//!
//! Вызовы блокирующие: Kotlin зовёт их из рабочего потока, а не с UI.
//! Аналитический путь (`LiveEvent`) идёт без текста: только хеши, длины
//! и время. Отдельно, для экранов чатов, наружу уходят `LiveChat` и
//! `LiveMessage` с текстом — это клиентский путь ADR 0016: текст живёт
//! в памяти и не пишется ни в базу, ни в анализ.

use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use profile_core::MessageEvent;
use session::live::{LiveConfig, LiveFlow};

use crate::FfiError;

/// Сколько событий держим в памяти для пересчёта профиля.
const MAX_EVENTS: usize = 50_000;

/// Предел на размер списка чатов и истории — чтобы один вызов не висел.
const MAX_CHATS: u32 = 200;

/// Событие для интерфейса: без текста, только размер и время.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LiveEvent {
    /// Хеш чата в hex — тот же, что в отчёте и в opt-out.
    pub chat_hash: String,
    pub length_chars: u32,
    pub when: i64,
    pub outgoing: bool,
}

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
}

/// Сообщение диалога для экрана мессенджера (ADR 0016).
#[derive(Debug, Clone, uniffi::Record)]
pub struct LiveMessage {
    pub id: i32,
    pub outgoing: bool,
    /// Время отправки в секундах unix.
    pub when_unix: i64,
    pub text: String,
}

struct Live {
    runtime: tokio::runtime::Runtime,
    flow: LiveFlow,
    events: Vec<MessageEvent>,
    db_path: String,
    window_days: u32,
    tz_offset_hours: i32,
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
        events: Vec::new(),
        db_path: String::new(),
        window_days: 7,
        tz_offset_hours: 0,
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

/// Сколько событий уже поймано — интерфейс показывает это счётчиком.
#[uniffi::export]
pub fn live_collected() -> Result<u32, FfiError> {
    let guard = lock()?;
    Ok(guard.as_ref().map(|live| live.events.len()).unwrap_or(0) as u32)
}

/// Запомнить, куда писать профиль и в каком окне его считать.
#[uniffi::export]
pub fn live_configure(
    db_path: String,
    window_days: u32,
    tz_offset_hours: i32,
) -> Result<(), FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    live.db_path = db_path;
    live.window_days = window_days.clamp(1, 365);
    live.tz_offset_hours = tz_offset_hours;
    Ok(())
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

/// Подождать следующее сообщение. `None` — за отведённое время ничего
/// не пришло, это норма для тихого аккаунта.
#[uniffi::export]
pub fn live_next(timeout_ms: u32) -> Result<Option<LiveEvent>, FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    let timeout = Duration::from_millis(timeout_ms.clamp(100, 60_000) as u64);
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        let slice = left.min(WAIT_SLICE);
        let event = live
            .runtime
            .block_on(live.flow.next_event(slice))
            .map_err(FfiError::new)?;
        let Some(event) = event else {
            if PAUSED.load(std::sync::atomic::Ordering::Relaxed) {
                return Ok(None);
            }
            continue;
        };
        let shown = LiveEvent {
            chat_hash: format!("{:016x}", event.chat_id_hash),
            length_chars: event.length_chars,
            when: event.timestamp,
            outgoing: event.is_outgoing,
        };
        live.events.push(event);
        // Раз в 20 событий фиксируем состояние сессии: тогда ключ и pts
        // переживают внезапное убийство процесса.
        if live.events.len() % 20 == 0 {
            let _ = live.flow.flush();
        }
        // Держим буфер ограниченным: профиль считается по последним событиям.
        if live.events.len() > MAX_EVENTS {
            let extra = live.events.len() - MAX_EVENTS;
            live.events.drain(0..extra);
        }
        return Ok(Some(shown));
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
        })
        .collect())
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
    }
}

/// Пересчитать окна из накопленных событий, записать в базу и вернуть отчёт.
#[uniffi::export]
pub fn live_report() -> Result<crate::ProfileReport, FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    if live.db_path.is_empty() {
        return Err(FfiError::new("живая сессия: не задан путь к базе"));
    }
    let db = live.db_path.clone();
    let window_days = live.window_days;
    let tz = live.tz_offset_hours;
    live.flow.flush().map_err(FfiError::new)?;
    let events = std::mem::take(&mut live.events);
    let result = cli::analyze_events(&events, window_days, Some(&db), tz).map_err(FfiError::new);
    if let Some(live) = guard.as_mut() {
        live.events = events;
    }
    result?;
    crate::load(&db)
}

/// Закрыть сессию: состояние сбрасывается на диск, буфер освобождается.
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
