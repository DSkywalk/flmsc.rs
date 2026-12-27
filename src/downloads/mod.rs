//! Songs kept on this computer: the queue that downloads them, their files and their compression.
//!
//! It works like in Android: a downloaded song is still the one of the server, but it's played from
//! its file. Everything goes on with the window closed, and its threads sleep when there is nothing
//! to do.

mod compress;
mod files;
mod tags;

pub use files::{album_path, playlist_path};

use crate::api::Client;
use crate::config::write_private;
use crate::model::{Playlist, Song};
use crate::player::decode;
use crate::ui::images::cover_file;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

/// Files with the list of downloads and with what is still to be done.
const LIBRARY_FILE: &str = "downloads.json";
const QUEUE_FILE: &str = "download_queue.json";

/// Times that a download cut in the middle is tried.
const MAX_ATTEMPTS: u32 = 3;

/// Wait before trying again, which doubles each time up to a limit.
const RETRY_DELAY: Duration = Duration::from_secs(30);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(300);

/// Time without receiving anything after which a download is given up.
const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Side in pixels of the covers kept with the downloads; one of the sizes used by the lists.
const COVER_SIZE: u32 = 300;

/// A song is compressed only if at least this part of its size is saved.
const MIN_SAVING: f64 = 0.15;

/// Types of file that can keep all the quality; the others would only get worse.
const LOSSLESS: [&str; 6] = ["FLAC", "ALAC", "M4A", "WAV", "AIF", "AIFF"];

/// A downloaded song.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Download {
    /// What the server says about it; it's shown without asking for it again.
    pub song: Song,
    pub file: PathBuf,
    /// Place inside the downloads folder, without extension.
    path: String,
    /// Type of the file, in capital letters.
    pub format: String,
    /// Bytes of the file.
    pub size: u64,
    /// Whether it was turned into an MP3 here to save space.
    pub compressed: bool,
}

impl Download {
    /// Bytes that it would take once compressed.
    pub fn compressed_size(&self) -> u64 {
        self.song.duration * compress::BITRATE / 8 / 1000
    }

    /// Whether compressing it makes sense.
    pub fn can_compress(&self) -> bool {
        let is_smaller = (self.compressed_size() as f64) < self.size as f64 * (1.0 - MIN_SAVING);
        let is_lossless = LOSSLESS.contains(&self.format.as_str());
        !self.compressed && self.song.duration > 0 && is_smaller && is_lossless
    }
}

/// A playlist whose songs were downloaded.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedPlaylist {
    pub playlist: Playlist,
    /// Ids of its songs, in order.
    pub songs: Vec<String>,
}

/// A song waiting to be downloaded.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
    pub song: Song,
    /// Place inside the downloads folder, without extension.
    path: String,
    /// Downloads again the original of a compressed song.
    restore: bool,
}

/// Everything downloaded.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Library {
    /// Songs in the order in which they were downloaded.
    pub songs: Vec<Arc<Download>>,
    pub playlists: Vec<SavedPlaylist>,
    /// Position of each song in `songs`, by id.
    #[serde(skip)]
    index: HashMap<String, usize>,
    /// Songs downloaded of each album, by id.
    #[serde(skip)]
    albums: HashMap<String, u32>,
}

impl Library {
    /// Finds a song by its id.
    pub fn get(&self, id: &str) -> Option<&Arc<Download>> {
        self.songs.get(*self.index.get(id)?)
    }

    /// Whether all the songs of an album are downloaded.
    pub fn has_album(&self, id: &str, song_count: u32) -> bool {
        self.albums.get(id).is_some_and(|count| *count >= song_count)
    }

    /// Finds a playlist by its id.
    pub fn playlist(&self, id: &str) -> Option<&SavedPlaylist> {
        self.playlists.iter().find(|saved| saved.playlist.id == id)
    }

    /// Adds a song, or changes the one with the same id. Returns the one that there was.
    fn put(&mut self, download: Download) -> Option<Arc<Download>> {
        let download = Arc::new(download);
        if let Some(index) = self.index.get(&download.song.id) {
            return Some(std::mem::replace(&mut self.songs[*index], download));
        }
        self.index.insert(download.song.id.clone(), self.songs.len());
        *self.albums.entry(download.song.album_id.clone()).or_default() += 1;
        self.songs.push(download);
        None
    }

