# Агент 0 — Основа

Владеет: `crates/session`, `crates/cli`.
Читать до первой команды: `AGENTS.md`, ADR 0001 (grammers), 0005 (ToS), 0016 (текст отдельным путём), 0020 (VK Music потоком).
Источник этого брифа: `docs/skills/agent-0-osnova.md` — при его правке обновить и этот файл.

## Задача

Скелет воркспейса, схема данных, живая сессия `grammers` на Android. Критический путь: без M1 ни одна другая часть не начинается.

## Скиллы (открытые репозитории)

- **Lonami/grammers** — основная библиотека, репозиторий на Codeberg: https://codeberg.org/Lonami/grammers. Читать `examples/`, модули `client`, `session`, `mtproto`; паттерны авторизации и обновлений копировать оттуда, не изобретать. Подключение — git-зависимость с пином `rev` и закоммиченным `Cargo.lock` (ADR 0001).
- **tdlib/td** — эталон поведения: как решается реконнект, хранение сессии, порядок доставки. Сверять логику, код не брать.
- **tokio-rs/tokio** — каналы, graceful shutdown, таймауты. Весь поток обновлений на tokio.
- **serde-rs/serde** — сериализация `profile-core` и снапшотов.

## Правила

- `profile-core` — единственный источник типов между крейтами; менять только здесь и только с записью в `docs/decisions/`.
- В `session` живёт `EventNormalizer` — единственное место, видящее сырой текст. Он обязан дропать текст сразу после превращения в `MessageEvent`.
- Реконнект и восстановление сессии — не «потом», а часть определения готовности M1.
- Секреты — из окружения (`TELEGRAM_API_ID`, `TELEGRAM_API_HASH`), никогда в файлах.
- ADR 0005: live-сессия — за фича-флагом, по умолчанию выключена; сетевые тесты — только на запасном аккаунте.

## Инструкции репозитория (общие)

- Правишь только свои пути. Чужой крейт — запрос владельцу, не правка.
- Перед финалом: `git status -s` и `git diff --stat` — в диффе только твои файлы.
- Не `git reset --hard`, не `git clean -fd`, не force-push, не переписывать историю. Откат одного файла — `git restore <path>`.
- Не коммитить артефакты (`target/`, `Cargo.lock` — коммитится, он нужен для пина).
- Проверки перед сдачей: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- Новое архитектурное решение — новый файл `docs/decisions/NNNN-*.md`, а не правка принятого ADR.

## Текущее состояние кода

- `crates/profile-core`: `MessageEvent` (схема v2 — поле `text: TextStats`), `AttachmentKind`, `TextStats`, `StyleFeatures`, `BehaviorFeatures`, `WindowFeatures`, `SCHEMA_VERSION = 2`, `SchemaError`, трейт `EventSource`, `SourceError`. Схема v3 (`chat_id_hash`, `LatencyQuantiles`, `LengthHistogram`) решена ADR 0008, но в коде ещё не поднята — поднимает владелец этого крейта.
- `crates/session`: `text_stats()` и `normalize()`/`normalize_with()` — текст умирает здесь; `hash_id()` (blake3); `MockSource`; `export::parse_export`/`ExportSource` — разбор `result.json`.
- `crates/session/src/live.rs` (фича `live-session`): `LiveConfig::from_env` (`TELEGRAM_API_ID`, `TELEGRAM_API_HASH`, `TELEGRAM_PHONE`), `LiveSession::open` (SqliteSession + SenderPool), `ensure_login` (код из stdin), `stream` + `next_event` (catch_up), `event_from_message`, `peer_key`. Пять юнит-тестов без сети; сама сеть проверяется на запасном аккаунте.
- grammers — git-зависимость с пином `11e13a9`, включает `sqlite-storage`; `rusqlite` без `bundled` (ADR 0007), нужен системный `libsqlite3-dev`.
- CLI: `login`, `watch` и `probe` под фича-флагом; файл сессии `dispersonality.session` — в `.gitignore`.

## Ограничение сети

На этой машине TCP до DC Telegram (149.154.167.51:443) открывается, но данные прокси рвёт: `probe` возвращает `Connection reset by peer`. Значит `login`/`watch` здесь не пройдут — их надо запускать там, где Telegram доступен: на машине разработчика или на VPS. Это ограничение среды, а не кода.

## Первый шаг

Вход на запасном аккаунте в разрешённой сети: `cargo run -p cli --features live-session -- login`, затем `watch` — проверить поток обновлений и переживание реконнекта на хосте, и только после этого переносить на Android.

## Определение готовности M1

1. Сессия живёт сутки на телефоне: сон устройства, смена сети, полётный режим.
2. Поток обновлений восстанавливается после реконнекта без пропусков.
3. Перезапуск процесса приложения восстанавливает сессию без повторной авторизации.
4. Фоновый сервис не в топе потребления батареи за сутки.

## Статус (2026-11-27)

Схема v3 поднята: `profile-core` `SCHEMA_VERSION = 3` (`6607c86`), хранилище и cli переведены (`5b6ce8a`, `cd20996`). Этапы 0–4 ADR 0008 закрыты. Остался незакрытым только M1: суточный прогон живой сессии на телефоне/запасном аккаунте (реконнект, перезапуск, батарея) — код к нему готов, нужна сеть до DC Telegram с устройства пользователя.
