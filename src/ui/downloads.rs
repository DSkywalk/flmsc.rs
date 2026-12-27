//! Downloads in the interface: their marks, their buttons and what is known without the server.

use super::app::{App, Params, Route, ToastKind};
use super::data::{Data, Key};
use super::dialogs::Dialog;
use super::icons::Icon;
use super::images::Images;
use super::kit::{clickable, focus_ring, icon_button, size, tooltip};
use super::menus::{Item, divider, item};
use super::theme::*;
use crate::api::library;
use crate::downloads::{Download, Library, Progress, album_path, playlist_path};
use crate::model::{Album, Artist, Playlist, Song};
use crate::rules::quality::Quality;
use crate::rules::special_albums::{normalize_text, without_special_albums};
use eframe::egui::{Color32, Pos2, Rect, Stroke, Ui, Vec2, pos2, vec2};
use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;
use std::sync::Arc;

/// Downloaded songs of an album.
#[derive(Default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub image_id: String,
    /// In the order of the album.
    pub songs: Vec<Arc<Download>>,
}

/// What is downloaded, ready for the lists; it's prepared again only when something changes.
#[derive(Default)]
pub struct Local {
    library: Arc<Library>,
    /// The last one downloaded goes first.
    pub songs: Vec<Song>,
    /// All the albums, A-Z.
    pub groups: Vec<Group>,
    /// Albums for the lists: without the special ones, A-Z.
    pub albums: Vec<Album>,
    /// The same albums, the last one downloaded first.
    pub recent_albums: Vec<Album>,
    /// Artists of those albums, A-Z.
    pub artists: Vec<Artist>,
}

impl Local {
    /// Prepares the lists.
    pub fn new(library: &Arc<Library>) -> Self {
        let mut groups: HashMap<&str, Group> = HashMap::new();
        for download in &library.songs {
            let song = &download.song;
            let key = if song.album_id.is_empty() { &song.album } else { &song.album_id };
            let group = groups.entry(key).or_insert_with(|| Group {
                id: song.album_id.clone(),
                name: song.album.clone(),
                artist: song.album_artist.clone(),
                image_id: song.album_id.clone(),
                songs: Vec::new(),
            });
            group.songs.push(Arc::clone(download));
        }
        let mut groups: Vec<Group> = groups.into_values().collect();
        for group in &mut groups {
            group.songs.sort_by_cached_key(|download| {
                let song = &download.song;
                (song.disc, song.track, normalize_text(&song.name))
            });
        }
        groups.sort_by_cached_key(|group| (normalize_text(&group.name), group.id.clone()));

        let albums = without_special_albums(groups.iter().map(Group::album).collect());
        let mut seen = HashSet::new();
        let newest = library.songs.iter().rev().map(|download| download.song.album_id.as_str());
        let newest = newest.filter(|id| seen.insert(*id));
        let recent_albums =
            newest.filter_map(|id| albums.iter().find(|album| album.id == id)).cloned().collect();
        let mut artists: Vec<Artist> = Vec::new();
        for artist in albums.iter().filter_map(|album| album.album_artists.first()) {
            if !artists.iter().any(|other| other.id == artist.id) {
                let (id, name) = (artist.id.clone(), artist.name.clone());
                artists.push(Artist { image_id: id.clone(), id, name, ..Artist::default() });
            }
        }
        artists.sort_by_cached_key(|artist| normalize_text(&artist.name));
        Self {
            library: Arc::clone(library),
            songs: library.songs.iter().rev().map(|download| download.song.clone()).collect(),
            groups,
            albums,
            recent_albums,
            artists,
        }
    }

    /// Whether it was made with this list of downloads.
    pub fn is_of(&self, library: &Arc<Library>) -> bool {
        Arc::ptr_eq(&self.library, library)
    }

