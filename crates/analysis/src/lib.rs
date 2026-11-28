//! Вектор профиля, агрегация окон 7/30/90 и детектор дрейфа (Агент 2).
//! Эмбеддинги и ONNX — после альфы (ADR 0005: без обучения моделей).
//!
//! Агрегация — чистые функции над срезом снапшотов: ни БД, ни сети, ни
//! текущего времени. Момент наблюдения (`end`) передаётся аргументом,
//! чтобы тест мог зафиксировать границы.

pub mod dashboard;

use profile_core::WindowFeatures;

/// Порядок компонент вектора фиксирован и версионируется вместе со схемой:
/// `[mean_length, length_var, messages_per_day, night_share, ttr,
/// mean_sentence_words]` (ADR 0009).
pub const VECTOR_LEN: usize = 6;

/// Сутки в секундах: окна хранят границы в секундах.
pub const DAY_SECS: i64 = 86_400;

/// Горизонты агрегации (бриф Агента 2): неделя, месяц, квартал.
pub const HORIZONS_DAYS: [i64; 3] = [7, 30, 90];

/// Готовый вектор профиля: единственное, что уходит наружу анализа.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileVector {
    pub values: Vec<f64>,
}

impl ProfileVector {
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

/// Покомпонентное среднее по окнам без весов; на пустом входе — пустой вектор.
/// Оставлено для совместимости: у окон разной длины среднее без весов
/// смещено в сторону коротких окон, для горизонтов используйте
/// [`profile_for_period`].
pub fn aggregate(windows: &[WindowFeatures]) -> ProfileVector {
    if windows.is_empty() {
        return ProfileVector { values: Vec::new() };
    }
    let mut sums = [0.0f64; VECTOR_LEN];
    for w in windows {
        sums[0] += w.style.mean_length;
        sums[1] += w.style.length_var;
        sums[2] += w.behavior.messages_per_day;
        sums[3] += w.behavior.night_share;
        sums[4] += w.style.ttr;
        sums[5] += w.style.mean_sentence_words;
    }
    let n = windows.len() as f64;
    ProfileVector {
        values: sums.iter().map(|s| s / n).collect(),
    }
}

/// Циркадный профиль (ADR 0012): распределение сообщений по локальным часам.
#[derive(Debug, Clone, PartialEq)]
pub struct CircadianProfile {
    /// Доля сообщений по часам 00–23. Сумма равна 1.0; на пустом входе — нули.
    pub hours: [f64; 24],
    /// Час с наибольшей долей; `None` — сообщений нет. При равенстве
    /// выбирается более ранний час, чтобы результат не зависел от порядка окон.
    pub peak_hour: Option<u32>,
    /// Доля сообщений в 00:00–05:59 локального времени.
    pub night_share: f64,
    /// Сколько сообщений попало в гистограмму.
    pub messages: u32,
}

/// Складывает гистограммы окон и переводит их в доли.
///
/// Ожидаются окна без пересечений по времени (так их режет конвейер): часы —
/// это счётчики, поэтому пересекающиеся окна посчитают сообщения дважды.
pub fn circadian(windows: &[WindowFeatures]) -> CircadianProfile {
    let mut hours = [0u32; 24];
    for w in windows {
        for (slot, add) in hours.iter_mut().zip(w.hour_histogram.hours) {
            *slot += add;
        }
    }
    let total: u32 = hours.iter().sum();
    if total == 0 {
        return CircadianProfile {
            hours: [0.0; 24],
            peak_hour: None,
            night_share: 0.0,
            messages: 0,
        };
    }
    let mut shares = [0.0f64; 24];
    for (share, count) in shares.iter_mut().zip(hours) {
        *share = f64::from(count) / f64::from(total);
    }
    let mut peak = 0usize;
    for (hour, share) in shares.iter().enumerate() {
        if *share > shares[peak] {
            peak = hour;
        }
    }
    let night: f64 = shares[..6].iter().sum();
    CircadianProfile {
        hours: shares,
        peak_hour: Some(peak as u32),
        night_share: night,
        messages: total,
    }
}

/// Профиль за период `[start, end)`.
///
/// Каждое окно входит вклад пропорционально своему перекрытию с периодом:
/// окно, попавшее в период наполовину, весит половину. Так разреженный ряд
/// (окна не идут подряд) не искажает среднее, а хвост периода не считается
/// по целому окну, вышедшему за границу. Окно нулевой длины весит ноль;
/// если суммарный вес нулевой, вектор пустой — «данных нет», а не нули.
pub fn profile_for_period(windows: &[WindowFeatures], start: i64, end: i64) -> ProfileVector {
    if end <= start {
        return ProfileVector { values: Vec::new() };
    }
    let mut sums = [0.0f64; VECTOR_LEN];
    let mut weight_total = 0.0f64;
    for w in windows {
        let (ws, we) = w.window;
        let overlap = we.min(end) - ws.max(start);
        if overlap <= 0 {
            continue;
        }
        let weight = overlap as f64;
        weight_total += weight;
        sums[0] += w.style.mean_length * weight;
        sums[1] += w.style.length_var * weight;
        sums[2] += w.behavior.messages_per_day * weight;
        sums[3] += w.behavior.night_share * weight;
        sums[4] += w.style.ttr * weight;
        sums[5] += w.style.mean_sentence_words * weight;
    }
    if weight_total <= 0.0 {
        return ProfileVector { values: Vec::new() };
    }
    ProfileVector {
        values: sums.iter().map(|s| s / weight_total).collect(),
    }
}

/// Профиль за один горизонт в днях, оканчивающийся в `end`.
#[derive(Debug, Clone, PartialEq)]
pub struct HorizonProfile {
    pub days: i64,
    /// Границы периода `[start, end)`, секунды с эпохи UTC.
    pub period: (i64, i64),
    /// Окон, перекрывающихся с периодом.
    pub windows: usize,
    /// Пустой вектор — за период нет данных.
    pub vector: ProfileVector,
}

/// Профили за 7, 30 и 90 дней, оканчивающиеся в `end`.
///
/// Окна, вышедшие за `end`, обрезаются: будущее в прошлый период не входит.
pub fn horizon_profiles(windows: &[WindowFeatures], end: i64) -> Vec<HorizonProfile> {
    HORIZONS_DAYS
        .iter()
        .map(|&days| {
            let start = end - days * DAY_SECS;
            let used = windows
                .iter()
                .filter(|w| w.window.1.min(end) - w.window.0.max(start) > 0)
                .count();
            HorizonProfile {
                days,
                period: (start, end),
                windows: used,
                vector: profile_for_period(windows, start, end),
            }
        })
        .collect()
}

/// Дневной ряд сообщений в день по окнам одного чата.
///
/// День без окна — это день без сообщений: в конвейере окно пишется только
/// при наличии сообщений, поэтому пропуск заполняется нулём, а не
/// интерполяцией. Разреженный ряд так не «схлопывается» и отпуск виден как
/// провал, а не как выпавший кусок.
pub fn daily_series(windows: &[WindowFeatures]) -> Vec<f64> {
    let Some(first) = windows.iter().map(|w| w.window.0).min() else {
        return Vec::new();
    };
    let last = windows.iter().map(|w| w.window.1).max().unwrap_or(first);
    if last <= first {
        return Vec::new();
    }
    let first_day = first.div_euclid(DAY_SECS);
    let last_day = last.div_euclid(DAY_SECS);
    let days = (last_day - first_day) as usize;
    if days == 0 {
        return Vec::new();
    }
    let mut series = vec![0.0f64; days];
    for w in windows {
        let (ws, we) = w.window;
        if we <= ws {
            continue;
        }
        let from = (ws.div_euclid(DAY_SECS) - first_day).max(0) as usize;
        let to = ((we - 1).div_euclid(DAY_SECS) - first_day + 1).min(days as i64) as usize;
        for value in series.iter_mut().take(to).skip(from) {
            *value = w.behavior.messages_per_day;
        }
    }
    series
}

/// Профиль одного чата: вектор, горизонты и дрейф только по его окнам.
///
/// Дрейф осмыслен внутри личности; общий вектор по всем чатам его размывает,
/// поэтому отчёт всегда строится по отдельным чатам.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatReport {
    pub chat_id_hash: u64,
    pub windows: usize,
    pub vector: ProfileVector,
    pub horizons: Vec<HorizonProfile>,
    /// Сдвиг режима (см. [`detect_drift`]); `None` — данных меньше трёх
    /// месяцев или режим стабилен.
    pub drift: Option<DriftSignal>,
}

