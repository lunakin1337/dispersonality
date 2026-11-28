//! Живая сессия Telegram на телефоне (ADR 0005, 0011) — за фича-флагом
//! `live-session`.
//!
//! Вызовы блокирующие: Kotlin зовёт их из рабочего потока, а не с UI.
//! Через границу уходят только хеши, длины и время — текста сообщений
//! в этой структуре нет по построению (`MessageEvent`).

use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use profile_core::MessageEvent;
use session::live::{LiveConfig, LiveFlow};

use crate::FfiError;

/// Сколько событий держим в памяти для пересчёта профиля.
const MAX_EVENTS: usize = 50_000;

/// Событие для интерфейса: без текста, только размер и время.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LiveEvent {
    /// Хеш чата в hex — тот же, что в отчёте и в opt-out.
    pub chat_hash: String,
    pub length_chars: u32,
    pub when: i64,
    pub outgoing: bool,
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
    if !authorized {
        runtime
            .block_on(flow.request_code())
            .map_err(FfiError::new)?;
    }
    let state = if authorized {
        "authorized"
    } else {
        "code_sent"
    };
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

/// Подождать следующее сообщение. `None` — за отведённое время ничего
/// не пришло, это норма для тихого аккаунта.
#[uniffi::export]
pub fn live_next(timeout_ms: u32) -> Result<Option<LiveEvent>, FfiError> {
    let mut guard = lock()?;
    let live = opened(&mut guard)?;
    let timeout = Duration::from_millis(timeout_ms.clamp(100, 60_000) as u64);
    let event = live
        .runtime
        .block_on(live.flow.next_event(timeout))
        .map_err(FfiError::new)?;
    let Some(event) = event else {
        return Ok(None);
    };
    let shown = LiveEvent {
        chat_hash: format!("{:016x}", event.chat_id_hash),
        length_chars: event.length_chars,
        when: event.timestamp,
        outgoing: event.is_outgoing,
    };
    live.events.push(event);
    // Держим буфер ограниченным: профиль считается по последним событиям.
    if live.events.len() > MAX_EVENTS {
        let extra = live.events.len() - MAX_EVENTS;
        live.events.drain(0..extra);
    }
    Ok(Some(shown))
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
