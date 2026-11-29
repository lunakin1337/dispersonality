# Dispersonality

Кастомный Telegram-клиент на Rust со встроенным on-device анализом личности: стилометрия, поведенческие и семантические сигналы превращаются в вектор профиля. Сообщения никогда не покидают устройство.

Концепт: [decks/dispersonality-concept.deck.json](decks/dispersonality-concept.deck.json) (PDF: `decks/dispersonality-concept.pdf`).

## Статус

ADR приняты: хранилище — SQLite ([0002](docs/decisions/0002-hranenie-vektorov.md)), схема типов ([0003](docs/decisions/0003-shcema-profile-core.md)), UI — Kotlin + uniffi ([0004](docs/decisions/0004-ui-stack.md)), соответствие ToS — альфа от экспорта, live-сессия за флагом ([0005](docs/decisions/0005-tos-compliance.md)), статистика текста в событии — схема v2 ([0006](docs/decisions/0006-textstats-schema-v2.md)), личность окна и распределения — v3 ([0008](docs/decisions/0008-schema-v3-okno-i-raspredeleniya.md)), TTR и структура предложений — v4 ([0009](docs/decisions/0009-schema-v4-ttr-i-predlozheniya.md)), часы суток и циркадный профиль — v5 ([0012](docs/decisions/0012-schema-v5-chasy-sutok.md)).

Альфа-минимум на десктопе собран: экспорт Telegram Desktop → `MessageEvent` → окна → признаки (стилометрия, TTR, длина предложения, поведение) → SQLite → вектор из шести компонент, агрегация 7/30/90 с весами по перекрытию, детектор дрейфа по точке смены, дашборд в HTML, opt-out по чату, бенчмарк прогона, клиент пользователя на локальной странице (ADR 0010). Живая сессия grammers подключена за фича-флагом `live-session` (ADR 0005).

Секреты — только из Vault/окружения: `TELEGRAM_API_ID`, `TELEGRAM_API_HASH`, `TELEGRAM_PHONE`.

## Структура репозитория

```
dispersonality/
├── crates/
│   ├── profile-core/   схема данных: MessageEvent, StyleFeatures, ProfileSnapshot. Источник истины для всех крейтов
│   ├── session/        grammers (Codeberg): авторизация, фоновая сессия, поток обновлений, реконнект
│   ├── features/       извлечение признаков: стилометрия, поведение, эмбеддинги. Чистые функции без сети и I/O
│   ├── profile/        хранилище временных рядов векторов (SQLite, ADR 0002), агрегация окон
│   ├── analysis/       потребители профиля: дашборд, детектор дрейфа, черновики ответов
│   └── matching/       приватный матчинг: шум (DP), бакетирование, протокол клиента
├── app/                Android-обёртка: Kotlin + uniffi (ADR 0004), сервис фона, UI
├── docs/
│   ├── skills/         инструкции по агентам: что читать и что делать
│   └── decisions/      ADR: принятые решения и их причина
├── decks/              концепт-документ в формате слайдов
├── exports/            собранные PDF
└── AGENTS.md           правила работы в репозитории
```

## Правила папок

- **crates/profile-core** — единственное место, где меняются типы между крейтами. Меняет только Агент 0; остальные предлагают правку, а не редактируют напрямую.
- **crates/session** — единственный крейт, который видит сеть и сырой текст. Всё, что уходит из него дальше, — структуры без содержимого сообщений.
- **crates/features** — без сети, без базы, без `tokio`. Вход и выход — структуры, тестируется на фикстурах.
- **crates/profile, crates/analysis** — работают против моков сессии, пока интеграция не собрана.
- **crates/matching** — не начинается, пока не готовы альфа-признаки; интерфейс проектируется заранее.
- **app** — владеет жизненным циклом Android-сервиса; логику не дублирует, зовёт крейты.
- **docs/skills** — по одному файлу на агента: ссылки на открытые репозитории и конкретные паттерны.

## Сборка и проверки

Каркас воркспейса создан (M0): `profile-core` — схема из ADR 0003/0006, `features` — стилометрия и поведение, `session` — граница приватности, мок и парсер экспорта, `profile` — SQLite-хранилище (ADR 0002), `analysis` — вектор профиля, `matching` — заглушка, `cli` — сквозной прогон. Команды:

```bash
cargo test --workspace     # тесты всех крейтов
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
cargo run -p cli -- analyze result.json --window-days 7 --db store.db   # горизонты и разбивка по чатам
cargo run -p cli -- dashboard store.db --out dispersonality.html        # дашборд без сети
cargo run -p cli -- optout store.db <chat-hash-hex> on                  # выключить чат и стереть его окна
cargo run -p cli -- bench result.json                                   # скорость разбора и признаков
cargo run -p cli -- serve --db store.db                                 # клиент пользователя на 127.0.0.1:8765
cargo run -p cli --features live-session -- login   # вход на запасном аккаунте
cargo run -p cli --features live-session -- watch   # поток обновлений
TELEGRAM_API_ID=... cargo run -p cli --features live-session -- probe  # проверка сети до Telegram
```

