//! Сессия (Агент 0): единственный крейт, который видит сеть и сырой текст.
//!
//! ADR 0005: живая сессия grammers — за фича-флагом и не входит в M0;
//! альфа читает Telegram Desktop export (`export`). Здесь — граница
//! приватности: текст превращается в числа и дальше не идёт.

#[cfg(feature = "live-session")]
pub mod chat;
pub mod export;
#[cfg(feature = "live-session")]
pub mod file_session;
#[cfg(feature = "live-session")]
pub mod live;

use profile_core::{AttachmentKind, EventSource, MessageEvent, SourceError, TextStats};

/// Числовая статистика текста. Единственное, что остаётся от текста
/// после нормализации (ADR 0006).
pub fn text_stats(text: &str) -> TextStats {
    let mut punctuation = 0usize;
    let mut non_space = 0usize;
    let mut letters = 0usize;
    let mut uppercase = 0usize;
    let mut has_question = false;
    // Словоформы: нижний регистр, разделитель — любой не-алфавитно-цифровой
    // символ. Множество живёт только здесь и наружу не выходит (ADR 0009).
    let mut unique: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut token = String::new();
    let mut sentence_count = 0u32;
    let mut segment_has_word = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if ch == '\n' && segment_has_word {
                sentence_count += 1;
                segment_has_word = false;
            }
            if !token.is_empty() {
                unique.insert(std::mem::take(&mut token));
            }
            continue;
        }
        non_space += 1;
        if ch.is_alphanumeric() {
            if ch.is_alphabetic() {
                letters += 1;
                if ch.is_uppercase() {
                    uppercase += 1;
                }
            }
            segment_has_word = true;
            token.extend(ch.to_lowercase());
        } else {
            if !token.is_empty() {
                unique.insert(std::mem::take(&mut token));
            }
            if matches!(ch, '.' | '!' | '?' | '؛' | '…') && segment_has_word {
                sentence_count += 1;
                segment_has_word = false;
            }
            if ch == '?' || ch == '؟' {
                has_question = true;
            }
            if ch.is_ascii_punctuation() || is_unicode_punctuation(ch) {
                punctuation += 1;
            }
        }
    }
    if !token.is_empty() {
        unique.insert(token);
    }
    if segment_has_word {
        sentence_count += 1;
    }
    TextStats {
        punctuation_rate: if non_space == 0 {
            0.0
        } else {
            punctuation as f64 / non_space as f64
        },
        has_question,
        uppercase_ratio: if letters == 0 {
            0.0
        } else {
            uppercase as f64 / letters as f64
        },
        word_count: text.split_whitespace().count() as u32,
        unique_words: unique.len() as u32,
        sentence_count,
    }
}

/// Пунктуация вне ASCII: диапазоны General Punctuation, CJK-знаков
/// и полноширинных форм, которые реально встречаются в переписке.
fn is_unicode_punctuation(ch: char) -> bool {
    matches!(ch,
        '\u{060C}'..='\u{061F}'
        | '\u{2010}'..='\u{2027}'
        | '\u{2030}'..='\u{205E}'
        | '\u{2116}'
        | '\u{3001}'..='\u{3003}'
        | '\u{FF01}'..='\u{FF1F}'
    )
}

/// Заглушка источника для тестов всех потребителей.
pub struct MockSource {
    events: std::collections::VecDeque<MessageEvent>,
}

impl MockSource {
    pub fn new(events: Vec<MessageEvent>) -> Self {
        Self {
            events: events.into(),
        }
    }
}

