//! Music player: the queue, the sound engine and everything that follows the song being played.
//!
//! It works on its own threads, so the music goes on with the window closed.

pub mod clip;
pub mod decode;
pub mod engine;
pub mod equalizer;
pub mod listens;
pub mod queue;
pub mod source;

use crate::api::{Client, library};
use crate::config;
use crate::downloads::Downloads;
use crate::model::Song;
use crate::rules::auto_dj::{DJ_HISTORY_SIZE, DJ_MIN_REMAINING, pick_dj_songs};
use crate::rules::special_albums::song_key;
use engine::{Engine, Event, Place, Track};
use equalizer::BANDS;
use listens::{Listen, Listens};
use queue::{Entry, Play, Queue, Repeat};
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread;
use std::time::{Duration, Instant};

/// How often the time dependent rules are checked.
const TICK: Duration = Duration::from_millis(250);

/// "Previous" goes back to the start of the song after this time.
const RESTART_AFTER_MS: u64 = 10_000;

/// A song counts as listened to after half of it, or after this time: the rule of Navidrome,
/// which is the same on Android.
const LISTENED_MS: u64 = 240_000;

/// Songs in a row that can fail before the music stops.
const MAX_FAILURES: u32 = 3;

/// When the sleep timer stops the music.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SleepTimer {
    At(Instant),
    EndOfSong,
    EndOfAlbum,
}

/// Everything about the player that the interface shows.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub entries: Arc<Vec<Entry>>,
    /// Position of the current song in `entries`.
    pub current: usize,
    pub song: Option<Song>,
    pub key: Option<u64>,
    pub playing: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub sleep: Option<SleepTimer>,
}

/// Something that has to be told to the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// A song couldn't be played.
    PlaybackError(String),
    /// A song of a weekly chart has started: period of the chart and id of the song.
    ChartSong(String, String),
}

/// State behind the lock.
struct State {
    queue: Queue,
    playing: bool,
    /// Entry that the engine has; None when it has to be loaded again.
    loaded: Option<u64>,
    /// Entry that was playing when the app closed, and its position.
    resume: Option<(u64, u64)>,
    /// Whether the engine has that entry ready, but it hasn't been heard yet.
    prepared: bool,
    /// Entry that was got ready, until it fails once: the server may be back since then.
    can_retry: Option<u64>,
    client: Option<Arc<Client>>,
    /// Songs that are played from this computer.
    downloads: Downloads,
    dj: bool,
    sleep: Option<SleepTimer>,
    /// Ids and song keys played in this session, oldest first.
    history: VecDeque<String>,
    dj_running: bool,
    /// Last song whose half already made the DJ add songs.
    half_done: Option<u64>,
    listened_ms: u64,
    /// Moment in which the song started, in Unix milliseconds.
    started: i64,
    scrobbled: bool,
    failures: u32,
    /// Album of the last song that started, for the sleep timer.
    last_album: String,
    entries: Arc<Vec<Entry>>,
    needs_save: bool,
    notices: Vec<Notice>,
}

/// Handle of the player, shared by the whole app.
#[derive(Clone)]
pub struct Player {
    inner: Arc<Inner>,
}

/// What every handle shares.
struct Inner {
    state: Mutex<State>,
    engine: Engine,
    /// Called after every change, from any thread.
    on_change: Box<dyn Fn() + Send + Sync>,
    /// Whether the server is told what is being listened to; off in the tests of the app.
    scrobbles: bool,
    listens: Listens,
}

