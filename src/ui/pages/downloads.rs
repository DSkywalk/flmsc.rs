//! Pages of the downloads: all the songs, their files, the queue and the page without connection.

use super::settings::{group, option};
use crate::config;
use crate::downloads::{Download, Progress};
use crate::model::Song;
use crate::player::queue::Play;
use crate::ui::app::{App, Params, Route};
use crate::ui::cards::{GAP, SongList, block, card_grid};
use crate::ui::data::Key;
use crate::ui::downloads::{Group, Local, describe, draw_badge};
use crate::ui::icons::Icon;
use crate::ui::kit::{
    Look, button, clickable, count, focus_ring, icon_button, joined, size, text,
};
use crate::ui::theme::*;
use eframe::egui::{Align2, Color32, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use std::collections::HashSet;
use std::sync::Arc;

/// Widest list of downloads.
const MAX_WIDTH: f32 = 1040.0;

/// Songs of the queue shown in the settings.
const SHOWN_WAITING: usize = 10;

/// Heights of an album, of a song and of a song of the queue.
const ALBUM: f32 = 96.0;
const SONG: f32 = 56.0;
const WAITING: f32 = 48.0;

/// Width of a row where long buttons no longer fit next to the texts.
const NARROW: f32 = 560.0;

/// Songs or albums in the row of the first page.
const HOME_ITEMS: usize = 30;

/// Says how the compression of some songs goes, and the part done of the current one.
fn compression_label(percent: Option<u8>, left: usize) -> String {
    let now = percent.map_or("En cola para comprimir".into(), |now| format!("Comprimiendo {now}%"));
    if left > 1 { format!("{now} · quedan {left}") } else { now }
}

/// Describes the file of a song.
fn describe_song(download: &Download) -> String {
    let kind = if download.compressed { "Comprimido · 320 kbps" } else { &download.format };
    format!("{} · {kind}", size(download.size))
}

/// Ids of some downloads.
fn ids<'a>(songs: impl IntoIterator<Item = &'a Arc<Download>>) -> Vec<String> {
    songs.into_iter().map(|download| download.song.id.clone()).collect()
}

/// Draws a box to mark something. Returns true if it was clicked.
fn check_box(ui: &Ui, rect: Rect, on: bool, id: &str) -> bool {
    let response = clickable(ui, rect, ("check", id));
    let mark = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
    if on {
        ui.painter().rect_filled(mark, 4.0, PRIMARY);
        let point = |x: f32, y: f32| mark.min + vec2(x, y);
        let tick = vec![point(4.5, 9.5), point(7.5, 12.5), point(13.5, 6.0)];
        ui.painter().line(tick, Stroke::new(2.0, ON_PRIMARY));
    } else {
        let color = if response.hovered() { FOREGROUND } else { OUTLINE };
        ui.painter().rect_stroke(mark, 4.0, Stroke::new(1.5, color), StrokeKind::Inside);
    }
    focus_ring(ui, &response, mark.expand(2.0), 5.0);
    response.clicked()
}

/// Takes the next line of a list of downloads.
fn line(ui: &mut Ui, height: f32) -> Rect {
    let rect = block(ui, height);
    rect.with_max_x(rect.right().min(rect.left() + MAX_WIDTH))
}

impl App {
    // ---- Songs ----

    /// Draws the page with the downloaded music, the last one first, as albums or as songs.
    pub(super) fn downloaded_page(&mut self, ui: &mut Ui) {
        let local = Arc::clone(&self.local);
        let by_song = self.settings.downloads_by_song;
        let count = if by_song { local.songs.len() } else { local.recent_albums.len() };
        let title = self.page_title(ui, "Descargadas", Some(count), 52.0);
        if self.play_button(ui, title.right_center(), count > 0) {
            let songs = if by_song { local.songs.clone() } else { local.songs_by_album() };
            self.play_songs(songs, None, Play::Now);
        }
        if local.songs.is_empty() {
            self.note(ui, "Aún no hay música descargada");
            return;
        }
        let chips = [(None, "Álbumes", !by_song), (None, "Canciones", by_song)];
        if let Some(index) = self.chips(ui, &chips) {
            self.settings.downloads_by_song = index == 1;
        }
        if by_song {
            self.song_list(ui, &SongList::new(&local.songs));
        } else if local.recent_albums.is_empty() {
                // The hidden albums aren't shown anywhere, but their songs are.
            self.note(ui, "Lo descargado está en «Canciones»");
        } else {
            card_grid(ui, local.recent_albums.len(), |ui, rect, index| {
                let album = &local.recent_albums[index];
                self.album_card(ui, rect, album, "", true);
            });
        }
    }

