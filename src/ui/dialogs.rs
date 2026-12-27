//! Windows over the app: playlists, updates, long texts and the search of lyrics.

use super::app::{App, Route, ToastKind, UpdateStatus};
use super::cards::block;
use super::guess::Guess;
use super::icons::Icon;
use super::images::picture_to_send;
use super::kit::{
    Look, button, clickable, count, focus_ring, icon_button, input, joined, labeled_input,
    paragraph, spinner, switch, text,
};
use super::shell::part;
use super::theme::*;
use crate::api::client::{ApiError, Client};
use crate::api::library;
use crate::api::lyrics::{LyricMatch, search_lyrics};
use crate::model::{Playlist, Song};
use crate::rules::playlist_groups::filter_playlists;
use eframe::egui::{
    Align2, Area, Color32, Id, Key, Order, Rect, ScrollArea, Sense, Shadow, Stroke, StrokeKind, Ui,
    pos2, vec2,
};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

/// Shadow under menus and lists.
pub const SHADOW: Shadow =
    Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(110) };

/// Widths of the dialogs: a normal one, the one of the lyrics and the one of the game.
const WIDTH: f32 = 440.0;
const WIDE: f32 = 780.0;
const GUESS: f32 = 760.0;

/// Space around the content.
const PADDING: f32 = 12.0;

/// Seconds that a dialog takes to appear.
const FADE_SECONDS: f64 = 0.2;

/// Seconds without typing before searching.
const TYPING_SECONDS: f64 = 0.5;

/// Text shown when a playlist can't be changed.
const NOT_SAVED: &str = "No se han podido guardar los cambios.";

/// Playlists remembered after adding songs to them. The menus offer two, and one of these may be the
/// playlist on screen.
const REMEMBERED: usize = 3;

/// Gives the songs to add; only asked for once the playlist is chosen.
type LoadIds = Arc<dyn Fn(&Client) -> Result<Vec<String>, ApiError> + Send + Sync>;

/// A dialog and what the user has done in it.
pub enum Dialog {
    /// Title and content of a long text.
    Text(String, String),
    Update,
    /// Name and visibility of a playlist; None when it's a new one.
    EditPlaylist { playlist: Option<Playlist>, name: String, public: bool, busy: bool },
    DeletePlaylist { playlist: Playlist, busy: bool },
    /// Name of what is going to be deleted, ids of its songs, and playlist to forget.
    DeleteDownloads { name: String, ids: HashSet<String>, playlist: Option<String> },
    AddToPlaylist { load: LoadIds, words: String, busy: bool },
    SearchLyrics(LyricsSearch),
    /// Question of the game of the weekly chart.
    Guess(Box<Guess>),
}

/// Search of lyrics on the internet.
pub struct LyricsSearch {
    name: String,
    artist: String,
    /// Moment when the search has to start; None if it's done or on its way.
    search_at: Option<f64>,
    /// Number of the last search, to ignore the answers of the others.
    number: u64,
    loading: bool,
    results: Vec<LyricMatch>,
    chosen: Option<usize>,
}

/// What to do after drawing a dialog.
pub(super) enum Next {
    Stay,
    Close,
}

impl Dialog {
    /// Starts a search of lyrics with the names of a song.
    pub fn search_lyrics(name: &str, artist: &str) -> Self {
        Self::SearchLyrics(LyricsSearch {
            name: name.into(),
            artist: artist.into(),
            search_at: Some(0.0),
            number: 0,
            loading: true,
            results: Vec::new(),
            chosen: None,
        })
    }

    /// Text at the top.
    fn title(&self) -> &str {
        match self {
            Self::Text(title, _) => title,
            Self::Update => "Actualización disponible",
            Self::EditPlaylist { playlist: None, .. } => "Nueva lista",
            Self::EditPlaylist { .. } => "Editar lista",
            Self::DeletePlaylist { .. } => "Eliminar lista",
            Self::DeleteDownloads { .. } => "Borrar descargas",
            Self::AddToPlaylist { .. } => "Añadir a una lista",
            Self::SearchLyrics(_) => "Buscar letras",
            Self::Guess(_) => "¿Qué canción es?",
        }
    }
}

