//! Источник событий из экспорта Telegram Desktop (`result.json`).
//!
//! Формат — по https://core.telegram.org/import-export: `text` это строка
//! или массив строк и сущностей, `date_unixtime` приходит строкой,
//! сервисные сообщения помечены `type: "service"`. Экспорт одного чата —
//! одиночный объект Chat, полный — объект с `chats.list`.

use crate::{hash_id, normalize_with, NormalizeError};
use profile_core::{AttachmentKind, EventSource, MessageEvent, SourceError};
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("bad message at index {index}: {reason}")]
    BadMessage { index: usize, reason: String },
    #[error("unsupported export root: neither `chats.list` nor `messages`")]
    UnsupportedRoot,
    #[error("normalize: {0}")]
    Normalize(#[from] NormalizeError),
}

pub struct ExportSource {
    events: std::collections::VecDeque<MessageEvent>,
}

impl ExportSource {
    /// Разбор всего экспорта: все чаты, отсортировано по времени.
    pub fn parse(json: &str) -> Result<Self, ExportError> {
        Ok(Self {
            events: parse_export(json)?.into(),
        })
    }
}

impl EventSource for ExportSource {
    fn next_batch(&mut self, max_len: usize) -> Result<Vec<MessageEvent>, SourceError> {
        if self.events.is_empty() {
            return Err(SourceError::Exhausted);
        }
        let take = max_len.min(self.events.len());
        Ok(self.events.drain(..take).collect())
    }
}

pub fn parse_export(json: &str) -> Result<Vec<MessageEvent>, ExportError> {
    let root: Value = serde_json::from_str(json)?;
    let own_id = root
        .get("personal_information")
        .and_then(|p| p.get("user_id"))
        .and_then(Value::as_i64)
        .map(|id| format!("user{id}"));

    let chats: Vec<&Value> = if let Some(list) = root
        .get("chats")
        .and_then(|c| c.get("list"))
        .and_then(Value::as_array)
    {
        list.iter().collect()
    } else if root.get("messages").and_then(Value::as_array).is_some() {
        vec![&root]
    } else {
        return Err(ExportError::UnsupportedRoot);
    };

    let mut events = Vec::new();
    for chat in chats {
        let chat_key = chat
            .get("id")
            .and_then(Value::as_i64)
            .map(|id| format!("chat:{id}"))
            .unwrap_or_else(|| "chat:0".to_string());
        let chat_hash = hash_id(&chat_key);
        let Some(messages) = chat.get("messages").and_then(Value::as_array) else {
            continue;
        };
        for (index, m) in messages.iter().enumerate() {
            if m.get("type").and_then(Value::as_str) == Some("service") {
                continue;
            }
            let timestamp = message_timestamp(m).ok_or_else(|| ExportError::BadMessage {
                index,
                reason: "нет `date_unixtime` (unix-секунды)".to_string(),
            })?;
            let from_id = m.get("from_id").and_then(Value::as_str).unwrap_or("");
            let author_hash = hash_id(from_id);
            let text = flatten_text(m.get("text"));
            let message_id = m.get("id").and_then(Value::as_i64).unwrap_or(index as i64);
            events.push(normalize_with(
                &text,
                chat_hash,
                message_id,
                author_hash,
                timestamp,
                own_id.as_deref() == Some(from_id) && !from_id.is_empty(),
                attachment_kind(m),
            )?);
        }
    }
    events.sort_by_key(|e| (e.timestamp, e.message_id));
    Ok(events)
}

fn message_timestamp(m: &Value) -> Option<i64> {
    m.get("date_unixtime")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<i64>().ok())
        .or_else(|| m.get("date_unixtime").and_then(Value::as_i64))
}

