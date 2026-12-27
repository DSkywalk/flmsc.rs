//! State of the interface: where the user is, what is loaded and what can be done.

use super::big_player::BigPlayer;
use super::data::{Cache, Data, ItemMut, Key, Query};
use super::dialogs::Dialog;
use super::downloads::Local;
use super::equalizer::EqualizerView;
use super::icons::Icon;
use super::images::{self, Images};
use super::kit::shortcut;
use super::lyrics::LyricsView;
use super::menus::Menu;
use super::pages::login::{EXPIRED, LoginForm};
use super::sleep_timer::SleepForm;
use super::theme;
use super::visualizer::Visualizer;
use super::wheel::Wheel;
use crate::api::library::{self, AlbumSort, ItemKind};
use crate::api::{ApiError, Client, Session};
use crate::config::{self, Settings};
use crate::downloads::{self, Downloads};
use crate::model::{Album, Playlist, Song};
use crate::player::queue::Play;
use crate::player::{Notice, Player, Snapshot};
use crate::rules::random::shuffled;
use crate::rules::tops::{ChartKind, Game};
use crate::system::commands::{Command, Commands};
use crate::system::secrets;
use crate::system::tray::Tray;
use crate::updater::{self, Update};
use eframe::egui::{self, Key as Press, Modifiers, PointerButton, ViewportCommand};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

/// Text shown when a request fails.
pub const NO_CONNECTION: &str = "No hay conexión con el servidor.";

/// Songs played by the shuffle button of a genre.
const GENRE_SHUFFLE: usize = 100;

/// Time that a message stays on screen.
const TOAST_SECONDS: f64 = 4.0;

/// Time between searches for updates; each one is skipped if the last is less than a day old.
const UPDATE_INTERVAL: Duration = Duration::from_secs(3600);

/// Time without changes before the settings are saved.
const SAVE_DELAY: Duration = Duration::from_secs(1);

/// What a finished task does with the app.
type Done = Box<dyn FnOnce(&mut App) + Send>;

/// Pages of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Home,
    Search,
    Albums,
    Playlists,
    Artists,
    Genres,
    Settings,
    TopRated,
    /// Charts of the family.
    Tops,
    /// Songs downloaded.
    Downloaded,
    /// Files of those songs, to compress or delete them.
    Downloads,
    Album(String),
    Artist(String),
    Playlist(String),
    Genre(String),
}

/// What the user has chosen in a page; it's still there when going back to it.
#[derive(Clone, Debug, Default)]
pub struct Params {
    /// Text of the search box, and the part of it already searched.
    pub text: String,
    pub search: String,
    /// Moment of the last key pressed in the search box.
    pub typed_at: f64,
    pub sort: AlbumSort,
    pub by_name: bool,
    pub only_favourites: bool,
    pub only_downloaded: bool,
    pub year: Option<i32>,
    /// Shows the songs of a genre, or the downloaded ones, instead of their albums.
    pub show_songs: bool,
    /// Shows what is folded: the extras of an artist or the advanced settings.
    pub unfolded: bool,
    /// Downloaded albums that show their songs, and songs marked in them.
    pub opened: HashSet<String>,
    pub checked: HashSet<String>,
    /// Album of the day on screen.
    pub daily: usize,
    /// Chart on screen.
    pub chart: ChartKind,
}

/// A page visited.
#[derive(Clone, Debug)]
pub struct Visit {
    /// Different for every visit; the scroll position is remembered by it.
    pub id: u64,
    pub route: Route,
    pub params: Params,
}

/// Kinds of messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Info,
    Error,
}

/// Message shown for a moment at the bottom.
pub struct Toast {
    pub kind: ToastKind,
    pub message: String,
    /// Moment when it was shown; None until then.
    pub since: Option<f64>,
}

/// What the updater is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    Downloading,
    Installing,
    Failed,
}

/// State of the updates.
#[derive(Default)]
pub struct Updates {
    pub available: Option<Update>,
    pub status: UpdateStatus,
    pub progress: u32,
    checked: Option<Instant>,
}