    /// Downloaded songs of an album, in order.
    pub fn album(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|group| !id.is_empty() && group.id == id)
    }

    /// Downloaded songs of the albums, the last one downloaded first.
    pub fn songs_by_album(&self) -> Vec<Song> {
        let groups = self.recent_albums.iter().filter_map(|album| self.album(&album.id));
        groups.flat_map(|group| &group.songs).map(|download| download.song.clone()).collect()
    }

    /// Downloaded songs of a playlist, in order.
    pub fn playlist_songs(&self, id: &str) -> Vec<Song> {
        let ids = self.library.playlist(id).map_or(&[][..], |saved| &saved.songs);
        let songs = ids.iter().filter_map(|id| self.library.get(id));
        let of_playlist = |song: &Song| Song { playlist_id: Some(id.to_owned()), ..song.clone() };
        songs.map(|download| of_playlist(&download.song)).collect()
    }

    /// Answers instead of the server when it can't be reached, if there is something to show.
    pub fn answer(&self, key: &Key) -> Option<Data> {
        match key {
            Key::Album(id) => {
                let group = self.album(id)?;
                let songs = group.songs.iter().map(|download| download.song.clone()).collect();
                Some(Data::Album(Box::new(Album { songs, ..group.album() })))
            }
            Key::Playlist(id) => {
                let playlist = self.library.playlist(id)?.playlist.clone();
                Some(Data::Playlist(playlist, self.playlist_songs(id)))
            }
            Key::Playlists if !self.library.playlists.is_empty() => {
                let saved = self.library.playlists.iter().map(|saved| saved.playlist.clone());
                Some(Data::Playlists(saved.collect()))
            }
            _ => None,
        }
    }
}

impl Group {
    /// What is known about the album.
    fn album(&self) -> Album {
        Album {
            id: self.id.clone(),
            name: self.name.clone(),
            album_artist: self.artist.clone(),
            album_artists: self.songs[0].song.album_artists.clone(),
            image_id: self.image_id.clone(),
            song_count: self.songs.len() as u32,
            duration: self.songs.iter().map(|download| download.song.duration).sum(),
            ..Album::default()
        }
    }
}

/// What the button of the downloads does.
pub fn download_label(progress: Option<Progress>) -> &'static str {
    match progress {
        None => "Descargar",
        Some(Progress::Done) => "Borrar descarga",
        Some(_) => "Cancelar la descarga",
    }
}

/// Draws the mark of what is downloaded: a circle with an arrow, and a ring while it's arriving.
///
/// * `size` - Diameter, with the ring.
/// * `colors` - Colours of the circle and of the arrow.
pub fn draw_badge(
    ui: &Ui,
    images: &mut Images,
    center: Pos2,
    size: f32,
    progress: Progress,
    colors: (Color32, Color32),
) {
    let (fill, arrow) = colors;
    let mut radius = size / 2.0;
    if progress != Progress::Done {
        let stroke = (size / 9.0).max(1.5);
        let ring = radius - stroke / 2.0;
        ui.painter().circle_stroke(center, ring, Stroke::new(stroke, alpha(fill, 0.3)));
        if let Progress::Part(part) = progress {
            let steps = (part * 48.0).ceil().max(1.0);
            let point =
                |step: f32| center + ring * Vec2::angled(TAU * (part * step / steps - 0.25));
            let arc: Vec<Pos2> = (0..=steps as usize).map(|step| point(step as f32)).collect();
            ui.painter().line(arc, Stroke::new(stroke, fill));
        }
        radius -= stroke * 1.8;
    }
    ui.painter().circle_filled(center, radius, fill);
    let side = radius * 1.5;
    images.icon(ui, Rect::from_center_size(center, vec2(side, side)), Icon::ArrowDown, arrow, true);
}

impl App {
    /// Notes how the downloads are now, and tells their problems.
    pub(super) fn follow_downloads(&mut self) {
        self.saved = self.downloads.snapshot();
        if !self.local.is_of(&self.saved.library) {
            self.local = Arc::new(Local::new(&self.saved.library));
        }
        if let Some(problem) = self.downloads.take_notice() {
            self.toast(ToastKind::Error, problem);
        }
    }

    /// Uses what the server has just said about the downloaded songs.
    pub(super) fn refresh_downloads(&self, data: &Data) {
        let songs = match data {
            Data::Album(album) => &album.songs,
            Data::Playlist(_, songs) => songs,
            _ => return,
        };
        for song in songs {
            self.downloads.update_song(&song.id, |old| old.clone_from(song));
        }
    }

    /// Saves the new order of a playlist, if it's downloaded.
    pub(super) fn keep_playlist_order(&self, key: &Key) {
        if let Some(Data::Playlist(playlist, songs)) = self.cache.peek(key).as_deref()
            && self.saved.library.playlist(&playlist.id).is_some()
        {
            let ids = songs.iter().map(|song| song.id.clone()).collect();
            self.downloads.save_playlist(playlist.clone(), ids);
        }
    }

    // ---- Actions ----

    /// Downloads songs in the folders of their albums.
    pub(super) fn download_songs(&self, songs: &[Song]) {
        let songs = songs.iter().map(|song| (song.clone(), album_path(song)));
        self.downloads.add(songs.collect());
    }

