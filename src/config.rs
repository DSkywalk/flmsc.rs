//! What the app remembers between sessions: settings, user and queue.

use crate::api::Session;
use crate::player::equalizer::{BANDS, Preset};
use crate::player::queue::Queue;
use crate::rules::tops::Game;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{env, fs, io};

/// Name of the folders of the app.
const FOLDER: &str = "flmusic";

/// Looks of the visualizer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VisualizerStyle {
    Dots,
    Bars,
    Wave,
    /// Two meters with needles, one for each channel.
    Retro,
    /// Two rows of lights, one for each channel.
    Deck,
}

/// Choices of the user and small things that the app remembers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Size of texts and controls: 1.0, 1.15 or 1.3.
    pub zoom: f32,
    /// Look of the visualizer; None when it's off.
    pub visualizer: Option<VisualizerStyle>,
    /// Colours chosen for each look of the visualizer, in the order of its list.
    pub visualizer_colors: [usize; 5],
    pub dj: bool,
    /// Whether the music goes on when the window is closed.
    pub keep_playing: bool,
    /// Id of the sound card; None for the system's one.
    pub audio_device: Option<String>,
    pub volume: u32,
    pub muted: bool,
    /// Setting of the equalizer, and the bands that the user moved by hand, in dB.
    pub equalizer: Preset,
    pub own_equalizer: [i8; BANDS],
    pub queue_open: bool,
    pub queue_width: f32,
    pub genres_by_name: bool,
    pub playlists_by_owner: bool,
    /// Whether the downloaded music is shown as songs instead of albums.
    pub downloads_by_song: bool,
    /// Folder of the downloaded songs; None for the usual one.
    pub download_folder: Option<PathBuf>,
    /// Last playlist played from its page; shown as a sticker on Home.
    pub last_playlist: Option<String>,
    /// Playlists where songs were added, the last one first; offered in the menus.
    pub used_playlists: Vec<String>,
    pub show_time_left: bool,
    /// Size of the window, before the zoom.
    pub window_size: (f32, f32),
    pub window_position: Option<(f32, f32)>,
    pub maximized: bool,
    /// Moment of the last search for updates, in Unix seconds.
    pub update_checked: i64,
}

impl Default for Settings {
    /// Settings of a new installation.
    fn default() -> Self {
        Self {
            zoom: 1.0,
            visualizer: Some(VisualizerStyle::Dots),
            visualizer_colors: [0; 5],
            dj: true,
            keep_playing: false,
            audio_device: None,
            volume: 30,
            muted: false,
            equalizer: Preset::Flat,
            own_equalizer: [0; BANDS],
            queue_open: true,
            queue_width: 400.0,
            genres_by_name: false,
            playlists_by_owner: false,
            downloads_by_song: false,
            download_folder: None,
            last_playlist: None,
            used_playlists: Vec::new(),
            show_time_left: false,
            window_size: (1440.0, 900.0),
            window_position: None,
            maximized: false,
            update_checked: 0,
        }
    }
}

impl Settings {
    /// Change of each band of the equalizer, in dB.
    pub fn gains(&self) -> [i8; BANDS] {
        self.equalizer.gains(self.own_equalizer)
    }
}

/// Whether the app is being tried apart from the user's one.
pub fn is_test_home() -> bool {
    env::var_os("FLMUSIC_HOME").is_some()
}

/// Folder where the settings are kept. `FLMUSIC_HOME` changes it, to try things apart.
pub fn config_dir() -> PathBuf {
    match env::var_os("FLMUSIC_HOME") {
        Some(home) => PathBuf::from(home).join("config"),
        None => dirs::config_dir().unwrap_or_default().join(FOLDER),
    }
}

/// Folder of what can be downloaded again.
pub fn cache_dir() -> PathBuf {
    match env::var_os("FLMUSIC_HOME") {
        Some(home) => PathBuf::from(home).join("cache"),
        None => dirs::cache_dir().unwrap_or_default().join(FOLDER),
    }
}

/// Usual folder of the downloaded songs: the music of the user.
pub fn default_download_folder() -> PathBuf {
    let music = match env::var_os("FLMUSIC_HOME") {
        Some(home) => Some(PathBuf::from(home).join("Music")),
        None => dirs::audio_dir().or_else(|| Some(dirs::home_dir()?.join("Music"))),
    };
    music.unwrap_or_default().join("FL.music")
}

/// Writes a file that only the user can read, all at once so that it's never left half written.
pub fn write_private(path: &Path, content: &[u8]) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    let partial = path.with_extension("part");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    io::Write::write_all(&mut options.open(&partial)?, content)?;
    fs::rename(partial, path)
}

/// Reads a file of the settings folder; None if it isn't there or can't be understood.
fn read<T: DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_slice(&fs::read(config_dir().join(name)).ok()?).ok()
}

/// Writes a file of the settings folder.
fn write(name: &str, value: &impl Serialize) {
    let content = serde_json::to_vec(value).expect("plain data");
    if let Err(error) = write_private(&config_dir().join(name), &content) {
        eprintln!("Can't save {name}: {error}");
    }
}

/// Reads the settings, or the default ones the first time.
pub fn load_settings() -> Settings {
    read("settings.json").unwrap_or_default()
}

/// Saves the settings.
pub fn save_settings(settings: &Settings) {
    write("settings.json", settings);
}

/// Reads the last user. It has no hash if it isn't signed in any more.
pub fn load_session() -> Session {
    read("session.json").unwrap_or_default()
}

/// Saves the user.
pub fn save_session(session: &Session) {
    write("session.json", session);
}

/// Reads the queue of the last session.
pub fn load_queue() -> Queue {
    read("queue.json").unwrap_or_default()
}

/// Saves the queue.
pub fn save_queue(queue: &Queue) {
    write("queue.json", queue);
}

/// Reads the game of the weekly chart.
pub fn load_game() -> Game {
    read("game.json").unwrap_or_default()
}

/// Saves the game of the weekly chart.
pub fn save_game(game: &Game) {
    write("game.json", game);
}
