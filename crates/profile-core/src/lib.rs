//! Схема типов между крейтами (ADR 0003, 0006).
//!
//! Сырой текст сообщений не существует в этом крейте: `MessageEvent`
//! несёт только метаданные и числовую статистику текста. Граница
//! приватности — в `crates/session`.

/// Числовая статистика текста сообщения (ADR 0006). Считается внутри
/// `session`, где текст ещё существует; сам текст сюда не попадает.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct TextStats {
    /// Знаки пунктуации / непробельные символы, 0.0 — пунктуации нет.
    pub punctuation_rate: f64,
    /// Есть вопросительный знак (ASCII или арабский).
    pub has_question: bool,
    /// Заглавные буквы / буквы, 0.0 — букв нет.
    pub uppercase_ratio: f64,
    pub word_count: u32,
}

/// Событие сообщения без содержимого. Единственный тип, проходящий
/// от источника (`session`) к потребителям (`features`, `profile`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MessageEvent {
    pub chat_id_hash: u64,
    pub message_id: i64,
    pub author_id_hash: u64,
    /// Секунды с эпохи UTC.
    pub timestamp: i64,
    pub length_chars: u32,
    pub is_outgoing: bool,
    pub attachment: AttachmentKind,
    pub text: TextStats,
}

/// Тип вложения — признак, содержимое не передаётся.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    None,
    Media,
    File,
    Sticker,
    Voice,
}

/// Стилометрические признаки одного окна.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct StyleFeatures {
    pub mean_length: f64,
    pub length_var: f64,
    pub punctuation_rate: f64,
    pub question_rate: f64,
    pub uppercase_rate: f64,
}

/// Поведенческие признаки одного окна.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct BehaviorFeatures {
    pub messages_per_day: f64,
    pub night_share: f64,
    pub reply_latency_mean: f64,
}

/// Признаки окна; расширение — только добавлением именованного поля.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WindowFeatures {
    pub schema_version: u32,
    pub style: StyleFeatures,
    pub behavior: BehaviorFeatures,
    /// Начало и конец окна, секунды с эпохи UTC.
    pub window: (i64, i64),
}

pub const SCHEMA_VERSION: u32 = 2;

impl Default for WindowFeatures {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            style: StyleFeatures::default(),
            behavior: BehaviorFeatures::default(),
            window: (0, 0),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SchemaError {
    #[error("unsupported schema_version {found}, expected <= {expected}")]
    UnsupportedVersion { found: u32, expected: u32 },
}

impl WindowFeatures {
    /// Чтение старого снапшота: несовместимая версия — типизированная
    /// ошибка, не паника (правило AGENTS.md). Снапшоты прошлых версий
    /// принимаются как есть.
    pub fn validate(self) -> Result<Self, SchemaError> {
        if self.schema_version > SCHEMA_VERSION {
            return Err(SchemaError::UnsupportedVersion {
                found: self.schema_version,
                expected: SCHEMA_VERSION,
            });
        }
        Ok(self)
    }
}

/// Источник событий (ADR 0003): мок, экспорт Telegram Desktop,
/// живая сессия — реализуются в своих крейтах против этого трейта.
pub trait EventSource {
    /// Пакет событий в порядке поступления.
    fn next_batch(&mut self, max_len: usize) -> Result<Vec<MessageEvent>, SourceError>;
}

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("source exhausted")]
    Exhausted,
    #[error("underlying error: {0}")]
    Other(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event() -> MessageEvent {
        MessageEvent {
            chat_id_hash: 7,
            message_id: 42,
            author_id_hash: 9,
            timestamp: 1_705_314_225,
            length_chars: 11,
            is_outgoing: true,
            attachment: AttachmentKind::Voice,
            text: TextStats {
                punctuation_rate: 2.0 / 11.0,
                has_question: true,
                uppercase_ratio: 0.25,
                word_count: 2,
            },
        }
    }

    #[test]
    fn default_window_is_current_schema_version() {
        assert_eq!(WindowFeatures::default().schema_version, SCHEMA_VERSION);
    }

    #[test]
    fn validate_accepts_older_and_current_snapshots() {
        let old = WindowFeatures {
            schema_version: 1,
            ..Default::default()
        };
        assert!(old.validate().is_ok());
        assert!(WindowFeatures::default().validate().is_ok());
    }

    #[test]
    fn validate_rejects_future_snapshot_without_panic() {
        let future = WindowFeatures {
            schema_version: SCHEMA_VERSION + 1,
            ..Default::default()
        };
        assert!(matches!(
            future.validate(),
            Err(SchemaError::UnsupportedVersion { .. })
        ));
    }

    #[test]
    fn message_event_roundtrips_through_json() {
        let json = serde_json::to_string(&event()).unwrap();
        let back: MessageEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(back, event());
        assert_eq!(back.text.word_count, 2);
    }
}