    /// Keeps only some songs. Returns the others.
    fn retain(&mut self, is_kept: impl Fn(&Download) -> bool) -> Vec<Arc<Download>> {
        let (kept, removed) = std::mem::take(&mut self.songs).into_iter().partition(|d| is_kept(d));
        self.songs = kept;
        self.count();
        removed
    }

    /// Fills in what isn't saved in the file.
    fn count(&mut self) {
        self.index.clear();
        self.albums.clear();
        for (index, download) in self.songs.iter().enumerate() {
            self.index.insert(download.song.id.clone(), index);
            *self.albums.entry(download.song.album_id.clone()).or_default() += 1;
        }
    }
}

/// What is still to be done, as it's saved.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedQueue {
    paused: bool,
    downloads: Arc<Vec<Waiting>>,
    compressions: Arc<Vec<String>>,
}

/// How much of a group of songs is downloaded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// It's in the queue, but it isn't known how much is left.
    Waiting,
    /// Part done, from 0 to 1.
    Part(f32),
    Done,
}

/// Everything that the interface shows.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub library: Arc<Library>,
    /// Songs to download, the current one first.
    pub queue: Arc<Vec<Waiting>>,
    queued: Arc<HashSet<String>>,
    pub paused: bool,
    /// Whether the first song of the queue is being received now.
    pub is_active: bool,
    /// Part received of the first song of the queue, if its size is known.
    part: Option<f32>,
    /// Ids of the songs to compress, the current one first.
    pub compressions: Arc<Vec<String>>,
    /// Percentage done of the first of them.
    percent: Option<u8>,
}

impl Snapshot {
    /// Tells how a group of songs is going; None if some aren't downloaded nor in the queue.
    pub fn progress<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> Option<Progress> {
        let (mut count, mut done, mut queued) = (0_u32, 0.0, 0_u32);
        for id in ids {
            count += 1;
            if self.queued.contains(id) {
                queued += 1;
                let is_first = self.queue.first().is_some_and(|first| first.song.id == id);
                done += self.part.filter(|_| is_first).unwrap_or(0.0);
            } else if self.library.get(id).is_some() {
                done += 1.0;
            }
        }
        if count == 0 {
            None
        } else if queued > 0 {
            Some(if done > 0.0 { Progress::Part(done / count as f32) } else { Progress::Waiting })
        } else {
            (done >= count as f32).then_some(Progress::Done)
        }
    }

    /// Tells whether a song is being compressed, and the percentage done if it has started.
    pub fn compression(&self, id: &str) -> Option<Option<u8>> {
        let position = self.compressions.iter().position(|other| other == id)?;
        Some(self.percent.filter(|_| position == 0))
    }
}

/// Why a download has stopped.
enum Stop {
    /// It was taken out of the queue, or the queue was paused.
    Cancelled,
    /// The server can't be reached: it waits for as long as needed.
    Unreachable(String),
    /// It was cut; it's tried some times.
    Cut(String),
    /// The server doesn't have the song.
    Refused(String),
    /// The file can't be written.
    Disk(String),
}

/// State behind the lock.
struct State {
    now: Snapshot,
    client: Option<Arc<Client>>,
    /// Downloads folder.
    folder: PathBuf,
    /// Changes when the user does something, so that nobody goes on waiting.
    nudges: u64,
    /// Files to delete.
    trash: Vec<Arc<Download>>,
    /// Whether the list of songs and the queue have changed since they were saved.
    unsaved: (bool, bool),
    /// Last problem, to tell it to the user.
    notice: Option<String>,
}

impl State {
    /// Changes the songs waiting to be downloaded.
    fn change_queue(&mut self, change: impl FnOnce(&mut Vec<Waiting>)) {
        let queue = Arc::make_mut(&mut self.now.queue);
        // A pause ends with its songs: it can only be seen and undone while there are some.
        self.now.paused &= !queue.is_empty();
        change(queue);
        self.now.queued = Arc::new(queue.iter().map(|waiting| waiting.song.id.clone()).collect());
        self.unsaved.1 = true;
    }

