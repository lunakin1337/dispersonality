//! Сессия: единственный крейт, который видит сеть и сырой текст.
//!
//! Здесь два сетевых пути и ничего больше: Telegram на grammers (ADR 0001,
//! живая сессия — за флагом `live-session`, ADR 0005) и VK Music (ADR 0020).
//! Аналитика вынесена в отдельный проект (ADR 0019): тексты сообщений
//! по-прежнему не покидают этот крейт и не пишутся на диск.

#[cfg(feature = "live-session")]
pub mod chat;
#[cfg(feature = "live-session")]
pub mod file_session;
#[cfg(feature = "live-session")]
pub mod live;
pub mod vk;
