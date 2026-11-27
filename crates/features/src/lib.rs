//! Извлечение признаков (Агент 1): чистые функции, без сети, БД и async.
//!
//! Текст сюда не попадает (ADR 0006): ставки берутся из `TextStats`,
//! посчитанных внутри `session`.

use profile_core::{
    BehaviorFeatures, LatencyQuantiles, LengthHistogram, MessageEvent, StyleFeatures,
    WindowFeatures,
};

fn hour_of(timestamp: i64, time_offset_hours: i32) -> u32 {
    let shifted = timestamp + i64::from(time_offset_hours) * 3_600;
    (shifted.rem_euclid(86_400) / 3600) as u32
}

/// Границы «ночи»: 00:00–05:59 локального времени.
const NIGHT_HOURS: u32 = 6;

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

/// Задержки пар «исходящее → следующее входящее», секунды.
pub fn reply_latencies(events: &[MessageEvent]) -> Vec<f64> {
    let mut latencies = Vec::new();
    for pair in events.windows(2) {
        if pair[0].is_outgoing && !pair[1].is_outgoing && pair[1].timestamp >= pair[0].timestamp {
            latencies.push((pair[1].timestamp - pair[0].timestamp) as f64);
        }
    }
    latencies
}

/// Квантили Hyndman–Fan тип 7; пустой вход — `None` (ADR 0008).
pub fn latency_quantiles(latencies: &[f64]) -> Option<LatencyQuantiles> {
    if latencies.is_empty() {
        return None;
    }
    let mut xs = latencies.to_vec();
    xs.sort_by(|a, b| a.partial_cmp(b).expect("finite latencies"));
    let n = xs.len();
    let quantile = |q: f64| -> f64 {
        let h = (n - 1) as f64 * q + 1.0;
        let lo = (h.floor() as usize).min(n);
        let frac = h - h.floor();
        let a = xs[lo - 1];
        let b = xs[lo.min(n - 1)];
        a + frac * (b - a)
    };
    Some(LatencyQuantiles {
        p10: quantile(0.1),
        p50: quantile(0.5),
        p90: quantile(0.9),
        n: n as u32,
    })
}

/// Поведение окна: интенсивность, ночная доля (00:00–05:59 локального
/// времени), средняя задержка ответа.
///
/// `window_secs` — длина окна: интенсивность меряется относительно длины
/// окна, а не размаха сообщений (иначе редкий чат выглядит плотным).
/// `time_offset_hours` — смещение локального времени от UTC (например, 3
/// для MSK); «ночь» считается по локальному времени.
pub fn behavior_features(
    events: &[MessageEvent],
    window_secs: i64,
    time_offset_hours: i32,
) -> BehaviorFeatures {
    if events.is_empty() {
        return BehaviorFeatures::default();
    }
    let n = events.len() as f64;
    let days = if window_secs > 0 {
        (window_secs as f64 / 86_400.0).max(1.0)
    } else {
        // Окно не задано (например, прямой вызов на произвольном наборе):
        // резервный вариант — размах сообщений, минимум один день.
        let first = events[0].timestamp;
        let last = events[events.len() - 1].timestamp;
        (((last - first) as f64 / 86_400.0).ceil()).max(1.0)
    };
    let night = events
        .iter()
        .filter(|e| hour_of(e.timestamp, time_offset_hours) < NIGHT_HOURS)
        .count() as f64;
    let latencies = reply_latencies(events);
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

pub fn window_features(
    events: &[MessageEvent],
    window_secs: i64,
    time_offset_hours: i32,
) -> WindowFeatures {
    let mut histogram = LengthHistogram::default();
    for e in events {
        histogram.push(e.length_chars);
    }
    let latencies = reply_latencies(events);
    WindowFeatures {
        style: style_features(events),
        behavior: behavior_features(events, window_secs, time_offset_hours),
        latency: latency_quantiles(&latencies),
        length_histogram: histogram,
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
        let f = window_features(&[], 7 * 86_400, 0);
        assert_eq!(f.style, StyleFeatures::default());
        assert_eq!(f.behavior, BehaviorFeatures::default());
        assert_eq!(f.latency, None);
        assert_eq!(f.length_histogram.total, 0);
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
        let f = behavior_features(&events, 0, 0);
        assert!((f.night_share - 2.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn night_shifts_with_local_offset() {
        // 03:00 UTC — это 06:00 по MSK (+3), то есть уже не ночь.
        let events = [ev(3 * 3600, 5, false), ev(4 * 3600, 5, false)];
        let utc = behavior_features(&events, 0, 0);
        assert!((utc.night_share - 1.0).abs() < 1e-9);
        let msk = behavior_features(&events, 0, 3);
        assert_eq!(msk.night_share, 0.0);
        // и обратно: 23:00 UTC — это 02:00 по MSK, ночь.
        let late = behavior_features(&[ev(23 * 3600, 5, false)], 0, 3);
        assert!((late.night_share - 1.0).abs() < 1e-9);
    }

    #[test]
    fn reply_latency_matches_outgoing_then_incoming() {
        let events = [ev(0, 5, true), ev(30, 5, false), ev(100, 5, false)];
        let f = behavior_features(&events, 0, 0);
        assert!((f.reply_latency_mean - 30.0).abs() < 1e-9);
    }

    #[test]
    fn messages_per_day_uses_window_length_not_event_span() {
        // 10 сообщений внутри одного часа, окно 7 дней: размах сообщений —
        // 1 день (10/день), длина окна — 7 дней (10/7 в день).
        let mut events = Vec::new();
        for i in 0..10 {
            events.push(ev(i * 60, 5, false));
        }
        let week = behavior_features(&events, 7 * 86_400, 0);
        assert!((week.messages_per_day - 10.0 / 7.0).abs() < 1e-9);
        let one_day = behavior_features(&events, 86_400, 0);
        assert!((one_day.messages_per_day - 10.0).abs() < 1e-9);
    }

    #[test]
    fn latency_quantiles_match_adr_example() {
        // ADR 0008: [30,60,90,120] -> p10=39, p50=75, p90=111 (тип 7).
        let q = latency_quantiles(&[30.0, 60.0, 90.0, 120.0]).unwrap();
        assert!((q.p10 - 39.0).abs() < 1e-9, "p10={}", q.p10);
        assert!((q.p50 - 75.0).abs() < 1e-9, "p50={}", q.p50);
        assert!((q.p90 - 111.0).abs() < 1e-9, "p90={}", q.p90);
        assert_eq!(q.n, 4);
        assert_eq!(latency_quantiles(&[]), None);
        let one = latency_quantiles(&[5.0]).unwrap();
        assert_eq!((one.p10, one.p50, one.p90), (5.0, 5.0, 5.0));
    }

    #[test]
    fn window_features_fills_histogram_and_latency() {
        let events = [ev(0, 30, true), ev(30, 1500, false), ev(60, 20, true)];
        let f = window_features(&events, 86_400, 0);
        let q = f.latency.expect("есть пара исходящее → входящее");
        assert_eq!(q.n, 1);
        assert!((q.p50 - 30.0).abs() < 1e-9);
        assert_eq!(f.length_histogram.total, 3);
        // 30 -> корз.2, 1500 -> корз.7, 20 -> корз.1
        assert_eq!(f.length_histogram.buckets, [0, 1, 1, 0, 0, 0, 0, 1]);
    }
}