/// Leaves space between the parts of a dialog.
fn gap(ui: &mut Ui) {
    ui.add_space(16.0);
}

impl App {
    /// Opens the form of a new playlist.
    pub(super) fn open_create_playlist(&mut self) {
        let (playlist, name) = (None, String::new());
        self.dialog = Some(Dialog::EditPlaylist { playlist, name, public: true, busy: false });
    }

    /// Opens the form to change a playlist.
    pub(super) fn open_edit_playlist(&mut self, playlist: Playlist) {
        let (name, public) = (playlist.name.clone(), playlist.public);
        let playlist = Some(playlist);
        self.dialog = Some(Dialog::EditPlaylist { playlist, name, public, busy: false });
    }

    /// Asks before deleting a playlist.
    pub(super) fn open_delete_playlist(&mut self, playlist: Playlist) {
        self.dialog = Some(Dialog::DeletePlaylist { playlist, busy: false });
    }

    /// Opens the list of playlists to add songs to.
    ///
    /// * `load` - Gives the ids of the songs.
    pub(super) fn open_add_to_playlist(
        &mut self,
        load: impl Fn(&Client) -> Result<Vec<String>, ApiError> + Send + Sync + 'static,
    ) {
        let load = Arc::new(load);
        self.dialog = Some(Dialog::AddToPlaylist { load, words: String::new(), busy: false });
    }

    /// Moves a song of a playlist to the place of another one.
    ///
    /// * `shown` - Songs in the order that the user sees.
    pub(super) fn move_playlist_song(&mut self, id: &str, shown: &[Song], from: usize, to: usize) {
        let (id, changed) = (id.to_owned(), super::data::Key::Playlist(id.to_owned()));
        let shown: Vec<String> = shown.iter().map(|song| song.id.clone()).collect();
        let before = self.cache.move_song(&changed, from, to);
        self.is_moving = true;
        self.request(
            move |client| library::move_in_playlist(client, &id, &shown, from, to),
            move |app, answer| {
                app.is_moving = false;
                if matches!(answer, Ok(true)) {
                    app.keep_playlist_order(&changed);
                }
                if !matches!(answer, Ok(true)) {
                    app.cache.restore(&changed, before);
                    let changed = "La lista ha cambiado en otro sitio. Vuelve a mover la canción.";
                    app.toast(ToastKind::Error, if answer.is_ok() { changed } else { NOT_SAVED });
                }
                if answer.is_ok() {
                    // The places of its songs are others now.
                    app.cache.expire(&changed);
                }
            },
        );
    }

    /// Takes a song out of a playlist.
    ///
    /// * `item_id` - Place of the song in the playlist.
    pub(super) fn remove_playlist_song(&mut self, id: &str, item_id: &str) {
        let (id, item_id, changed) = (id.to_owned(), item_id.to_owned(), id.to_owned());
        self.request(
            move |client| library::remove_from_playlist(client, &id, &item_id),
            move |app, answer| match answer {
                Ok(()) => app.expire_playlists(&changed),
                Err(_) => app.toast(ToastKind::Error, NOT_SAVED),
            },
        );
    }

    /// Draws the dialog on screen, if there is one.
    pub(super) fn show_dialog(&mut self) {
        let opened = Id::unique("dialog-opened");
        let ctx = self.ctx.clone();
        let Some(mut dialog) = self.dialog.take() else {
            ctx.data_mut(|data| data.remove::<f64>(opened));
            return;
        };
        let now = ctx.input(|input| input.time);
        let since = ctx.data_mut(|data| *data.get_temp_mut_or(opened, now));
        let opacity = ((now - since) / FADE_SECONDS).clamp(0.05, 1.0) as f32;
        if opacity < 1.0 {
            ctx.request_repaint();
        }

        let screen = ctx.content_rect();
        let back = Area::new(Id::unique("dialog-back")).order(Order::Middle).fixed_pos(screen.min);
        let back = back.show(&ctx, |ui| {
            ui.set_opacity(opacity);
            let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(128));
            response
        });
        let can_close = !matches!(
            (&dialog, self.updates.status),
            (Dialog::Update, UpdateStatus::Downloading | UpdateStatus::Installing)
        );
        let must_close = back.inner.clicked() && now > since
            || self.menu.is_none() && ctx.input(|input| input.key_pressed(Key::Escape));

