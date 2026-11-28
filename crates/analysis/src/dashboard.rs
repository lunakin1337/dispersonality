//! Дашборд на хосте (Агент 2): статический HTML из готовых отчётов.
//!
//! Ни сети, ни JS, ни внешних ресурсов: файл открывается с диска и не
//! тянет запросов. Палитра строго из `docs/skills/design-theme.md`:
//! фон `#0A1430`, основной акцент `#0297DE`, второй `#FC734D`.

use crate::{ChatReport, CircadianProfile, VECTOR_LEN};

const BG: &str = "#0A1430";
const ACCENT: &str = "#0297DE";
const ACCENT_2: &str = "#FC734D";

/// Подписи компонент вектора в порядке [`crate::VECTOR_LEN`].
const LABELS: [&str; VECTOR_LEN] = [
    "длина сообщения, симв.",
    "разброс длины",
    "сообщений в день",
    "доля ночных",
    "TTR",
    "слов в предложении",
];

/// Палитра дашборда — для теста, что цвета на месте.
pub const PALETTE: [&str; 3] = [BG, ACCENT, ACCENT_2];

/// Статическая страница по отчётам чатов.
pub fn html(chats: &[ChatReport], circadian: &CircadianProfile) -> String {
    let mut body = String::new();
    body.push_str(&circadian_card(circadian));
    if chats.is_empty() {
        body.push_str("<p class=\"empty\">Данных нет: в хранилище ни одного окна.</p>");
    }
    for chat in chats {
        body.push_str(&chat_card(chat));
    }
    let total_windows: usize = chats.iter().map(|c| c.windows).sum();
    format!(
        r#"<!DOCTYPE html>
<html lang="ru"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Dispersonality — профиль</title>
<style>
:root{{--bg:{BG};--fg:#E6ECF5;--dim:#8FA3BF;--accent:{ACCENT};--accent2:{ACCENT_2}}}
*{{box-sizing:border-box}}
body{{margin:0;background:var(--bg);color:var(--fg);
font:15px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif}}
main{{max-width:960px;margin:0 auto;padding:32px 20px 64px}}
h1{{font-size:22px;margin:0 0 4px}}
.sub{{color:var(--dim);margin:0 0 28px}}
.card{{background:rgba(255,255,255,.04);border:1px solid rgba(255,255,255,.08);
border-radius:14px;padding:20px;margin:0 0 20px}}
.card h2{{font-size:15px;font-family:ui-monospace,SFMono-Regular,Menlo,monospace;
margin:0 0 14px;color:var(--accent)}}
.grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(140px,1fr));gap:12px}}
@media (min-width:700px){{.grid{{grid-template-columns:repeat(3,1fr)}}}}
.cell{{background:rgba(255,255,255,.03);border-radius:10px;padding:10px 12px}}
.cell b{{display:block;font-size:20px;font-variant-numeric:tabular-nums}}
.cell span{{color:var(--dim);font-size:12px}}
.scroll{{overflow-x:auto;-webkit-overflow-scrolling:touch}}
table{{width:100%;min-width:520px;border-collapse:collapse;margin-top:14px;
font-variant-numeric:tabular-nums}}
@media (max-width:520px){{
  table{{min-width:0;font-size:13px}}
  th,td{{padding:6px 4px}}
  /* на узком экране убираем второстепенные столбцы, а не режем числа */
  th:nth-child(4),td:nth-child(4),th:nth-child(6),td:nth-child(6){{display:none}}
}}
th,td{{text-align:right;padding:6px 8px;border-bottom:1px solid rgba(255,255,255,.07)}}
th:first-child,td:first-child{{text-align:left;color:var(--dim)}}
th{{color:var(--dim);font-weight:500;font-size:12px}}
.badge{{display:inline-block;padding:3px 10px;border-radius:999px;font-size:12px;
background:rgba(252,115,77,.15);color:var(--accent2);border:1px solid rgba(252,115,77,.4)}}
.badge.ok{{background:rgba(2,151,222,.12);color:var(--accent);border-color:rgba(2,151,222,.4)}}
.empty{{color:var(--dim)}}
.hours{{display:grid;grid-template-columns:repeat(24,1fr);gap:2px;align-items:end;
height:110px;margin:0 0 6px}}
.hour{{background:var(--accent);border-radius:3px 3px 0 0;min-height:2px}}
.axis{{display:grid;grid-template-columns:repeat(4,1fr);color:var(--dim);font-size:11px}}
.axis span:last-child{{text-align:right}}
</style></head><body><main>
<h1>Dispersonality</h1>
<p class="sub">Профиль стиля общения: {n_chats} чат(ов), {total_windows} окон.
Данные не покидают машину.</p>
{body}
</main></body></html>"#,
        n_chats = chats.len(),
    )
}