    /// Whether a song is the one to download now.
    fn is_downloading(&self, id: &str) -> bool {
        !self.now.paused && self.now.queue.first().is_some_and(|first| first.song.id == id)
    }

    /// Changes the songs downloaded.
    fn change_library<T>(&mut self, change: impl FnOnce(&mut Library) -> T) -> T {
        self.unsaved.0 = true;
        change(Arc::make_mut(&mut self.now.library))
    }

    /// Takes a song out of the ones to compress.
    fn end_compression(&mut self, id: &str) {
        self.now.percent = None;
        Arc::make_mut(&mut self.now.compressions).retain(|other| other != id);
        self.unsaved.1 = true;
    }
}

/// What every handle shares.
struct Inner {
    state: Mutex<State>,
    /// Told after every change.
    changed: Condvar,
    /// Folder of the lists.
    store: PathBuf,
    /// Held while the lists are written, so that an old one never replaces a new one.
    saving: Mutex<()>,
    /// Called when the interface has something new to show, from any thread.
    on_change: Box<dyn Fn() + Send + Sync>,
}

/// Handle of the downloads, shared by the whole app.
#[derive(Clone)]
pub struct Downloads {
    inner: Arc<Inner>,
}

impl Downloads {
    /// Reads the lists of the last session and goes on with what was left.
    ///
    /// * `store` - Folder of the lists.
    /// * `folder` - Downloads folder.
    pub fn new(store: PathBuf, folder: PathBuf, on_change: impl Fn() + Send + Sync + 'static) -> Self {
        let mut library: Library = read(&store.join(LIBRARY_FILE)).unwrap_or_default();
        library.count();
        // Files deleted by hand. With their whole folder missing, the disk may not be connected.
        let is_there = |download: &Download| {
            let has_folder = || files::root_of(&download.file, &download.path).is_some_and(Path::is_dir);
            download.file.is_file() || !has_folder()
        };
        let lost = library.retain(is_there);
        let saved: SavedQueue = read(&store.join(QUEUE_FILE)).unwrap_or_default();

        let mut state = State {
            now: Snapshot {
                library: Arc::new(library),
                queue: saved.downloads,
                paused: saved.paused,
                compressions: saved.compressions,
                ..Snapshot::default()
            },
            client: None,
            folder,
            nudges: 0,
            trash: Vec::new(),
            unsaved: (false, false),
            notice: None,
        };
        let library = Arc::clone(&state.now.library);
        state.change_queue(|queue| {
            queue.retain(|waiting| {
                let old = library.get(&waiting.song.id);
                old.is_none_or(|old| waiting.restore && old.compressed)
            });
        });
        state.unsaved = (!lost.is_empty(), false);

        let downloads = Self {
            inner: Arc::new(Inner {
                state: Mutex::new(state),
                changed: Condvar::new(),
                store,
                saving: Mutex::new(()),
                on_change: Box::new(on_change),
            }),
        };
        for (name, run) in [
            ("downloads", Self::download_all as fn(&Self)),
            ("compress", Self::compress_all),
            ("downloads-disk", Self::keep_disk),
        ] {
            let downloads = downloads.clone();
            let thread = thread::Builder::new().name(name.into());
            thread.spawn(move || run(&downloads)).expect("can't create a thread");
        }
        downloads
    }