/// Отчёты по чатам, отсортированные по хешу личности.
pub fn chat_reports(windows: &[WindowFeatures]) -> Vec<ChatReport> {
    let mut per_chat: std::collections::BTreeMap<u64, Vec<WindowFeatures>> =
        std::collections::BTreeMap::new();
    for w in windows {
        per_chat.entry(w.chat_id_hash).or_default().push(w.clone());
    }
    per_chat
        .into_iter()
        .map(|(chat_id_hash, owned)| {
            let end = owned.iter().map(|w| w.window.1).max().unwrap_or(0);
            let series = daily_series(&owned);
            ChatReport {
                chat_id_hash,
                windows: owned.len(),
                vector: aggregate(&owned),
                horizons: horizon_profiles(&owned, end),
                drift: detect_drift(&series, &DriftConfig::default()),
            }
        })
        .collect()
}

/// Параметры детектора дрейфа.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriftConfig {
    /// Длина сравниваемого блока в точках (днях). Не меньше 30: отпуск
    /// длиной в две недели — не дрейф (бриф Агента 2).
    pub window_days: usize,
    /// Порог стандартизованной разницы средних.
    pub threshold: f64,
    /// Минимальный относительный сдвиг: доля от среднего базового блока.
    pub min_effect: f64,
}

impl Default for DriftConfig {
    fn default() -> Self {
        Self {
            window_days: 30,
            threshold: 1.5,
            min_effect: 0.25,
        }
    }
}

