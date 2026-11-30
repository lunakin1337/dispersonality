//! Мост между ядром и клиентом на Android (ADR 0011).
//!
//! Сеть и сырой текст остаются в `session`; сюда выходят только готовые
//! строки чатов, сообщения открытого диалога и ссылки VK Music.

use std::fmt::Display;

uniffi::setup_scaffolding!();

#[cfg(feature = "live-session")]
pub mod live;
pub mod vk;

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    // Поле не `message`: в Kotlin у исключения уже есть `message` от Throwable.
    #[error("{reason}")]
    Failure { reason: String },
}

impl FfiError {
    fn new(error: impl Display) -> Self {
        FfiError::Failure {
            reason: error.to_string(),
        }
    }
}

/// Версия ядра: клиент показывает её на экране «о программе».
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