    /// Draws the row of the last downloaded music, as chosen in its page.
    pub(super) fn downloaded_row(&mut self, ui: &mut Ui) {
        if self.settings.downloads_by_song || self.local.recent_albums.is_empty() {
            self.downloaded_songs_row(ui);
        } else {
            let local = Arc::clone(&self.local);
            let albums = &local.recent_albums[..local.recent_albums.len().min(HOME_ITEMS)];
            let link = Some((Route::Downloaded, Params::default()));
            self.album_row(ui, "Descargadas", link, albums);
        }
    }

    /// Draws the row of the last downloaded songs.
    fn downloaded_songs_row(&mut self, ui: &mut Ui) {
        let local = Arc::clone(&self.local);
        let songs: &[Song] = &local.songs[..local.songs.len().min(HOME_ITEMS)];
        if !songs.is_empty() {
            let link = Some((Route::Downloaded, Params::default()));
            self.song_cards(ui, "Descargadas", link, songs);
        }
    }

    /// Draws the first page when the server can't be reached: what is downloaded.
    pub(super) fn offline_home(&mut self, ui: &mut Ui) {
        let all = block(ui, 80.0);
        ui.painter().rect_filled(all, 12.0, CARD_FILL);
        let left = all.left() + 20.0;
        let title = text("Sin conexión").weight(SEMIBOLD);
        title.paint(ui, pos2(left, all.center().y - 1.0), Align2::LEFT_BOTTOM);
        let about = text("Solo se muestra la música descargada").size(MD).weight(NORMAL);
        about.color(MUTED).paint(ui, pos2(left, all.center().y + 2.0), Align2::LEFT_TOP);
        let retry = button("Reintentar", Look::Filled).size(42.0, MD);
        let right = all.right_center() - vec2(20.0, 0.0);
        if retry.show_right(ui, &mut self.images, right).0 {
            self.retry(&Key::Home);
        }
        ui.add_space(GAP);
        let local = Arc::clone(&self.local);
        let params = Params { only_downloaded: true, ..Params::default() };
        self.album_row(ui, "Álbumes", Some((Route::Albums, params)), &local.albums);
        self.downloaded_songs_row(ui);
    }

    // ---- Files ----

    /// Draws the page to compress and delete the downloaded files.
    pub(super) fn downloads_page(&mut self, ui: &mut Ui) {
        let local = Arc::clone(&self.local);
        self.page_title(ui, "Música descargada", None, 0.0);
        if local.songs.is_empty() {
            self.note(ui, "Aún no hay música descargada");
            return;
        }
        let by_song = self.visit().params.show_songs;
        if let Some(index) = self.chips(ui, &[(None, "Álbumes", !by_song), (None, "Pistas", by_song)])
        {
            self.params().show_songs = index == 1;
        }
        if by_song {
            self.files_by_song(ui, &local);
            return;
        }
        for group in &local.groups {
            let is_open = self.visit().params.opened.contains(&group.id);
            self.album_files(ui, group, is_open);
            if is_open {
                self.songs_of_album(ui, group);
            }
            ui.add_space(12.0);
        }
    }

    /// Draws the files of all the songs, only the ones on screen.
    fn files_by_song(&mut self, ui: &mut Ui, local: &Local) {
        let songs = local.groups.iter().flat_map(|group| &group.songs);
        for download in songs {
            let row = line(ui, SONG);
            ui.add_space(4.0);
            if ui.is_rect_visible(row) {
                ui.painter().rect_filled(row, 8.0, CARD_FILL);
                self.song_file(ui, row, download, true);
            }
        }
    }