        let is_game = matches!(dialog, Dialog::Guess(_));
        let width = match dialog {
            Dialog::SearchLyrics(_) => WIDE,
            Dialog::Guess(_) => GUESS,
            _ => WIDTH,
        };
        let width = width.min(screen.width() - 32.0);
        let padding = if is_game { 26.0 } else { PADDING };
        let area = Area::new(Id::unique("dialog")).order(Order::Middle);
        let shown = area.anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(&ctx, |ui| {
            ui.set_opacity(opacity);
            let frame = eframe::egui::Frame::new()
                .fill(BACKGROUND)
                .stroke(Stroke::new(2.0, BORDER))
                .corner_radius(8.0)
                .inner_margin(padding);
            let frame = if is_game { frame.fill(SURFACE).stroke(Stroke::NONE).corner_radius(24.0) } else { frame };
            frame
                .show(ui, |ui| {
                    ui.set_width(width - padding * 2.0 - 4.0);
                let header = block(ui, 36.0);
                let title = text(dialog.title()).size(XXL).weight(BOLD).elide(header.width() - 80.0);
                    if is_game {
                    title.paint(ui, header.left_center(), Align2::LEFT_CENTER);
                } else {
                    title.paint(ui, header.center(), Align2::CENTER_CENTER);
                }
                let place = Rect::from_center_size(
                    pos2(header.right() - 17.0, header.center().y),
                    vec2(34.0, 34.0),
                );
                let close = icon_button(Icon::Close, "Cerrar").icon_size(18.0);
                if can_close && close.show(ui, &mut self.images, place) {
                    return Next::Close;
                }
                ui.add_space(12.0);
                self.dialog_content(ui, &mut dialog)
            })
            .inner
        });
        ctx.move_to_top(shown.response.layer_id);
        let is_closed = can_close && must_close || matches!(shown.inner, Next::Close);
        // Something in the dialog may have opened another one.
        if self.dialog.is_none() && !is_closed {
            self.dialog = Some(dialog);
        }
    }

    /// Draws what is inside a dialog.
    fn dialog_content(&mut self, ui: &mut Ui, dialog: &mut Dialog) -> Next {
        match dialog {
            Dialog::Text(_, content) => {
                let height = self.ctx.content_rect().height() * 0.7;
                let area = ScrollArea::vertical().max_height(height).min_scrolled_height(height);
                area.show(ui, |ui| {
                    let width = ui.available_width() - 16.0;
                    let content = text(content.as_str()).weight(NORMAL).line_height(1.6);
                    paragraph(ui, content.wrap(width, usize::MAX));
                });
                Next::Stay
            }
            Dialog::Update => self.update_content(ui),
            Dialog::EditPlaylist { playlist, name, public, busy } => {
                let playlist = playlist.clone();
                self.edit_playlist_content(ui, playlist, name, public, busy)
            }
            Dialog::DeletePlaylist { playlist, busy } => {
                let width = ui.available_width();
                let question =
                    format!("¿Eliminar la lista «{}»? Las canciones no se borran.", playlist.name);
                let question = text(question).weight(NORMAL).line_height(1.4).wrap(width, 6);
                paragraph(ui, question);
                gap(ui);
                match self.answers(ui, "Eliminar", Look::Danger, true, *busy) {
                    Some(true) => {
                        *busy = true;
                        self.delete_playlist(playlist.id.clone());
                        Next::Stay
                    }
                    Some(false) => Next::Close,
                    None => Next::Stay,
                }
            }
            Dialog::DeleteDownloads { name, ids, playlist } => {
                let (songs, will) = match ids.len() {
                    1 => ("la canción descargada".to_owned(), "volverá"),
                    number => (format!("las {number} canciones descargadas"), "volverán"),
                };
                let question = format!(
                    "¿Borrar de este equipo {songs} de «{name}»? Se {will} a reproducir desde el \
                     servidor."
                );
                let width = ui.available_width();
                paragraph(ui, text(question).weight(NORMAL).line_height(1.4).wrap(width, 6));
                gap(ui);
                match self.answers(ui, "Borrar", Look::Danger, true, false) {
                    Some(true) => {
                        self.downloads.delete(ids);
                        if let Some(playlist) = playlist {
                            self.downloads.forget_playlist(playlist);
                        }
                        Next::Close
                    }
                    Some(false) => Next::Close,
                    None => Next::Stay,
                }
            }
            Dialog::AddToPlaylist { load, words, busy } => {
                let load = Arc::clone(load);
                self.add_to_playlist_content(ui, &load, words, busy);
                Next::Stay
            }
            Dialog::SearchLyrics(search) => self.search_lyrics_content(ui, search),
            Dialog::Guess(guess) => self.guess_content(ui, guess),
        }
    }

    /// Draws the buttons at the end: cancel and the one that does something.
    ///
    /// Returns true if the action was chosen and false if it was cancelled.
    fn answers(
        &mut self,
        ui: &mut Ui,
        action: &str,
        look: Look,
        enabled: bool,
        busy: bool,
    ) -> Option<bool> {
        let row = block(ui, 42.0);
        let accept = button(action, look).size(42.0, LG).enabled(enabled).busy(busy);
        let (accepted, left) = accept.show_right(ui, &mut self.images, row.right_center());
        let cancel = button("Cancelar", Look::Default).size(42.0, LG);
        let right = pos2(left - 16.0, row.center().y);
        let (cancelled, _) = cancel.show_right(ui, &mut self.images, right);
        (accepted || cancelled).then_some(accepted)
    }

    // ---- Updates ----

    /// Draws the notes of the new version and how its installation goes.
    fn update_content(&mut self, ui: &mut Ui) -> Next {
        let Some(update) = self.updates.available.clone() else {
            return Next::Close;
        };
        let version = text(format!("Versión {}", update.version)).size(XL).weight(BOLD);
        paragraph(ui, version);
        gap(ui);
        if !update.notes.is_empty() {
            let height = self.ctx.content_rect().height() * 0.45;
            ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| {
                let width = ui.available_width() - 16.0;
                let notes = text(update.notes.trim()).weight(NORMAL).line_height(1.6);
                paragraph(ui, notes.wrap(width, usize::MAX));
            });
            gap(ui);
        }
        let width = ui.available_width();
        let message = match self.updates.status {
            UpdateStatus::Downloading => format!("Descargando… {}%", self.updates.progress),
            UpdateStatus::Installing => "Instalando… El equipo pedirá tu contraseña y la \
                                         aplicación se abrirá sola al terminar."
                .into(),
            UpdateStatus::Failed => {
                "No se pudo actualizar. Revisa la conexión y vuelve a intentarlo.".into()
            }
            UpdateStatus::Idle | UpdateStatus::Checking => String::new(),
        };
        if !message.is_empty() {
            paragraph(ui, text(message).weight(NORMAL).line_height(1.4).wrap(width, 5));
        }
        match self.updates.status {
            UpdateStatus::Downloading => {
                ui.add_space(8.0);
                let bar = block(ui, 12.0);
                ui.painter().rect_filled(bar, 6.0, SURFACE);
                let done = bar.width() * self.updates.progress as f32 / 100.0;
                ui.painter().rect_filled(bar.with_max_x(bar.left() + done), 6.0, PRIMARY);
                return Next::Stay;
            }
            UpdateStatus::Installing => return Next::Stay,
            UpdateStatus::Failed => gap(ui),
            UpdateStatus::Idle | UpdateStatus::Checking => {}
        }
        let has_failed = self.updates.status == UpdateStatus::Failed;
        let row = block(ui, 42.0);
        let install = if has_failed { "Reintentar" } else { "Actualizar" };
        let install = button(install, Look::Filled).size(42.0, LG);
        let (is_accepted, left) = install.show_right(ui, &mut self.images, row.right_center());
        if is_accepted {
            self.start_update();
        }
        let later = button("Más tarde", Look::Default).size(42.0, LG);
        let right = pos2(left - 16.0, row.center().y);
        if later.show_right(ui, &mut self.images, right).0 { Next::Close } else { Next::Stay }
    }

    // ---- Playlists ----

    /// Draws the form with the name and the visibility of a playlist.
    fn edit_playlist_content(
        &mut self,
        ui: &mut Ui,
        playlist: Option<Playlist>,
        name: &mut String,
        public: &mut bool,
        busy: &mut bool,
    ) -> Next {
        labeled_input(ui, "Nombre de la lista", input(name, "playlist-name").focus(), LG);
        gap(ui);
        let row = block(ui, 30.0);
        let place = Rect::from_min_size(row.min, vec2(56.0, 30.0));
        let label = text("Visible para toda la familia");
        let label = label.paint(ui, pos2(place.right() + 12.0, row.center().y), Align2::LEFT_CENTER);
        let is_clicked = clickable(ui, label, "playlist-public-label").clicked();
        if switch(ui, place, *public, "playlist-public") || is_clicked {
            *public = !*public;
        }
        gap(ui);
        let is_complete = !name.trim().is_empty();
        let action = if playlist.is_some() { "Guardar" } else { "Crear" };
        let is_confirmed = is_complete && !*busy && ui.input(|input| input.key_pressed(Key::Enter));
        let answer = self.answers(ui, action, Look::Filled, is_complete, *busy);
        if answer == Some(true) || is_confirmed {
            *busy = true;
            self.save_playlist(playlist, name.trim().to_owned(), *public);
        }
        if answer == Some(false) { Next::Close } else { Next::Stay }
    }

    /// Creates a playlist or changes one.
    fn save_playlist(&mut self, playlist: Option<Playlist>, name: String, public: bool) {
        let is_new = playlist.is_none();
        let shown_name = name.clone();
        self.request(
            move |client| match playlist {
                Some(playlist) => {
                    let playlist = Playlist { name, public, ..playlist };
                    library::update_playlist(client, &playlist)?;
                    Ok(playlist.id)
                }
                None => library::create_playlist(client, &name, public),
            },
            move |app, answer| match answer {
                Ok(id) => {
                    app.dialog = None;
                    app.expire_playlists(&id);
                    if is_new {
                        let message = format!("Lista «{shown_name}» creada");
                        app.toast(ToastKind::Success, message);
                    }
                }
                Err(_) => app.playlist_failed(),
            },
        );
    }

    /// Asks for a picture and uses it for a playlist.
    pub(super) fn choose_playlist_image(&mut self, id: String) {
        self.spawn(
            || {
                let dialog = rfd::FileDialog::new().set_title("Imagen de la lista");
                let kinds = ["jpg", "jpeg", "png", "webp", "gif"];
                let path = dialog.add_filter("Imágenes", &kinds).pick_file()?;
                Some(picture_to_send(&path))
            },
            move |app, picture| match picture {
                Some(Ok((kind, picture))) => app.set_playlist_image(id, kind, picture),
                Some(Err(error)) => {
                    eprintln!("The picture couldn't be read: {error}");
                    app.toast(ToastKind::Error, "No se ha podido abrir la imagen.");
                }
                None => {}
            },
        );
    }

    /// Changes the picture of a playlist.
    fn set_playlist_image(&mut self, id: String, kind: &'static str, picture: Vec<u8>) {
        let changed = id.clone();
        self.request(
            move |client| library::set_playlist_image(client, &id, kind, &picture),
            move |app, answer| match answer {
                Ok(()) => {
                    app.expire_playlists(&changed);
                    app.toast(ToastKind::Success, "Imagen cambiada");
                }
                Err(_) => app.toast(ToastKind::Error, NOT_SAVED),
            },
        );
    }

    /// Deletes a playlist, leaving its page if it's the one on screen.
    fn delete_playlist(&mut self, id: String) {
        let deleted = id.clone();
        self.request(
            move |client| library::delete_playlist(client, &id),
            move |app, answer| {
                if answer.is_err() {
                    return app.playlist_failed();
                }
                app.dialog = None;
                if app.visit().route == Route::Playlist(deleted.clone()) {
                    app.open(Route::Playlists);
                }
                app.expire_playlists(&deleted);
            },
        );
    }

    /// Tells that a playlist couldn't be changed, and lets the user try again.
    fn playlist_failed(&mut self) {
        self.toast(ToastKind::Error, NOT_SAVED);
        if let Some(
            Dialog::EditPlaylist { busy, .. }
            | Dialog::DeletePlaylist { busy, .. }
            | Dialog::AddToPlaylist { busy, .. },
        ) = &mut self.dialog
        {
            *busy = false;
        }
    }

    /// Draws the playlists that the user can change.
    fn add_to_playlist_content(
        &mut self,
        ui: &mut Ui,
        load: &LoadIds,
        words: &mut String,
        busy: &mut bool,
    ) {
        let user = self.client.as_ref().map(|client| client.session().user_id);
        let is_own = |playlist: &Playlist| Some(&playlist.owner_id) == user.as_ref();
        let mut playlists = filter_playlists(&self.playlists(), words);
        playlists.retain(|playlist| !playlist.smart && self.can_edit(playlist));
        playlists.sort_by_key(|playlist| !is_own(playlist));

        let place = block(ui, 50.0);
        let field = input(words, "playlist-search").font(XL).focus();
        field.placeholder("Busca una lista o escribe el nombre de una nueva").show(ui, place);
        ui.add_space(12.0);
        let new_name = words.trim().to_owned();
        let height = self.ctx.content_rect().height() * 0.5;
        let mut chosen: Option<(Option<String>, String)> = None;
        ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| {
            if *busy {
                ui.set_opacity(0.6);
            }
            if !new_name.is_empty() {
                let label = format!("Crear «{new_name}»");
                if self.playlist_row(ui, None, &label) && !*busy {
                    chosen = Some((None, new_name.clone()));
                }
            }
            for playlist in &playlists {
                if self.playlist_row(ui, Some(playlist), &playlist.name) && !*busy {
                    chosen = Some((Some(playlist.id.clone()), playlist.name.clone()));
                }
            }
        });
        if let Some((id, name)) = chosen {
            *busy = true;
            self.add_songs(id, name, Arc::clone(load));
        }
    }

    /// Draws a playlist to choose, or the one to create. Returns true if it was clicked.
    fn playlist_row(&mut self, ui: &mut Ui, playlist: Option<&Playlist>, label: &str) -> bool {
        let row = block(ui, 60.8);
        ui.add_space(4.0);
        if !ui.is_rect_visible(row) {
            return false;
        }
        let response = clickable(ui, row, playlist.map_or("", |playlist| &playlist.id));
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(row, 8.0, SELECTED);
        }
        focus_ring(ui, &response, row, 8.0);
        let corner = row.min + vec2(6.4, 6.4);
        let cover = Rect::from_min_size(corner, vec2(48.0, 48.0));
        let mut right = row.right() - 6.4;
        if let Some(playlist) = playlist {
            self.images.cover(ui, cover, 4.0, &playlist.image_id, Icon::Playlist, 1.0);
            let songs = count(playlist.song_count as usize, "canción", "canciones");
            let songs = text(songs).size(SM).weight(NORMAL).color(MUTED);
            let end = pos2(right, row.center().y);
            right = songs.paint(ui, end, Align2::RIGHT_CENTER).left() - 12.0;
        } else {
            ui.painter().rect_filled(cover, 8.0, PRIMARY);
            let icon = Rect::from_center_size(cover.center(), vec2(18.0, 18.0));
            self.images.icon(ui, icon, Icon::Add, ON_PRIMARY, false);
        }
        let start = pos2(cover.right() + 12.0, row.center().y);
        let label = text(label).weight(NORMAL).elide(right - start.x);
        label.paint(ui, start, Align2::LEFT_CENTER);
        response.clicked()
    }

    /// Adds to a playlist the songs that it doesn't have yet, creating it if needed.
    pub(super) fn add_songs(&mut self, id: Option<String>, name: String, load: LoadIds) {
        let new_name = name.clone();
        self.request(
            move |client| {
                let songs = load(client)?;
                let id = match id {
                    Some(id) => id,
                    None => library::create_playlist(client, &new_name, true)?,
                };
                let added = library::add_to_playlist(client, &id, &songs)?;
                Ok((id, added))
            },
            move |app, answer| match answer {
                Ok((id, added)) => {
                    if matches!(app.dialog, Some(Dialog::AddToPlaylist { .. })) {
                        app.dialog = None;
                    }
                    app.expire_playlists(&id);
                    let used = &mut app.settings.used_playlists;
                    used.retain(|other| *other != id);
                    used.insert(0, id);
                    used.truncate(REMEMBERED);
                    match added {
                        0 => app.toast(ToastKind::Info, format!("Ya estaba en «{name}»")),
                        _ => {
                            let songs = count(added, "canción añadida", "canciones añadidas");
                            app.toast(ToastKind::Success, format!("{songs} a «{name}»"));
                        }
                    }
                }
                Err(_) => app.playlist_failed(),
            },
        );
    }

    // ---- Lyrics ----

    /// Draws the search of lyrics: the fields, what was found and how it looks.
    fn search_lyrics_content(&mut self, ui: &mut Ui, search: &mut LyricsSearch) -> Next {
        let now = ui.input(|input| input.time);
        let fields = block(ui, 72.2);
        let half = (fields.width() - 16.0) / 2.0;
        let mut has_changed = false;
        for (index, (label, value)) in
            [("Nombre", &mut search.name), ("Artista", &mut search.artist)].into_iter().enumerate()
        {
            let corner = fields.min + vec2((half + 16.0) * index as f32, 0.0);
            let place = Rect::from_min_size(corner, vec2(half, fields.height()));
            let field = input(value, ("lyrics-search", index));
            let field = if index == 0 { field.focus() } else { field };
            part(ui, place, label, |ui| {
                has_changed |= labeled_input(ui, label, field, LG).changed();
            });
        }
        if has_changed {
            search.search_at = Some(now + TYPING_SECONDS);
        }
        match search.search_at {
            Some(moment) if moment <= now => self.start_lyrics_search(search),
            Some(moment) => ui.request_repaint_after(Duration::from_secs_f64(moment - now)),
            None => {}
        }

        ui.add_space(12.0);
        let body = block(ui, (self.ctx.content_rect().height() - 330.0).clamp(160.0, 400.0));
        let stroke = Stroke::new(1.0, BORDER);
        ui.painter().hline(body.x_range(), body.top(), stroke);
        ui.painter().hline(body.x_range(), body.bottom(), stroke);
        let body = body.shrink2(vec2(0.0, 12.0));
        let has_choice = search.chosen.is_some();
        let list = if has_choice { body.with_max_x(body.left() + half) } else { body };
        part(ui, list, "found", |ui| {
            if search.loading {
                spinner(ui, list.center(), 32.0, FOREGROUND);
                return;
            }
            if search.results.is_empty() {
                let message = text("Sin resultados").color(MUTED);
                message.paint(ui, list.center(), Align2::CENTER_CENTER);
            }
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for (index, found) in search.results.iter().enumerate() {
                    if lyrics_row(ui, found, index, search.chosen == Some(index)) {
                        search.chosen = Some(index);
                    }
                }
            });
        });
        let chosen = search.chosen.and_then(|index| search.results.get(index)).cloned();
        if let Some(found) = &chosen {
            let preview = body.with_min_x(body.right() - half);
            part(ui, preview, "preview", |ui| {
                let area = ScrollArea::vertical().id_salt(search.chosen).auto_shrink(false);
                area.show(ui, |ui| {
                    let width = ui.available_width() - 16.0;
                    for line in &found.lyrics.lines {
                        let line = text(&line.text).size(XXL).weight(SEMIBOLD).line_height(1.2);
                        paragraph(ui, line.wrap(width, usize::MAX));
                        ui.add_space(20.0);
                    }
                });
            });
        }

        ui.add_space(12.0);
        let row = block(ui, 42.0);
        let mut right = row.right_center();
        let confirm = button("Confirmar", Look::Filled).size(42.0, MD).enabled(has_choice);
        let (is_confirmed, left) = confirm.show_right(ui, &mut self.images, right);
        right.x = left - 16.0;
        let export = button("Exportar letras", Look::Default).size(42.0, MD).enabled(has_choice);
        let (is_exported, left) = export.show_right(ui, &mut self.images, right);
        right.x = left - 16.0;
        let cancel = button("Cancelar", Look::Default).size(42.0, MD);
        let (is_cancelled, _) = cancel.show_right(ui, &mut self.images, right);
        if let Some(found) = chosen {
            if is_exported {
                let kind = if found.lyrics.synced { "lrc" } else { "txt" };
                self.export_lyrics(&found.name, &found.artist, kind, found.lyrics.to_file(0));
            }
            if is_confirmed {
                self.lyrics.replace(Some(found.lyrics));
            }
        }
        if is_cancelled || is_confirmed { Next::Close } else { Next::Stay }
    }

    /// Searches what is written in the fields.
    fn start_lyrics_search(&mut self, search: &mut LyricsSearch) {
        search.search_at = None;
        search.loading = true;
        search.number += 1;
        let (name, artist, number) = (search.name.clone(), search.artist.clone(), search.number);
        self.request(
            move |client| Ok(search_lyrics(client, &name, &artist)),
            move |app, answer| {
                if let Some(Dialog::SearchLyrics(search)) = &mut app.dialog
                    && search.number == number
                {
                    search.loading = false;
                    search.chosen = None;
                    search.results = answer.unwrap_or_default();
                }
            },
        );
    }
}