    /// Locks the state.
    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap()
    }

    /// Tells everybody that something has changed.
    fn tell(&self, state: MutexGuard<State>) {
        drop(state);
        self.inner.changed.notify_all();
        (self.inner.on_change)();
    }

    // ---- For the interface and the player ----

    /// Copy of the state for the interface; it's cheap.
    pub fn snapshot(&self) -> Snapshot {
        self.state().now.clone()
    }

    /// Last problem, if it hasn't been told yet.
    pub fn take_notice(&self) -> Option<String> {
        self.state().notice.take()
    }

    /// File of a song, if it's downloaded and it's there.
    pub fn file(&self, id: &str) -> Option<PathBuf> {
        let file = self.state().now.library.get(id)?.file.clone();
        file.is_file().then_some(file)
    }

    /// Changes the server; None when the user signs out.
    pub fn set_client(&self, client: Option<Arc<Client>>) {
        let mut state = self.state();
        state.client = client;
        state.nudges += 1;
        self.tell(state);
    }

    /// Changes the folder of the next downloads.
    pub fn set_folder(&self, folder: PathBuf) {
        self.state().folder = folder;
    }

    /// Adds songs to the queue, unless they are downloaded or already in it.
    ///
    /// * `songs` - Songs with their place in the downloads folder, without extension.
    pub fn add(&self, songs: Vec<(Song, String)>) {
        let songs = songs.into_iter().map(|(song, path)| Waiting { song, path, restore: false });
        self.enqueue(songs.collect());
    }

    /// Downloads again the originals of some compressed songs. Meanwhile the compressed ones are
    /// still used.
    pub fn restore<'a>(&self, ids: impl IntoIterator<Item = &'a str>) {
        let library = Arc::clone(&self.state().now.library);
        let songs = ids.into_iter().filter_map(|id| library.get(id)).filter(|old| old.compressed);
        let songs = songs.map(|old| Waiting {
            song: old.song.clone(),
            path: old.path.clone(),
            restore: true,
        });
        self.enqueue(songs.collect());
    }

    /// Adds songs to the queue.
    fn enqueue(&self, songs: Vec<Waiting>) {
        let mut state = self.state();
        let library = Arc::clone(&state.now.library);
        state.change_queue(|queue| {
            let mut known: HashSet<String> = queue.iter().map(|w| w.song.id.clone()).collect();
            for mut waiting in songs {
                let id = &waiting.song.id;
                if (waiting.restore || library.get(id).is_none()) && known.insert(id.clone()) {
                    forget_context(&mut waiting.song);
                    queue.push(waiting);
                }
            }
        });
        state.nudges += 1;
        self.tell(state);
    }

    /// Takes songs out of the queue. What was received of them is thrown away.
    pub fn cancel(&self, ids: &HashSet<String>) {
        let mut state = self.state();
        state.change_queue(|queue| queue.retain(|waiting| !ids.contains(&waiting.song.id)));
        state.nudges += 1;
        self.tell(state);
    }

    /// Empties the queue.
    pub fn cancel_all(&self) {
        let mut state = self.state();
        state.change_queue(Vec::clear);
        state.nudges += 1;
        self.tell(state);
    }

    /// Pauses the queue or goes on with it. The current song will start again from zero.
    pub fn set_paused(&self, paused: bool) {
        let mut state = self.state();
        state.now.paused = paused;
        state.unsaved.1 = true;
        state.nudges += 1;
        self.tell(state);
    }

    /// Deletes songs from this computer, and cancels the ones that are waiting.
    pub fn delete(&self, ids: &HashSet<String>) {
        let mut state = self.state();
        state.change_queue(|queue| queue.retain(|waiting| !ids.contains(&waiting.song.id)));
        for id in ids {
            state.end_compression(id);
        }
        let removed = state.change_library(|library| library.retain(|d| !ids.contains(&d.song.id)));
        state.trash.extend(removed);
        state.nudges += 1;
        self.tell(state);
    }

    /// Compresses the songs that can be compressed.
    pub fn compress<'a>(&self, ids: impl IntoIterator<Item = &'a str>) {
        let mut state = self.state();
        let now = &mut state.now;
        let list = Arc::make_mut(&mut now.compressions);
        for id in ids {
            let is_useful = now.library.get(id).is_some_and(|download| download.can_compress());
            if is_useful && !list.iter().any(|other| other == id) {
                list.push(id.to_owned());
            }
        }
        state.unsaved.1 = true;
        self.tell(state);
    }

    /// Remembers that a playlist is downloaded.
    pub fn save_playlist(&self, playlist: Playlist, songs: Vec<String>) {
        let mut state = self.state();
        state.change_library(|library| {
            library.playlists.retain(|saved| saved.playlist.id != playlist.id);
            library.playlists.push(SavedPlaylist { playlist, songs });
        });
        self.tell(state);
    }

    /// Forgets that a playlist is downloaded; its songs are deleted apart.
    pub fn forget_playlist(&self, id: &str) {
        let mut state = self.state();
        state.change_library(|library| library.playlists.retain(|saved| saved.playlist.id != id));
        self.tell(state);
    }

    /// Changes a downloaded song, to update its stars or favourite.
    pub fn update_song(&self, id: &str, change: impl FnOnce(&mut Song)) {
        let mut state = self.state();
        let Some(old) = state.now.library.get(id) else {
            return;
        };
        let mut new = Download::clone(old);
        change(&mut new.song);
        forget_context(&mut new.song);
        if new != **old {
            state.change_library(|library| library.put(new));
            self.tell(state);
        }
    }

    // ---- Disk ----

    /// Deletes files and saves the lists whenever there is a reason, for ever.
    fn keep_disk(&self) {
        loop {
            let state = self.state();
            let is_idle = |state: &mut State| state.trash.is_empty() && state.unsaved == (false, false);
            drop(self.inner.changed.wait_while(state, is_idle).unwrap());
            self.save();
        }
    }

    /// Deletes the files that aren't wanted and saves what has changed.
    pub fn save(&self) {
        let _guard = self.inner.saving.lock().unwrap();
        let mut state = self.state();
        let trash = std::mem::take(&mut state.trash);
        let (library, queue) = std::mem::take(&mut state.unsaved);
        let now = state.now.clone();
        drop(state);
        for download in trash {
            files::delete(&download.file, &download.path);
        }
        if library {
            write(&self.inner.store.join(LIBRARY_FILE), &*now.library);
        }
        if queue {
            let saved = SavedQueue {
                paused: now.paused,
                downloads: now.queue,
                compressions: now.compressions,
            };
            write(&self.inner.store.join(QUEUE_FILE), &saved);
        }
    }

    /// Puts a finished file in its place and adds it to the list. Returns false if it isn't wanted
    /// any more.
    ///
    /// * `part` - File just written.
    /// * `extension` - Extension that it will have.
    /// * `is_wanted` - Asked at the last moment, when nobody else can change it.
    fn store(
        &self,
        part: &Path,
        extension: &str,
        mut new: Download,
        is_wanted: impl FnOnce(&State) -> bool,
        end: impl FnOnce(&mut State),
    ) -> Result<bool, String> {
        let mut state = self.state();
        if !is_wanted(&state) {
            return Ok(false);
        }
        let old = state.now.library.get(&new.song.id).cloned();
        let folder = files::root_of(part, &new.path).unwrap_or(&state.folder);
        let own = old.as_ref().map(|old| old.file.as_path());
        new.file = files::free_path(folder, &new.path, extension, own);
        fs::rename(part, &new.file).map_err(|error| error.to_string())?;
        if let Some(old) = old.filter(|old| old.file != new.file) {
            state.trash.push(old);
        }
        state.change_library(|library| library.put(new));
        end(&mut state);
        self.tell(state);
        Ok(true)
    }

    // ---- Downloads ----

    /// Downloads the songs of the queue one after another, for ever.
    fn download_all(&self) {
        let mut attempts = 0;
        let mut delay = RETRY_DELAY;
        loop {
            let state = self.state();
            let has_nothing = |state: &mut State| {
                state.now.paused || state.now.queue.is_empty() || state.client.is_none()
            };
            let mut state = self.inner.changed.wait_while(state, has_nothing).unwrap();
            let nudges = state.nudges;
            let waiting = state.now.queue[0].clone();
            let client = state.client.clone().expect("just checked");
            let folder = state.folder.clone();
            state.now.is_active = true;
            self.tell(state);

            let result = self.download(&waiting, &client, &folder);
            let mut state = self.state();
            (state.now.is_active, state.now.part) = (false, None);
            let id = &waiting.song.id;
            let song = &waiting.song.name;
            let mut must_wait = false;
            match result {
                Ok(()) | Err(Stop::Cancelled) => {}
                Err(Stop::Unreachable(error)) => {
                    eprintln!("Download of «{song}», waiting for the server: {error}");
                    must_wait = true;
                }
                Err(Stop::Cut(error)) if attempts + 1 < MAX_ATTEMPTS => {
                    eprintln!("Download of «{song}» cut: {error}");
                    attempts += 1;
                    must_wait = true;
                }
                Err(Stop::Cut(error) | Stop::Refused(error)) => {
                    eprintln!("Download of «{song}» failed: {error}");
                    state.change_queue(|queue| queue.retain(|waiting| waiting.song.id != *id));
                    state.notice = Some(format!("No se ha podido descargar «{song}»."));
                }
                Err(Stop::Disk(error)) => {
                    // The next ones would fail too: the user has to do something.
                    eprintln!("The downloads folder can't be used: {error}");
                    state.now.paused = true;
                    state.unsaved.1 = true;
                    state.notice = Some("No se puede guardar en la carpeta de descargas.".into());
                }
            }
            self.tell(state);
            if must_wait {
                let state = self.state();
                let is_waiting = |state: &mut State| state.nudges == nudges;
                drop(self.inner.changed.wait_timeout_while(state, delay, is_waiting).unwrap());
                delay = (delay * 2).min(MAX_RETRY_DELAY);
            } else {
                (attempts, delay) = (0, RETRY_DELAY);
            }
        }
    }

    /// Downloads a song and adds it to the list.
    fn download(&self, waiting: &Waiting, client: &Client, folder: &Path) -> Result<(), Stop> {
        let part = part_file(folder, &waiting.path, &waiting.song.id);
        let result = self.receive(waiting, client, &part);
        if result.is_err() {
            // It may not exist.
            _ = fs::remove_file(&part);
            files::delete_empty_folders(&part, &waiting.path);
        }
        result
    }

    /// Receives a song in a temporary file and puts it in its place.
    fn receive(&self, waiting: &Waiting, client: &Client, part: &Path) -> Result<(), Stop> {
        let song = &waiting.song;
        let disk = |error: std::io::Error| Stop::Disk(error.to_string());
        // What can't be decoded here would be useless without the server, that converts it.
        let is_playable = decode::is_supported(&song.container);
        let format = if is_playable { "raw" } else { "mp3&maxBitRate=320" };
        let extension = match song.container.to_lowercase() {
            container if is_playable && !container.is_empty() => container,
            _ => "mp3".into(),
        };
        let request = client.agent().get(client.stream_url(&song.id, Some(format)));
        let request = request.config().timeout_per_read(Some(READ_TIMEOUT)).build();
        let mut response = request.call().map_err(|error| Stop::Unreachable(error.to_string()))?;
        let header = |name: &str| response.headers().get(name)?.to_str().ok();
        let is_error = header("content-type").is_some_and(|kind| kind.contains("json") || kind.contains("xml"));
        let length: Option<u64> = header("content-length").and_then(|value| value.parse().ok());
        match response.status().as_u16() {
            200 if is_error => {
                return Err(error_of(&response.body_mut().read_to_string().unwrap_or_default()));
            }
            200 => {}
            404 => return Err(Stop::Refused("HTTP 404".into())),
            status => return Err(Stop::Cut(format!("HTTP {status}"))),
        }

        fs::create_dir_all(part.parent().expect("it's inside a folder")).map_err(disk)?;
        let mut file = File::create(part).map_err(disk)?;
        let mut body = response.into_body().into_reader();
        let mut buffer = vec![0; 64 * 1024];
        let (mut written, mut last_percent) = (0_u64, None);
        loop {
            let read = body.read(&mut buffer).map_err(|error| Stop::Cut(error.to_string()))?;
            let mut state = self.state();
            if !state.is_downloading(&song.id) {
                return Err(Stop::Cancelled);
            }
            let percent = length.map(|length| (written + read as u64) * 100 / length.max(1));
            if percent != last_percent {
                last_percent = percent;
                state.now.part = percent.map(|percent| percent.min(100) as f32 / 100.0);
                self.tell(state);
            } else {
                drop(state);
            }
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read]).map_err(disk)?;
            written += read as u64;
        }
        if written == 0 || length.is_some_and(|length| written < length) {
            return Err(Stop::Cut("the file isn't complete".into()));
        }
        file.sync_all().map_err(disk)?;
        drop(file);

        let new = Download {
            song: song.clone(),
            path: waiting.path.clone(),
            format: extension.to_uppercase(),
            size: written,
            ..Download::default()
        };
        let is_wanted = |state: &State| state.is_downloading(&song.id);
        let end = |state: &mut State| {
            state.change_queue(|queue| _ = queue.remove(0));
            (state.now.is_active, state.now.part) = (false, None);
        };
        match self.store(part, &extension, new, is_wanted, end) {
            Ok(true) => {
                // They are kept on the disk, to be seen without connection.
                for image_id in [&song.image_id, &song.album_id] {
                    _ = cover_file(client, image_id, COVER_SIZE);
                }
                Ok(())
            }
            Ok(false) => Err(Stop::Cancelled),
            Err(error) => Err(Stop::Disk(error)),
        }
    }

    // ---- Compression ----

    /// Compresses the songs that are waiting one after another, for ever.
    fn compress_all(&self) {
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        crate::system::glibc::work_in_background();
        loop {
            let state = self.state();
            let has_nothing = |state: &mut State| state.now.compressions.is_empty();
            let state = self.inner.changed.wait_while(state, has_nothing).unwrap();
            let id = state.now.compressions[0].clone();
            let old = state.now.library.get(&id).filter(|old| old.can_compress()).cloned();
            drop(state);

            let result = old.as_ref().map_or(Ok(()), |old| self.compress_one(old));
            let mut state = self.state();
            if let (Err(error), Some(old)) = (result, &old) {
                eprintln!("Compression of «{}» failed: {error}", old.song.name);
                state.notice = Some(format!("No se ha podido comprimir «{}».", old.song.name));
            }
            state.end_compression(&id);
            self.tell(state);
        }
    }

    /// Changes a song for its compressed version, unless it's cancelled.
    fn compress_one(&self, old: &Arc<Download>) -> Result<(), String> {
        let id = &old.song.id;
        let is_wanted = |state: &State| {
            let is_first = state.now.compressions.first() == Some(id);
            // It could have been deleted and downloaded again meanwhile.
            is_first && state.now.library.get(id).is_some_and(|now| now.file == old.file)
        };
        let folder = files::root_of(&old.file, &old.path).ok_or("wrong path")?;
        let part = part_file(folder, &old.path, id);
        let result = compress::compress(&old.file, &old.song, &part, |percent| {
            let mut state = self.state();
            let goes_on = is_wanted(&state);
            state.now.percent = goes_on.then_some(percent);
            self.tell(state);
            goes_on
        });
        let is_stored = result.and_then(|size| {
            let Some(size) = size else {
                return Ok(false);
            };
            let mut new = Download::clone(old);
            (new.format, new.size, new.compressed) = ("MP3".into(), size, true);
            self.store(&part, "mp3", new, is_wanted, |state| state.end_compression(id))
        });
        if !matches!(is_stored, Ok(true)) {
            // It may not exist.
            _ = fs::remove_file(&part);
            files::delete_empty_folders(&part, &old.path);
        }
        is_stored.map(|_| ())
    }
}