/// The app.
pub struct App {
    pub(super) ctx: egui::Context,
    pub(super) settings: Settings,
    saved_settings: Settings,
    changed_at: Option<Instant>,
    pub(super) client: Option<Arc<Client>>,
    /// Changes with the user, so that late answers for the previous one are ignored.
    generation: u64,
    pub(super) player: Player,
    /// What the player was doing at the start of the frame.
    pub(super) now: Snapshot,
    pub(super) downloads: Downloads,
    /// How the downloads were at the start of the frame.
    pub(super) saved: downloads::Snapshot,
    /// What is downloaded, ready for the lists.
    pub(super) local: Arc<Local>,
    pub(super) images: Images,
    pub(super) cache: Cache,
    /// Game of the last weekly chart that the user has seen.
    pub(super) game: Game,
    sender: Sender<Done>,
    results: Receiver<Done>,
    visits: Vec<Visit>,
    index: usize,
    next_visit: u64,
    /// Moment when the current page was opened, for its animation.
    pub(super) opened_at: f64,
    /// Moment when the last window closed.
    closed_at: f64,
    /// Frames drawn since the app started, in all its windows.
    frame: u64,
    pub(super) menu: Option<Menu>,
    pub(super) dialog: Option<Dialog>,
    pub(super) toasts: Vec<Toast>,
    pub(super) big: BigPlayer,
    pub(super) lyrics: LyricsView,
    pub(super) visualizer: Visualizer,
    pub(super) equalizer: EqualizerView,
    pub wheel: Wheel,
    /// Last song whose quality was asked to the server.
    pub(super) quality_asked: String,
    pub(super) sleep: SleepForm,
    pub(super) login: LoginForm,
    pub(super) updates: Updates,
    /// Button waiting for its action to end.
    pub(super) busy: Option<Icon>,
    /// Outputs of sound for the settings; None until they are asked for.
    pub(super) devices: Option<Vec<(String, String)>>,
    commands: Commands,
    tray: Option<Tray>,
    quitting: bool,
    /// Whether the new place of a song of a playlist is being saved.
    pub(super) is_moving: bool,
    /// Whether the window is closing only to open again in front of the others.
    reopening: bool,
    /// What egui knew of a window that is opening again, like how far down each page was.
    memory: Option<egui::Memory>,
    /// When the window opened.
    attached_at: Instant,
    /// Program to start when this one ends, after an update.
    pub relaunch: Option<PathBuf>,
}

impl App {
    /// Creates the app with the user and the settings of the last session.
    pub fn new(
        ctx: &egui::Context,
        settings: Settings,
        player: Player,
        downloads: Downloads,
        commands: Commands,
    ) -> Self {
        let (sender, results) = channel();
        let mut app = Self {
            ctx: ctx.clone(),
            saved_settings: settings.clone(),
            changed_at: None,
            client: None,
            generation: 0,
            now: player.snapshot(),
            saved: downloads.snapshot(),
            local: Arc::new(Local::default()),
            downloads,
            images: Images::new(ctx),
            cache: Cache::default(),
            game: config::load_game(),
            sender,
            results,
            visits: Vec::new(),
            index: 0,
            next_visit: 0,
            opened_at: 0.0,
            closed_at: 0.0,
            frame: 0,
            menu: None,
            dialog: None,
            toasts: Vec::new(),
            big: BigPlayer::default(),
            lyrics: LyricsView::default(),
            visualizer: Visualizer::default(),
            equalizer: EqualizerView::default(),
            wheel: Wheel::default(),
            quality_asked: String::new(),
            sleep: SleepForm::default(),
            login: LoginForm::new("", ""),
            updates: Updates::default(),
            busy: None,
            devices: None,
            commands,
            tray: None,
            quitting: false,
            is_moving: false,
            reopening: false,
            memory: None,
            attached_at: Instant::now(),
            relaunch: None,
            settings,
            player,
        };
        app.reset_visits();
        app.updates.available = updater::known_update();
        app.attach(ctx);
        app.restore_session();
        app
    }

