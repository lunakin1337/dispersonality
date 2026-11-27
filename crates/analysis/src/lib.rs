//! Вектор профиля и агрегация окон (Агент 2).
//! Эмбеддинги и ONNX — после альфы (ADR 0005: без обучения моделей).

use profile_core::WindowFeatures;

/// Порядок компонент вектора фиксирован и версионируется вместе со схемой.
pub const VECTOR_LEN: usize = 4;

/// Готовый вектор профиля: единственное, что уходит наружу анализа.
pub struct ProfileVector {
    pub values: Vec<f64>,
}

/// Покомпонентное среднее по окнам; на пустом входе — пустой вектор.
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
    }
    let n = windows.len() as f64;
    ProfileVector {
        values: sums.iter().map(|s| s / n).collect(),
    }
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

    #[test]
    fn empty_windows_give_empty_vector() {
        assert!(aggregate(&[]).values.is_empty());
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
}