/// `text`: строка, либо массив строк и объектов-сущностей `{type, text}`.
fn flatten_text(value: Option<&Value>) -> String {
    let mut out = String::new();
    match value {
        Some(Value::String(s)) => out.push_str(s),
        Some(Value::Array(items)) => {
            for item in items {
                match item {
                    Value::String(s) => out.push_str(s),
                    Value::Object(o) => {
                        if let Some(s) = o.get("text").and_then(Value::as_str) {
                            out.push_str(s);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    out
}

fn attachment_kind(m: &Value) -> AttachmentKind {
    let media = m.get("media_type").and_then(Value::as_str);
    match media {
        Some("voice_message") | Some("audio_file") => AttachmentKind::Voice,
        Some("sticker") => AttachmentKind::Sticker,
        Some("file") => AttachmentKind::File,
        Some(_) => AttachmentKind::Media,
        None => {
            if m.get("file").is_some() && m.get("photo").is_none() {
                AttachmentKind::File
            } else if m.get("photo").is_some() {
                AttachmentKind::Media
            } else {
                AttachmentKind::None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SINGLE_CHAT: &str = r#"{
      "id": 555, "name": "Не храним", "type": "personal_chat",
      "messages": [
        {"id": 1, "type": "message", "date": "2024-01-15T10:23:45",
         "date_unixtime": "1705314225", "from": "Alice", "from_id": "user111",
         "text": "Прочитал первую главу."},
        {"id": 2, "type": "message", "date": "2024-01-15T10:40:00",
         "date_unixtime": "1705315200", "from": "Bob", "from_id": "user222",
         "text": ["И что скажешь? ", {"type": "link", "text": "https://example.org"}]},
        {"id": 3, "type": "service", "date": "2024-01-15T10:41:00",
         "date_unixtime": "1705315260", "action": "pin_message"},
        {"id": 4, "type": "message", "date": "2024-01-15T10:42:00",
         "date_unixtime": "1705315320", "from": "Alice", "from_id": "user111",
         "media_type": "sticker", "text": ""}
      ]
    }"#;

    const FULL_EXPORT: &str = r#"{
      "about": "x",
      "personal_information": {"user_id": 111},
      "chats": {"list": [
        {"id": -100123, "type": "public_channel", "messages": [
          {"id": 10, "type": "message", "date_unixtime": "1705400000",
           "from_id": "user111", "text": "мой пост"}
        ]}
      ]}
    }"#;

    #[test]
    fn single_chat_export_parses_and_skips_service() {
        let events = parse_export(SINGLE_CHAT).unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].message_id, 1);
        assert_eq!(events[0].length_chars, 22);
        assert!(events[1].text.has_question);
        // сущность дала текст ссылки в длину
        assert!(events[1].length_chars > 15);
        assert_eq!(events[2].attachment, AttachmentKind::Sticker);
    }

    #[test]
    fn single_chat_export_has_no_own_messages_without_personal_info() {
        let events = parse_export(SINGLE_CHAT).unwrap();
        assert!(events.iter().all(|e| !e.is_outgoing));
    }

    #[test]
    fn full_export_detects_outgoing_and_hashes_ids() {
        let events = parse_export(FULL_EXPORT).unwrap();
        assert_eq!(events.len(), 1);
        assert!(events[0].is_outgoing);
        assert_eq!(events[0].chat_id_hash, hash_id("chat:-100123"));
        assert_eq!(events[0].author_id_hash, hash_id("user111"));
    }

    #[test]
    fn unknown_root_is_rejected() {
        assert!(matches!(
            parse_export("{\"foo\": 1}"),
            Err(ExportError::UnsupportedRoot)
        ));
    }

    #[test]
    fn empty_chat_list_is_not_an_error() {
        let events = parse_export("{\"chats\": {\"list\": []}}").unwrap();
        assert!(events.is_empty());
    }

    #[test]
    fn message_without_timestamp_is_rejected() {
        let json = r#"{"id": 1, "messages": [{"id": 1, "type": "message", "text": "x"}]}"#;
        assert!(matches!(
            parse_export(json),
            Err(ExportError::BadMessage { .. })
        ));
    }

    #[test]
    fn export_source_serves_batches() {
        let mut src = ExportSource::parse(SINGLE_CHAT).unwrap();
        assert_eq!(src.next_batch(2).unwrap().len(), 2);
        assert_eq!(src.next_batch(5).unwrap().len(), 1);
        assert!(matches!(src.next_batch(5), Err(SourceError::Exhausted)));
    }
}
