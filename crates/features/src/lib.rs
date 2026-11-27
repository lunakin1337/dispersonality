//! Извлечение признаков (Агент 1): чистые функции, без сети, БД и async.
//!
//! Текст сюда не попадает (ADR 0006): ставки берутся из `TextStats`,
//! посчитанных внутри `session`.

use profile_core::{BehaviorFeatures, MessageEvent, StyleFeatures, WindowFeatures};

fn hour_of(timestamp: i64) -> u32 {
    (timestamp.rem_euclid(86_400) / 3600) as u32
}

/// Среднее по сообщениям, у которых есть слова: пустые и медиа-сообщения
/// не должны занижать ставки.
fn mean_over_text<F: Fn(&MessageEvent) -> f64>(events: &[MessageEvent], f: F) -> f64 {
    let mut sum = 0.0;
    let mut n = 0usize;
    for e in events.iter().filter(|e| e.text.word_count > 0) {
        sum += f(e);
        n += 1;
    }
    if n == 0 {
        0.0
    } else {
        sum / n as f64
    }
}

/// Стилометрия окна: длины и доли по метаданным и `TextStats`.
pub fn style_features(events: &[MessageEvent]) -> StyleFeatures {
    let n = events.len();
    if n == 0 {
        return StyleFeatures::default();
    }
    let lengths: Vec<f64> = events.iter().map(|e| f64::from(e.length_chars)).collect();
    let mean = lengths.iter().sum::<f64>() / n as f64;
    let var = if n > 1 {
        lengths.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / (n - 1) as f64
    } else {
        0.0
    };
    let with_text = events.iter().filter(|e| e.text.word_count > 0).count();
    StyleFeatures {
        mean_length: mean,
        length_var: var,
        punctuation_rate: mean_over_text(events, |e| e.text.punctuation_rate),
        question_rate: if with_text == 0 {
            0.0
        } else {
            mean_over_text(events, |e| if e.text.has_question { 1.0 } else { 0.0 })
        },
        uppercase_rate: mean_over_text(events, |e| e.text.uppercase_ratio),
    }
}

/// Поведение окна: интенсивность, ночная доля (00:00–05:59 UTC), средняя
/// задержка между исходящим и следующим входящим.
pub fn behavior_features(events: &[MessageEvent]) -> BehaviorFeatures {
    if events.is_empty() {
        return BehaviorFeatures::default();
    }
    let n = events.len() as f64;
    let first = events[0].timestamp;
    let last = events[events.len() - 1].timestamp;
    let mut days = ((last - first) as f64 / 86_400.0).ceil();
    if days < 1.0 {
        days = 1.0;
    }
    let night = events.iter().filter(|e| hour_of(e.timestamp) < 6).count() as f64;
    let mut latencies = Vec::new();
    for pair in events.windows(2) {
        if pair[0].is_outgoing && !pair[1].is_outgoing && pair[1].timestamp >= pair[0].timestamp {
            latencies.push((pair[1].timestamp - pair[0].timestamp) as f64);
        }
    }
    let latency_mean = if latencies.is_empty() {
        0.0
    } else {
        latencies.iter().sum::<f64>() / latencies.len() as f64
    };
    BehaviorFeatures {
        messages_per_day: n / days,
        night_share: night / n,
        reply_latency_mean: latency_mean,
    }
}

pub fn window_features(events: &[MessageEvent]) -> WindowFeatures {
    WindowFeatures {
        style: style_features(events),
        behavior: behavior_features(events),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use profile_core::{AttachmentKind, TextStats};

    fn ev(ts: i64, len: u32, out: bool) -> MessageEvent {
        MessageEvent {
            chat_id_hash: 1,
            message_id: ts,
            author_id_hash: 2,
            timestamp: ts,
            length_chars: len,
            is_outgoing: out,
            attachment: AttachmentKind::None,
            text: TextStats {
                word_count: (len > 0) as u32,
                ..Default::default()
            },
        }
    }

    fn ev_text(ts: i64, words: u32, punct: f64, question: bool, upper: f64) -> MessageEvent {
        MessageEvent {
            text: TextStats {
                punctuation_rate: punct,
                has_question: question,
                uppercase_ratio: upper,
                word_count: words,
            },
            ..ev(ts, 10, true)
        }
    }

    #[test]
    fn empty_input_gives_zeroed_features() {
        let f = window_features(&[]);
        assert_eq!(f.style, StyleFeatures::default());
        assert_eq!(f.behavior, BehaviorFeatures::default());
    }

    #[test]
    fn single_message_variance_is_zero() {
        let f = style_features(&[ev(1_000, 10, true)]);
        assert_eq!(f.mean_length, 10.0);
        assert_eq!(f.length_var, 0.0);
    }

    #[test]
    fn mean_and_variance_are_exact() {
        let events = [ev(0, 10, true), ev(60, 20, true), ev(120, 30, true)];
        let f = style_features(&events);
        assert!((f.mean_length - 20.0).abs() < 1e-9);
        assert!((f.length_var - 100.0).abs() < 1e-9);
    }

    #[test]
    fn text_rates_average_over_messages_with_words() {
        let events = [
            ev_text(0, 3, 0.1, false, 0.0),
            ev_text(60, 2, 0.3, true, 1.0),
            ev(120, 0, false), // без слов не влияет на ставки
        ];
        let f = style_features(&events);
        assert!((f.punctuation_rate - 0.2).abs() < 1e-9);
        assert!((f.question_rate - 0.5).abs() < 1e-9);
        assert!((f.uppercase_rate - 0.5).abs() < 1e-9);
    }

    #[test]
    fn window_without_words_has_zero_text_rates() {
        let f = style_features(&[ev(0, 0, false)]);
        assert_eq!(f.punctuation_rate, 0.0);
        assert_eq!(f.question_rate, 0.0);
        assert_eq!(f.uppercase_rate, 0.0);
    }

    #[test]
    fn night_share_counts_only_night_hours() {
        let events = [
            ev(0, 5, false),
            ev(7 * 3600, 5, false),
            ev(3 * 3600, 5, false),
        ];
        let f = behavior_features(&events);
        assert!((f.night_share - 2.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn reply_latency_matches_outgoing_then_incoming() {
        let events = [ev(0, 5, true), ev(30, 5, false), ev(100, 5, false)];
        let f = behavior_features(&events);
        assert!((f.reply_latency_mean - 30.0).abs() < 1e-9);
    }
}
