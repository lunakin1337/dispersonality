# Architecture

Состояние на v0.5.4 (ноябрь 2026). Источник истины — код и `docs/decisions/`.

## Слои (снизу вверх)

- `crates/profile-core` — типы профиля и снапшотов, `SCHEMA_VERSION` (сейчас 5), миграции старых снапшотов.
- `crates/session` — единственное место с сетью и сырым текстом.
  - `export.rs` — разбор `result.json` (Telegram Desktop JSON-экспорт).
  - `file_session.rs` — хранилище сессии в одном файле (ADR 0014): JSON, ключ авторизации лежит внутри `DcOption` (`dc_options`), не отдельным полем.
  - `live.rs` (фича `live-session`) — живая сессия на grammers/MTProto: `LiveFlow` с `open`, `submit_code`, `chats`, `history`, `send`, `next_event`. `unread_of(&tl::enums::Dialog)` достаёт непрочитанные: у диалога `unread_count`, у папки сумма unmuted+muted, у сообщества 0.
  - `chat.rs` — клиентские структуры `ChatRow` (`key, title, last_text, last_when, unread, avatar`) и `ChatMessage`; единственный путь, которым текст уходит в интерфейс (ADR 0016) — в БД и анализ он не попадает. `avatar` — путь к скачанной в кэш фотографии профиля (`cacheDir/avatars`, имя файла — хеш ключа, ADR 0018); пусто — UI рисует букву.
- `crates/features` — чистые признаки, без сети/БД/async.
- `crates/profile`, `crates/analysis` — агрегация 7/30/90, дрейф, циркадный профиль, дашборд.
- `crates/ffi` — мост uniffi к готовым функциям; глобальный слот `Mutex<Option<Live>>`, `livePause`/`liveResume` для двух владельцев (экран и сервис фона).
- `crates/cli` — конвейер M0: `analyze`, `dashboard`, `serve`, `probe`, `login`, `watch`.

## Восстановление входа

`live_open(api_id, api_hash, phone, session_path)` открывает сохранённую сессию **без запроса кода** и возвращает `"authorized"` / `"code_needed"`; при успехе сбрасывает файл сессии на диск. `live_begin` — только по явному действию пользователя (ввод кода). Ключ сбрасывается на диск каждые 20 событий (`live_next`). ADR 0017.

## Android-клиент (`app/android`, Kotlin + Compose)

- Главный экран — чаты как в Telegram: список (`ChatListScreen`), непрочитанные синим кружком, поиск, диалог с пузырями и композером.
- Нижнее меню: «Чаты» / «Анализ»; на вкладке «Анализ» — вход в Telegram, импорт `result.json`, отчёты, карточка «часы суток».
- Слушание: экран (`startListening`) и foreground-сервис `LiveService` (тип `dataSync`, уведомление с кнопкой «стоп») передают друг другу слот через `livePause`/`liveResume`.
- Холодный старт: `LaunchedEffect` читает `livePrefs` и зовёт `liveOpen` — вход поднимается сам; `LiveService.prepare()` тоже использует `liveOpen`, поэтому сервис не инициирует запрос кода.
- Автообновление списка: при событии `liveNext` и открытом списке чатов список тихо перезагружается не чаще раза в 8 с (`loadChats(quiet = true)`).
- Открытый диалог: при открытии шлётся `mark_read` (`liveMarkRead`, Telegram `readHistory`) и гаснет счётчик; диалог тихо дочитывается не чаще раза в 4 с.
- Аватары: `chats(limit, avatarDir)` качает фото один раз в кэш под FNV-хешем ключа; ошибка сети даёт букву, а не пустой экран (ADR 0018).
- Сборка: `bash app/android/build.sh` (Rust `.so` под aarch64 + генерация uniffi-биндингов из `.so` + Gradle). Новая FFI-функция не видна Kotlin, пока не прогнан build.sh.

## Чего в альфе нет

Матчинг, эмбеддинги/кластеры тем, LLM-черновики (только интерфейсы, ADR 0013), iOS, десктоп.