    /// Draws the files of an album, which open to show the ones of its songs.
    fn album_files(&mut self, ui: &mut Ui, group: &Group, is_open: bool) {
        // Without room, the buttons go under the texts.
        let is_narrow = ui.available_width() < NARROW;
        let card = line(ui, if is_narrow { ALBUM + 48.0 } else { ALBUM });
        if !ui.is_rect_visible(card) {
            return;
        }
        let response = clickable(ui, card, ("files", &group.id));
        let fill = if response.hovered() { CARD_HOVER } else { CARD_FILL };
        ui.painter().rect_filled(card, 12.0, fill);
        focus_ring(ui, &response, card, 12.0);
        let y = card.top() + ALBUM / 2.0;
        let buttons_y = if is_narrow { card.bottom() - 30.0 } else { y };
        let cover = Rect::from_min_size(card.min + vec2(12.0, 12.0), vec2(72.0, 72.0));
        self.images.cover(ui, cover, 8.0, &group.image_id, Icon::Album, 1.0);

        let icon = if is_open { Icon::ChevronUp } else { Icon::ChevronDown };
        let place = Rect::from_center_size(pos2(card.right() - 28.0, y), vec2(18.0, 18.0));
        self.images.icon(ui, place, icon, FOREGROUND, false);
        let mut right = card.right() - if is_narrow { 12.0 } else { 56.0 };
        let states: Vec<Option<u8>> =
            group.songs.iter().filter_map(|d| self.saved.compression(&d.song.id)).collect();
        let is_compressible = group.songs.iter().any(|download| download.can_compress());
        if states.is_empty() {
            let place = Rect::from_center_size(pos2(right - 20.0, buttons_y), vec2(40.0, 40.0));
            let delete = icon_button(Icon::Delete, "Borrar descargas").icon_size(18.0);
            let clicked = ui.push_id(&group.id, |ui| delete.show(ui, &mut self.images, place));
            if clicked.inner {
                let ids = ids(&group.songs).into_iter().collect();
                self.ask_delete_downloads(&group.name, ids, None);
            }
            right -= 48.0;
            if is_compressible {
                // It compresses the marked songs, or all of them if there are none.
                let checked = &self.visit().params.checked;
                let is_marked = |download: &&Arc<Download>| checked.contains(&download.song.id);
                let mut chosen = ids(group.songs.iter().filter(is_marked));
                let mut label = format!("Comprimir selección ({})", chosen.len());
                let mut look = Look::Filled;
                if chosen.is_empty() {
                    (chosen, label, look) = (ids(&group.songs), "Comprimir".into(), Look::Default);
                }
                let compress = button(&label, look).icon(Icon::Compress).size(38.0, MD);
                let shown = ui.push_id(&group.id, |ui| {
                    compress.show_right(ui, &mut self.images, pos2(right, buttons_y))
                });
                right = shown.inner.1 - 12.0;
                if shown.inner.0 {
                    self.params().checked.retain(|id| !chosen.contains(id));
                    self.downloads.compress(chosen.iter().map(String::as_str));
                }
            }
        } else {
            let percent = states.iter().flatten().next().copied();
            let center = pos2(right - 120.0, buttons_y);
            let place = Rect::from_center_size(center, vec2(240.0, 36.0));
            compression_bar(ui, place, percent, states.len());
            right = place.left() - 16.0;
        }

        if is_narrow {
            right = card.right() - 56.0;
        }
        let left = cover.right() + 14.0;
        let width = right - left;
        let title = text(&group.name).weight(SEMIBOLD).elide(width);
        title.paint(ui, pos2(left, y - 12.0), Align2::LEFT_BOTTOM);
        let artist = text(&group.artist).size(MD).weight(NORMAL).color(MUTED).elide(width);
        artist.paint(ui, pos2(left, y), Align2::LEFT_CENTER);
        let mut details = describe(&group.songs);
        let mut start = pos2(left, y + 20.0);
        if group.songs.iter().all(|download| download.compressed) {
            let icon = Rect::from_center_size(start + vec2(7.0, 0.0), vec2(14.0, 14.0));
            self.images.icon(ui, icon, Icon::Compress, PRIMARY, true);
            start.x += 20.0;
            details = format!("{details} · Comprimido · 320 kbps");
        } else if is_compressible {
            let small = |d: &Arc<Download>| {
                if d.can_compress() { d.compressed_size() } else { d.size }
            };
            let total = group.songs.iter().map(small).sum();
            details = format!("{details} · ≈ {} a 320 kbps", size(total));
        }
        let details = text(details).size(SM).weight(NORMAL).color(MUTED);
        details.elide(right - start.x).paint(ui, start, Align2::LEFT_CENTER);
        if response.clicked() {
            let opened = &mut self.params().opened;
            if !opened.remove(&group.id) {
                opened.insert(group.id.clone());
            }
        }
    }

