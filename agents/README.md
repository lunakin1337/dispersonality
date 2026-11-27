# Агенты проекта

Самодостаточные брифы: каждый файл содержит полный текст своего скилла из `docs/skills/`, общие инструкции репозитория, текущее состояние кода и первый шаг. Агенту достаточно открыть один файл.

| Агент | Файл | Владеет | Бриф-источник |
|---|---|---|---|
| 0 — Основа | `agent-0-osnova.md` | `crates/session`, `crates/profile-core` | `docs/skills/agent-0-osnova.md` |
| 1 — Признаки | `agent-1-priznaki.md` | `crates/features` | `docs/skills/agent-1-priznaki.md` |
| 2 — Данные | `agent-2-dannye.md` | `crates/profile`, `crates/analysis` | `docs/skills/agent-2-dannye.md` |
| 3 — Приложение | `agent-3-prilozhenie.md` | `app/` | `docs/skills/agent-3-prilozhenie.md` |
| 4 — Матчинг | `agent-4-matchting.md` | `crates/matching` | `docs/skills/agent-4-matchting.md` |

Общее для всех — `AGENTS.md`; палитра — `docs/skills/design-theme.md` (встроена в бриф Агента 3).

Правило синхронизации: правка брифа в `docs/skills/agent-N-*.md` — повод обновить `agents/agent-N-*.md` в том же изменении. Решения, принятые в `docs/decisions/`, в брифах уже учтены (0002 SQLite вместо redb, 0004 Kotlin + uniffi, 0005 live-сессия за флагом, 0006 статистика текста в событии).
