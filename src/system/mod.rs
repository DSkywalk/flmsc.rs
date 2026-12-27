//! What the app needs from the desktop: media keys, icon next to the clock, passwords...

pub mod commands;
pub mod feishin;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub mod glibc;
pub mod instance;
pub mod media;
#[cfg(windows)]
mod messages;
pub mod secrets;
pub mod tray;
