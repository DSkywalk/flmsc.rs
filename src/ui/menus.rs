//! Menus of the right button: only what anybody can use.

use super::app::{App, Route};
use super::icons::Icon;
use super::kit::{stars, switch, text};
use super::theme::*;
use crate::api::ApiError;
use crate::api::client::Client;
use crate::api::library::{self, ItemKind};
use crate::model::{Album, Artist, Playlist, Song};
use crate::player::queue::{Entry, Play};
use eframe::egui::{
    Align2, Area, CursorIcon, Id, Key, Order, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    pos2, vec2,
};
use std::sync::Arc;

/// Width of the menus.
const WIDTH: f32 = 304.0;

/// Height of an entry with one line of text.
const ROW: f32 = 34.2;

/// Width of a menu with switches, and height of these, for their explanations.
const WIDE: f32 = 354.0;
const SWITCH_ROW: f32 = 54.0;

/// Playlists offered to add something without opening the list of all of them.
const USED_PLAYLISTS: usize = 2;

/// What the automatic DJ does.
pub const DJ_ABOUT: &str = "Continúa la cola con canciones similares";

/// What a menu is about.
#[derive(Clone, Debug)]
pub enum Target {
    Song(Song),
    /// A song seen in the playlist with this id.
    PlaylistSong(Song, String),
    Queue(Entry),
    Album(Album),
    Artist(Artist),
    Playlist(Playlist),
    /// Outputs of sound.
    Devices,
    /// The whole queue.
    QueueOptions,
}

/// A menu on screen.
pub struct Menu {
    target: Target,
    position: Pos2,
    /// Entry chosen with the arrows of the keyboard.
    chosen: Option<usize>,
    /// It was opened in this same frame, so the click that did it must not close it.
    is_new: bool,
}

/// What an entry of a menu does.
enum Action {
    /// Shows the stars of the song with this id.
    Rate(String, u8),
    Run(Box<dyn FnOnce(&mut App)>),
    /// Turns something on or off without closing the menu.
    Switch { about: &'static str, on: bool, run: fn(&mut App) },
    /// Line between groups.
    Divider,
}

/// Entry of a menu.
pub struct Item {
    icon: Option<Icon>,
    label: String,
    action: Action,
    /// Marks the choice in use.
    selected: bool,
}

/// Creates an entry that does something.
pub fn item(icon: Icon, label: &str, run: impl FnOnce(&mut App) + 'static) -> Item {
    let action = Action::Run(Box::new(run));
    Item { icon: Some(icon), label: label.into(), action, selected: false }
}

/// Creates the entry with the stars of a song.
fn rating(id: &str, value: u8) -> Item {
    let action = Action::Rate(id.into(), value);
    Item { icon: Some(Icon::Star), label: "Valoración".into(), action, selected: false }
}

/// Creates a line between groups.
pub fn divider() -> Item {
    Item { icon: None, label: String::new(), action: Action::Divider, selected: false }
}

/// Draws an entry with a switch and its explanation. Returns true if the switch was clicked.
fn draw_switch(ui: &Ui, row: Rect, label: &str, about: &str, on: bool) -> bool {
    let left = row.left() + 12.0;
    let middle = row.center().y;
    let place = Align2::RIGHT_CENTER.anchor_size(pos2(row.right() - 12.0, middle), vec2(44.0, 24.0));
    let width = place.left() - left - 8.0;
    let label = text(label).size(MD).weight(NORMAL).elide(width);
    label.paint(ui, pos2(left, middle - 1.0), Align2::LEFT_BOTTOM);
    let about = text(about).size(SM).weight(NORMAL).color(MUTED).elide(width);
    about.paint(ui, pos2(left, middle + 1.0), Align2::LEFT_TOP);
    switch(ui, place, on, "menu-switch")
}

/// Creates the three ways of playing something.
fn plays(label: &str, play: impl Fn(&mut App, Play) + Clone + 'static) -> [Item; 3] {
    let (now, last, next) = (play.clone(), play.clone(), play);
    [
        item(Icon::Play, label, move |app| now(app, Play::Now)),
        item(Icon::PlayLast, "Añadir a la cola", move |app| last(app, Play::Last)),
        item(Icon::PlayNext, "A continuación", move |app| next(app, Play::Next)),
    ]
}

/// Asks for all the songs of an artist, without the ones of special albums.
fn artist_songs(client: &Client, id: &str) -> Result<Vec<Song>, ApiError> {
    let page = library::artist(client, id)?;
    let albums: Vec<Album> = page.discography.into_iter().chain(page.singles).collect();
    library::albums_songs(client, &albums)
}

/// Ids of some songs.
fn ids(songs: Vec<Song>) -> Vec<String> {
    songs.into_iter().map(|song| song.id).collect()
}

impl App {
    /// Opens the menu of something when it gets a click of the right button.
    pub(super) fn menu_on(&mut self, response: &Response, target: impl FnOnce() -> Target) {
        if response.secondary_clicked()
            && let Some(position) = response.interact_pointer_pos()
        {
            self.open_menu(target(), position);
        }
    }