/// Reads one of the lists; None if it isn't there or can't be understood.
fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Writes one of the lists.
fn write(path: &Path, value: &impl Serialize) {
    let content = serde_json::to_vec(value).expect("plain data");
    if let Err(error) = write_private(path, &content) {
        eprintln!("Can't save {}: {error}", path.display());
    }
}

/// Temporary file of a song, next to its place.
fn part_file(folder: &Path, path: &str, id: &str) -> PathBuf {
    let place = folder.join(path);
    place.with_file_name(format!(".{}.part", files::valid_name(id)))
}

/// Removes from a song what only matters in the list where it was.
fn forget_context(song: &mut Song) {
    song.playlist_item_id = None;
    song.mix_genre = None;
    song.playlist_id = None;
}

/// Understands an error of the Subsonic API.
fn error_of(answer: &str) -> Stop {
    let data: serde_json::Value = serde_json::from_str(answer).unwrap_or_default();
    let error = &data["subsonic-response"]["error"];
    let message = format!("the server says: {}", error["message"].as_str().unwrap_or("unknown"));
    match error["code"].as_i64() {
        Some(70) => Stop::Refused(message),
        // Problems with the user, which aren't the song's fault.
        Some(40..=50) => Stop::Unreachable(message),
        _ => Stop::Cut(message),
    }
}

#[cfg(test)]
mod tests;