impl Player {
    /// Creates the player with the queue of the last session, paused.
    pub fn new(
        settings: &config::Settings,
        downloads: Downloads,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let queue = config::load_queue();
        let device = settings.audio_device.clone();
        let resume = queue.current().map(|entry| (entry.key, queue.position));
        let inner = Arc::new_cyclic(|weak: &Weak<Inner>| {
            let events = weak.clone();
            let engine = Engine::new(crate::api::client::new_agent(), device, move |event| {
                if let Some(inner) = events.upgrade() {
                    Player { inner }.on_event(event);
                }
            });
            Inner {
                state: Mutex::new(State {
                    entries: Arc::new(queue.entries().to_vec()),
                    queue,
                    playing: false,
                    loaded: None,
                    resume,
                    prepared: false,
                    can_retry: None,
                    client: None,
                    downloads,
                    dj: settings.dj,
                    sleep: None,
                    history: VecDeque::new(),
                    dj_running: false,
                    half_done: None,
                    listened_ms: 0,
                    started: 0,
                    scrobbled: false,
                    failures: 0,
                    last_album: String::new(),
                    needs_save: false,
                    notices: Vec::new(),
                }),
                engine,
                on_change: Box::new(on_change),
                scrobbles: std::env::var_os("FLMUSIC_NO_SCROBBLE").is_none(),
                listens: Listens::open(config::config_dir().join("listens.json")),
            }
        });
        let player = Self { inner };
        player.set_volume(settings.volume, settings.muted);
        player.set_equalizer(settings.gains());
        let ticking = Arc::downgrade(&player.inner);
        thread::Builder::new()
            .name("player-clock".into())
            .spawn(move || {
                while let Some(inner) = ticking.upgrade() {
                    Self { inner }.tick();
                    thread::sleep(TICK);
                }
            })
            .expect("can't create a thread");
        player
    }

