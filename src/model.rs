//! Library items shown by the views, independent of how the server sends them.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Reference to an artist or a genre: just enough to show it and open its page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// A song of the library.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Song {
    pub id: String,
    pub name: String,
    pub album: String,
    pub album_id: String,
    pub album_artist: String,
    pub album_artists: Vec<Named>,
    pub artist: String,
    pub artists: Vec<Named>,
    pub genres: Vec<Named>,
    pub moods: Vec<String>,
    pub disc: u32,
    pub disc_subtitle: String,
    pub comment: String,
    pub track: u32,
    /// Length in milliseconds.
    pub duration: u64,
    pub play_count: u32,
    pub favourite: bool,
    /// Stars, 0 when it isn't rated.
    pub rating: u8,
    pub image_id: String,
    /// File extension on the server ("flac", "opus"...).
    pub container: String,
    /// Bits of each sample; 0 if it's unknown or the format doesn't have them.
    pub bit_depth: u32,
    /// Samples per second, or 0.
    pub sample_rate: u32,
    /// Kilobits per second, or 0.
    pub bit_rate: u32,
    /// Id of the entry inside a playlist; only for songs read from one.
    pub playlist_item_id: Option<String>,
    /// Genre of the Genre Mix that queued this song.
    pub mix_genre: Option<String>,
    /// Playlist this song was read from, so that its listens are counted for it.
    pub playlist_id: Option<String>,
    /// Period of the weekly chart that queued this song, so that the covered ones aren't shown.
    pub chart: Option<String>,
}

/// An album of the library.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub album_artist: String,
    pub album_artists: Vec<Named>,
    pub genres: Vec<Named>,
    pub image_id: String,
    /// Year shown in the views, if the server knows it.
    pub year: Option<i32>,
    pub release_types: Vec<String>,
    pub song_count: u32,
    /// Length in milliseconds.
    pub duration: u64,
    pub play_count: u32,
    pub last_played: Option<String>,
    pub favourite: bool,
    pub rating: u8,
    /// Songs in order; only filled in by the album page.
    pub songs: Vec<Song>,
    /// Plays of each song by everybody, by id and without the ones that have none; only filled in
    /// by the album page, and None if the server doesn't count them.
    pub plays: Option<HashMap<String, u32>>,
}

/// An album artist of the library.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub biography: String,
    pub image_id: String,
    pub album_count: u32,
    pub song_count: u32,
    pub favourite: bool,
    pub rating: u8,
}

/// A genre of the library.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Genre {
    pub id: String,
    pub name: String,
    pub album_count: u32,
    pub song_count: u32,
}

/// A playlist of any user of the server.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub owner_id: String,
    pub description: String,
    pub public: bool,
    pub image_id: String,
    pub song_count: u32,
    /// Length in milliseconds.
    pub duration: u64,
    /// True when its songs come from rules and can't be edited by hand.
    pub smart: bool,
}