    /// Draws the files of the songs of an album, to choose which ones to compress.
    fn songs_of_album(&mut self, ui: &mut Ui, group: &Group) {
        for download in &group.songs {
            let row = line(ui, SONG).with_min_x(ui.min_rect().left() + 24.0);
            if ui.is_rect_visible(row) {
                self.song_file(ui, row, download, false);
            }
        }
    }

    /// Draws the file of a song.
    ///
    /// * `is_alone` - It's in the list of all the songs, with its own button to compress.
    fn song_file(&mut self, ui: &mut Ui, row: Rect, download: &Arc<Download>, is_alone: bool) {
        let song = &download.song;
        let y = row.center().y;
        let mut left = row.left() + 12.0;
        let compression = self.saved.compression(&song.id);
        let is_free = compression.is_none() && download.can_compress();
        if !is_alone {
            let place = Rect::from_center_size(pos2(left + 12.0, y), vec2(32.0, 32.0));
            let is_on = self.visit().params.checked.contains(&song.id);
            if is_free && check_box(ui, place, is_on, &song.id) {
                let checked = &mut self.params().checked;
                if !checked.remove(&song.id) {
                    checked.insert(song.id.clone());
                }
            }
            left += 40.0;
        }
        let mut right = row.right() - 12.0;
        if let Some(percent) = compression {
            let place = Rect::from_min_max(pos2(right - 220.0, y - 18.0), pos2(right, y + 18.0));
            compression_bar(ui, place, percent, 1);
            right = place.left() - 16.0;
        } else {
            let place = Rect::from_center_size(pos2(right - 20.0, y), vec2(40.0, 40.0));
            let delete = icon_button(Icon::Delete, "Borrar descarga").icon_size(16.0);
            let delete = delete.color(MUTED);
            if ui.push_id(&song.id, |ui| delete.show(ui, &mut self.images, place)).inner {
                self.downloads.delete(&HashSet::from([song.id.clone()]));
            }
            right -= 48.0;
            if is_alone && is_free {
                let shown = ui.push_id((&song.id, "compress"), |ui| {
                    if row.width() < NARROW {
                        let place = Rect::from_center_size(pos2(right - 20.0, y), vec2(40.0, 40.0));
                        let compress = icon_button(Icon::Compress, "Comprimir").icon_size(18.0);
                        return (compress.show(ui, &mut self.images, place), place.left());
                    }
                    let compress = button("Comprimir", Look::Default).icon(Icon::Compress);
                    compress.size(36.0, MD).show_right(ui, &mut self.images, pos2(right, y))
                });
                right = shown.inner.1 - 12.0;
                if shown.inner.0 {
                    self.downloads.compress([song.id.as_str()]);
                }
            }
        }
        let title = text(&song.name).size(MD).weight(MEDIUM).elide(right - left);
        title.paint(ui, pos2(left, y), Align2::LEFT_BOTTOM);
        let mut start = pos2(left, y + 10.0);
        if download.compressed {
            let icon = Rect::from_center_size(start + vec2(6.0, 0.0), vec2(12.0, 12.0));
            self.images.icon(ui, icon, Icon::Compress, PRIMARY, true);
            start.x += 17.0;
        }
        let artist = if is_alone { joined(&[&song.artist, &song.album]) } else { String::new() };
        let details = joined(&[&describe_song(download), &artist]);
        let details = text(details).size(SM).weight(NORMAL).color(MUTED);
        details.elide(right - start.x).paint(ui, start, Align2::LEFT_CENTER);
    }