    /// Locks the state.
    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap()
    }

    /// Sends the queue to the engine and tells everybody that something has changed.
    ///
    /// * `restart` - Whether the current song has to start again from the beginning.
    fn apply(&self, mut state: MutexGuard<State>, restart: bool) {
        let engine = &self.inner.engine;
        let current = state.queue.current().cloned();
        match &current {
            Some(entry) => {
                let changed = state.loaded != Some(entry.key);
                if state.prepared && (changed || restart || state.playing) {
                    state.prepared = false;
                    if !changed && !restart {
                        self.song_started(&mut state, entry);
                    }
                }
                if (changed || restart) && state.playing {
                    if let Some(track) = state.track(entry) {
                        let resume = state.resume.take().filter(|_| !restart);
                        let start = resume.filter(|(key, _)| *key == entry.key);
                        engine.load(track, start.map_or(0, |(_, position)| position));
                        state.loaded = Some(entry.key);
                        self.song_started(&mut state, entry);
                    }
                } else if changed || restart {
                    // It isn't downloaded until it's going to be heard.
                    engine.stop();
                    state.loaded = None;
                }
                let next = state.next_track();
                engine.set_next(next.filter(|_| state.loaded.is_some()));
            }
            None => {
                state.playing = false;
                state.loaded = None;
                engine.stop();
            }
        }
        engine.set_playing(state.playing);
        state.changed();
        drop(state);
        (self.inner.on_change)();
    }

    /// Notes that a song starts: history of the DJ, charts and "now playing" of the server.
    fn song_started(&self, state: &mut State, entry: &Entry) {
        state.remember(&entry.song);
        state.last_album.clone_from(&entry.song.album_id);
        state.listened_ms = 0;
        state.scrobbled = false;
        state.started = chrono::Utc::now().timestamp_millis();
        if let Some(period) = entry.song.chart.clone() {
            state.notices.push(Notice::ChartSong(period, entry.song.id.clone()));
        }
        let Some(client) = state.client.clone().filter(|_| self.inner.scrobbles) else {
            return;
        };
        self.inner.listens.send_later(&client);
        let id = entry.song.id.clone();
        thread::spawn(move || {
            if let Err(error) = library::now_playing(&client, &id) {
                eprintln!("Now playing: {error}");
            }
        });
    }

    /// Tells the server that the song that is playing has been listened to.
    fn song_listened(&self, state: &State, song: &Song) {
        if let Some(client) = state.client.as_ref().filter(|_| self.inner.scrobbles) {
            let listen = Listen {
                user_id: client.session().user_id,
                song_id: song.id.clone(),
                started: state.started,
                playlist: song.playlist_id.clone(),
            };
            self.inner.listens.add(listen, client);
        }
    }

    /// Reacts to what the engine says.
    fn on_event(&self, event: Event) {
        let mut state = self.state();
        match event {
            Event::Advanced(key) => {
                state.failures = 0;
                if !state.queue.select(key) {
                    // The song was removed at the last moment.
                    self.apply(state, false);
                    return;
                }
                state.loaded = Some(key);
                if state.stops_at_this_change() {
                    state.playing = false;
                    state.sleep = None;
                    state.loaded = None;
                }
                if let Some(entry) = state.queue.current().cloned()
                    && state.playing
                {
                    self.song_started(&mut state, &entry);
                }
                self.apply(state, false);
                self.refill();
            }
            Event::Ended(key) => {
                if state.loaded != Some(key) {
                    return;
                }
                state.loaded = None;
                // The DJ may have added songs since the engine was told what came next.
                let goes_on = state.queue.skip_next() && !state.stops_at_this_change();
                if !goes_on {
                    state.playing = false;
                    state.sleep = state.sleep.filter(|timer| matches!(timer, SleepTimer::At(_)));
                }
                self.apply(state, false);
            }
            Event::Failed(key, error) => {
                eprintln!("Playback: {error}");
                if state.queue.current().is_none_or(|entry| entry.key != key) {
                    // It was the next one: it will be tried again when its turn comes.
                    return;
                }
                if state.can_retry.take() == Some(key) {
                    state.resume = Some((key, self.inner.engine.position()));
                    state.loaded = None;
                    self.apply(state, false);
                    return;
                }
                state.failures += 1;
                state.loaded = None;
                state.notices.push(Notice::PlaybackError(error));
                if state.failures >= MAX_FAILURES || !state.queue.skip_next() {
                    state.playing = false;
                    state.failures = 0;
                }
                self.apply(state, false);
            }
        }
    }

    /// Checks what depends on time: listening count, sleep timer, DJ and saving the queue.
    fn tick(&self) {
        let mut state = self.state();
        if state.needs_save {
            state.needs_save = false;
            let queue = self.queue_to_save(&state);
            drop(state);
            config::save_queue(&queue);
            state = self.state();
        }
        if !state.playing {
            return;
        }
        if let Some(SleepTimer::At(at)) = state.sleep
            && Instant::now() >= at
        {
            state.sleep = None;
            state.playing = false;
            self.apply(state, false);
            return;
        }
        let Some(entry) = state.queue.current().cloned() else {
            return;
        };
        let duration = entry.song.duration;
        if !self.inner.engine.is_waiting() {
            state.listened_ms += TICK.as_millis() as u64;
        }
        let enough = (duration / 2).min(LISTENED_MS);
        if !state.scrobbled && duration > 0 && state.listened_ms >= enough {
            state.scrobbled = true;
            self.song_listened(&state, &entry.song);
        }
        let past_half = duration > 0 && self.inner.engine.position() >= duration / 2;
        let is_last = state.queue.upcoming().next().is_none();
        if is_last && past_half && state.half_done != Some(entry.key) {
            state.half_done = Some(entry.key);
            drop(state);
            self.refill();
        }
    }

    /// Adds songs if few are left and somebody (the DJ or a Mix) has to keep going.
    fn refill(&self) {
        let mut state = self.state();
        let Some(client) = state.client.clone() else {
            return;
        };
        let Some(seed) = state.queue.last().cloned() else {
            return;
        };
        let mix_genre = seed.song.mix_genre.clone();
        if state.dj_running
            || state.queue.repeat != Repeat::None
            || state.queue.upcoming().count() >= DJ_MIN_REMAINING
            || (mix_genre.is_none() && !state.dj)
        {
            return;
        }
        state.dj_running = true;
        let mut exclude: HashSet<String> = state.history.iter().cloned().collect();
        for entry in state.queue.entries() {
            exclude.insert(entry.song.id.clone());
            exclude.extend(song_key(&entry.song));
        }
        drop(state);

        let player = self.clone();
        thread::spawn(move || {
            let source = library::ServerSongs(&client);
            let mut songs = pick_dj_songs(&seed.song, mix_genre.as_deref(), exclude, &source);
            for song in &mut songs {
                song.mix_genre.clone_from(&mix_genre);
            }
            let mut state = player.state();
            state.dj_running = false;
            // The user may have started something else while the server was answering.
            let is_same = state.queue.last().is_some_and(|last| last.key == seed.key);
            if is_same && !songs.is_empty() {
                state.queue.add(songs, false);
                player.apply(state, false);
            }
        });
    }

    /// Copy of the state for the interface; cheap when nothing has changed.
    pub fn snapshot(&self) -> Snapshot {
        let state = self.state();
        let current = state.queue.current();
        Snapshot {
            entries: Arc::clone(&state.entries),
            current: state.queue.current_index(),
            song: current.map(|entry| entry.song.clone()),
            key: current.map(|entry| entry.key),
            playing: state.playing,
            shuffle: state.queue.is_shuffled(),
            repeat: state.queue.repeat,
            sleep: state.sleep,
        }
    }

    /// Notices waiting to be shown.
    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut self.state().notices)
    }

    /// Changes the server; None when the user signs out.
    ///
    /// The song of the last session gets ready, so that it sounds at once when it's asked for.
    pub fn set_client(&self, client: Option<Arc<Client>>) {
        let mut state = self.state();
        state.client = client;
        if let Some(client) = state.client.as_ref().filter(|_| self.inner.scrobbles) {
            self.inner.listens.send_later(client);
        }
        if state.client.is_none() || state.loaded.is_some() || state.playing {
            return;
        }
        if let Some((key, position)) = state.resume
            && let Some(entry) = state.queue.current().filter(|entry| entry.key == key)
            && let Some(track) = state.track(entry)
        {
            self.inner.engine.load(track, position);
            (state.resume, state.loaded, state.prepared) = (None, Some(key), true);
            state.can_retry = Some(key);
        }
    }

    /// Server in use, if the user is signed in.
    pub fn client(&self) -> Option<Arc<Client>> {
        self.state().client.clone()
    }

    /// Position of the current song in milliseconds.
    pub fn position(&self) -> u64 {
        self.position_in(&self.state())
    }

    /// Position of the current song, which may be waiting since the last session.
    fn position_in(&self, state: &State) -> u64 {
        if state.loaded.is_some() {
            return self.inner.engine.position();
        }
        let current = state.queue.current().map(|entry| entry.key);
        state.resume.filter(|(key, _)| Some(*key) == current).map_or(0, |(_, position)| position)
    }

    /// Frames per second of the sound card.
    pub fn rate(&self) -> u32 {
        self.inner.engine.rate()
    }

    /// Copies the two channels around the moment that will be heard after a time, for the
    /// visualizer.
    pub fn copy_sound(&self, output: &mut [[f32; 2]], ahead: Duration) {
        self.inner.engine.copy_sound(output, ahead);
    }

    /// Plays songs now or adds them to the queue.
    ///
    /// * `start_id` - Song to start from; only when they play now.
    pub fn play_songs(&self, songs: Vec<Song>, start_id: Option<&str>, play: Play) {
        if songs.is_empty() {
            return;
        }
        let mut state = self.state();
        if play == Play::Now || state.queue.entries().is_empty() {
            state.queue.replace(songs, start_id);
            state.playing = true;
            state.half_done = None;
        } else {
            state.queue.add(songs, play == Play::Next);
        }
        self.apply(state, false);
    }

    /// Plays an entry of the queue.
    pub fn play_entry(&self, key: u64) {
        let mut state = self.state();
        if state.queue.select(key) {
            state.playing = true;
            self.apply(state, true);
            self.refill();
        }
    }

    /// Continues or pauses the music.
    pub fn set_playing(&self, playing: bool) {
        let mut state = self.state();
        state.playing = playing && state.queue.current().is_some();
        self.apply(state, false);
    }

    /// Continues the music if it's paused and pauses it if it isn't.
    pub fn toggle_playing(&self) {
        let playing = self.state().playing;
        self.set_playing(!playing);
    }

    /// Goes to the next song.
    pub fn next(&self) {
        let mut state = self.state();
        let is_repeated = state.queue.repeat == Repeat::One;
        if !state.queue.skip_next() && !is_repeated {
            state.playing = false;
        }
        self.apply(state, true);
        self.refill();
    }

    /// Goes back to the start of the song, or to the previous one if it has just started.
    pub fn previous(&self) {
        if self.position() > RESTART_AFTER_MS {
            self.seek(0);
            return;
        }
        let mut state = self.state();
        state.queue.skip_previous();
        self.apply(state, true);
        self.refill();
    }

    /// Jumps to a position of the current song, in milliseconds.
    pub fn seek(&self, position: u64) {
        let mut state = self.state();
        let Some(entry) = state.queue.current().cloned() else {
            return;
        };
        if state.loaded == Some(entry.key) {
            self.inner.engine.seek(position);
        } else if let Some(track) = state.track(&entry) {
            self.inner.engine.load(track, position);
            state.loaded = Some(entry.key);
            self.song_started(&mut state, &entry);
        }
        drop(state);
        (self.inner.on_change)();
    }

    /// Turns the random order on or off.
    pub fn toggle_shuffle(&self) {
        let mut state = self.state();
        let shuffle = !state.queue.is_shuffled();
        state.queue.set_shuffle(shuffle);
        self.apply(state, false);
    }

    /// Changes the repeat mode: none, this song, all.
    pub fn toggle_repeat(&self) {
        let mut state = self.state();
        state.queue.repeat = state.queue.repeat.toggled();
        self.apply(state, false);
    }

    /// Removes an entry of the queue.
    pub fn remove(&self, key: u64) {
        let mut state = self.state();
        state.queue.remove(key);
        self.apply(state, false);
    }

    /// Moves an entry of the queue before the one in position `to`.
    pub fn move_entry(&self, key: u64, to: usize) {
        let mut state = self.state();
        state.queue.move_to(key, to);
        self.apply(state, false);
    }

    /// Empties the queue and stops the music.
    pub fn clear(&self) {
        let mut state = self.state();
        state.queue.clear();
        state.sleep = None;
        self.apply(state, false);
    }

    /// Changes the volume (0 to 100) without losing it while muted.
    pub fn set_volume(&self, volume: u32, muted: bool) {
        self.inner.engine.set_volume(if muted { 0 } else { volume });
    }

    /// Changes the bands of the equalizer, in dB.
    pub fn set_equalizer(&self, gains: [i8; BANDS]) {
        self.inner.engine.set_equalizer(gains);
    }

    /// Uses another sound card; None for the system's one.
    pub fn set_device(&self, device: Option<String>) {
        self.inner.engine.set_device(device);
    }

    /// Turns the DJ on or off; when it starts it adds songs if few are left.
    pub fn set_dj(&self, on: bool) {
        self.state().dj = on;
        if on {
            self.refill();
        }
    }

    /// Sets or removes the sleep timer.
    pub fn set_sleep(&self, timer: Option<SleepTimer>) {
        let mut state = self.state();
        state.sleep = timer;
        state.changed();
    }

    /// Changes the songs of the queue with an id, to update their stars or favourite.
    pub fn update_songs(&self, id: &str, change: impl Fn(&mut Song)) {
        let mut state = self.state();
        state.queue.update_songs(id, change);
        state.changed();
    }

    /// Copies the queue with the position of its current song.
    fn queue_to_save(&self, state: &State) -> Queue {
        let mut queue = state.queue.clone();
        queue.position = self.position_in(state);
        queue
    }

    /// Saves the queue now, because the app is closing.
    pub fn save(&self) {
        let queue = self.queue_to_save(&self.state());
        config::save_queue(&queue);
    }
}

