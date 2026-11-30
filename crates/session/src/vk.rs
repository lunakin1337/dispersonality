//! VK Music: список треков и прямые ссылки на поток (ADR 0020).
//!
//! Ничего не скачивается: `url` — временная ссылка на mp3/поток, её
//! проигрывает плеер на телефоне. Токен VK — секрет: он приходит сюда
//! аргументом, не логируется и не сохраняется ядром.
//!
//! Разбор ответа — чистая функция (`parse_audio`), поэтому формат проверяется
//! тестами без сети; сами запросы проверяются только на живом аккаунте.

use std::time::Duration;

use serde::Deserialize;

const API_HOST: &str = "https://api.vk.com/method";
/// Версия API, на которой отдаются `count`/`items` (а не голый массив).
pub const API_VERSION: &str = "5.131";
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum VkError {
    #[error("VK: сеть недоступна: {0}")]
    Network(String),
    #[error("VK: сервер ответил {0}")]
    Status(u16),
    #[error("VK отклонил запрос: {0}")]
    Api(String),
    #[error("VK: не разобрать ответ: {0}")]
    Parse(String),
    #[error("VK: сначала войдите в аккаунт")]
    NoToken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkTrack {
    pub id: i64,
    pub owner_id: i64,
    pub artist: String,
    pub title: String,
    pub duration: u32,
    /// Пустая строка — трек недоступен для прослушивания (регион, удалён).
    pub url: String,
}

impl VkTrack {
    pub fn playable(&self) -> bool {
        !self.url.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VkPage {
    pub total: u32,
    pub tracks: Vec<VkTrack>,
}

#[derive(Deserialize)]
struct Envelope {
    response: Option<serde_json::Value>,
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    error_code: i64,
    #[serde(default)]
    error_msg: String,
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    count: i64,
    #[serde(default)]
    items: Vec<RawTrack>,
}

#[derive(Deserialize)]
struct RawTrack {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    owner_id: i64,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    duration: i64,
    #[serde(default)]
    url: String,
}

impl From<RawTrack> for VkTrack {
    fn from(raw: RawTrack) -> Self {
        Self {
            id: raw.id,
            owner_id: raw.owner_id,
            artist: raw.artist,
            title: raw.title,
            duration: u32::try_from(raw.duration.max(0)).unwrap_or(0),
            url: raw.url,
        }
    }
}

/// Ответ `audio.get` / `audio.search`: `{response:{count,items}}` или ошибка.
pub fn parse_audio(json: &str) -> Result<VkPage, VkError> {
    let envelope: Envelope =
        serde_json::from_str(json).map_err(|e| VkError::Parse(e.to_string()))?;
    if let Some(error) = envelope.error {
        return Err(VkError::Api(describe_api_error(&error)));
    }
    let response = envelope
        .response
        .ok_or_else(|| VkError::Parse("в ответе нет response".to_string()))?;
    let page: Page = serde_json::from_value(response).map_err(|e| VkError::Parse(e.to_string()))?;
    Ok(VkPage {
        total: u32::try_from(page.count.max(0)).unwrap_or(0),
        tracks: page.items.into_iter().map(VkTrack::from).collect(),
    })
}

/// Ответ `audio.getById`: массив треков (в части версий — `{items:[]}`).
pub fn parse_single_url(json: &str) -> Result<String, VkError> {
    let envelope: Envelope =
        serde_json::from_str(json).map_err(|e| VkError::Parse(e.to_string()))?;
    if let Some(error) = envelope.error {
        return Err(VkError::Api(describe_api_error(&error)));
    }
    let response = envelope
        .response
        .ok_or_else(|| VkError::Parse("в ответе нет response".to_string()))?;
    if let Some(track) = serde_json::from_value::<Page>(response.clone())
        .ok()
        .and_then(|page| page.items.into_iter().next())
    {
        return Ok(track.url);
    }
    let tracks: Vec<RawTrack> =
        serde_json::from_value(response).map_err(|e| VkError::Parse(e.to_string()))?;
    tracks
        .into_iter()
        .next()
        .map(|track| track.url)
        .ok_or_else(|| VkError::Api("трек не найден".to_string()))
}

fn describe_api_error(error: &ApiError) -> String {
    if error.error_msg.is_empty() {
        format!("ошибка {}", error.error_code)
    } else {
        format!("{} (код {})", error.error_msg, error.error_code)
    }
}

fn get(token: &str, method: &str, params: &[(&str, &str)]) -> Result<String, VkError> {
    if token.trim().is_empty() {
        return Err(VkError::NoToken);
    }
    let agent = ureq::AgentBuilder::new().timeout(HTTP_TIMEOUT).build();
    let mut request = agent
        .get(&format!("{API_HOST}/{method}"))
        .query("access_token", token)
        .query("v", API_VERSION);
    for (key, value) in params {
        request = request.query(key, value);
    }
    match request.call() {
        Ok(response) => response
            .into_string()
            .map_err(|e| VkError::Network(e.to_string())),
        Err(ureq::Error::Status(code, response)) => {
            // VK кладёт причину в тело и при 4xx — показываем её, а не код.
            let body = response.into_string().unwrap_or_default();
            match parse_audio(&body) {
                Err(VkError::Api(message)) => Err(VkError::Api(message)),
                _ => Err(VkError::Status(code)),
            }
        }
        Err(ureq::Error::Transport(error)) => {
            Err(VkError::Network(without_secret(&error.to_string(), token)))
        }
    }
}

/// Текст ошибки без токена: ureq печатает полный адрес запроса, а в нём
/// `access_token`. Секрет не должен доехать до интерфейса и логов.
fn without_secret(text: &str, token: &str) -> String {
    let secret = token.trim();
    if secret.is_empty() {
        text.to_string()
    } else {
        text.replace(secret, "***")
    }
}

/// Треки аккаунта: `audio.get`.
pub fn audio_page(token: &str, count: u32, offset: u32) -> Result<VkPage, VkError> {
    let count = count.clamp(1, 600).to_string();
    let offset = offset.to_string();
    let body = get(
        token,
        "audio.get",
        &[("count", &count), ("offset", &offset)],
    )?;
    parse_audio(&body)
}

/// Поиск по всей музыке VK: `audio.search`.
pub fn audio_search(token: &str, query: &str, count: u32) -> Result<VkPage, VkError> {
    if query.trim().is_empty() {
        return Ok(VkPage {
            total: 0,
            tracks: Vec::new(),
        });
    }
    let count = count.clamp(1, 200).to_string();
    let body = get(token, "audio.search", &[("q", query), ("count", &count)])?;
    parse_audio(&body)
}

/// Свежая ссылка на трек: старые `url` истекают, а трек уже в очереди.
pub fn track_url(token: &str, owner_id: i64, id: i64) -> Result<String, VkError> {
    let audios = format!("{owner_id}_{id}");
    let body = get(token, "audio.getById", &[("audios", &audios)])?;
    parse_single_url(&body)
}

/// Имя владельца токена для строки аккаунта: `users.get`.
pub fn account_name(token: &str) -> Result<String, VkError> {
    let body = get(token, "users.get", &[("fields", "first_name,last_name")])?;
    let envelope: Envelope =
        serde_json::from_str(&body).map_err(|e| VkError::Parse(e.to_string()))?;
    if let Some(error) = envelope.error {
        return Err(VkError::Api(describe_api_error(&error)));
    }
    #[derive(Deserialize)]
    struct User {
        #[serde(default)]
        first_name: String,
        #[serde(default)]
        last_name: String,
    }
    let users: Vec<User> = serde_json::from_value(
        envelope
            .response
            .ok_or_else(|| VkError::Parse("в ответе нет response".to_string()))?,
    )
    .map_err(|e| VkError::Parse(e.to_string()))?;
    users
        .into_iter()
        .next()
        .map(|user| {
            format!("{} {}", user.first_name, user.last_name)
                .trim()
                .to_string()
        })
        .filter(|name| !name.is_empty())
        .ok_or_else(|| VkError::Api("аккаунт не найден".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"{"response":{"count":2,"items":[
        {"id":10,"owner_id":1,"artist":"Кино","title":"Звезда","duration":245,
         "url":"https://psv4.vkuseraudio.net/p1/one.mp3?extra=abc"},
        {"id":11,"owner_id":1,"artist":"","title":"Без исполнителя","duration":-5,"url":""}
    ]}}"#;

    #[test]
    fn parses_page_with_playable_and_dead_tracks() {
        let page = parse_audio(PAGE).unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.tracks.len(), 2);
        assert_eq!(page.tracks[0].artist, "Кино");
        assert_eq!(page.tracks[0].duration, 245);
        assert!(page.tracks[0].playable());
        assert_eq!(page.tracks[1].duration, 0, "отрицательная длительность — 0");
        assert!(!page.tracks[1].playable(), "без url трек не играет");
    }

    #[test]
    fn empty_library_is_a_page_not_an_error() {
        let page = parse_audio(r#"{"response":{"count":0,"items":[]}}"#).unwrap();
        assert_eq!(
            page,
            VkPage {
                total: 0,
                tracks: vec![]
            }
        );
    }

    #[test]
    fn api_error_keeps_message_and_code() {
        let err =
            parse_audio(r#"{"error":{"error_code":5,"error_msg":"User authorization failed"}}"#)
                .unwrap_err();
        assert_eq!(
            err,
            VkError::Api("User authorization failed (код 5)".to_string())
        );
    }

    #[test]
    fn broken_json_is_a_typed_error() {
        assert!(matches!(parse_audio("не json"), Err(VkError::Parse(_))));
        assert!(matches!(parse_audio("{}"), Err(VkError::Parse(_))));
    }

    #[test]
    fn get_by_id_accepts_array_and_object() {
        let array = r#"{"response":[{"id":10,"owner_id":1,"url":"https://a/1.mp3"}]}"#;
        assert_eq!(parse_single_url(array).unwrap(), "https://a/1.mp3");
        let object =
            r#"{"response":{"count":1,"items":[{"id":10,"owner_id":1,"url":"https://a/2.mp3"}]}}"#;
        assert_eq!(parse_single_url(object).unwrap(), "https://a/2.mp3");
        let empty = r#"{"response":[]}"#;
        assert!(matches!(parse_single_url(empty), Err(VkError::Api(_))));
    }

    #[test]
    fn empty_token_fails_before_network() {
        assert_eq!(audio_page("  ", 100, 0).unwrap_err(), VkError::NoToken);
        assert_eq!(audio_search("", "кино", 10).unwrap_err(), VkError::NoToken);
        assert_eq!(track_url("", 1, 2).unwrap_err(), VkError::NoToken);
    }

    #[test]
    fn empty_search_query_does_not_hit_network() {
        let page = audio_search("token", "   ", 10).unwrap();
        assert_eq!(page.total, 0);
        assert!(page.tracks.is_empty());
    }

    #[test]
    fn network_error_text_never_carries_the_token() {
        // Так выглядит ошибка ureq: адрес запроса с access_token внутри.
        let text = "https://api.vk.com/method/audio.get?access_token=vk1.a.SECRET&v=5.131: Connection Failed";
        let cleaned = without_secret(text, "vk1.a.SECRET");
        assert!(!cleaned.contains("SECRET"), "токен утёк в текст ошибки");
        assert!(cleaned.contains("api.vk.com"), "причина остаётся читаемой");
        assert_eq!(
            without_secret("нет сети", ""),
            "нет сети",
            "пустой токен ничего не портит"
        );
    }
}