## Клиент пользователя

`serve` поднимает страницу на `127.0.0.1:8765` (ADR [0010](docs/decisions/0010-klient-polzovatelya-na-hoste.md)):
указать путь к `result.json` или выбрать файл, получить профиль, горизонты
7/30/90, дрейф по чатам и переключатели opt-out. Страница работает офлайн, сырой
текст сообщений на неё не попадает.

```bash
cargo run -p cli -- analyze result.json --db store.db    # сначала заполнить хранилище
cargo run -p cli -- serve --db store.db --port 8765      # затем открыть http://127.0.0.1:8765
```

На Windows прежнее условие сборки остаётся: `sqlite3.lib` должен находиться
через `SQLITE3_LIB_DIR` (см. ADR 0007), потому что `rusqlite` собирается без
`bundled`.

## Android-клиент

`app/android` — приложение на Kotlin + Compose, которое ходит в ядро через
`crates/ffi` (uniffi 0.33, ADR [0011](docs/decisions/0011-android-klient-uniffi.md)).
Экранов два: главный — **чаты как в Telegram** (поиск, круглые аватары, время
последнего сообщения, диалог с пузырями, галочки у своих и композер), и
вкладка **«Анализ»** в нижнем меню — там вход в Telegram, импорт `result.json`
и отчёты (ADR [0015](docs/decisions/0015-zhivaya-sessiya-na-telefone.md),
[0016](docs/decisions/0016-tekst-v-interfeys-otdelnym-putem.md)).
В списке чатов у непрочитанных диалогов синий кружок со счётчиком
(`unread` из `messages.getDialogs`, у папок — сумма по вложенным чатам).
Открыл чат — счётчик гаснет: Telegram получает `messages.readHistory`
(`liveMarkRead`), поэтому то же самое видят и другие клиенты аккаунта.
Фотографии профиля качаются в кэш телефона под хешем ключа пира
(ADR [0018](docs/decisions/0018-avatary-v-keshe-telefona.md)); нет файла —
рисуется буква.

Список чатов и открытый диалог сами догоняют новые сообщения: список — не
чаще раза в 8 с, диалог — не чаще раза в 4 с, без мигания композера.

Когда экран уходит в фон, слушание подхватывает foreground-сервис
(`LiveService`, тип `dataSync`) с видимым уведомлением и кнопкой
«остановить»: так сообщения доходят и при закрытом экране. Текст он не
читает — только хеш, длину и время.

Живая сессия: вводишь `api_id`, `api_hash` и номер, Telegram присылает код,
после входа приложение слушает новые сообщения и пересчитывает профиль каждые
20 событий. Ключи лежат только в приватных настройках приложения — в
репозиторий и в APK они не попадают. Аналитический путь текст сообщений за
границу `session` не выпускает: наружу идут хеш чата, длина и время.
Клиентский путь (экраны мессенджера) получает текст `ChatRow`/`ChatMessage`
в память — в базу и анализ он не попадает, — и отправляет только по нажатию
кнопки: автоответов от твоего имени нет.

```bash
export ANDROID_HOME=$HOME/android-sdk       # platform 35, build-tools 35.0.0, NDK 27
./app/android/build.sh                      # .so → Kotlin-биндинги → app-debug.apk
```

APK: `app/android/app/build/outputs/apk/debug/app-debug.apk`, ABI `arm64-v8a`.
В мобильную сборку `rusqlite` идёт с `bundled` — системного sqlite на Android
нет. Сессия Telegram хранится JSON-файлом (`crates/session/src/file_session.rs`),
поэтому `libsql` в зависимостях больше нет (ADR [0014](docs/decisions/0014-sessiya-faylom-bez-libsql.md)).
Вход в Telegram переживает перезапуск: при холодном старте приложение открывает
сохранённую сессию через `live_open` без запроса кода и подтверждает
`liveOpened()`, а ключ авторизации сбрасывается на диск каждые 20 событий
(ADR [0017](docs/decisions/0017-sessiya-perezhivaet-perezapusk.md)).

## Roadmap

Альфа-минимум на десктопе (4 недели, от экспорта):

1. Неделя 1: воркспейс + `profile-core` + `ExportSource` (Telegram Desktop JSON) + стилометрия + хранилище. — сделано
2. Неделя 2: конвейер «экспорт → вектор → хранилище», поведенческие признаки, дашборд на хосте. — сделано
3. Неделя 3: бенчмарк профиля, opt-out per-chat, прототип `grammers`-сессии на запасном аккаунте. — сделано, кроме прогона живой сессии на устройстве
4. Неделя 4: клиент пользователя на хосте (`serve`) и Android-клиент с мессенджером — сделано; черновики за флагом — не начато

Полный план с вехами M0–M4 (до 14 недель, живая сессия, ONNX) — в концепт-деке; он расширяет альфа-минимум, а не заменяет его.

Семантика (эмбеддинги), черновики на LLM и матчинг — после альфы.