    /// Opens a menu at a point of the window.
    pub(super) fn open_menu(&mut self, target: Target, position: Pos2) {
        self.menu = Some(Menu { target, position, chosen: None, is_new: true });
    }

    /// Opens the menu with the outputs of sound.
    pub(super) fn open_devices_menu(&mut self) {
        self.load_devices();
        if let Some(position) = self.ctx.input(|input| input.pointer.interact_pos()) {
            self.open_menu(Target::Devices, position);
        }
    }

    /// Asks the system for the outputs of sound.
    pub(super) fn load_devices(&mut self) {
        self.spawn(crate::player::engine::list_devices, |app, devices| app.devices = Some(devices));
    }

    /// Uses another output of sound; None for the one of the system.
    pub(super) fn set_device(&mut self, device: Option<String>) {
        self.settings.audio_device = device.clone();
        self.player.set_device(device);
    }

    /// Entries that add songs to a playlist: any of them, or the last ones used.
    ///
    /// * `current` - Playlist where the songs are, which isn't offered.
    /// * `load` - Gives the ids of the songs.
    fn add_to_playlist_items(
        &self,
        current: Option<&str>,
        load: impl Fn(&Client) -> Result<Vec<String>, ApiError> + Clone + Send + Sync + 'static,
    ) -> Vec<Item> {
        let load_later = load.clone();
        let mut items = vec![item(Icon::PlaylistAdd, "Añadir a una lista", move |app| {
            app.open_add_to_playlist(load_later);
        })];
        let all = self.cache.peek(&super::data::Key::Playlists);
        let Some(super::data::Data::Playlists(all)) = all.as_deref() else {
            return items;
        };
        let used = self.settings.used_playlists.iter().filter(|id| Some(id.as_str()) != current);
        let used = used.filter_map(|id| all.iter().find(|playlist| playlist.id == *id));
        let used = used.filter(|playlist| !playlist.smart && self.can_edit(playlist));
        items.extend(used.take(USED_PLAYLISTS).map(|playlist| {
            let (id, name, load) = (playlist.id.clone(), playlist.name.clone(), load.clone());
            item(Icon::Playlist, &format!("Añadir a «{name}»"), move |app| {
                app.add_songs(Some(id), name, Arc::new(load));
            })
        }));
        items
    }

    /// Entries for one song. `extra` goes before the ones of its download.
    ///
    /// * `playlist` - The one where the song is seen, if any.
    fn song_items(&self, song: &Song, playlist: Option<&str>, extra: Option<Item>) -> Vec<Item> {
        let mut items = vec![rating(&song.id, song.rating)];
        let played = song.clone();
        items.extend(plays("Reproducir sola", move |app, play| {
            app.play_songs(vec![played.clone()], None, play);
        }));
        items.push(divider());
        items.extend(self.go_to(Icon::Album, "Ir al álbum", &song.album_id, Route::Album));
        let artist = song.artists.first().map_or("", |artist| artist.id.as_str());
        items.extend(self.go_to(Icon::Artist, "Ir al artista", artist, Route::Artist));
        let id = song.id.clone();
        items.extend(self.add_to_playlist_items(playlist, move |_| Ok(vec![id.clone()])));
        items.extend(extra);
        items.extend(self.song_download_items(song));
        items
    }

    /// Entry that opens a page, unless it's the one on screen.
    fn go_to(
        &self,
        icon: Icon,
        label: &str,
        id: &str,
        route: impl FnOnce(String) -> Route,
    ) -> Option<Item> {
        let route = route(id.to_owned());
        let is_useful = !id.is_empty() && self.visit().route != route;
        is_useful.then(|| item(icon, label, move |app| app.open(route)))
    }

