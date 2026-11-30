# Решения (ADR)

Один файл на решение: `NNNN-kratkoe-imya.md`.

Шаблон:

```markdown
# NNNN. Название решения

Дата: YYYY-MM-DD
Статус: предложено | принято | заменено

## Контекст
Что заставило принимать решение.

## Решение
Что выбрано и почему.

## Последствия
Что становится проще, что сложнее, что теперь запрещено.
```

## Принятые

- `0001-grammers-vmesto-tdlib.md` — ядро на `grammers` (MTProto 2.0, Rust) вместо tdlib.
- `0002-hranenie-vektorov.md` — хранилище временных рядов (redb vs SQLite).
- `0003-shcema-profile-core.md` — схема типов между крейтами.
- `0004-ui-stack.md` — стек приложения.
- `0005-tos-compliance.md` — границы соответствия ToS Telegram.
- `0006-textstats-schema-v2.md` — `TextStats` в `MessageEvent`, схема v2.
- `0007-sqlite-bez-bundled.md` — `rusqlite` без `bundled`.
- `0008-schema-v3-okno-i-raspredeleniya.md` — схема v3: `chat_id_hash`, квантили задержки, гистограмма длины — одним подъёмом версии.
- `0009-schema-v4-ttr-i-predlozheniya.md` — схема v4: TTR, слов на предложение, вектор из шести компонент.
- `0010-klient-polzovatelya-na-hoste.md` — клиент пользователя: локальная страница на 127.0.0.1 без новых зависимостей.
- `0011-android-klient-uniffi.md` — Android-клиент: мост uniffi, Compose, `bundled`-sqlite только в мобильной сборке.
- `0012-schema-v5-chasy-sutok.md` — схема v5: гистограмма часов суток, циркадный профиль в отчёте, дашборде и приложении.
- `0013-chernoviki-tolko-interfeys.md` — черновики: только интерфейс, реализация после альфы.
- `0014-sessiya-faylom-bez-libsql.md` — сессия Telegram хранится JSON-файлом, `libsql` из зависимостей уходит.
- `0015-zhivaya-sessiya-na-telefone.md` — живая сессия на телефоне: `LiveFlow` в `session`, блокирующий мост uniffi, вход по коду.
- `0016-tekst-v-interfeys-otdelnym-putem.md` — мессенджер: текст и заголовки чатов идут в интерфейс отдельным путём, мимо анализа и хранилища.
- `0017-sessiya-perezhivaet-perezapusk.md` — вход в Telegram переживает перезапуск: `live_open` без запроса кода, flush ключа каждые 20 событий.
- `0018-avatary-v-keshe-telefona.md` — фотографии профиля качаются в кэш телефона под хешем ключа, без имён чатов в именах файлов.
- `0019-analitika-v-otdelnom-proekte.md` — аналитика вынесена в отдельный проект; здесь остаётся Telegram-клиент.
- `0020-vk-music-potokom.md` — VK Music: OAuth в WebView, токен на телефоне, стриминг ExoPlayer без скачивания.
