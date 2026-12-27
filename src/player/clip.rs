//! Some seconds of a song for the game of the charts, apart from the queue: nobody is told that it
//! has been listened to.

use super::Player;
use super::engine::{Engine, Track};
use super::queue::Entry;
use crate::config::Settings;
use crate::model::Song;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

/// Length of a clip in milliseconds.
pub const CLIP_MS: u64 = 16_000;

/// How often the end is looked for.
const TICK: Duration = Duration::from_millis(50);

/// What the clip and its clock share.
struct Shared {
    engine: Engine,
    playing: AtomicBool,
    /// The song couldn't be played.
    failed: Arc<AtomicBool>,
    /// The song goes on after the clip.
    whole: AtomicBool,
}

/// A clip of a song, which sounds until it's dropped or it ends.
pub struct Clip {
    shared: Arc<Shared>,
    track: Track,
    /// Position of the song where it starts.
    start: u64,
}

impl Clip {
    /// Starts to play the clip of a song. None if the song can't be reached.
    ///
    /// It starts at a third of the song, because many ones take long to be recognised.
    pub fn play(player: &Player, settings: &Settings, song: &Song) -> Option<Self> {
        let track = player.track(song)?;
        let failed = Arc::new(AtomicBool::new(false));
        let has_failed = Arc::clone(&failed);
        let device = settings.audio_device.clone();
        let engine = Engine::new(crate::api::client::new_agent(), device, move |event| {
            if matches!(event, super::engine::Event::Failed(..)) {
                has_failed.store(true, Ordering::Relaxed);
            }
        });
        engine.set_volume(if settings.muted { 0 } else { settings.volume });
        let shared = Arc::new(Shared {
            engine,
            playing: AtomicBool::new(false),
            failed,
            whole: AtomicBool::new(false),
        });
        let start = (song.duration / 3).min(song.duration.saturating_sub(CLIP_MS));
        let clip = Self { shared, track, start };
        clip.restart();
        // It has to end on time even if the window doesn't draw.
        let clock = Arc::downgrade(&clip.shared);
        thread::spawn(move || {
            while let Some(shared) = clock.upgrade() {
                let is_whole = shared.whole.load(Ordering::Relaxed);
                if !is_whole && shared.engine.position() >= start + CLIP_MS {
                    shared.set_playing(false);
                }
                drop(shared);
                thread::sleep(TICK);
            }
        });
        Some(clip)
    }

    /// Plays it from its start.
    fn restart(&self) {
        self.shared.failed.store(false, Ordering::Relaxed);
        self.shared.engine.load(self.track.clone(), self.start);
        self.shared.set_playing(true);
    }

    /// Pauses it or goes on; once it has ended, it starts again.
    pub fn toggle(&self) {
        if self.is_playing() {
            self.shared.set_playing(false);
        } else if self.elapsed() >= CLIP_MS || self.has_failed() {
            self.restart();
        } else {
            self.shared.set_playing(true);
        }
    }

    /// Lets the song sound until its end, from where the clip is.
    pub fn play_on(&self) {
        self.shared.whole.store(true, Ordering::Relaxed);
        self.shared.set_playing(true);
    }

    /// Whether it's sounding.
    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Relaxed) && !self.has_failed()
    }

    /// Whether the song couldn't be played.
    pub fn has_failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }

    /// Milliseconds already heard.
    pub fn elapsed(&self) -> u64 {
        self.shared.engine.position().saturating_sub(self.start).min(CLIP_MS)
    }
}

impl Shared {
    /// Continues or pauses the sound.
    fn set_playing(&self, playing: bool) {
        if self.playing.swap(playing, Ordering::Relaxed) != playing {
            self.engine.set_playing(playing);
        }
    }
}

impl Player {
    /// Place of the sound of a song that isn't in the queue.
    fn track(&self, song: &Song) -> Option<Track> {
        self.state().track(&Entry { key: 0, song: song.clone() })
    }
}