    /// Downloads a playlist in its own folder.
    fn download_playlist(&self, playlist: &Playlist, songs: &[Song]) {
        let ids = songs.iter().map(|song| song.id.clone()).collect();
        self.downloads.save_playlist(playlist.clone(), ids);
        let place = |(index, song): (usize, &Song)| {
            (song.clone(), playlist_path(&playlist.name, index + 1, song))
        };
        self.downloads.add(songs.iter().enumerate().map(place).collect());
    }

    /// Asks before deleting several downloads.
    ///
    /// * `playlist` - Playlist to forget with them.
    pub(super) fn ask_delete_downloads(
        &mut self,
        name: &str,
        ids: HashSet<String>,
        playlist: Option<String>,
    ) {
        self.dialog = Some(Dialog::DeleteDownloads { name: name.into(), ids, playlist });
    }

    /// Downloads a song, or cancels or deletes its download.
    pub(super) fn toggle_download(&self, song: &Song) {
        if self.saved.progress([song.id.as_str()]).is_none() {
            self.download_songs(std::slice::from_ref(song));
        } else {
            self.downloads.delete(&HashSet::from([song.id.clone()]));
        }
    }

    /// Does what the button of the downloads of an album says.
    pub(super) fn toggle_album_download(&mut self, name: &str, songs: &[Song]) {
        let ids = songs.iter().map(|song| song.id.clone()).collect();
        match self.saved.progress(songs.iter().map(|song| song.id.as_str())) {
            None => self.download_songs(songs),
            Some(Progress::Done) => self.ask_delete_downloads(name, ids, None),
            Some(_) => self.downloads.cancel(&ids),
        }
    }

    /// Does what the button of the downloads of a playlist says.
    pub(super) fn toggle_playlist_download(&mut self, playlist: &Playlist, songs: &[Song]) {
        let ids: HashSet<String> = songs.iter().map(|song| song.id.clone()).collect();
        match self.saved.progress(songs.iter().map(|song| song.id.as_str())) {
            None => self.download_playlist(playlist, songs),
            Some(Progress::Done) => {
                self.ask_delete_downloads(&playlist.name, ids, Some(playlist.id.clone()));
            }
            Some(_) => {
                self.downloads.cancel(&ids);
                self.downloads.forget_playlist(&playlist.id);
            }
        }
    }

    /// Compresses songs and shows how it goes.
    pub(super) fn compress(&mut self, ids: &[String]) {
        self.downloads.compress(ids.iter().map(String::as_str));
        if self.visit().route != Route::Downloads {
            self.open_with(Route::Downloads, Params::default());
        }
    }

    // ---- Menus ----

    /// Entry that compresses songs or recovers their quality, if it makes sense.
    fn quality_item(&self, songs: &[Arc<Download>]) -> Option<Item> {
        let ids: Vec<String> = songs.iter().map(|download| download.song.id.clone()).collect();
        let is_busy = |id: &String| {
            self.saved.compression(id).is_some()
                || self.saved.progress([id.as_str()]) != Some(Progress::Done)
        };
        if ids.is_empty() || ids.iter().any(is_busy) {
            return None;
        }
        if songs.iter().all(|download| download.compressed) {
            // The mark of the original, as in Android.
            let songs: Vec<Song> = songs.iter().map(|download| download.song.clone()).collect();
            let icon = match Quality::of_album(&songs) {
                Some(Quality::High) => Icon::QualityHigh,
                _ => Icon::QualityCd,
            };
            return Some(item(icon, "Restaurar calidad", move |app| {
                app.downloads.restore(ids.iter().map(String::as_str));
            }));
        }
        songs
            .iter()
            .any(|download| download.can_compress())
            .then(|| item(Icon::Compress, "Ahorrar espacio", move |app| app.compress(&ids)))
    }

    /// Entries of the menu of a song about its download.
    pub(super) fn song_download_items(&self, song: &Song) -> Vec<Item> {
        let saved = self.saved.library.get(&song.id).cloned();
        let mut items: Vec<Item> = self.quality_item(saved.as_slice()).into_iter().collect();
        let progress = self.saved.progress([song.id.as_str()]);
        let icon = match progress {
            None => Icon::Download,
            Some(Progress::Done) => Icon::Delete,
            Some(_) => Icon::Close,
        };
        let song = song.clone();
        items.push(item(icon, download_label(progress), move |app| app.toggle_download(&song)));
        items
    }

