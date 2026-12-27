//! Media keys and the player shown by the desktop (MPRIS on Linux).

use super::commands::{Command, Commands};
use crate::player::Player;
use crate::ui::images;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::Duration;

/// Size of the cover shown by the desktop.
const COVER_SIZE: u32 = 300;

/// Handle of the window for the media keys of Windows; other systems don't need it.
pub fn window_handle(context: &eframe::CreationContext) -> Option<isize> {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(RawWindowHandle::Win32(handle)) = context.window_handle().map(|h| h.as_raw()) {
            return Some(handle.hwnd.get());
        }
    }
    _ = context;
    None
}

/// Waits until the player changes; false when the app closes.
fn wait_change(changes: &Receiver<()>) -> bool {
    if changes.recv().is_err() {
        return false;
    }
    // Several changes together need only one update.
    thread::sleep(Duration::from_millis(50));
    while changes.try_recv().is_ok() {}
    true
}

/// Address of a cover for the desktop.
///
/// It's the one of a file because the one of the server carries the user's token.
fn cover_url(player: &Player, image_id: &str) -> Option<String> {
    let path = images::cover_file(&*player.client()?, image_id, COVER_SIZE)?;
    Some(format!("file://{}", path.display()))
}

/// The desktop asks through D-Bus, so that nothing runs until it does.
#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use crate::player::Snapshot;
    use std::collections::HashMap;
    use zbus::blocking::connection::Builder;
    use zbus::blocking::object_server::InterfaceRef;
    use zbus::interface;
    use zbus::zvariant::{ObjectPath, Value};

    /// Where every player is.
    const PATH: &str = "/org/mpris/MediaPlayer2";

    /// The app, for the desktop.
    struct Program {
        commands: Commands,
    }

    /// Names given by the MPRIS specification.
    #[interface(name = "org.mpris.MediaPlayer2")]
    impl Program {
        /// Shows the window.
        fn raise(&self) {
            self.commands.send(Command::Raise);
        }

        /// Closes the app.
        fn quit(&self) {
            self.commands.send(Command::Quit);
        }

        /// Whether `quit` works.
        #[zbus(property)]
        fn can_quit(&self) -> bool {
            true
        }

        /// Whether `raise` works.
        #[zbus(property)]
        fn can_raise(&self) -> bool {
            true
        }

        /// Whether the queue is offered too.
        #[zbus(property)]
        fn has_track_list(&self) -> bool {
            false
        }

        /// Name for the user.
        #[zbus(property)]
        fn identity(&self) -> &str {
            "FL.music"
        }

        /// File of the menu of the desktop, for the icon.
        #[zbus(property)]
        fn desktop_entry(&self) -> &str {
            "fl-music"
        }

        /// Addresses that can be opened: none.
        #[zbus(property)]
        fn supported_uri_schemes(&self) -> Vec<String> {
            Vec::new()
        }

        /// Files that can be opened: none.
        #[zbus(property)]
        fn supported_mime_types(&self) -> Vec<String> {
            Vec::new()
        }
    }

    /// The player, for the desktop.
    struct Controls {
        player: Player,
        /// Address of the cover of the current song.
        cover: Option<String>,
    }

    /// Identifies an entry of the queue.
    fn track_id(now: &Snapshot) -> ObjectPath<'static> {
        let path = match now.key {
            Some(key) => format!("/org/flmusic/track/{key}"),
            None => "/org/mpris/MediaPlayer2/TrackList/NoTrack".to_owned(),
        };
        ObjectPath::try_from(path).expect("valid path")
    }

    /// Names given by the MPRIS specification. The times are microseconds.
    #[interface(name = "org.mpris.MediaPlayer2.Player")]
    impl Controls {
        /// Goes to the next song.
        fn next(&self) {
            self.player.next();
        }

        /// Goes to the previous song.
        fn previous(&self) {
            self.player.previous();
        }

        /// Stops the music.
        fn pause(&self) {
            self.player.set_playing(false);
        }

        /// Stops the music, or goes on with it.
        fn play_pause(&self) {
            self.player.toggle_playing();
        }

        /// Stops the music.
        fn stop(&self) {
            self.player.set_playing(false);
        }

        /// Goes on with the music.
        fn play(&self) {
            self.player.set_playing(true);
        }

        /// Jumps forward, or back if it's negative.
        fn seek(&self, offset: i64) {
            let position = self.player.position().saturating_add_signed(offset / 1000);
            self.player.seek(position);
        }

        /// Jumps to a point of a song, if it's still the current one.
        fn set_position(&self, track: ObjectPath<'_>, position: i64) {
            let now = self.player.snapshot();
            let length = now.song.as_ref().map_or(0, |song| song.duration);
            if let Ok(position) = u64::try_from(position / 1000)
                && position <= length
                && track == track_id(&now)
            {
                self.player.seek(position);
            }
        }

        /// Opens an address; the app has none to open.
        fn open_uri(&self, _uri: String) {}

        /// Whether there is music.
        #[zbus(property)]
        fn playback_status(&self) -> &str {
            let now = self.player.snapshot();
            match (now.song.is_some(), now.playing) {
                (false, _) => "Stopped",
                (true, true) => "Playing",
                (true, false) => "Paused",
            }
        }

        /// What is playing.
        #[zbus(property)]
        fn metadata(&self) -> HashMap<&str, Value<'_>> {
            let now = self.player.snapshot();
            let mut data = HashMap::from([("mpris:trackid", Value::from(track_id(&now)))]);
            if let Some(song) = now.song {
                data.insert("mpris:length", Value::from(song.duration as i64 * 1000));
                data.insert("xesam:title", Value::from(song.name));
                data.insert("xesam:album", Value::from(song.album));
                data.insert("xesam:artist", Value::from(vec![song.artist]));
                if let Some(cover) = &self.cover {
                    data.insert("mpris:artUrl", Value::from(cover.as_str()));
                }
            }
            data
        }

        /// Point of the song that is being heard.
        #[zbus(property(emits_changed_signal = "false"))]
        fn position(&self) -> i64 {
            self.player.position() as i64 * 1000
        }

        /// Speed of the music, which can't be changed.
        #[zbus(property)]
        fn rate(&self) -> f64 {
            1.0
        }

        /// Slowest speed.
        #[zbus(property)]
        fn minimum_rate(&self) -> f64 {
            1.0
        }

        /// Fastest speed.
        #[zbus(property)]
        fn maximum_rate(&self) -> f64 {
            1.0
        }

        /// Volume for the desktop, which can't change the one of the app.
        #[zbus(property)]
        fn volume(&self) -> f64 {
            1.0
        }

        /// Whether `next` works.
        #[zbus(property)]
        fn can_go_next(&self) -> bool {
            true
        }

        /// Whether `previous` works.
        #[zbus(property)]
        fn can_go_previous(&self) -> bool {
            true
        }

        /// Whether `play` works.
        #[zbus(property)]
        fn can_play(&self) -> bool {
            true
        }

        /// Whether `pause` works.
        #[zbus(property)]
        fn can_pause(&self) -> bool {
            true
        }

        /// Whether `seek` works.
        #[zbus(property)]
        fn can_seek(&self) -> bool {
            true
        }

        /// Whether the desktop can control the player.
        #[zbus(property)]
        fn can_control(&self) -> bool {
            true
        }
    }

    /// Attends the media keys and tells the desktop what is playing, in the background.
    ///
    /// * `changes` - Receives something every time that the player changes.
    pub fn start(player: Player, changes: Receiver<()>, commands: Commands, _window: Option<isize>) {
        thread::spawn(move || {
            if let Err(error) = serve(&player, &changes, commands) {
                eprintln!("There won't be media keys: {error}");
            }
        });
    }

    /// Offers the player to the desktop until the app closes.
    fn serve(player: &Player, changes: &Receiver<()>, commands: Commands) -> zbus::Result<()> {
        let controls = Controls { player: player.clone(), cover: None };
        let connection = Builder::session()?
            .serve_at(PATH, Program { commands })?
            .serve_at(PATH, controls)?
            .name("org.mpris.MediaPlayer2.flmusic")?
            .build()?;
        let controls: InterfaceRef<Controls> = connection.object_server().interface(PATH)?;
        let mut shown = None;
        while wait_change(changes) {
            let now = player.snapshot();
            let is_new = shown != now.key;
            if is_new {
                shown = now.key;
                let cover = now.song.and_then(|song| cover_url(player, &song.image_id));
                controls.get_mut().cover = cover;
            }
            let (interface, emitter) = (controls.get(), controls.signal_emitter());
            if is_new {
                zbus::block_on(interface.metadata_changed(emitter))?;
            }
            zbus::block_on(interface.playback_status_changed(emitter))?;
        }
        Ok(())
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::*;
    use souvlaki::{
        MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition,
        PlatformConfig, SeekDirection,
    };

    /// Jump of the "forward" and "back" keys that don't say how much.
    const SEEK_STEP: Duration = Duration::from_secs(10);

/// Attends the media keys and tells the desktop what is playing, in the background.
///
/// * `changes` - Receives something every time that the player changes.
/// * `window` - Handle of the window; only Windows needs it.
pub fn start(player: Player, changes: Receiver<()>, commands: Commands, window: Option<isize>) {
    thread::spawn(move || {
        let config = PlatformConfig {
            display_name: "FL.music",
            dbus_name: "flmusic",
            hwnd: window.map(|handle| handle as *mut std::ffi::c_void),
        };
        let mut controls = match MediaControls::new(config) {
            Ok(controls) => controls,
            Err(error) => return eprintln!("There won't be media keys: {error:?}"),
        };
        let target = player.clone();
        if let Err(error) = controls.attach(move |event| attend(&target, &commands, event)) {
            return eprintln!("There won't be media keys: {error:?}");
        }
        let mut shown = None;
            while wait_change(&changes) {
            update(&player, &mut controls, &mut shown);
        }
    });
}

/// Does what a media key asks for.
fn attend(player: &Player, commands: &Commands, event: MediaControlEvent) {
    let jump = |direction: SeekDirection, by: Duration| {
        let (position, by) = (player.position(), by.as_millis() as u64);
        player.seek(match direction {
            SeekDirection::Forward => position + by,
            SeekDirection::Backward => position.saturating_sub(by),
        });
    };
    match event {
        MediaControlEvent::Play => player.set_playing(true),
        MediaControlEvent::Pause | MediaControlEvent::Stop => player.set_playing(false),
        MediaControlEvent::Toggle => player.toggle_playing(),
        MediaControlEvent::Next => player.next(),
        MediaControlEvent::Previous => player.previous(),
        MediaControlEvent::Seek(direction) => jump(direction, SEEK_STEP),
        MediaControlEvent::SeekBy(direction, by) => jump(direction, by),
        MediaControlEvent::SetPosition(position) => player.seek(position.0.as_millis() as u64),
        MediaControlEvent::Raise => commands.send(Command::Raise),
        MediaControlEvent::Quit => commands.send(Command::Quit),
        _ => {}
    }
}

/// Tells the desktop what is playing.
///
/// * `shown` - Entry of the queue that the desktop already knows.
fn update(player: &Player, controls: &mut MediaControls, shown: &mut Option<u64>) {
    let now = player.snapshot();
    if *shown != now.key {
        *shown = now.key;
        let song = now.song.clone().unwrap_or_default();
            let cover = cover_url(player, &song.image_id);
        let result = controls.set_metadata(MediaMetadata {
            title: Some(&song.name),
            album: Some(&song.album),
            artist: Some(&song.artist),
            cover_url: cover.as_deref(),
            duration: Some(Duration::from_millis(song.duration)),
        });
        if let Err(error) = result {
            eprintln!("The desktop can't show the song: {error:?}");
        }
    }
    let progress = Some(MediaPosition(Duration::from_millis(player.position())));
    let result = controls.set_playback(match (now.song.is_some(), now.playing) {
        (false, _) => MediaPlayback::Stopped,
        (true, true) => MediaPlayback::Playing { progress },
        (true, false) => MediaPlayback::Paused { progress },
    });
    if let Err(error) = result {
        eprintln!("The desktop can't show the player: {error:?}");
    }
}
}

pub use platform::start;
