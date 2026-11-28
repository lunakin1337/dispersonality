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
    /// Различных словоформ (нижний регистр, только буквы и цифры), ADR 0009.
    /// Наружу как TTR не выносится: на коротком сообщении это шум.
    #[serde(default)]
    pub unique_words: u32,
    /// Сегментов с `[.!?…]` или переводом строки и хотя бы одним словом.
    #[serde(default)]
    pub sentence_count: u32,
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
    /// Среднее TTR по сообщениям с числом слов не меньше порога (ADR 0009).
    /// `0.0` — таких сообщений в окне нет или снапшот старше v4.
    #[serde(default)]
    pub ttr: f64,
    /// Σ слов / Σ предложений по окну; `0.0` — предложений нет.
    #[serde(default)]
    pub mean_sentence_words: f64,
}

/// Поведенческие признаки одного окна.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct BehaviorFeatures {
    pub messages_per_day: f64,
    pub night_share: f64,
    pub reply_latency_mean: f64,
}

/// Квантили задержки ответа (ADR 0008): p10/p50/p90, Hyndman–Fan тип 7.
/// `n` — число пар «исходящее → следующее входящее»; `n == 0` значит
/// «пар не было» и хранится как `None`, а не как нули.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LatencyQuantiles {
    pub p10: f64,
    pub p50: f64,
    pub p90: f64,
    pub n: u32,
}

/// Гистограмма длины сообщений по `LENGTH_EDGES`, верхняя граница корзины
/// включительно. `total` — сумма корзин: нормализация не доверяет массиву.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LengthHistogram {
    pub buckets: [u32; 8],
    pub total: u32,
}

impl LengthHistogram {
    /// Корзина для длины `len` по границам `LENGTH_EDGES`.
    pub fn bucket_of(len: u32) -> usize {
        let mut i = 0;
        while i < LENGTH_EDGES.len() && len > LENGTH_EDGES[i] {
            i += 1;
        }
        i
    }

    pub fn push(&mut self, len: u32) {
        self.buckets[Self::bucket_of(len)] += 1;
        self.total += 1;
    }
}

/// Распределение сообщений по часам локальных суток (0–23), ADR 0012.
/// `total` — сумма корзин: нормализация не доверяет массиву.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HourHistogram {
    pub hours: [u32; 24],
    pub total: u32,
}

impl HourHistogram {
    /// Сообщение в час `hour` (0–23); значения вне диапазона отбрасываются,
    /// чтобы битая запись не разъехалась с `total`.
    pub fn push(&mut self, hour: u32) {
        if let Some(slot) = self.hours.get_mut(hour as usize) {
            *slot += 1;
            self.total += 1;
        }
    }
}

/// Верхние границы первых семи корзин; восьмая — всё, что больше последней.
/// Константа, чтобы корзины были сравнимы между версиями и запусками.
pub const LENGTH_EDGES: [u32; 7] = [0, 20, 50, 100, 200, 500, 1000];

/// Признаки окна; расширение — только добавлением именованного поля.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WindowFeatures {
    pub schema_version: u32,
    /// Личность окна: хеш чата, окнами которого оно вырезано. `0` —
    /// зарезервированный сентинел «личность не задана»; хранилище такие
    /// окна отклоняет.
    pub chat_id_hash: u64,
    pub style: StyleFeatures,
    pub behavior: BehaviorFeatures,
    /// Начало и конец окна, секунды с эпохи UTC.
    pub window: (i64, i64),
    /// `None` — пар «исходящее → входящее» не было (или запись схемы v2).
    pub latency: Option<LatencyQuantiles>,
    pub length_histogram: LengthHistogram,
    /// Часы суток локального времени автора (ADR 0012). В снапшотах до v5
    /// поля не было — читается как пустая гистограмма.
    #[serde(default)]
    pub hour_histogram: HourHistogram,
}

pub const SCHEMA_VERSION: u32 = 5;