    // ---- Settings ----

    /// Draws the options of the downloads: the queue, the files and the folder.
    pub(super) fn storage_options(&mut self, ui: &mut Ui) {
        if !self.saved.queue.is_empty() {
            self.waiting_songs(ui);
        }
        let rows = group(ui, 2);
        let library = &self.saved.library;
        let total = library.songs.iter().map(|download| download.size).sum();
        let description = if library.songs.is_empty() {
            "Aún no hay música descargada".to_owned()
        } else {
            format!("{} · {}", count(library.songs.len(), "canción", "canciones"), size(total))
        };
        let right = option(ui, rows[0], "Música descargada", &description, 120.0);
        let manage = button("Gestionar", Look::Default).size(42.0, MD);
        if manage.show_right(ui, &mut self.images, right).0 {
            self.open(Route::Downloads);
        }

        let folder = self.settings.download_folder.clone();
        let is_own = folder.is_some();
        let folder = folder.unwrap_or_else(config::default_download_folder);
        let mut description = folder.display().to_string();
        if !is_own {
            description += " (predeterminada)";
        }
        let is_narrow = rows[1].width() < NARROW;
        let width = match (is_own, is_narrow) {
            (true, false) => 300.0,
            (true, true) => 150.0,
            (false, _) => 100.0,
        };
        let right = option(ui, rows[1], "Carpeta de descargas", &description, width);
        let change = button("Cambiar", Look::Default).size(42.0, MD);
        let (is_changed, left) = change.show_right(ui, &mut self.images, right);
        if is_changed {
            self.choose_download_folder();
        }
        if is_own {
            let label = "Usar la predeterminada";
            let is_clicked = if is_narrow {
                let place = Rect::from_center_size(pos2(left - 26.0, right.y), vec2(40.0, 40.0));
                icon_button(Icon::Restore, label).icon_size(18.0).show(ui, &mut self.images, place)
            } else {
                let usual = button(label, Look::Subtle).size(42.0, MD);
                usual.show_right(ui, &mut self.images, pos2(left - 8.0, right.y)).0
            };
            if is_clicked {
                self.set_download_folder(None);
            }
        }
    }

    /// Asks for the folder of the next downloads.
    fn choose_download_folder(&mut self) {
        let current = self.settings.download_folder.clone();
        let current = current.unwrap_or_else(config::default_download_folder);
        self.spawn(
            move || {
                // The usual folder may not exist yet.
                let start = current.ancestors().find(|folder| folder.is_dir());
                let dialog = rfd::FileDialog::new().set_title("Carpeta de descargas");
                dialog.set_directory(start.unwrap_or(&current)).pick_folder()
            },
            |app, folder| {
                if folder.is_some() {
                    app.set_download_folder(folder);
                }
            },
        );
    }

    /// Changes the folder of the next downloads; None for the usual one.
    fn set_download_folder(&mut self, folder: Option<std::path::PathBuf>) {
        self.settings.download_folder.clone_from(&folder);
        self.downloads.set_folder(folder.unwrap_or_else(config::default_download_folder));
    }