/// Draws lyrics found in the search. Returns true if they were clicked.
fn lyrics_row(ui: &mut Ui, found: &LyricMatch, index: usize, is_chosen: bool) -> bool {
    let all = block(ui, 70.0);
    let row = all.with_max_x(all.right() - 16.0);
    ui.add_space(8.0);
    let response = clickable(ui, row, index);
    let is_hot = response.hovered() || response.has_focus();
    let color = match (is_chosen, is_hot) {
        (true, _) => alpha(PRIMARY, if is_hot { 0.4 } else { 0.3 }),
        (false, true) => SURFACE,
        (false, false) => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(row, 5.0, color);
    let width = row.width() - 16.0;
    let kind = if found.lyrics.synced { "Sincronizada" } else { "Sin sincronizar" };
    for (line, content) in [
        text(&found.name).size(MD).weight(SEMIBOLD),
        text(&found.artist).weight(NORMAL).color(MUTED),
        text(joined(&["LRCLIB", kind])).size(SM).weight(NORMAL).color(MUTED),
    ]
    .into_iter()
    .enumerate()
    {
        let corner = row.min + vec2(8.0, 7.0 + 18.6 * line as f32);
        content.elide(width).paint(ui, corner, Align2::LEFT_TOP);
    }
    if is_hot {
        ui.painter().rect_stroke(row, 5.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    }
    response.clicked()
}
