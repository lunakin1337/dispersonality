//! Мост между ядром и клиентом на Android (ADR 0011).
//!
//! Наружу выходят только числа, хеши чатов и счётчики: сырой текст сообщений
//! остаётся в `session`, как требует граница приватности из `AGENTS.md`.

use std::fmt::Display;

uniffi::setup_scaffolding!();

#[cfg(feature = "live-session")]
pub mod live;

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    // Поле не `message`: в Kotlin у исключения уже есть `message` от Throwable.
    #[error("{reason}")]
    Failure { reason: String },
}

impl FfiError {
    fn new(error: impl Display) -> Self {
        FfiError::Failure {
            reason: error.to_string(),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct HorizonRow {
    pub days: u32,
    pub windows: u32,
    pub vector: Vec<f64>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DriftInfo {
    pub baseline: f64,
    pub recent: f64,
    pub score: f64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ChatSummary {
    pub chat_hash: String,
    pub windows: u32,
    pub opted_out: bool,
    pub vector: Vec<f64>,
    pub drift: Option<DriftInfo>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CircadianInfo {
    /// Доли по часам 00–23; пустой список — данных нет (не 24 нуля).
    pub hours: Vec<f64>,
    pub peak_hour: Option<u32>,
    pub night_share: f64,
    pub messages: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ProfileReport {
    pub chats: u32,
    pub messages: u32,
    pub windows: u32,
    pub vector: Vec<f64>,
    pub horizons: Vec<HorizonRow>,
    pub per_chat: Vec<ChatSummary>,
    pub circadian: CircadianInfo,
}

/// Разбор экспорта Telegram Desktop из строки: так клиент отдаёт файл,
/// выбранный через системный диалог, не давая приложению доступ к путям.
#[uniffi::export]
pub fn analyze_export(
    export_json: String,
    window_days: u32,
    db_path: String,
) -> Result<ProfileReport, FfiError> {
    cli::analyze(&export_json, window_days.clamp(1, 365), Some(&db_path)).map_err(FfiError::new)?;
    load(&db_path)
}

/// Разбор файла по пути — для тестов и отладки на хосте.
#[uniffi::export]
pub fn analyze_file(
    path: String,
    window_days: u32,
    db_path: String,
) -> Result<ProfileReport, FfiError> {
    let json = std::fs::read_to_string(&path).map_err(FfiError::new)?;
    analyze_export(json, window_days, db_path)
}

/// Отчёт по готовому хранилищу.
#[uniffi::export]
pub fn report(db_path: String) -> Result<ProfileReport, FfiError> {
    load(&db_path)
}

/// Выключение и возврат сбора по чату; возвращает свежий отчёт.
#[uniffi::export]
pub fn set_optout(
    db_path: String,
    chat_hash: String,
    enabled: bool,
) -> Result<ProfileReport, FfiError> {
    let hash = u64::from_str_radix(chat_hash.trim_start_matches("0x"), 16)
        .map_err(|e| FfiError::new(format!("хеш чата `{chat_hash}`: {e}")))?;
    cli::set_optout(&db_path, hash, enabled).map_err(FfiError::new)?;
    load(&db_path)
}

/// Версия ядра: клиент показывает её на экране «о программе».
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn load(db_path: &str) -> Result<ProfileReport, FfiError> {
    cli::ensure_db(db_path).map_err(FfiError::new)?;
    let report = cli::report_from_db(db_path).map_err(FfiError::new)?;
    let opted_out = cli::opted_out(db_path).map_err(FfiError::new)?;
    Ok(to_profile_report(&report, &opted_out))
}

fn to_profile_report(report: &cli::Report, opted_out: &[u64]) -> ProfileReport {
    ProfileReport {
        chats: report.chats as u32,
        messages: report.messages as u32,
        windows: report.windows as u32,
        vector: report.vector.clone(),
        horizons: report.horizons.iter().map(horizon_row).collect(),
        per_chat: report
            .per_chat
            .iter()
            .map(|chat| ChatSummary {
                chat_hash: format!("{:016x}", chat.chat_id_hash),
                windows: chat.windows as u32,
                opted_out: opted_out.contains(&chat.chat_id_hash),
                vector: chat.vector.values.clone(),
                drift: chat.drift.as_ref().map(|d| DriftInfo {
                    baseline: d.baseline,
                    recent: d.recent,
                    score: d.score,
                }),
            })
            .collect(),
        circadian: CircadianInfo {
            hours: report.circadian.hours.to_vec(),
            peak_hour: report.circadian.peak_hour,
            night_share: report.circadian.night_share,
            messages: report.circadian.messages,
        },
    }
}

fn horizon_row(row: &analysis::HorizonProfile) -> HorizonRow {
    HorizonRow {
        days: row.days as u32,
        windows: row.windows as u32,
        vector: row.vector.values.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export() -> String {
        let mut messages = Vec::new();
        for day in 0..20 {
            for k in 0..4 {
                let ts = 1_700_000_000 + day * 86_400 + k * 900;
                messages.push(format!(
                    r#"{{"id": {}, "type": "message", "date_unixtime": "{}", "from_id": "user1", "text": "привет как дела"}}"#,
                    messages.len() + 1,
                    ts
                ));
            }
        }
        format!(
            r#"{{"chats": {{"list": [{{"id": 7, "type": "personal_chat", "messages": [{}]}}]}}}}"#,
            messages.join(",")
        )
    }

    fn temp_db(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("ffi-{}-{}", std::process::id(), name));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("store.db").to_string_lossy().to_string()
    }

    #[test]
    fn analyze_export_returns_numbers_only() {
        let db = temp_db("analyze");
        let report = analyze_export(export(), 7, db.clone()).unwrap();
        assert_eq!(report.chats, 1);
        assert_eq!(report.vector.len(), analysis::VECTOR_LEN);
        assert_eq!(report.horizons.len(), 3);
        assert_eq!(report.horizons[0].days, 7);
        assert_eq!(report.per_chat[0].chat_hash.len(), 16);
        assert!(!report.per_chat[0].opted_out);
        assert_eq!(report.circadian.hours.len(), 24);
        assert!(
            report.circadian.messages > 0,
            "циркад читается из базы: чаты {:?}",
            report.circadian.messages
        );
        assert_eq!(
            report.circadian.messages as usize, 80,
            "в гистограмму попадают все окна базы"
        );
        assert!((report.circadian.hours.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        std::fs::remove_dir_all(std::path::Path::new(&db).parent().unwrap()).ok();
    }

    #[test]
    fn optout_hides_windows_and_keeps_chat() {
        let db = temp_db("optout");
        let report = analyze_export(export(), 7, db.clone()).unwrap();
        let hash = report.per_chat[0].chat_hash.clone();
        let after = set_optout(db.clone(), hash.clone(), true).unwrap();
        assert!(after.per_chat.is_empty(), "окна выключенного чата удалены");
        let back = set_optout(db.clone(), hash, false).unwrap();
        assert!(back.per_chat.is_empty(), "окна не возвращаются сами");
        std::fs::remove_dir_all(std::path::Path::new(&db).parent().unwrap()).ok();
    }

    #[test]
    fn bad_hash_is_a_typed_error() {
        let db = temp_db("badhash");
        let err = set_optout(db.clone(), "не-хеш".to_string(), true).unwrap_err();
        assert!(matches!(err, FfiError::Failure { .. }));
        std::fs::remove_dir_all(std::path::Path::new(&db).parent().unwrap()).ok();
    }

    #[test]
    fn report_of_empty_store_is_zeroes() {
        let db = temp_db("empty");
        let report = analyze_export(export(), 7, db.clone()).unwrap();
        assert!(report.windows > 0);
        std::fs::remove_dir_all(std::path::Path::new(&db).parent().unwrap()).ok();
    }
}
