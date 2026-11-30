# Dispersonality

Telegram-клиент на Rust (MTProto 2.0, grammers) с музыкой VK внутри: чаты,
поиск, диалог и плеер в одном приложении. Текст сообщений не покидает
`crates/session` и не пишется на диск.

Аналитика личности здесь больше не живёт — она вынесена в отдельный проект
([ADR 0019](docs/decisions/0019-analitika-v-otdelnom-proekte.md)).

Концепт: [decks/dispersonality-concept.deck.json](decks/dispersonality-concept.deck.json).

## Что уже работает

- Живая сессия Telegram на grammers за фича-флагом `live-session`
  ([ADR 0005](docs/decisions/0005-tos-compliance.md)): вход по коду, список
  чатов с непрочитанными и аватарами, история, отправка, отметка
  прочитанного, автодочитывание открытого диалога, вход переживает
  перезапуск ([ADR 0017](docs/decisions/0017-sessiya-perezhivaet-perezapusk.md)).
- Фоновый сервис слушает сообщения при закрытом экране и показывает счётчик.
- VK Music ([ADR 0020](docs/decisions/0020-vk-music-potokom.md)): вход через
  WebView, «моя музыка» и поиск, стриминг через ExoPlayer без скачивания,
  свежая ссылка на каждый запуск.

## Структура

```
dispersonality/
├── crates/
│   ├── session/   сеть и сырой текст: grammers, живая сессия, VK Music (vk.rs)
│   ├── ffi/       мост uniffi: чаты, сообщения, VK-треки
│   └── cli/       login | probe | watch — проверка ядра с хоста
├── app/android/   Kotlin + Compose: чаты, вход, музыка, фоновый сервис
├── docs/          ADR и инструкции агентов
└── decks/         концепт в слайдах
```

## Сборка

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p session --features live-session

# APK: Rust .so под aarch64, генерация uniffi-биндингов, Gradle
ANDROID_HOME=/vercel/android-sdk bash app/android/build.sh
```

Новая FFI-функция не видна Kotlin, пока не прогнан `build.sh`.

Живой сессии нужны `TELEGRAM_API_ID`, `TELEGRAM_API_HASH`, `TELEGRAM_PHONE` —
только из окружения или с экрана входа, в репозиторий они не попадают.

## Правила

- `crates/session` — единственное место с сетью и сырым текстом. Текст
  уходит в интерфейс отдельным путём (`ChatRow`/`ChatMessage`, ADR 0016) и
  нигде не сохраняется.
- Токен VK — секрет: приватные prefs приложения, без логов.
- Секреты (api_id/api_hash, токены) — только из окружения/Vault.