impl State {
    /// Refreshes the copy that the interface reads.
    fn changed(&mut self) {
        if self.entries.as_slice() != self.queue.entries() {
            self.entries = Arc::new(self.queue.entries().to_vec());
        }
        self.needs_save = true;
    }

    /// Place of the sound of an entry: its file if it's downloaded, or its address.
    fn track(&self, entry: &Entry) -> Option<Track> {
        let song = &entry.song;
        if let Some(path) = self.downloads.file(&song.id) {
            let extension = path.extension().unwrap_or_default().to_string_lossy().into_owned();
            return Some(Track { key: entry.key, place: Place::File(path), extension });
        }
        let client = self.client.as_ref()?;
        let supported = decode::is_supported(&song.container);
        let format = (!supported).then_some("mp3&maxBitRate=320");
        Some(Track {
            key: entry.key,
            place: Place::Url(client.stream_url(&song.id, format)),
            extension: if supported { song.container.clone() } else { "mp3".into() },
        })
    }

    /// Song that the engine has to prepare. None if the music has to stop before it.
    fn next_track(&self) -> Option<Track> {
        if self.sleep == Some(SleepTimer::EndOfSong) {
            return None;
        }
        self.track(self.queue.next()?)
    }

    /// Tells whether the sleep timer ends now that the song has changed.
    fn stops_at_this_change(&self) -> bool {
        match self.sleep {
            Some(SleepTimer::EndOfSong) => true,
            Some(SleepTimer::EndOfAlbum) => {
                let entry = self.queue.current();
                entry.is_none_or(|entry| entry.song.album_id != self.last_album)
            }
            _ => false,
        }
    }

    /// Remembers a played song, forgetting the oldest ones past the limit.
    fn remember(&mut self, song: &Song) {
        for key in [Some(song.id.clone()), song_key(song)].into_iter().flatten() {
            self.history.retain(|old| *old != key);
            self.history.push_back(key);
        }
        while self.history.len() > DJ_HISTORY_SIZE {
            self.history.pop_front();
        }
    }
}