impl EventSource for MockSource {
    fn next_batch(&mut self, max_len: usize) -> Result<Vec<MessageEvent>, SourceError> {
        if self.events.is_empty() {
            return Err(SourceError::Exhausted);
        }
        let take = max_len.min(self.events.len());
        Ok(self.events.drain(..take).collect())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum NormalizeError {
    #[error("timestamp {0} is negative")]
    NegativeTimestamp(i64),
}

/// Граница приватности: из сырых данных — событие без содержимого.
/// `raw_text` живёт только внутри этого вызова (ADR 0005, п.4).
pub fn normalize(
    raw_text: &str,
    chat_id_hash: u64,
    message_id: i64,
    author_id_hash: u64,
    timestamp: i64,
    is_outgoing: bool,
) -> Result<MessageEvent, NormalizeError> {
    normalize_with(
        raw_text,
        chat_id_hash,
        message_id,
        author_id_hash,
        timestamp,
        is_outgoing,
        AttachmentKind::None,
    )
}

/// То же, с типом вложения (экспорт различает медиа, файлы, стикеры, голос).
#[allow(clippy::too_many_arguments)]
pub fn normalize_with(
    raw_text: &str,
    chat_id_hash: u64,
    message_id: i64,
    author_id_hash: u64,
    timestamp: i64,
    is_outgoing: bool,
    attachment: AttachmentKind,
) -> Result<MessageEvent, NormalizeError> {
    if timestamp < 0 {
        return Err(NormalizeError::NegativeTimestamp(timestamp));
    }
    Ok(MessageEvent {
        chat_id_hash,
        message_id,
        author_id_hash,
        timestamp,
        length_chars: raw_text.chars().count() as u32,
        is_outgoing,
        attachment,
        text: text_stats(raw_text),
    })
}

/// Псевдонимизация идентификатора (ADR 0006): blake3, младшие 8 байт.
pub fn hash_id(id: &str) -> u64 {
    let digest = blake3::hash(id.as_bytes());
    u64::from_le_bytes(digest.as_bytes()[..8].try_into().expect("8 bytes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(text: &str) -> MessageEvent {
        normalize(text, 1, 1, 2, 100, true).unwrap()
    }

    #[test]
    fn unique_words_ignore_case_and_punctuation() {
        let s = text_stats("Привет, привет! ПРИВЕТ.");
        assert_eq!(s.unique_words, 1);
        // "hello" и "hello," — одна словоформа
        assert_eq!(text_stats("hello, hello world").unique_words, 2);
        // пунктуация без слов не даёт словоформ
        assert_eq!(text_stats("!!! ...").unique_words, 0);
        // цифры считаются словами
        assert_eq!(text_stats("42 42 7").unique_words, 2);
    }

    #[test]
    fn sentences_count_segments_with_words() {
        assert_eq!(text_stats("Привет, мир! Как дела?").sentence_count, 2);
        assert_eq!(text_stats("Одно предложение без знака").sentence_count, 1);
        assert_eq!(text_stats("Раз\nдва\n\nтри").sentence_count, 3);
        assert_eq!(text_stats("...").sentence_count, 0);
        assert_eq!(text_stats("").sentence_count, 0);
        // слова без точки в конце всё равно дают предложение
        assert_eq!(text_stats("Привет. Пока").sentence_count, 2);
    }

    #[test]
    fn mock_source_yields_batches_then_exhausts() {
        let mut src = MockSource::new(vec![ev("a"), ev("b"), ev("c")]);
        assert_eq!(src.next_batch(2).unwrap().len(), 2);
        assert_eq!(src.next_batch(2).unwrap().len(), 1);
        assert!(matches!(src.next_batch(2), Err(SourceError::Exhausted)));
    }

    #[test]
    fn normalize_counts_chars_not_bytes() {
        assert_eq!(ev("привет").length_chars, 6);
    }

    #[test]
    fn normalize_rejects_negative_timestamp() {
        assert!(normalize("x", 1, 1, 2, -1, true).is_err());
    }

    #[test]
    fn punctuation_rate_counts_marks_over_non_space() {
        // "Привет, мир!" → 11 непробельных, 2 знака
        let s = text_stats("Привет, мир!");
        assert!((s.punctuation_rate - 2.0 / 11.0).abs() < 1e-9);
        assert_eq!(s.word_count, 2);
        assert!(!s.has_question);
    }

    #[test]
    fn question_mark_is_detected() {
        assert!(text_stats("Ты где?").has_question);
        assert!(text_stats("من؟").has_question);
        assert!(!text_stats("Ты где.").has_question);
    }

    #[test]
    fn uppercase_ratio_ignores_digits_and_punctuation() {
        let s = text_stats("ДА, ok 123!");
        // букв: Д А o k = 4, заглавных: Д А = 2
        assert!((s.uppercase_ratio - 0.5).abs() < 1e-9);
    }

    #[test]
    fn empty_text_has_zero_rates() {
        let s = text_stats("");
        assert_eq!(s.punctuation_rate, 0.0);
        assert_eq!(s.uppercase_ratio, 0.0);
        assert_eq!(s.word_count, 0);
    }

    #[test]
    fn hash_id_is_stable_and_distinct() {
        assert_eq!(hash_id("user111"), hash_id("user111"));
        assert_ne!(hash_id("user111"), hash_id("user222"));
    }
}
