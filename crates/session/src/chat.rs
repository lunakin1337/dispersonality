//! Клиентские модели мессенджера (ADR 0016), за фича-флагом `live-session`.
//!
//! Здесь единственный путь, по которому сырой текст сообщений и названия
//! чатов покидают `crates/session`: короткоживущие структуры для отрисовки
//! в интерфейсе. Они не пишутся в нашу базу, не попадают в `features`,
//! `profile` и логи — аналитический путь идёт отдельно, через
//! `MessageEvent` без содержимого.

/// Строка списка чатов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRow {
    /// Стабильный ключ пира (вид + сырой id), тот же формат, что в opt-out.
    pub key: String,
    pub title: String,
    pub last_text: String,
    pub last_when: i64,
    /// Непрочитанные сообщения в чате (0, если всё прочитано).
    pub unread: i32,
    /// Путь к скачанной фотографии профиля; пусто — рисуем букву.
    pub avatar: String,
    /// Вид пира: `user`, `group`, `channel` или `community`.
    pub kind: String,
    /// Открытый @username, если он есть.
    pub username: String,
}

/// Сообщение в открытом диалоге.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub id: i32,
    pub outgoing: bool,
    pub when: i64,
    pub text: String,
    /// У сообщения есть фото — его можно запросить через `photo`.
    pub has_photo: bool,
}

impl ChatMessage {
    /// Сообщение без вложений: обычный текстовый пузырь.
    pub fn text(id: i32, outgoing: bool, when: i64, text: impl Into<String>) -> Self {
        Self {
            id,
            outgoing,
            when,
            text: text.into(),
            has_photo: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_row_keeps_text_and_time() {
        let row = ChatRow {
            key: "Channel:5".to_string(),
            title: "Чат".to_string(),
            last_text: "привет".to_string(),
            last_when: 1_700_000_000,
            unread: 3,
            avatar: String::new(),
            kind: "channel".to_string(),
            username: "kanal".to_string(),
        };
        assert_eq!(row.last_text, "привет");
        assert_eq!(row.last_when, 1_700_000_000);
        assert_eq!(row.unread, 3);
        assert_eq!(row.username, "kanal");
    }

    #[test]
    fn chat_message_marks_outgoing() {
        let mine = ChatMessage::text(7, true, 0, "ок");
        assert!(mine.outgoing);
        assert_eq!(mine.id, 7);
        assert!(!mine.has_photo);
    }
}