    /// Entry that adds or removes a favourite.
    fn favourite(kind: ItemKind, id: &str, is_favourite: bool) -> Item {
        let id = id.to_owned();
        let (icon, label) = if is_favourite {
            (Icon::Unfavourite, "Quitar de favoritos")
        } else {
            (Icon::Favourite, "Añadir a favoritos")
        };
        item(icon, label, move |app| app.set_favourite(kind, &id, !is_favourite))
    }

    /// Entries for an album.
    fn album_items(&self, album: &Album) -> Vec<Item> {
        let id = album.id.clone();
        let mut items: Vec<Item> =
            plays("Reproducir", move |app, play| app.play_album(&id, play)).into();
        let artist = album.album_artists.first().map(|artist| artist.id.clone());
        let radio = (album.id.clone(), artist.clone());
        items.push(item(Icon::Radio, "Radio del álbum", move |app| {
            app.play_radio(Some(radio.0), radio.1);
        }));
        items.push(divider());
        items.extend(self.go_to(Icon::Album, "Ir al álbum", &album.id, Route::Album));
        let artist = artist.unwrap_or_default();
        items.extend(self.go_to(Icon::Artist, "Ir al artista", &artist, Route::Artist));
        items.push(Self::favourite(ItemKind::Album, &album.id, album.favourite));
        let id = album.id.clone();
        items.extend(
            self.add_to_playlist_items(None, move |client| {
                library::album_songs(client, &id).map(ids)
        }));
        items.extend(self.album_download_items(album));
        items
    }

    /// Entries for an artist.
    fn artist_items(&self, artist: &Artist) -> Vec<Item> {
        let id = artist.id.clone();
        let mut items: Vec<Item> = plays("Reproducir", move |app, play| {
            let id = id.clone();
            app.with_songs(
                move |client| artist_songs(client, &id),
                move |app, songs| app.play_songs(songs, None, play),
            );
        })
        .into();
        let id = artist.id.clone();
        items.push(item(Icon::Radio, "Radio de artista", move |app| {
            app.play_radio(None, Some(id));
        }));
        items.push(divider());
        items.extend(self.go_to(Icon::Artist, "Ir al artista", &artist.id, Route::Artist));
        items.push(Self::favourite(ItemKind::Artist, &artist.id, artist.favourite));
        let id = artist.id.clone();
        items.extend(
            self.add_to_playlist_items(None, move |client| artist_songs(client, &id).map(ids)),
        );
        items
    }

    /// Whether the user can change a playlist.
    pub(super) fn can_edit(&self, playlist: &Playlist) -> bool {
        self.client.as_ref().is_some_and(|client| {
            let session = client.session();
            session.is_admin || session.user_id == playlist.owner_id
        })
    }

    /// Entries for a playlist.
    fn playlist_items(&self, playlist: &Playlist) -> Vec<Item> {
        let id = playlist.id.clone();
        let mut items: Vec<Item> = plays("Reproducir", move |app, play| {
            app.play_playlist(&id, play, false);
        })
        .into();
        let id = playlist.id.clone();
        items.push(item(Icon::Shuffle, "Aleatorio", move |app| {
            app.play_playlist(&id, Play::Now, true);
        }));
        items.push(divider());
        let id = playlist.id.clone();
        items.extend(self.add_to_playlist_items(Some(&playlist.id), move |client| {
            library::playlist_songs(client, &id).map(ids)
        }));
        items.push(self.playlist_download_item(playlist));
        if self.can_edit(playlist) {
            let (edited, deleted) = (playlist.clone(), playlist.clone());
            items.push(divider());
            items.push(item(Icon::Edit, "Editar lista", move |app| app.open_edit_playlist(edited)));
            let id = playlist.id.clone();
            items.push(item(Icon::Image, "Cambiar imagen", move |app| {
                app.choose_playlist_image(id);
            }));
            items.push(item(Icon::Delete, "Eliminar lista", move |app| {
                app.open_delete_playlist(deleted);
            }));
        }
        items
    }

    /// Entries with the outputs of sound.
    fn device_items(&self) -> Vec<Item> {
        let current = self.settings.audio_device.clone();
        let choice = |id: Option<String>, label: &str| Item {
            icon: None,
            label: label.into(),
            selected: id == current,
            action: Action::Run(Box::new(move |app: &mut Self| app.set_device(id))),
        };
        let mut items = vec![choice(None, "La del sistema"), divider()];
        for (id, name) in self.devices.iter().flatten() {
            items.push(choice(Some(id.clone()), name));
        }
        items
    }