    /// Uses a new window, after having closed the previous one.
    ///
    /// Returns the moment when the previous one closed; the clock has to go on from it.
    pub fn attach(&mut self, ctx: &egui::Context) -> f64 {
        if let Some(memory) = self.memory.take() {
            ctx.memory_mut(|now| *now = memory);
        }
        theme::apply(ctx);
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        ctx.set_zoom_factor(self.settings.zoom);
        self.ctx = ctx.clone();
        self.images = Images::new(ctx);
        self.images.set_client(self.client.clone());
        self.commands.set_window(Some(ctx.clone()));
        self.opened_at = self.closed_at;
        self.attached_at = Instant::now();
        self.menu = None;
        if !std::mem::take(&mut self.reopening) {
            self.dialog = None;
        }
        self.closed_at
    }

    /// Whether the app goes on after closing the window.
    pub fn stays_open(&self) -> bool {
        self.settings.keep_playing && self.tray.is_some() && !self.quitting
    }

    /// Whether the window has closed only to open again.
    pub fn is_reopening(&self) -> bool {
        self.reopening && !self.quitting
    }

    /// Brings the window to the front of the others.
    fn raise(&mut self) {
        // Wayland doesn't let a window do that, nor come back when it's minimized; but a new one
        // opens in front. A window that has just opened may not know yet that it's there.
        let has_wayland = std::env::var("WAYLAND_DISPLAY").is_ok_and(|name| !name.is_empty());
        if cfg!(target_os = "linux") && has_wayland {
            let is_front = self.ctx.input(|input| input.viewport().focused) == Some(true);
            if !is_front && self.attached_at.elapsed() > Duration::from_secs(1) {
                self.reopening = true;
                self.close();
            }
            return;
        }
        self.ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        self.ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    /// Closes the window and the app.
    pub fn quit(&mut self) {
        self.quitting = true;
        self.close();
    }

    /// Closes the window.
    fn close(&self) {
        self.ctx.send_viewport_cmd(ViewportCommand::Close);
        // A covered window doesn't look at the order until something wakes it up.
        self.ctx.request_repaint();
    }

    /// Saves everything; called when the window closes.
    pub fn save(&mut self) {
        self.commands.set_window(None);
        config::save_settings(&self.settings);
        self.saved_settings = self.settings.clone();
        // The token may have been renewed since the user signed in.
        if let Some(client) = &self.client {
            config::save_session(&client.session());
        }
        self.player.save();
        // The window's memory isn't needed while only the music goes on. The clock is kept.
        self.closed_at = self.ctx.input(|input| input.time);
        self.memory = self.is_reopening().then(|| self.ctx.memory(|memory| memory.clone()));
        self.ctx = egui::Context::default();
        self.images.close();
    }

    // ---- Tasks ----

    /// Runs something slow in the background and then uses its result.
    pub(super) fn spawn<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        let (sender, commands) = (self.sender.clone(), self.commands.clone());
        let generation = self.generation;
        thread::spawn(move || {
            let result = job();
            let done: Done = Box::new(move |app: &mut Self| {
                if app.generation == generation {
                    done(app, result);
                }
            });
            // Nobody listens when the app is ending.
            if sender.send(done).is_ok() {
                commands.repaint();
            }
        });
    }