impl Default for WindowFeatures {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            chat_id_hash: 0,
            style: StyleFeatures::default(),
            behavior: BehaviorFeatures::default(),
            window: (0, 0),
            latency: None,
            length_histogram: LengthHistogram::default(),
            hour_histogram: HourHistogram::default(),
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
    /// ошибка, не паника (правило AGENTS.md). Снапшоты v1–v2 принимаются,
    /// но поля, которых в них не было, сбрасываются к «нет данных»:
    /// `latency = None`, пустая гистограмма, `chat_id_hash = 0`.
    pub fn validate(mut self) -> Result<Self, SchemaError> {
        if self.schema_version > SCHEMA_VERSION {
            return Err(SchemaError::UnsupportedVersion {
                found: self.schema_version,
                expected: SCHEMA_VERSION,
            });
        }
        if self.schema_version < 3 {
            self.latency = None;
            self.length_histogram = LengthHistogram::default();
            self.chat_id_hash = 0;
        }
        if self.schema_version < 4 {
            // v3-снапшот не содержал этих признаков: «нет данных», а не нули.
            self.style.ttr = 0.0;
            self.style.mean_sentence_words = 0.0;
        }
        if self.schema_version < 5 {
            self.hour_histogram = HourHistogram::default();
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
                unique_words: 1,
                sentence_count: 1,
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
    fn v2_snapshot_reads_with_no_distribution_data() {
        let v2 = WindowFeatures {
            schema_version: 2,
            chat_id_hash: 77,
            latency: Some(LatencyQuantiles {
                p10: 1.0,
                p50: 2.0,
                p90: 3.0,
                n: 5,
            }),
            length_histogram: LengthHistogram {
                buckets: [1, 0, 0, 0, 0, 0, 0, 0],
                total: 1,
            },
            ..Default::default()
        };
        let back = serde_json::from_str::<WindowFeatures>(&serde_json::to_string(&v2).unwrap())
            .unwrap()
            .validate()
            .unwrap();
        assert_eq!(back.chat_id_hash, 0);
        assert_eq!(back.latency, None);
        assert_eq!(back.length_histogram.total, 0);
    }

    #[test]
    fn v3_snapshot_reads_without_ttr_and_sentence_data() {
        // v3-JSON не содержит ttr/mean_sentence_words: поля должны
        // прочитаться как «нет данных», а не сломать разбор.
        let v3 = r#"{"schema_version":3,"chat_id_hash":5,"style":{"mean_length":10.0,
            "length_var":1.0,"punctuation_rate":0.1,"question_rate":0.2,
            "uppercase_rate":0.3},"behavior":{"messages_per_day":2.0,
            "night_share":0.1,"reply_latency_mean":60.0},"window":[0,604800],
            "latency":null,"length_histogram":{"buckets":[0,0,0,0,0,0,0,0],"total":0}}"#;
        let w = serde_json::from_str::<WindowFeatures>(v3)
            .unwrap()
            .validate()
            .unwrap();
        assert_eq!(w.schema_version, 3);
        assert_eq!(w.style.ttr, 0.0);
        assert_eq!(w.style.mean_sentence_words, 0.0);
        assert_eq!(w.style.mean_length, 10.0);
        // запись новее текущей схемы не принимается
        let future = WindowFeatures {
            schema_version: SCHEMA_VERSION + 1,
            ..Default::default()
        };
        assert!(future.validate().is_err());
    }

    #[test]
    fn v4_snapshot_reads_without_hour_histogram() {
        // v4-JSON не содержит hour_histogram: поле обязано прочитаться
        // как пустое, а не сломать разбор старого снапшота.
        let v4 = r#"{"schema_version":4,"chat_id_hash":5,"style":{"mean_length":10.0,
            "length_var":1.0,"punctuation_rate":0.1,"question_rate":0.2,
            "uppercase_rate":0.3,"ttr":0.5,"mean_sentence_words":7.0},
            "behavior":{"messages_per_day":2.0,"night_share":0.1,
            "reply_latency_mean":60.0},"window":[0,604800],"latency":null,
            "length_histogram":{"buckets":[0,0,0,0,0,0,0,0],"total":0}}"#;
        let w = serde_json::from_str::<WindowFeatures>(v4)
            .unwrap()
            .validate()
            .unwrap();
        assert_eq!(w.schema_version, 4);
        assert_eq!(w.hour_histogram.total, 0);
        assert_eq!(w.hour_histogram.hours, [0u32; 24]);
        assert_eq!(w.style.ttr, 0.5);
    }

    #[test]
    fn hour_histogram_ignores_hours_outside_the_day() {
        let mut h = HourHistogram::default();
        h.push(0);
        h.push(23);
        h.push(24);
        h.push(u32::MAX);
        assert_eq!(h.total, 2);
        assert_eq!(h.total, h.hours.iter().sum::<u32>());
        assert_eq!(h.hours[0], 1);
        assert_eq!(h.hours[23], 1);
    }

    #[test]
    fn bucket_edges_are_inclusive_upper_bounds() {
        // границы LENGTH_EDGES = [0, 20, 50, 100, 200, 500, 1000]
        assert_eq!(LengthHistogram::bucket_of(0), 0);
        assert_eq!(LengthHistogram::bucket_of(1), 1);
        assert_eq!(LengthHistogram::bucket_of(20), 1);
        assert_eq!(LengthHistogram::bucket_of(21), 2);
        assert_eq!(LengthHistogram::bucket_of(100), 3);
        assert_eq!(LengthHistogram::bucket_of(1000), 6);
        assert_eq!(LengthHistogram::bucket_of(1001), 7);
    }

    #[test]
    fn histogram_total_counts_every_push() {
        let mut h = LengthHistogram::default();
        for len in [30u32, 60, 90, 120, 5, 1500] {
            h.push(len);
        }
        assert_eq!(h.total, 6);
        assert_eq!(h.total, h.buckets.iter().sum::<u32>());
        // 5→корз.1, 30→корз.2, 60 и 90→корз.3, 120→корз.4, 1500→корз.7
        assert_eq!(h.buckets, [0, 1, 1, 2, 1, 0, 0, 1]);
    }

    #[test]
    fn window_features_roundtrips_through_json() {
        let mut w = WindowFeatures {
            chat_id_hash: 9,
            window: (0, 3_600),
            ..Default::default()
        };
        w.latency = Some(LatencyQuantiles {
            p10: 39.0,
            p50: 75.0,
            p90: 111.0,
            n: 4,
        });
        let back: WindowFeatures =
            serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
        assert_eq!(back, w);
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