    /// Entries of the menu of an album about its downloads.
    pub(super) fn album_download_items(&self, album: &Album) -> Vec<Item> {
        let mut items = vec![divider()];
        let waiting = self.saved.queue.iter().map(|waiting| &waiting.song);
        let waiting: HashSet<String> = waiting
            .filter(|song| song.album_id == album.id)
            .map(|song| song.id.clone())
            .collect();
        if !waiting.is_empty() {
            items.push(item(Icon::Close, "Cancelar la descarga", move |app| {
                app.downloads.cancel(&waiting);
            }));
            return items;
        }
        if !self.saved.library.has_album(&album.id, album.song_count.max(1)) {
            let id = album.id.clone();
            items.push(item(Icon::Download, "Descargar", move |app| {
                app.with_songs(
                    move |client| library::album_songs(client, &id),
                    |app, songs| app.download_songs(&songs),
                );
            }));
        }
        if let Some(group) = self.local.album(&album.id) {
            items.extend(self.quality_item(&group.songs));
            let ids = group.songs.iter().map(|download| download.song.id.clone()).collect();
            let name = album.name.clone();
            items.push(item(Icon::Delete, "Borrar descarga", move |app| {
                app.ask_delete_downloads(&name, ids, None);
            }));
        }
        items
    }

    /// Entry of the menu of a playlist about its download.
    pub(super) fn playlist_download_item(&self, playlist: &Playlist) -> Item {
        let id = playlist.id.clone();
        let Some(saved) = self.saved.library.playlist(&id) else {
            return item(Icon::Download, "Descargar", move |app| {
                app.request(
                    move |client| library::playlist(client, &id),
                    |app, answer| match answer {
                        Ok((playlist, songs)) => app.download_playlist(&playlist, &songs),
                        Err(_) => app.toast(ToastKind::Error, super::app::NO_CONNECTION),
                    },
                );
            });
        };
        let ids: HashSet<String> = saved.songs.iter().cloned().collect();
        let name = playlist.name.clone();
        item(Icon::Delete, "Borrar descarga", move |app| {
            app.ask_delete_downloads(&name, ids, Some(id));
        })
    }

    // ---- Marks ----

    /// Draws the mark of a downloaded song before a text. Returns the width it takes.
    ///
    /// * `left` - Middle of the left side of the text.
    pub(super) fn song_badge(&mut self, ui: &Ui, left: Pos2, id: &str) -> f32 {
        const SIZE: f32 = 14.0;
        let Some(progress) = self.saved.progress([id]) else {
            return 0.0;
        };
        let center = left + vec2(SIZE / 2.0, 0.0);
        draw_badge(ui, &mut self.images, center, SIZE, progress, (PRIMARY, ON_PRIMARY));
        SIZE + 5.0
    }

    /// Draws the mark of a downloaded album or playlist in the corner of its card.
    pub(super) fn card_badge(&mut self, ui: &Ui, card: Rect, progress: Progress) {
        if ui.is_rect_visible(card) {
            let center = pos2(card.right() - 19.0, card.top() + 19.0);
            ui.painter().circle_filled(center, 13.0, alpha(BACKGROUND, 0.75));
            let colors = match progress {
                Progress::Done => (Color32::TRANSPARENT, FOREGROUND),
                _ => (PRIMARY, ON_PRIMARY),
            };
            draw_badge(ui, &mut self.images, center, 22.0, progress, colors);
        }
    }

    /// Draws the button that downloads the song being played.
    pub(super) fn download_button(&mut self, ui: &Ui, rect: Rect) {
        let Some(song) = self.now.song.clone() else {
            icon_button(Icon::Download, "").enabled(false).show(ui, &mut self.images, rect);
            return;
        };
        let progress = self.saved.progress([song.id.as_str()]);
        let label = download_label(progress);
        let Some(progress) = progress else {
            if icon_button(Icon::Download, label).show(ui, &mut self.images, rect) {
                self.toggle_download(&song);
            }
            return;
        };
        let response = clickable(ui, rect, "bar-download");
        if response.hovered() {
            ui.painter().rect_filled(rect, rect.height() / 2.0, SELECTED);
        }
        let colors = (PRIMARY, ON_PRIMARY);
        draw_badge(ui, &mut self.images, rect.center(), 20.0, progress, colors);
        focus_ring(ui, &response, rect, rect.height() / 2.0);
        if tooltip(response, label).clicked() {
            self.toggle_download(&song);
        }
    }
}

/// Describes some downloads: size and types of file.
pub fn describe(songs: &[Arc<Download>]) -> String {
    let mut formats: Vec<&str> = songs.iter().map(|download| download.format.as_str()).collect();
    formats.sort_unstable();
    formats.dedup();
    let total = songs.iter().map(|download| download.size).sum();
    format!("{} · {}", size(total), formats.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_downloaded_answers_nothing() {
        let local = Local::default();
        assert!(local.answer(&Key::Album("a".into())).is_none());
        assert!(local.answer(&Key::Playlists).is_none());
    }
}