/// Найденный сдвиг: блок после точки смены против блока до неё.
#[derive(Debug, Clone, PartialEq)]
pub struct DriftSignal {
    /// Индекс первого дня блока после изменения в переданном ряду.
    pub day: usize,
    pub baseline: f64,
    pub recent: f64,
    /// `(recent - baseline) / (доля разброса, не меньше 1)`.
    pub score: f64,
}

/// Поиск точки смены режима: все разбиения ряда на два соседних блока по
/// `window_days` дней, берётся самое заметное из подтверждённых.
///
/// Сравнение только последних блоков пропускает сдвиг, случившийся раньше,
/// поэтому сканируется весь ряд. Сдвиг засчитывается, только если новый
/// уровень держится до конца ряда — отпуск в две недели не дотягивает ни до
/// блока из 30 дней, ни до подтверждения хвостом. Ничего не копится между
/// вызовами: результат зависит только от ряда и параметров.
pub fn detect_drift(series: &[f64], cfg: &DriftConfig) -> Option<DriftSignal> {
    let n = cfg.window_days;
    if n == 0 || series.len() < 2 * n {
        return None;
    }
    let mut best: Option<DriftSignal> = None;
    for split in n..=series.len() - n {
        // База — до 60 дней перед точкой, но не длиннее самого начала ряда.
        let baseline = &series[split.saturating_sub(2 * n)..split];
        let recent = &series[split..split + n];
        let (mr, mb) = (mean(recent), mean(baseline));
        let shift = mr - mb;
        // Разброс внутри блоков: постоянный ряд даёт ноль, поэтому в знаменателе
        // не меньше 1 — иначе любой шум объявлялся бы дрейфом.
        let sd = pooled_sd(recent, mr, baseline, mb);
        let score = shift / sd.max(1.0);
        let relative = if mb.abs() > 1e-9 {
            (shift / mb).abs()
        } else {
            shift.abs()
        };
        if score.abs() < cfg.threshold || relative < cfg.min_effect {
            continue;
        }
        // Сдвиг подтверждается только если режим держится до конца ряда:
        // отпуск возвращается к прежнему уровню и тревоги не даёт.
        let tail = mean(&series[series.len() - n..]);
        let tail_shift = tail - mb;
        let holds = tail_shift * shift > 0.0
            && (if mb.abs() > 1e-9 {
                (tail_shift / mb).abs()
            } else {
                tail_shift.abs()
            }) >= cfg.min_effect;
        if !holds {
            continue;
        }
        let better = best.as_ref().is_none_or(|b| score.abs() > b.score.abs());
        if better {
            best = Some(DriftSignal {
                day: split,
                baseline: mb,
                recent: mr,
                score,
            });
        }
    }
    best
}

fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    xs.iter().sum::<f64>() / xs.len() as f64
}

/// Объединённое стандартное отклонение двух блоков; шум не меньше 1.0,
/// чтобы округления не превращали постоянный ряд в дрейф.
fn pooled_sd(a: &[f64], ma: f64, b: &[f64], mb: f64) -> f64 {
    let var = |xs: &[f64], m: f64| {
        if xs.len() < 2 {
            0.0
        } else {
            xs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / xs.len() as f64
        }
    };
    ((var(a, ma) + var(b, mb)) / 2.0).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use profile_core::{BehaviorFeatures, StyleFeatures};

    fn window(mean_length: f64, per_day: f64) -> WindowFeatures {
        WindowFeatures {
            style: StyleFeatures {
                mean_length,
                ..Default::default()
            },
            behavior: BehaviorFeatures {
                messages_per_day: per_day,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn window_span(span: (i64, i64), mean_length: f64, per_day: f64) -> WindowFeatures {
        WindowFeatures {
            window: span,
            ..window(mean_length, per_day)
        }
    }

    #[test]
    fn daily_series_expands_windows_and_fills_gaps_with_zero() {
        assert!(daily_series(&[]).is_empty());
        let a = window_span((0, 2 * DAY_SECS), 10.0, 3.0);
        assert_eq!(daily_series(&[a]), vec![3.0, 3.0]);
        // провал в 4 дня между окнами — нули, а не выпавший кусок ряда
        let a = window_span((0, DAY_SECS), 10.0, 4.0);
        let b = window_span((5 * DAY_SECS, 6 * DAY_SECS), 10.0, 2.0);
        assert_eq!(daily_series(&[a, b]), vec![4.0, 0.0, 0.0, 0.0, 0.0, 2.0]);
    }

    #[test]
    fn daily_series_of_chat_with_vacation_then_return_is_not_drift() {
        // Окно в день по 10 сообщений 60 дней, 14 дней тишины, снова 10.
        let mut windows: Vec<WindowFeatures> = (0..60)
            .map(|d| window_span((d * DAY_SECS, (d + 1) * DAY_SECS), 10.0, 10.0))
            .collect();
        windows
            .extend((74..104).map(|d| window_span((d * DAY_SECS, (d + 1) * DAY_SECS), 10.0, 10.0)));
        let series = daily_series(&windows);
        assert_eq!(series.len(), 104);
        assert!(series[61..74].iter().all(|v| *v == 0.0));
        assert!(detect_drift(&series, &DriftConfig::default()).is_none());
    }

    #[test]
    fn empty_windows_give_empty_vector() {
        assert!(aggregate(&[]).values.is_empty());
        assert!(profile_for_period(&[], 0, DAY_SECS).is_empty());
    }

    #[test]
    fn each_component_is_averaged_separately() {
        let v = aggregate(&[window(10.0, 2.0), window(30.0, 4.0)]).values;
        assert_eq!(v.len(), VECTOR_LEN);
        assert!((v[0] - 20.0).abs() < 1e-9, "mean_length: {}", v[0]);
        assert!((v[2] - 3.0).abs() < 1e-9, "messages_per_day: {}", v[2]);
        // компоненты не схлопываются в одно число
        assert!((v[0] - v[2]).abs() > 1e-6);
    }

    #[test]
    fn single_window_passes_through() {
        let v = aggregate(&[window(7.5, 1.5)]).values;
        assert!((v[0] - 7.5).abs() < 1e-9);
        assert!((v[2] - 1.5).abs() < 1e-9);
    }

    #[test]
    fn period_weights_windows_by_overlap() {
        // Окно 7 дней и окно 1 день, период 8 дней: вклад 7:1, а не 1:1.
        let w7 = window_span((0, 7 * DAY_SECS), 10.0, 2.0);
        let w1 = window_span((7 * DAY_SECS, 8 * DAY_SECS), 80.0, 12.0);
        let v = profile_for_period(&[w7, w1], 0, 8 * DAY_SECS).values;
        let expect_len = (10.0 * 7.0 + 80.0 * 1.0) / 8.0;
        let expect_day = (2.0 * 7.0 + 12.0 * 1.0) / 8.0;
        assert!((v[0] - expect_len).abs() < 1e-9, "mean_length: {}", v[0]);
        assert!((v[2] - expect_day).abs() < 1e-9, "per_day: {}", v[2]);
    }

    #[test]
    fn period_clips_window_at_its_bounds() {
        // Окно выходит за конец периода: считается только перекрытие.
        let w = window_span((0, 10 * DAY_SECS), 10.0, 2.0);
        let v = profile_for_period(std::slice::from_ref(&w), 0, 4 * DAY_SECS).values;
        assert!((v[0] - 10.0).abs() < 1e-9);
        // окно целиком за периодом не даёт данных
        assert!(profile_for_period(&[w], 20 * DAY_SECS, 30 * DAY_SECS).is_empty());
    }

    #[test]
    fn zero_length_window_has_no_weight() {
        let w = window_span((5 * DAY_SECS, 5 * DAY_SECS), 10.0, 2.0);
        assert!(profile_for_period(&[w], 0, 10 * DAY_SECS).is_empty());
    }

    #[test]
    fn horizons_end_at_given_moment_with_fixed_periods() {
        let w = window_span((0, 100 * DAY_SECS), 10.0, 2.0);
        let hs = horizon_profiles(&[w], 100 * DAY_SECS);
        assert_eq!(hs.len(), 3);
        let days: Vec<i64> = hs.iter().map(|h| h.days).collect();
        assert_eq!(days, HORIZONS_DAYS.to_vec());
        assert_eq!(hs[0].period, (93 * DAY_SECS, 100 * DAY_SECS));
        assert_eq!(hs[2].period, (10 * DAY_SECS, 100 * DAY_SECS));
        assert!(hs.iter().all(|h| h.windows == 1));
    }

    #[test]
    fn horizons_ignore_windows_after_end() {
        let past = window_span((0, 7 * DAY_SECS), 5.0, 1.0);
        let future = window_span((100 * DAY_SECS, 107 * DAY_SECS), 500.0, 100.0);
        let hs = horizon_profiles(&[past, future], 7 * DAY_SECS);
        for h in &hs {
            assert!(
                (h.vector.values[0] - 5.0).abs() < 1e-9,
                "{}",
                h.vector.values[0]
            );
            assert!((h.vector.values[2] - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn sparse_series_stays_empty_on_long_horizons() {
        // Разреженный ряд: данные только за первые сутки, дальше 89 дней тишины.
        let w = window_span((0, DAY_SECS), 42.0, 8.0);
        let hs = horizon_profiles(&[w], 90 * DAY_SECS);
        // 7 дней назад окна уже нет — пусто, а не ноль.
        assert!(hs[0].vector.is_empty());
        assert_eq!(hs[0].windows, 0);
        // 90 дней покрывают окно, но среднее не «размазано»: оно считается
        // по перекрытию 1 суток и равно значению окна.
        assert_eq!(hs[2].windows, 1);
        assert!((hs[2].vector.values[0] - 42.0).abs() < 1e-9);
        assert!((hs[2].vector.values[2] - 8.0).abs() < 1e-9);
    }

    #[test]
    fn vacation_is_not_drift() {
        // 60 дней норма, 14 дней отпуска (почти тишина), потом снова норма.
        let mut series = vec![10.0; 60];
        series.extend(std::iter::repeat_n(0.2, 14));
        series.extend(std::iter::repeat_n(10.0, 30));
        assert!(
            detect_drift(&series, &DriftConfig::default()).is_none(),
            "отпуск не должен объявляться дрейфом"
        );
    }

    #[test]
    fn permanent_drop_is_drift() {
        let mut series = vec![10.0; 60];
        series.extend(std::iter::repeat_n(2.0, 30));
        let signal = detect_drift(&series, &DriftConfig::default()).expect("дрейф");
        assert_eq!(signal.day, 60);
        assert!((signal.baseline - 10.0).abs() < 1e-9);
        assert!((signal.recent - 2.0).abs() < 1e-9);
        assert!(signal.score < 0.0);
    }

    #[test]
    fn short_and_constant_series_have_no_drift() {
        assert!(detect_drift(&[10.0; 59], &DriftConfig::default()).is_none());
        assert!(detect_drift(&[10.0; 120], &DriftConfig::default()).is_none());
        assert!(detect_drift(&[], &DriftConfig::default()).is_none());
    }

    #[test]
    fn temporary_spike_is_not_drift() {
        // Месяц повышенной активности и возврат к прежнему уровню.
        let mut series = vec![2.0; 60];
        series.extend(std::iter::repeat_n(20.0, 30));
        series.extend(std::iter::repeat_n(2.0, 30));
        assert!(
            detect_drift(&series, &DriftConfig::default()).is_none(),
            "временный всплеск не должен объявляться спадом с 20 к 2"
        );
    }

    #[test]
    fn drift_needs_both_score_and_effect_size() {
        // Шум есть, но сдвиг мелкий: 1.0 -> 1.05 — не дрейф при min_effect 0.25.
        let mut series = vec![1.0; 60];
        series.extend(std::iter::repeat_n(1.05, 30));
        assert!(detect_drift(&series, &DriftConfig::default()).is_none());
    }

    #[test]
    fn circadian_shares_sum_to_one_and_peak_is_earliest_on_tie() {
        let mut a = window(10.0, 3.0);
        a.hour_histogram.hours[21] = 3;
        a.hour_histogram.hours[2] = 1;
        a.hour_histogram.total = 4;
        let mut b = window(10.0, 3.0);
        b.hour_histogram.hours[21] = 4;
        b.hour_histogram.total = 4;

        let c = circadian(&[a, b]);
        assert_eq!(c.messages, 8);
        assert_eq!(c.peak_hour, Some(21));
        assert!((c.hours[21] - 7.0 / 8.0).abs() < 1e-12);
        assert!((c.hours[2] - 1.0 / 8.0).abs() < 1e-12);
        // ночь 00–05: единственное сообщение в час 2
        assert!((c.night_share - 1.0 / 8.0).abs() < 1e-12);
        assert!((c.hours.iter().sum::<f64>() - 1.0).abs() < 1e-12);

        let mut tie = window(10.0, 3.0);
        tie.hour_histogram.hours[9] = 5;
        tie.hour_histogram.hours[5] = 5;
        tie.hour_histogram.total = 10;
        assert_eq!(
            circadian(&[tie]).peak_hour,
            Some(5),
            "при равенстве — ранний час"
        );
    }

    #[test]
    fn circadian_of_empty_windows_is_no_data_not_zeros() {
        let c = circadian(&[]);
        assert_eq!(c.messages, 0);
        assert_eq!(c.peak_hour, None);
        assert_eq!(c.night_share, 0.0);
        assert_eq!(c.hours, [0.0; 24]);
        // окна есть, но сообщений в них нет — тот же ответ
        assert_eq!(circadian(&[window(10.0, 0.0)]).peak_hour, None);
    }
}