fn circadian_card(c: &CircadianProfile) -> String {
    if c.messages == 0 || c.peak_hour.is_none() {
        return "<section class=\"card\"><h2>часы суток</h2>\
<p class=\"empty\">нет данных</p></section>"
            .to_string();
    }
    let max = c.hours.iter().copied().fold(0.0f64, f64::max).max(1e-9);
    let bars: String = c
        .hours
        .iter()
        .enumerate()
        .map(|(hour, share)| {
            format!(
                "<div class=\"hour\" style=\"height:{:.1}%\" title=\"{:02}:00 — {:.1}%\"></div>",
                share / max * 100.0,
                hour,
                share * 100.0
            )
        })
        .collect();
    let peak = c.peak_hour.unwrap_or(0);
    format!(
        r#"<section class="card">
<h2>часы суток · {} сообщ.</h2>
<div class="hours">{bars}</div>
<div class="axis"><span>00</span><span>06</span><span>12</span><span>18</span></div>
<p class="empty">пик {}:00–{}:00 · ночь 00–06: {:.1}%</p>
</section>"#,
        c.messages,
        peak,
        (peak + 1) % 24,
        c.night_share * 100.0
    )
}

fn chat_card(chat: &ChatReport) -> String {
    let cells: String = chat
        .vector
        .values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let label = LABELS.get(i).copied().unwrap_or("—");
            format!(
                "<div class=\"cell\"><b>{}</b><span>{}</span></div>",
                num(*v),
                label
            )
        })
        .collect();
    let mut rows = String::new();
    for h in &chat.horizons {
        let values = if h.vector.is_empty() {
            "<td colspan=\"6\" class=\"empty\">нет данных</td>".to_string()
        } else {
            h.vector
                .values
                .iter()
                .map(|v| format!("<td>{}</td>", num(*v)))
                .collect()
        };
        rows.push_str(&format!(
            "<tr><td>{} дн.</td><td>{}</td>{}</tr>",
            h.days, h.windows, values
        ));
    }
    let badge = match &chat.drift {
        Some(s) => format!(
            "<span class=\"badge\">дрейф: {} → {} в день (балл {})</span>",
            num(s.baseline),
            num(s.recent),
            num(s.score)
        ),
        None => "<span class=\"badge ok\">дрейфа нет</span>".to_string(),
    };
    format!(
        r#"<section class="card">
<h2>чат {:016x}</h2>
<div class="grid">{cells}</div>
<div class="scroll">
<table>
<thead><tr><th>период</th><th>окон</th><th>длина</th><th>разброс</th>
<th>в день</th><th>ночь</th><th>TTR</th><th>слов/предл.</th></tr></thead>
<tbody>{rows}</tbody></table>
</div>
<p>{badge}</p>
</section>"#,
        chat.chat_id_hash
    )
}

/// Число без лишних нулей: `2.500` → `2.5`, `0.000` → `0`.
fn num(v: f64) -> String {
    if !v.is_finite() {
        return "—".to_string();
    }
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{circadian, horizon_profiles, ProfileVector};
    use profile_core::{BehaviorFeatures, StyleFeatures, WindowFeatures};

    fn chat(hash: u64, windows: Vec<WindowFeatures>) -> ChatReport {
        ChatReport {
            chat_id_hash: hash,
            windows: windows.len(),
            vector: crate::aggregate(&windows),
            horizons: horizon_profiles(&windows, 7 * crate::DAY_SECS),
            drift: None,
        }
    }

    #[test]
    fn empty_store_renders_page_with_hint() {
        let page = html(&[], &circadian(&[]));
        assert!(page.contains("Данных нет"));
        assert!(page.contains("часы суток"));
        assert!(page.contains("нет данных"));
        assert!(page.contains("<!DOCTYPE html>"));
        // палитра строго из темы
        for color in PALETTE {
            assert!(page.contains(color), "нет цвета {color}");
        }
    }

    #[test]
    fn chat_card_shows_vector_and_horizons() {
        let w = WindowFeatures {
            chat_id_hash: 0xdeadbeef,
            style: StyleFeatures {
                mean_length: 42.0,
                ttr: 0.75,
                ..Default::default()
            },
            behavior: BehaviorFeatures {
                messages_per_day: 3.0,
                ..Default::default()
            },
            window: (0, 7 * crate::DAY_SECS),
            ..Default::default()
        };
        let mut hours = profile_core::HourHistogram::default();
        for _ in 0..5 {
            hours.push(21);
        }
        let page = html(
            &[chat(0xdeadbeef, vec![w])],
            &circadian(&[WindowFeatures {
                hour_histogram: hours,
                ..Default::default()
            }]),
        );
        assert!(page.contains("deadbeef"));
        assert!(page.contains("<b>42</b>"));
        assert!(page.contains("TTR"));
        assert!(page.contains("дрейфа нет"));
        assert!(page.contains("часы суток · 5 сообщ."));
        assert!(page.contains("пик 21:00–22:00"));
        // число без хвостовых нулей
        assert!(page.contains("<b>0.75</b>"));
        assert!(!page.contains("42.000"));
    }

    #[test]
    fn num_keeps_meaningful_digits() {
        assert_eq!(num(0.0), "0");
        assert_eq!(num(2.5), "2.5");
        assert_eq!(num(-3.25), "-3.25");
        assert_eq!(num(f64::NAN), "—");
        let _ = ProfileVector { values: vec![] };
    }
}
