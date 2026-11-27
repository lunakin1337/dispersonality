//! Матчинг (Агент 4): не начинается до готовности альфа-признаков;
//! интерфейс спроектирован заранее (правило из README).

use profile_core::WindowFeatures;

/// Сходство двух окон по стилометрии: пока заглушка интерфейса,
/// реализация — после стабилизации признаков.
pub fn similarity(a: &WindowFeatures, b: &WindowFeatures) -> f64 {
    let d = (a.style.mean_length - b.style.mean_length).abs();
    1.0 / (1.0 + d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_windows_score_one() {
        let w = WindowFeatures::default();
        assert!((similarity(&w, &w) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn farther_windows_score_lower() {
        let mut a = WindowFeatures::default();
        let mut b = WindowFeatures::default();
        a.style.mean_length = 0.0;
        b.style.mean_length = 10.0;
        let mut c = b.clone();
        c.style.mean_length = 100.0;
        assert!(similarity(&a, &c) < similarity(&a, &b));
    }
}