    /// Draws the songs waiting to be downloaded.
    fn waiting_songs(&mut self, ui: &mut Ui) {
        let queue = Arc::clone(&self.saved.queue);
        let shown = queue.len().min(SHOWN_WAITING);
        let has_more = queue.len() > shown;
        // Without room, the buttons go under the title.
        let is_narrow = ui.available_width() < NARROW;
        let top = if is_narrow { 112.0 } else { 68.0 };
        let height = top + WAITING * shown as f32 + if has_more { 40.0 } else { 8.0 };
        let all = block(ui, height);
        let all = all.with_max_x(all.right().min(all.left() + 832.0));
        ui.add_space(GAP);
        ui.painter().rect_filled(all, 20.0, CARD_FILL);
        let inner = all.shrink2(vec2(24.0, 0.0));
        let y = all.top() + 36.0;
        let title = text(format!("Cola de descargas ({})", queue.len())).weight(SEMIBOLD);
        title.paint(ui, pos2(inner.left(), y), Align2::LEFT_CENTER);
        let cancel = button("Cancelar todo", Look::Subtle).size(38.0, MD);
        let y = if is_narrow { y + 44.0 } else { y };
        let (is_cancelled, left) = cancel.show_right(ui, &mut self.images, pos2(inner.right(), y));
        if is_cancelled {
            self.downloads.cancel_all();
        }
        let is_paused = self.saved.paused;
        let (label, icon) =
            if is_paused { ("Reanudar", Icon::Play) } else { ("Pausar", Icon::Pause) };
        let pause = button(label, Look::Default).icon(icon).size(38.0, MD);
        if pause.show_right(ui, &mut self.images, pos2(left - 8.0, y)).0 {
            self.downloads.set_paused(!is_paused);
        }

        for (index, waiting) in queue.iter().take(shown).enumerate() {
            let song = &waiting.song;
            let y = all.top() + top + WAITING * (index as f32 + 0.5);
            let progress = self.saved.progress([song.id.as_str()]).unwrap_or(Progress::Waiting);
            let center = pos2(inner.left() + 12.0, y);
            draw_badge(ui, &mut self.images, center, 22.0, progress, (PRIMARY, ON_PRIMARY));
            let place = Rect::from_center_size(pos2(inner.right() - 16.0, y), vec2(34.0, 34.0));
            let cancel = icon_button(Icon::Close, "Cancelar").icon_size(16.0).color(MUTED);
            if ui.push_id(&song.id, |ui| cancel.show(ui, &mut self.images, place)).inner {
                self.downloads.cancel(&HashSet::from([song.id.clone()]));
            }
            let state = match progress {
                _ if is_paused => "En pausa".to_owned(),
                Progress::Part(part) => format!("Descargando… {} %", (part * 100.0) as u32),
                _ if index == 0 && self.saved.is_active => "Descargando…".to_owned(),
                _ => "En espera".to_owned(),
            };
            let left = inner.left() + 38.0;
            let width = place.left() - 8.0 - left;
            let title = text(&song.name).size(MD).weight(MEDIUM).elide(width);
            title.paint(ui, pos2(left, y), Align2::LEFT_BOTTOM);
            let state = text(joined(&[&song.artist, &state])).size(SM).weight(NORMAL);
            state.color(MUTED).elide(width).paint(ui, pos2(left, y + 1.0), Align2::LEFT_TOP);
        }
        if has_more {
            let more = text(format!("y {} más", queue.len() - shown)).size(MD).weight(NORMAL);
            let place = pos2(inner.left() + 38.0, all.bottom() - 24.0);
            more.color(MUTED).paint(ui, place, Align2::LEFT_CENTER);
        }
    }
}

/// Draws how a compression goes.
fn compression_bar(ui: &Ui, rect: Rect, percent: Option<u8>, left: usize) {
    let label = text(compression_label(percent, left)).size(SM).weight(NORMAL).color(MUTED);
    label.elide(rect.width()).paint(ui, rect.left_top(), Align2::LEFT_TOP);
    let bar = rect.with_min_y(rect.bottom() - 8.0);
    ui.painter().rect_filled(bar, 4.0, SEGMENT);
    let done = bar.width() * f32::from(percent.unwrap_or(0)) / 100.0;
    let color = if done > 0.0 { PRIMARY } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(bar.with_max_x(bar.left() + done), 4.0, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_the_compression_goes() {
        assert_eq!(compression_label(None, 1), "En cola para comprimir");
        assert_eq!(compression_label(Some(40), 3), "Comprimiendo 40% · quedan 3");
    }
}