    /// Entries for the whole queue.
    fn queue_items(&self) -> Vec<Item> {
        let action = Action::Switch {
            about: DJ_ABOUT,
            on: self.settings.dj,
            run: |app| app.set_dj(!app.settings.dj),
        };
        let label = "DJ automático".into();
        let mut items = vec![Item { icon: None, label, action, selected: false }];
        if self.now.song.is_some() {
            items.push(divider());
            // The big player has no place for it.
            if !self.big.open {
                let label = if self.equalizer.open { "Cerrar ecualizador" } else { "Ecualizador" };
                items.push(item(Icon::Equalizer, label, |app| {
                    app.equalizer.open = !app.equalizer.open;
                }));
            }
            items.push(item(Icon::Delete, "Vaciar cola", |app| app.player.clear()));
        }
        items
    }

    /// Whether the menu of the whole queue is open.
    pub(super) fn has_queue_menu(&self) -> bool {
        self.menu.as_ref().is_some_and(|menu| matches!(menu.target, Target::QueueOptions))
    }

    /// Entry that takes a song out of a playlist.
    fn remove_from_playlist(&self, song: &Song, playlist: &str) -> Option<Item> {
        let entry = song.playlist_item_id.clone()?;
        let all = self.cache.peek(&super::data::Key::Playlist(playlist.to_owned()))?;
        let super::data::Data::Playlist(details, _) = &*all else {
            return None;
        };
        if details.smart || !self.can_edit(details) {
            return None;
        }
        let id = playlist.to_owned();
        Some(item(Icon::Minus, "Quitar de la lista", move |app| {
            app.remove_playlist_song(&id, &entry);
        }))
    }

    /// Draws the menu that is open.
    pub(super) fn show_menu(&mut self) {
        let Some(menu) = self.menu.take() else {
            return;
        };
        let items = match &menu.target {
            Target::Song(song) => self.song_items(song, None, None),
            Target::PlaylistSong(song, playlist) => {
                self.song_items(song, Some(playlist), self.remove_from_playlist(song, playlist))
            }
            Target::Queue(entry) => {
                let key = entry.key;
                let remove = item(Icon::Minus, "Eliminar de la cola", move |app| {
                    app.player.remove(key);
                });
                self.song_items(&entry.song, None, Some(remove))
            }
            Target::Album(album) => self.album_items(album),
            Target::Artist(artist) => self.artist_items(artist),
            Target::Playlist(playlist) => self.playlist_items(playlist),
            Target::Devices => self.device_items(),
            Target::QueueOptions => self.queue_items(),
        };
        self.draw_menu(menu, items);
    }

