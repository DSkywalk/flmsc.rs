//! Access to a Navidrome server: its own API for the lists, Subsonic for music, covers and radios.

pub mod client;
pub mod library;
pub mod lyrics;
pub(crate) mod parse;

pub use client::{ApiError, Client, Session};
