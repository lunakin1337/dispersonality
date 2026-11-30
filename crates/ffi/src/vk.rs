//! VK Music для интерфейса (ADR 0020): только метаданные и ссылка на поток.
//!
//! Плеер живёт в приложении и играет прямо из сети; ядро ничего не качает
//! на диск. Токен приходит из Kotlin и нигде не сохраняется.

use session::vk;

use crate::FfiError;

/// Трек в том виде, который нужен списку и плееру.
#[derive(Debug, Clone, uniffi::Record)]
pub struct VkTrack {
    pub id: i64,
    pub owner_id: i64,
    pub artist: String,
    pub title: String,
    pub duration: u32,
    /// Временная ссылка на mp3; пустая — трек недоступен.
    pub url: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct VkPage {
    pub total: u32,
    pub tracks: Vec<VkTrack>,
}

fn page(value: vk::VkPage) -> VkPage {
    VkPage {
        total: value.total,
        tracks: value
            .tracks
            .into_iter()
            .map(|track| VkTrack {
                id: track.id,
                owner_id: track.owner_id,
                artist: track.artist,
                title: track.title,
                duration: track.duration,
                url: track.url,
            })
            .collect(),
    }
}

/// Моя музыка: `audio.get`.
#[uniffi::export]
pub fn vk_audio(token: String, count: u32, offset: u32) -> Result<VkPage, FfiError> {
    vk::audio_page(&token, count, offset)
        .map(page)
        .map_err(FfiError::new)
}

/// Поиск по всей музыке VK.
#[uniffi::export]
pub fn vk_search(token: String, query: String, count: u32) -> Result<VkPage, FfiError> {
    vk::audio_search(&token, &query, count)
        .map(page)
        .map_err(FfiError::new)
}

/// Свежая ссылка: старые истекают, а трек уже стоит в очереди.
#[uniffi::export]
pub fn vk_track_url(token: String, owner_id: i64, id: i64) -> Result<String, FfiError> {
    vk::track_url(&token, owner_id, id).map_err(FfiError::new)
}

/// Имя владельца токена для строки аккаунта.
#[uniffi::export]
pub fn vk_account_name(token: String) -> Result<String, FfiError> {
    vk::account_name(&token).map_err(FfiError::new)
}