    /// Draws the entries of a menu and does what the user chooses.
    fn draw_menu(&mut self, mut menu: Menu, items: Vec<Item>) {
        let ctx = self.ctx.clone();
        let window = ctx.content_rect();
        let height = |item: &Item| match item.action {
            Action::Divider => 9.0,
            Action::Switch { .. } => SWITCH_ROW,
            _ => ROW,
        };
        let has_switch = items.iter().any(|item| matches!(item.action, Action::Switch { .. }));
        let width = if has_switch { WIDE } else { WIDTH };
        let size = vec2(width, items.iter().map(height).sum::<f32>() + 10.0);
        // It opens to the other side when there is no room.
        let mut corner = menu.position;
        if corner.x + size.x > window.right() - 4.0 {
            corner.x = (corner.x - size.x).max(4.0);
        }
        corner.y = corner.y.min(window.bottom() - size.y - 4.0).max(4.0);

        // Behind the menu, the whole window only closes it.
        let area = Area::new(Id::unique("menu-back")).order(Order::Foreground);
        let back = area
            .fixed_pos(window.min)
            .show(&ctx, |ui| ui.allocate_exact_size(window.size(), Sense::click_and_drag()).1);
        let must_close = ctx.input(|input| {
            let clicked = input.pointer.any_pressed() && !menu.is_new;
            clicked && back.inner.contains_pointer() || input.key_pressed(Key::Escape)
        });
        self.move_choice(&mut menu, &items);
        let confirms = menu.chosen.is_some() && ctx.input(|input| input.key_pressed(Key::Enter));

        let mut chosen = confirms.then_some(menu.chosen).flatten();
        let area = Area::new(Id::unique("menu")).order(Order::Foreground).fixed_pos(corner);
        let mut rated = None;
        let response = area.show(&ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::click());
            ui.painter().add(super::dialogs::SHADOW.as_shape(rect, 8.0));
            ui.painter().rect_filled(rect, 8.0, BACKGROUND);
            ui.painter().rect_stroke(rect, 8.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
            let mut top = rect.top() + 5.0;
            for (index, item) in items.iter().enumerate() {
                if matches!(item.action, Action::Divider) {
                    let stroke = Stroke::new(1.0, BORDER);
                    ui.painter().hline(rect.shrink(5.0).x_range(), top + 4.5, stroke);
                    top += height(item);
                    continue;
                }
                let corner = pos2(rect.left() + 5.0, top);
                let row = Rect::from_min_size(corner, vec2(width - 10.0, height(item)));
                top += height(item);
                let response = ui.interact(row, Id::unique(("menu", index)), Sense::click());
                if response.hovered() {
                    menu.chosen = Some(index);
                }
                if menu.chosen == Some(index) {
                    ui.painter().rect_filled(row, 2.0, SURFACE);
                }
                if let Action::Switch { about, on, .. } = item.action {
                    let response = response.on_hover_cursor(CursorIcon::PointingHand);
                    if draw_switch(ui, row, &item.label, about, on) || response.clicked() {
                        chosen = Some(index);
                    }
                } else if let Some(rating) = self.draw_item(ui, row, item) {
                    rated = Some(rating);
                } else if response.on_hover_cursor(CursorIcon::PointingHand).clicked()
                    && !matches!(item.action, Action::Rate(..))
                {
                    chosen = Some(index);
                }
            }
        });
        ctx.move_to_top(response.response.layer_id);

        if let Some((id, value)) = rated {
            self.rate(&id, value);
            match &mut menu.target {
                Target::Song(song) | Target::PlaylistSong(song, _) => song.rating = value,
                Target::Queue(entry) => entry.song.rating = value,
                _ => {}
            }
        }
        let action = chosen.and_then(|index| items.into_iter().nth(index)).map(|item| item.action);
        let is_done = match action {
            Some(Action::Switch { run, .. }) => {
                run(self);
                false
            }
            Some(Action::Run(run)) => {
                run(self);
                true
            }
            Some(_) => true,
            None => must_close,
        };
        if !is_done && self.menu.is_none() {
            menu.is_new = false;
            self.menu = Some(menu);
        }
    }

    /// Moves the choice with the arrows of the keyboard.
    fn move_choice(&self, menu: &mut Menu, items: &[Item]) {
        let (down, up) = self
            .ctx
            .input(|input| (input.key_pressed(Key::ArrowDown), input.key_pressed(Key::ArrowUp)));
        if !down && !up {
            return;
        }
        let count = items.len();
        let mut index = menu.chosen.unwrap_or(if down { count - 1 } else { 0 });
        for _ in 0..count {
            index = (index + if down { 1 } else { count - 1 }) % count;
            if !matches!(items[index].action, Action::Divider) {
                break;
            }
        }
        menu.chosen = Some(index);
    }

    /// Draws an entry. Returns the new rating if its stars were clicked.
    fn draw_item(&mut self, ui: &Ui, row: Rect, item: &Item) -> Option<(String, u8)> {
        let y = row.center().y;
        let mut left = row.left() + 12.0;
        if let Some(icon) = item.icon {
            let place = Rect::from_center_size(pos2(left + 7.0, y), vec2(14.0, 14.0));
            self.images.icon(ui, place, icon, FOREGROUND, false);
            left += 24.0;
        }
        if item.selected {
            let mark = Rect::from_center_size(pos2(row.left() + 3.0, y), vec2(2.0, 17.0));
            ui.painter().rect_filled(mark, 1.0, PRIMARY);
        }
        text(&item.label).size(MD).weight(NORMAL).elide(row.right() - left - 8.0).paint(
            ui,
            pos2(left, y),
            Align2::LEFT_CENTER,
        );
        let Action::Rate(id, value) = &item.action else {
            return None;
        };
        let corner = pos2(row.right() - 12.0 - 110.0, y);
        let rating = stars(ui, &mut self.images, corner, 22.0, *value, true, "menu-stars")?;
        Some((id.clone(), rating))
    }
}
