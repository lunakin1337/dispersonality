//! Конвейер «экспорт → окна → признаки → хранилище → вектор».
//! Первый запускаемый артефакт проекта (M0): проверяет весь путь
//! без сети, телефона и api_id.

use profile_core::{MessageEvent, WindowFeatures};
use std::collections::{BTreeMap, HashSet};

pub mod serve;

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error("экспорт: {0}")]
    Export(#[from] session::export::ExportError),
    #[error("хранилище: {0}")]
    Store(#[from] profile::StoreError),
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("файл: {0}")]
    Io(#[from] std::io::Error),
}

pub struct Report {
    pub chats: usize,
    pub messages: usize,
    pub windows: usize,
    pub vector: Vec<f64>,
    /// Профили за 7/30/90 дней, оканчивающиеся на последнем окне.
    pub horizons: Vec<analysis::HorizonProfile>,
    /// Всё то же по отдельности на каждый чат: дрейф имеет смысл только
    /// внутри одной личности, общий вектор его размывает.
    pub per_chat: Vec<analysis::ChatReport>,
    /// Часы суток (ADR 0012) по всем окнам отчёта.
    pub circadian: analysis::CircadianProfile,
}

/// Отчёт по базе: все сохранённые окна без экспорта.
///
/// Нужен для дашборда: `analyze` может быть запущен на другом хосте, а база
/// при этом лежит здесь.
pub fn report_from_db(db: &str) -> Result<Report, CliError> {
    let store = profile::FeatureStore::open(rusqlite::Connection::open(db)?)?;
    let chats = store.chats()?;
    let mut windows = Vec::new();
    for chat in &chats {
        windows.extend(store.range(*chat, 0, i64::MAX)?);
    }
    let end = windows.iter().map(|w| w.window.1).max().unwrap_or(0);
    Ok(Report {
        chats: chats.len(),
        messages: 0,
        windows: windows.len(),
        vector: analysis::aggregate(&windows).values,
        horizons: analysis::horizon_profiles(&windows, end),
        per_chat: analysis::chat_reports(&windows),
        circadian: analysis::circadian(&windows),
    })
}

/// Дашборд по базе: HTML пишется в `out` и путь возвращается.
pub fn write_dashboard(db: &str, out: &str) -> Result<usize, CliError> {
    let report = report_from_db(db)?;
    let page = analysis::dashboard::html(&report.per_chat, &report.circadian);
    std::fs::write(out, page)?;
    Ok(report.chats)
}

pub use analysis::chat_reports;

/// Включить/выключить чат в хранилище (ADR 0005). Включение удаляет окна
/// чата: opt-out убирает уже собранное, а не только прекращает сбор.
pub fn set_optout(db: &str, chat_id_hash: u64, enabled: bool) -> Result<(), CliError> {
    let store = profile::FeatureStore::open(rusqlite::Connection::open(db)?)?;
    store.set_optout(chat_id_hash, enabled)?;
    Ok(())
}

/// Чаты, выключенные opt-out: окна у них уже удалены, но в клиенте они
/// остаются видимыми, иначе выключить чат было бы нельзя вернуть.
pub fn opted_out(db: &str) -> Result<Vec<u64>, CliError> {
    let store = profile::FeatureStore::open(rusqlite::Connection::open(db)?)?;
    Ok(store.opted_out()?)
}

/// Создаёт файл хранилища и схему, если их ещё нет: клиент можно открыть
/// на чистой машине, до первого анализа.
pub fn ensure_db(db: &str) -> Result<(), CliError> {
    profile::FeatureStore::open(rusqlite::Connection::open(db)?)?;
    Ok(())
}

/// Разбор экспорта и нарезка на окна по `window_days` дней на чат.
/// `time_offset_hours` — смещение локального времени от UTC для признака
/// «ночь» (3 — MSK).
pub fn build_windows(
    json: &str,
    window_days: u32,
    time_offset_hours: i32,
) -> Result<(BTreeMap<u64, usize>, Vec<WindowFeatures>), CliError> {
    let events = session::export::parse_export(json)?;
    let mut messages_per_chat: BTreeMap<u64, usize> = BTreeMap::new();
    for e in &events {
        *messages_per_chat.entry(e.chat_id_hash).or_default() += 1;
    }
    let windows = windows_from_events(&events, window_days.max(1), time_offset_hours);
    Ok((messages_per_chat, windows))
}

fn windows_from_events(
    events: &[MessageEvent],
    window_days: u32,
    time_offset_hours: i32,
) -> Vec<WindowFeatures> {
    let secs = i64::from(window_days) * 86_400;
    let mut per_chat: BTreeMap<u64, Vec<&MessageEvent>> = BTreeMap::new();
    for e in events {
        per_chat.entry(e.chat_id_hash).or_default().push(e);
    }
    let mut out = Vec::new();
    for chat_events in per_chat.values() {
        let Some(first) = chat_events.first() else {
            continue;
        };
        let mut buckets: BTreeMap<i64, Vec<MessageEvent>> = BTreeMap::new();
        for e in chat_events {
            let index = (e.timestamp - first.timestamp).div_euclid(secs);
            buckets.entry(index).or_default().push((*e).clone());
        }
        for (index, group) in buckets {
            let start = first.timestamp + index * secs;
            let chat_hash = group[0].chat_id_hash;
            let mut f = features::window_features(&group, secs, time_offset_hours);
            f.chat_id_hash = chat_hash;
            f.window = (start, start + secs);
            out.push(f);
        }
    }
    out
}

/// Полный прогон: окна, агрегат, при необходимости запись в SQLite.
/// `db`-запись требует, чтобы у каждого окна была личность (`chat_id_hash`),
/// которую нарезка проставляет из хеша чата.
pub fn analyze(json: &str, window_days: u32, db: Option<&str>) -> Result<Report, CliError> {
    analyze_tz(json, window_days, db, 3)
}

/// То же с явным часовым поясом (смещение от UTC в часах).
pub fn analyze_tz(
    json: &str,
    window_days: u32,
    db: Option<&str>,
    time_offset_hours: i32,
) -> Result<Report, CliError> {
    let events = session::export::parse_export(json)?;
    analyze_events(&events, window_days, db, time_offset_hours)
}

/// То же, но из уже нормализованных событий — путь живой сессии (ADR 0005).
/// Сырой текст сюда не доходит: у `MessageEvent` только хеши, длины и время.
pub fn analyze_events(
    events: &[MessageEvent],
    window_days: u32,
    db: Option<&str>,
    time_offset_hours: i32,
) -> Result<Report, CliError> {
    let mut per_chat_messages: BTreeMap<u64, usize> = BTreeMap::new();
    for e in events {
        *per_chat_messages.entry(e.chat_id_hash).or_default() += 1;
    }
    let mut windows = windows_from_events(events, window_days.max(1), time_offset_hours);
    if let Some(path) = db {
        let store = profile::FeatureStore::open(rusqlite::Connection::open(path)?)?;
        // Opt-out (ADR 0005): выключенный чат не попадает ни в отчёт, ни в БД.
        let excluded: HashSet<u64> = store.opted_out()?.into_iter().collect();
        for chat in &excluded {
            per_chat_messages.remove(chat);
        }
        windows.retain(|w| !excluded.contains(&w.chat_id_hash));
        for w in &windows {
            store.put(w)?;
        }
    }
    Ok(report_from(&windows, per_chat_messages))
}

fn report_from(windows: &[WindowFeatures], per_chat_messages: BTreeMap<u64, usize>) -> Report {
    let chats = per_chat_messages.len();
    let messages = per_chat_messages.values().sum();
    let vector = analysis::aggregate(windows).values;
    // Конец наблюдения — конец самого позднего окна: горизонты считаются
    // назад от него, а не от «сейчас», чтобы прогон был воспроизводим.
    let end = windows.iter().map(|w| w.window.1).max().unwrap_or(0);
    let horizons = analysis::horizon_profiles(windows, end);
    let per_chat = chat_reports(windows);
    Report {
        chats,
        messages,
        windows: windows.len(),
        vector,
        horizons,
        per_chat,
        circadian: analysis::circadian(windows),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPORT: &str = r#"{
      "personal_information": {"user_id": 111},
      "chats": {"list": [
        {"id": 7, "type": "personal_chat", "messages": [
          {"id": 1, "type": "message", "date_unixtime": "1705314225",
           "from_id": "user111", "text": "Привет!"},
          {"id": 2, "type": "message", "date_unixtime": "1705320000",
           "from_id": "user222", "text": "Привет, как дела?"}
        ]},
        {"id": 8, "type": "personal_chat", "messages": [
          {"id": 1, "type": "message", "date_unixtime": "1705500000",
           "from_id": "user111", "text": "ну что"}
        ]}
      ]}
    }"#;

    #[test]
    fn counts_chats_and_messages() {
        let (per_chat, windows) = build_windows(EXPORT, 7, 3).unwrap();
        assert_eq!(per_chat.len(), 2);
        assert_eq!(per_chat.values().sum::<usize>(), 3);
        assert_eq!(windows.len(), 2);
    }

    #[test]
    fn one_day_window_splits_messages() {
        let (_, windows) = build_windows(EXPORT, 1, 3).unwrap();
        // чат 7: два сообщения в один день → 1 окно; чат 8 → 1 окно
        assert_eq!(windows.len(), 2);
    }

    #[test]
    fn windows_carry_chat_identity_and_bounds() {
        let (_, windows) = build_windows(EXPORT, 7, 3).unwrap();
        assert_eq!(windows[0].window.1 - windows[0].window.0, 7 * 86_400);
        // личность окна = хеш чата; нулевой хеш хранилище отклоняет
        assert!(windows.iter().all(|w| w.chat_id_hash != 0));
        let hashes: HashSet<u64> = windows.iter().map(|w| w.chat_id_hash).collect();
        assert_eq!(hashes.len(), 2);
        assert!(windows.iter().all(|w| w.schema_version >= 1));
    }

    #[test]
    fn messages_per_day_uses_window_days_not_span() {
        // Оба сообщения чата "7" в пределах часа; при окне 7 дней
        // messages_per_day = 2/7, а не 2.
        let (_, windows) = build_windows(EXPORT, 7, 3).unwrap();
        let chat7 = windows
            .iter()
            .find(|w| w.chat_id_hash == session::hash_id("chat:7"))
            .expect("окно чата 7");
        assert!(
            (chat7.behavior.messages_per_day - 2.0 / 7.0).abs() < 1e-9,
            "got {}",
            chat7.behavior.messages_per_day
        );
    }

    #[test]
    fn analyze_produces_six_value_vector() {
        let report = analyze(EXPORT, 7, None).unwrap();
        assert_eq!(report.vector.len(), analysis::VECTOR_LEN);
        assert_eq!(report.vector.len(), 6);
        assert!(report.vector[0] > 0.0);
        // TTR на одном коротком сообщении — «нет данных», а не ноль-обманка
        assert_eq!(report.vector[4], 0.0);
        assert!(report.vector[5] > 0.0);
    }

    #[test]
    fn analyze_reports_three_horizons() {
        let report = analyze(EXPORT, 7, None).unwrap();
        assert_eq!(report.horizons.len(), 3);
        let days: Vec<i64> = report.horizons.iter().map(|h| h.days).collect();
        assert_eq!(days, analysis::HORIZONS_DAYS.to_vec());
        // конец наблюдения — конец самого позднего окна (чат 8)
        let end = 1_706_104_800;
        assert_eq!(report.horizons[0].period.1, end);
        // в последнюю неделю попадают оба окна: окно чата 7 перекрывает её
        // на 419 025 с, окно чата 8 — целиком
        assert_eq!(report.horizons[0].windows, 2);
        // в квартал попадают оба окна
        assert_eq!(report.horizons[2].windows, 2);
        assert!(!report.horizons[0].vector.is_empty());
    }

    #[test]
    fn analyze_skips_opted_out_chat() {
        let dir = std::env::temp_dir().join(format!("disp-optout-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("p.db");
        let db_path = db.to_str().unwrap();
        let first = analyze(EXPORT, 7, Some(db_path)).unwrap();
        assert_eq!(first.per_chat.len(), 2);
        let victim = first.per_chat[0].chat_id_hash;
        set_optout(db_path, victim, true).unwrap();
        let second = analyze(EXPORT, 7, Some(db_path)).unwrap();
        assert_eq!(second.per_chat.len(), 1);
        assert_ne!(second.per_chat[0].chat_id_hash, victim);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn per_chat_reports_keep_chats_apart() {
        let report = analyze(EXPORT, 7, None).unwrap();
        assert_eq!(report.per_chat.len(), 2);
        assert!(report.per_chat.iter().all(|c| c.windows == 1));
        // один чат, одно окно — трёх месяцев нет, дрейфа быть не может
        assert!(report.per_chat.iter().all(|c| c.drift.is_none()));
    }

    fn long_export(days: usize, early_per_day: usize, late_per_day: usize) -> String {
        let base = 1_700_000_000i64;
        let mut messages = Vec::new();
        for day in 0..days {
            let per_day = if day < 60 {
                early_per_day
            } else {
                late_per_day
            };
            for k in 0..per_day {
                let ts = base + day as i64 * 86_400 + k as i64 * 1_800;
                messages.push(format!(
                    r#"{{"id": {}, "type": "message", "date_unixtime": "{}", "from_id": "user1", "text": "сообщение {}"}}"#,
                    messages.len() + 1,
                    ts,
                    messages.len() + 1
                ));
            }
        }
        format!(
            r#"{{"chats": {{"list": [{{"id": 9, "type": "personal_chat", "messages": [{}]}}]}}}}"#,
            messages.join(",")
        )
    }

    #[test]
    fn per_chat_report_detects_sustained_drop() {
        let json = long_export(120, 6, 2);
        let report = analyze(&json, 7, None).unwrap();
        assert_eq!(report.per_chat.len(), 1);
        let chat = &report.per_chat[0];
        let drift = chat.drift.as_ref().expect("длительный спад — дрейф");
        assert!(drift.recent < drift.baseline, "{:?}", drift);
    }

    #[test]
    fn per_chat_report_ignores_two_week_vacation() {
        // 60 дней по 4, 14 дней тишины, 30 дней снова по 4.
        let mut messages = Vec::new();
        let base = 1_700_000_000i64;
        let push_day = |day: i64, per_day: usize, messages: &mut Vec<String>| {
            for k in 0..per_day {
                let ts = base + day * 86_400 + k as i64 * 1_800;
                messages.push(format!(
                    r#"{{"id": {}, "type": "message", "date_unixtime": "{}", "from_id": "user1", "text": "сообщение"}}"#,
                    messages.len() + 1,
                    ts
                ));
            }
        };
        for day in 0..60 {
            push_day(day, 4, &mut messages);
        }
        for day in 74..104 {
            push_day(day, 4, &mut messages);
        }
        let json = format!(
            r#"{{"chats": {{"list": [{{"id": 9, "type": "personal_chat", "messages": [{}]}}]}}}}"#,
            messages.join(",")
        );
        let report = analyze(&json, 7, None).unwrap();
        assert!(
            report.per_chat[0].drift.is_none(),
            "отпуск не должен быть дрейфом: {:?}",
            report.per_chat[0].drift
        );
    }

    #[test]
    fn analyze_writes_via_feature_store() {
        let dir = std::env::temp_dir().join(format!("disp-{}-{}", std::process::id(), 1));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.db");
        let p = path.to_string_lossy().to_string();
        let report = analyze(EXPORT, 7, Some(&p)).unwrap();
        assert_eq!(report.windows, 2);
        let conn = rusqlite::Connection::open(&path).unwrap();
        let store = profile::FeatureStore::open(conn).unwrap();
        // окна читаются по личности чата; два чата — две отдельные группы
        assert_eq!(store.chats().unwrap().len(), 2);
        assert_eq!(
            store
                .range(session::hash_id("chat:7"), 0, i64::MAX)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .range(session::hash_id("chat:8"), 0, i64::MAX)
                .unwrap()
                .len(),
            1
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