    /// Asks the server for something in the background and then uses the answer.
    pub(super) fn request<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Client) -> Result<T, ApiError> + Send + 'static,
        done: impl FnOnce(&mut Self, Result<T, ApiError>) + Send + 'static,
    ) {
        let Some(client) = self.client.clone() else {
            return;
        };
        self.spawn(
            move || job(&client),
            |app, result| {
                if let Err(error) = &result {
                    eprintln!("A request failed: {error}");
                }
                let is_expired = matches!(result, Err(ApiError::Unauthorized));
                done(app, result);
                if is_expired {
                    app.forget_user();
                    app.login.message = EXPIRED;
                }
            },
        );
    }

    /// Gives what a view needs, asking the server for it if it isn't there.
    pub(super) fn query(&mut self, key: &Key) -> Query {
        let (query, ask) = self.cache.look(key, self.frame);
        if ask {
            self.load(key, false);
        }
        query
    }

    /// Asks again for something that failed.
    pub(super) fn retry(&mut self, key: &Key) {
        if self.cache.start(key) {
            self.load(key, false);
        }
    }

    /// Asks for the next page of a list, unless it's already on its way.
    pub(super) fn load_more(&mut self, key: &Key) {
        let has_more = match self.cache.peek(key).as_deref() {
            Some(Data::Albums(list)) => list.next.is_some(),
            Some(Data::Artists(list)) => list.next.is_some(),
            _ => false,
        };
        if has_more && self.cache.start(key) {
            self.load(key, true);
        }
    }

    /// Asks the server for something that the cache has marked as loading.
    fn load(&mut self, key: &Key, more: bool) {
        let old = self.cache.peek(key);
        let (asked, answered) = (key.clone(), key.clone());
        self.request(
            move |client| match (&old, more) {
                (Some(old), true) => asked.fetch_more(client, old),
                _ => asked.fetch(client, old.as_deref()),
            },
            move |app, mut answer| {
                match &answer {
                    Ok(data) => app.refresh_downloads(data),
                    // What is downloaded can be seen without the server.
                    Err(ApiError::Network(_)) if app.cache.peek(&answered).is_none() => {
                        answer = app.local.answer(&answered).map_or(answer, Ok);
                    }
                    Err(_) => {}
                }
                app.cache.finish(&answered, answer);
            },
        );
    }

    /// All the playlists, if they have arrived.
    pub(super) fn playlists(&mut self) -> Vec<Playlist> {
        match self.query(&Key::Playlists).data.as_deref() {
            Some(Data::Playlists(playlists)) => playlists.clone(),
            _ => Vec::new(),
        }
    }

    // ---- Pages ----

    /// Page on screen.
    pub(super) fn visit(&self) -> &Visit {
        &self.visits[self.index]
    }

    /// Choices of the user in the page on screen.
    pub(super) fn params(&mut self) -> &mut Params {
        &mut self.visits[self.index].params
    }

    /// Opens a page.
    pub(super) fn open(&mut self, route: Route) {
        self.open_with(route, Params::default());
    }

    /// Opens a page with something already chosen.
    pub(super) fn open_with(&mut self, route: Route, params: Params) {
        self.visits.truncate(self.index + 1);
        self.visits.push(Visit { id: self.next_visit, route, params });
        self.next_visit += 1;
        self.move_to(self.visits.len() - 1);
    }

    /// Whether there are pages before and after this one.
    pub(super) fn can_move(&self) -> (bool, bool) {
        (self.index > 0, self.index + 1 < self.visits.len())
    }

    /// Goes to the previous page.
    pub(super) fn back(&mut self) {
        if self.can_move().0 {
            self.move_to(self.index - 1);
        }
    }

    /// Goes to the page that there was before going back.
    pub(super) fn forward(&mut self) {
        if self.can_move().1 {
            self.move_to(self.index + 1);
        }
    }

    /// Shows one of the pages visited.
    fn move_to(&mut self, index: usize) {
        self.index = index;
        self.opened_at = self.ctx.input(|input| input.time);
        self.big.open = false;
        self.busy = None;
        self.ctx.request_repaint();
    }

    /// Forgets the pages visited and goes to the first one.
    fn reset_visits(&mut self) {
        self.visits.clear();
        self.index = 0;
        self.open(Route::Home);
    }

    // ---- User ----

    /// Uses the user of the last session, or leaves it written in the sign in page.
    fn restore_session(&mut self) {
        let session = config::load_session();
        if session.hash.is_empty() {
            self.login = LoginForm::new(&session.url, &session.username);
        } else {
            self.resume(session);
        }
    }

    /// Uses a user that was already signed in.
    pub(super) fn resume(&mut self, session: Session) {
        let account = account(&session);
        // The keyring is only opened if the session has to be renewed.
        self.use_session(session, move || secrets::load(&account));
    }

    /// Uses a user that has just signed in.
    pub(super) fn enter(&mut self, session: Session, password: String) {
        config::save_session(&session);
        let (name, secret) = (account(&session), password.clone());
        thread::spawn(move || secrets::save(&name, &secret));
        self.use_session(session, move || password.clone());
    }

    /// Starts using a user.
    ///
    /// * `password` - Gives the password if the session has to be renewed.
    fn use_session(
        &mut self,
        session: Session,
        password: impl Fn() -> String + Send + Sync + 'static,
    ) {
        self.generation += 1;
        self.cache.clear();
        self.reset_visits();
        let client = Arc::new(Client::new(session, password));
        self.player.set_client(Some(Arc::clone(&client)));
        self.downloads.set_client(Some(Arc::clone(&client)));
        self.images.set_client(Some(Arc::clone(&client)));
        self.client = Some(client);
        self.request(library::server_name, |app, name| {
            if let (Some(client), Ok(name)) = (&app.client, name) {
                client.set_server_name(name);
                config::save_session(&client.session());
            }
        });
    }

    /// Goes back to the sign in page, where only the password has to be written again.
    fn forget_user(&mut self) {
        if let Some(client) = self.client.take() {
            let Session { url, username, .. } = client.session();
            self.generation += 1;
            self.player.set_client(None);
            self.downloads.set_client(None);
            self.images.set_client(None);
            self.cache.clear();
            self.big = BigPlayer::default();
            (self.menu, self.dialog) = (None, None);
            self.login = LoginForm::new(&url, &username);
            config::save_session(&Session { url, username, ..Session::default() });
        }
    }

    /// Stops the music and forgets the user and the password.
    pub(super) fn sign_out(&mut self) {
        if let Some(client) = &self.client {
            let name = account(&client.session());
            thread::spawn(move || secrets::delete(&name));
        }
        self.player.clear();
        self.forget_user();
    }

    /// Uses another address of the same server, and loads everything again from it.
    pub(super) fn change_server(&mut self, url: &str) {
        if let Some(client) = &self.client {
            let old = account(&client.session());
            client.set_url(url);
            self.downloads.set_client(Some(Arc::clone(client)));
            let new = account(&client.session());
            config::save_session(&client.session());
            thread::spawn(move || {
                let password = secrets::load(&old);
                if !password.is_empty() {
                    secrets::save(&new, &password);
                    secrets::delete(&old);
                }
            });
        }
        self.cache.clear();
        self.images.clear();
        self.toast(ToastKind::Success, "Guardado");
    }

    /// Forgets the covers and lists kept on this computer.
    pub(super) fn clear_cache(&mut self) {
        self.cache.clear();
        self.images.clear();
        self.spawn(images::clear_disk, |app, ()| {
            app.toast(ToastKind::Success, "Caché vaciada");
        });
    }

    // ---- Music ----

    /// Plays songs or adds them to the queue.
    ///
    /// * `start_id` - Song to start from; only when they play now.
    pub(super) fn play_songs(&mut self, songs: Vec<Song>, start_id: Option<&str>, play: Play) {
        self.player.play_songs(songs, start_id, play);
    }

    /// Asks for songs and uses them; says so if there are none.
    pub(super) fn with_songs(
        &mut self,
        job: impl FnOnce(&Client) -> Result<Vec<Song>, ApiError> + Send + 'static,
        then: impl FnOnce(&mut Self, Vec<Song>) + Send + 'static,
    ) {
        self.request(job, |app, answer| {
            app.busy = None;
            match answer {
                Ok(songs) if songs.is_empty() => {
                    app.toast(ToastKind::Info, "No hay canciones que reproducir.");
                }
                Ok(songs) => then(app, songs),
                Err(_) => app.toast(ToastKind::Error, NO_CONNECTION),
            }
        });
    }

    /// Plays an album.
    pub(super) fn play_album(&mut self, id: &str, play: Play) {
        let id = id.to_owned();
        let local = self.local.album(&id);
        let local = local.map(|group| group.songs.iter().map(|d| d.song.clone()).collect());
        self.with_songs(
            move |client| or_local(library::album_songs(client, &id), local.unwrap_or_default()),
            move |app, songs| app.play_songs(songs, None, play),
        );
    }

    /// Plays several albums one after another, or mixed.
    pub(super) fn play_albums(&mut self, albums: Vec<Album>, mixed: bool) {
        self.with_songs(
            move |client| library::albums_songs(client, &albums),
            move |app, songs| {
                let songs = if mixed { shuffled(songs) } else { songs };
                app.play_songs(songs, None, Play::Now);
            },
        );
    }

    /// Plays a playlist, and remembers it for the Home page.
    pub(super) fn play_playlist(&mut self, id: &str, play: Play, mixed: bool) {
        self.settings.last_playlist = Some(id.to_owned());
        let id = id.to_owned();
        let local = self.local.playlist_songs(&id);
        self.with_songs(
            move |client| or_local(library::playlist_songs(client, &id), local),
            move |app, songs| {
                let songs = if mixed { shuffled(songs) } else { songs };
                app.play_songs(songs, None, play);
            },
        );
    }

    /// Starts the endless mix of a genre.
    pub(super) fn play_mix(&mut self, genre: &str) {
        let genre = genre.to_owned();
        self.with_songs(
            move |client| Ok(library::mix_songs(client, &genre)),
            |app, songs| app.play_songs(songs, None, Play::Now),
        );
    }

    /// Starts a radio of songs like the ones of an album or an artist.
    pub(super) fn play_radio(&mut self, album_id: Option<String>, artist_id: Option<String>) {
        self.with_songs(
            move |client| {
                Ok(library::radio_songs(client, album_id.as_deref(), artist_id.as_deref()))
            },
            |app, songs| app.play_songs(songs, None, Play::Now),
        );
    }

    /// Plays random songs of a whole genre.
    pub(super) fn shuffle_genre(&mut self, genre: &str) {
        let genre = genre.to_owned();
        self.with_songs(
            move |client| Ok(library::shuffled_genre(client, &genre, GENRE_SHUFFLE)),
            |app, songs| app.play_songs(songs, None, Play::Now),
        );
    }

    // ---- Changes on the server ----

    /// Changes the stars of a song; 0 removes them.
    pub(super) fn rate(&mut self, id: &str, rating: u8) {
        self.mark(ItemKind::Song, id, Some(rating), None);
        let id = id.to_owned();
        self.request(
            move |client| library::set_rating(client, &id, rating),
            |app, answer| app.check_change(answer),
        );
    }

    /// Marks something as favourite, or not.
    pub(super) fn set_favourite(&mut self, kind: ItemKind, id: &str, on: bool) {
        self.mark(kind, id, None, Some(on));
        let id = id.to_owned();
        self.request(
            move |client| library::set_favourite(client, kind, &id, on),
            |app, answer| app.check_change(answer),
        );
    }

    /// Tells the user that a change wasn't saved, and shows again what the server has.
    fn check_change(&mut self, answer: Result<(), ApiError>) {
        if answer.is_err() {
            self.toast(ToastKind::Error, NO_CONNECTION);
            self.cache.clear();
        }
    }

    /// Shows a rating or a favourite mark everywhere before the server answers.
    fn mark(&mut self, kind: ItemKind, id: &str, rating: Option<u8>, favourite: Option<bool>) {
        let change = |item_rating: &mut u8, item_favourite: &mut bool| {
            *item_rating = rating.unwrap_or(*item_rating);
            *item_favourite = favourite.unwrap_or(*item_favourite);
        };
        self.cache.update(|item| match item {
            ItemMut::Song(song) if kind == ItemKind::Song && song.id == id => {
                change(&mut song.rating, &mut song.favourite);
            }
            ItemMut::Album(album) if kind == ItemKind::Album && album.id == id => {
                change(&mut album.rating, &mut album.favourite);
            }
            ItemMut::Artist(artist) if kind == ItemKind::Artist && artist.id == id => {
                change(&mut artist.rating, &mut artist.favourite);
            }
            _ => {}
        });
        if kind == ItemKind::Song {
            self.player.update_songs(id, |song| change(&mut song.rating, &mut song.favourite));
            self.downloads.update_song(id, |song| change(&mut song.rating, &mut song.favourite));
        }
    }

    /// Asks again for the playlists, after changing one.
    pub(super) fn expire_playlists(&mut self, id: &str) {
        self.cache.expire(&Key::Playlists);
        self.cache.expire(&Key::Playlist(id.to_owned()));
        self.cache.expire(&Key::Home);
    }

    // ---- Messages and updates ----

    /// Shows a message for a moment.
    pub(super) fn toast(&mut self, kind: ToastKind, message: impl Into<String>) {
        self.toasts.push(Toast { kind, message: message.into(), since: None });
    }

    /// Looks for updates.
    ///
    /// * `asked` - The user asked for it, so the result is told.
    pub(super) fn check_updates(&mut self, asked: bool) {
        if self.updates.status != UpdateStatus::Idle {
            return;
        }
        self.updates.status = UpdateStatus::Checking;
        self.settings.update_checked = chrono::Utc::now().timestamp();
        self.spawn(updater::check, move |app, result| {
            app.updates.status = UpdateStatus::Idle;
            match result {
                Ok(update) => {
                    app.updates.available = update;
                    if asked && app.updates.available.is_some() {
                        app.dialog = Some(Dialog::Update);
                    } else if asked {
                        app.toast(ToastKind::Success, "Ya tienes la última versión");
                    }
                }
                Err(error) => {
                    eprintln!("The search for updates failed: {error}");
                    if asked {
                        app.toast(ToastKind::Error, "No se pudo buscar actualizaciones");
                    }
                }
            }
        });
    }

    /// Downloads the new version and installs it; the app starts again on its own.
    pub(super) fn start_update(&mut self) {
        let Some(update) = self.updates.available.clone() else {
            return;
        };
        self.updates.status = UpdateStatus::Downloading;
        self.updates.progress = 0;
        // The program is replaced while it runs, so its path has to be known before.
        let program = std::env::current_exe().ok();
        let (sender, commands) = (self.sender.clone(), self.commands.clone());
        self.spawn(
            move || {
                let tell = |change: Done| {
                    if sender.send(change).is_ok() {
                        commands.repaint();
                    }
                };
                let mut last = 0;
                let package = updater::download(&update, |progress| {
                    if progress != last {
                        last = progress;
                        tell(Box::new(move |app: &mut Self| app.updates.progress = progress));
                    }
                })?;
                tell(Box::new(|app: &mut Self| app.updates.status = UpdateStatus::Installing));
                updater::install(&package)
            },
            move |app, result| match result {
                Ok(true) => {
                    app.relaunch = program;
                    app.quit();
                }
                Ok(false) => app.updates.status = UpdateStatus::Idle,
                Err(error) => {
                    eprintln!("The update failed: {error}");
                    app.updates.status = UpdateStatus::Failed;
                }
            },
        );
    }

    // ---- Every frame ----

    /// Does what the icon, the media keys or another copy of the app have asked for. It draws
    /// nothing, so it also works while other windows cover this one.
    pub fn attend_commands(&mut self) {
        for command in self.commands.take() {
            match command {
                Command::Raise => self.raise(),
                Command::Quit => self.quit(),
            }
        }
    }

    /// Uses what has arrived from the background since the last frame.
    fn catch_up(&mut self) {
        while let Ok(done) = self.results.try_recv() {
            done(self);
        }
        self.now = self.player.snapshot();
        self.follow_downloads();
        for notice in self.player.take_notices() {
            match notice {
                Notice::PlaybackError(song) => {
                    self.toast(ToastKind::Error, format!("No se ha podido reproducir «{song}»."));
                }
                // What sounds isn't a secret any more.
                Notice::ChartSong(period, id) => {
                    if self.game.covers(&period, &id) && self.game.uncover(&id) {
                        config::save_game(&self.game);
                    }
                }
            }
        }
        let is_time = self.updates.checked.is_none_or(|last| last.elapsed() > UPDATE_INTERVAL);
        if is_time && self.client.is_some() {
            self.updates.checked = Some(Instant::now());
            if updater::is_due(self.settings.update_checked, chrono::Utc::now().timestamp()) {
                self.check_updates(false);
            }
        }
        if self.settings.keep_playing && self.tray.is_none() {
            self.tray = Tray::new(self.player.clone(), self.commands.clone());
        } else if !self.settings.keep_playing {
            self.tray = None;
        }
    }

    /// Attends the keys that work everywhere.
    fn attend_keys(&mut self) {
        let is_free = self.ctx.memory(|memory| memory.focused().is_none());
        if self.dialog.is_none() && is_free && shortcut(&self.ctx, Press::Space) {
            self.player.toggle_playing();
        }
        let (back, forward) = self.ctx.input_mut(|input| {
            let pressed = |button| input.pointer.button_pressed(button);
            let mouse = (pressed(PointerButton::Extra1), pressed(PointerButton::Extra2));
            let left = input.consume_key(Modifiers::ALT, Press::ArrowLeft);
            let right = input.consume_key(Modifiers::ALT, Press::ArrowRight);
            (mouse.0 || left, mouse.1 || right)
        });
        if back {
            self.back();
        } else if forward {
            self.forward();
        }
    }

    /// Remembers the place of the window and saves the settings when they stop changing.
    fn keep_settings(&mut self) {
        let zoom = self.ctx.zoom_factor();
        let viewport = self.ctx.input(|input| input.viewport().clone());
        self.settings.maximized = viewport.maximized.unwrap_or(false);
        if !self.settings.maximized && viewport.minimized != Some(true) {
            if let Some(rect) = viewport.inner_rect {
                let size = rect.size() * zoom;
                self.settings.window_size = (size.x.round(), size.y.round());
            }
            if let Some(rect) = viewport.outer_rect {
                let place = rect.min.to_vec2() * zoom;
                self.settings.window_position = Some((place.x.round(), place.y.round()));
            }
        }
        if self.settings == self.saved_settings {
            self.changed_at = None;
            return;
        }
        let changed_at = *self.changed_at.get_or_insert_with(Instant::now);
        if changed_at.elapsed() >= SAVE_DELAY {
            config::save_settings(&self.settings);
            self.saved_settings = self.settings.clone();
        } else {
            self.ctx.request_repaint_after(SAVE_DELAY);
        }
    }

    /// Draws a frame.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        self.frame += 1;
        self.catch_up();
        if self.client.is_some() {
            self.attend_keys();
        }
        self.show_window(ui);
        self.show_menu();
        self.show_dialog();
        self.show_toasts(TOAST_SECONDS);
        self.keep_settings();
        // The clock of the player moves; what needs more frames asks for them.
        if self.now.playing {
            self.ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

/// Uses the downloaded songs, if there are any, when the server can't be reached.
fn or_local(answer: Result<Vec<Song>, ApiError>, local: Vec<Song>) -> Result<Vec<Song>, ApiError> {
    match answer {
        Err(ApiError::Network(_)) if !local.is_empty() => Ok(local),
        answer => answer,
    }
}

/// Name of a user in the keyring.
fn account(session: &Session) -> String {
    format!("{}@{}", session.username, session.url)
}
