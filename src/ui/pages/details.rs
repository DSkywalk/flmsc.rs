//! Pages of an album, an artist and a playlist.

use crate::api::library::ItemKind;
use crate::downloads::Progress;
use crate::model::{Album, Named, Song};
use crate::player::queue::Play;
use crate::rules::album_texts::{album_description, disc_texts};
use crate::rules::playlist_groups::owner_name;
use crate::rules::quality::Quality;
use crate::rules::random::shuffled;
use crate::ui::app::{App, Params, Route};
use crate::ui::cards::{
    GAP, Header, HeaderAction, HeaderButton, HeaderStyle, PLAIN, Pill, SongList, block, card_grid,
};
use crate::ui::data::{Data, Key};
use crate::ui::dialogs::Dialog;
use crate::ui::downloads::download_label;
use crate::ui::icons::Icon;
use crate::ui::kit::{clickable, count, joined, length, paragraph, text};
use crate::ui::menus::Target;
use crate::ui::quality::Mark;
use crate::ui::theme::*;
use eframe::egui::{Align2, Frame, Margin, Rect, Ui, pos2, vec2};

/// Button that only has an icon.
const ONLY_ICON: HeaderStyle = HeaderStyle { only_icon: true, ..PLAIN };

/// One that only has an icon and goes at the right side.
const AT_END: HeaderStyle = HeaderStyle { at_end: true, ..ONLY_ICON };

/// The button that plays.
fn play_style(enabled: bool) -> HeaderStyle {
    HeaderStyle { main: true, enabled, ..PLAIN }
}

/// Button of the downloads.
fn download_button(progress: Option<Progress>, enabled: bool) -> HeaderButton {
    let style = HeaderStyle { progress, enabled, ..AT_END };
    (Icon::Download, download_label(progress), style)
}

/// Reads the text of a biography, which comes as HTML with a link to its source.
fn biography_text(html: &str) -> String {
    let mut rest = html;
    let mut plain = String::new();
    while let Some((before, after)) = rest.split_once('<') {
        plain.push_str(before);
        let Some((tag, mut after)) = after.split_once('>') else {
            rest = "";
            break;
        };
        let is_source = tag.starts_with("a ") && tag.contains("last.fm");
        if is_source && let Some((_, end)) = after.split_once("</a>") {
            after = end;
        }
        rest = after;
    }
    plain.push_str(rest);
    let symbols =
        [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&#34;", "\"")];
    for (code, symbol) in symbols {
        plain = plain.replace(code, symbol);
    }
    plain.replace("&nbsp;", " ").replace("&amp;", "&").trim().to_owned()
}

impl App {
    /// Draws the page of an album.
    pub(super) fn album_page(&mut self, ui: &mut Ui, id: &str) {
        let Some(data) = self.page_data(ui, &Key::Album(id.to_owned())) else {
            return;
        };
        let Data::Album(album) = &*data else {
            return;
        };
        let songs = &album.songs;
        let pill = |label: &str, route: Route, params: Params| Pill {
            label: label.to_owned(),
            route,
            params,
        };
        let genre =
            |genre: &Named| pill(&genre.name, Route::Genre(genre.id.clone()), Params::default());
        let target = || Target::Album((**album).clone());
        let artists = (album.album_artists.as_slice(), album.album_artist.as_str());
        let has_artist = !artists.0.is_empty() || !artists.1.is_empty();
        let progress = self.saved.progress(songs.iter().map(|song| song.id.as_str()));
        let library = &self.saved.library;
        let is_compressed =
            |song: &Song| library.get(&song.id).is_some_and(|download| download.compressed);
        let mark = if !songs.is_empty() && songs.iter().all(is_compressed) {
            Some(Mark::Compressed)
        } else {
            Quality::of_album(songs).map(Mark::Original)
        };
        let header = Header {
            image_id: &album.image_id,
            empty: Icon::Album,
            is_round: false,
            title: &album.name,
            artists: has_artist.then_some((artists, &target)),
            pills: album.genres.iter().map(genre).collect(),
            about: "",
            details: length(album.duration),
            mark,
            year: album.year.map(|year| {
                let params = Params { year: Some(year), ..Params::default() };
                pill(&year.to_string(), Route::Albums, params)
            }),
            menu_on_cover: true,
            buttons: vec![
                (Icon::Play, "Reproducir", play_style(!songs.is_empty())),
                (Icon::Shuffle, "Aleatorio", ONLY_ICON),
                (Icon::Radio, "Radio del álbum", ONLY_ICON),
                (
                    Icon::Favourite,
                    "Favorito",
                    HeaderStyle { active: album.favourite, ..AT_END },
                ),
                download_button(progress, !songs.is_empty()),
            ],
        };
        if let Some(HeaderAction::Press(icon, place)) = self.detail_header(ui, &header) {
            match icon {
                Icon::Play => self.play_songs(songs.clone(), None, Play::Now),
                Icon::Shuffle => self.play_songs(shuffled(songs.clone()), None, Play::Now),
                Icon::Radio => {
                    let artist = album.album_artists.first().map(|artist| artist.id.clone());
                    self.busy = Some(Icon::Radio);
                    self.play_radio(Some(album.id.clone()), artist);
                }
                Icon::Favourite => self.set_favourite(ItemKind::Album, id, !album.favourite),
                Icon::Download => self.toggle_album_download(&album.name, songs),
                _ => self.open_menu(Target::Album((**album).clone()), place),
            }
        }
        ui.add_space(GAP);
        let description = album_description(songs);
        if !description.is_empty() {
            // Aligned with the titles of the discs.
            Frame::NONE.inner_margin(Margin::symmetric(8, 0)).show(ui, |ui| {
                let width = ui.available_width().min(700.0);
                let about = text(description).size(17.0).weight(NORMAL).line_height(1.6);
                paragraph(ui, about.wrap(width, usize::MAX));
            });
            ui.add_space(16.0);
        }
        let list = SongList {
            show_cover: false,
            show_album: false,
            titles: album.plays.is_some(),
            plays: album.plays.as_ref(),
            show_artist: songs.iter().any(|song| song.artist != album.album_artist),
            track_numbers: true,
            discs: songs.windows(2).any(|pair| pair[0].disc != pair[1].disc)
                || songs.first().is_some_and(|song| !disc_texts(songs, song.disc).0.is_empty()),
            ..SongList::new(songs)
        };
        self.song_list(ui, &list);
    }

    /// Draws a grid of albums with their year.
    fn dated_albums(&mut self, ui: &mut Ui, albums: &[Album], show_artist: bool) {
        card_grid(ui, albums.len(), |ui, rect, index| {
            let album = &albums[index];
            let year = album.year.map(|year| year.to_string()).unwrap_or_default();
            self.album_card(ui, rect, album, &year, show_artist);
        });
    }

    /// Draws the page of an artist.
    pub(super) fn artist_page(&mut self, ui: &mut Ui, id: &str) {
        let Some(data) = self.page_data(ui, &Key::Artist(id.to_owned())) else {
            return;
        };
        let Data::Artist(page) = &*data else {
            return;
        };
        let artist = &page.artist;
        let biography = biography_text(&page.biography);
        let favourite = HeaderStyle { active: artist.favourite, ..AT_END };
        let header = Header {
            image_id: &artist.image_id,
            empty: Icon::Artist,
            is_round: true,
            title: &artist.name,
            artists: None,
            pills: Vec::new(),
            about: &biography,
            details: String::new(),
            mark: None,
            year: None,
            menu_on_cover: false,
            buttons: vec![
                (Icon::Play, "Reproducir", play_style(true)),
                (Icon::Shuffle, "Aleatorio", ONLY_ICON),
                (Icon::Radio, "Radio de artista", ONLY_ICON),
                (Icon::Favourite, "Favorito", favourite),
                (Icon::More, "Más opciones", AT_END),
            ],
        };
        match self.detail_header(ui, &header) {
            Some(HeaderAction::ReadAbout) => {
                self.dialog = Some(Dialog::Text(artist.name.clone(), biography));
            }
            Some(HeaderAction::Press(icon, place)) => match icon {
                Icon::Play | Icon::Shuffle => {
                    let albums = page.discography.iter().chain(&page.singles).cloned().collect();
                    self.busy = Some(icon);
                    self.play_albums(albums, icon == Icon::Shuffle);
                }
                Icon::Radio => {
                    self.busy = Some(Icon::Radio);
                    self.play_radio(None, Some(id.to_owned()));
                }
                Icon::Favourite => self.set_favourite(ItemKind::Artist, id, !artist.favourite),
                _ => self.open_menu(Target::Artist(artist.clone()), place),
            },
            None => {}
        }

        if !page.favourites.is_empty() {
            ui.add_space(GAP);
            self.section(ui, "Tus preferidas");
            self.song_list(ui, &SongList {
                show_artist: false,
                titles: false,
                ..SongList::new(&page.favourites)
            });
        }
        for (title, albums, show_artist) in [
            ("Discografía", &page.discography, false),
            ("Sencillos", &page.singles, false),
            ("Aparece en", &page.appears_on, true),
        ] {
            if !albums.is_empty() {
                ui.add_space(GAP);
                self.section(ui, title);
                self.dated_albums(ui, albums, show_artist);
            }
        }
        if !page.extras.is_empty() {
            ui.add_space(GAP);
            if self.fold(ui, &format!("Extras ({})", page.extras.len())) {
                ui.add_space(GAP);
                self.dated_albums(ui, &page.extras, false);
            }
        }
    }

    /// Draws a title that shows and hides what is below. Returns whether it's shown.
    pub(super) fn fold(&mut self, ui: &mut Ui, title: &str) -> bool {
        let is_open = self.visit().params.unfolded;
        let rect = block(ui, 24.0);
        let label = text(title).size(XXL).weight(BOLD);
        let width = label.clone().layout(ui).size().x + 26.0;
        let place = Rect::from_min_size(rect.min, vec2(width, 24.0));
        let response = clickable(ui, place, "fold");
        let color = if response.hovered() { PRIMARY } else { FOREGROUND };
        label.color(color).paint(ui, place.left_center(), Align2::LEFT_CENTER);
        let center = pos2(place.right() - 9.0, place.center().y);
        let icon = if is_open { Icon::ChevronUp } else { Icon::ChevronDown };
        let icon_place = Rect::from_center_size(center, vec2(18.0, 18.0));
        self.images.icon(ui, icon_place, icon, color, false);
        if response.clicked() {
            self.params().unfolded = !is_open;
        }
        is_open
    }

    /// Draws the page of a playlist.
    pub(super) fn playlist_page(&mut self, ui: &mut Ui, id: &str) {
        let Some(data) = self.page_data(ui, &Key::Playlist(id.to_owned())) else {
            return;
        };
        let Data::Playlist(playlist, songs) = &*data else {
            return;
        };
        let has_songs = !songs.is_empty();
        let progress = self.saved.progress(songs.iter().map(|song| song.id.as_str()));
        // The totals of the server are zero in the smart lists that it hasn't filled yet.
        let duration = songs.iter().map(|song| song.duration).sum();
        let header = Header {
            image_id: &playlist.image_id,
            empty: Icon::Playlist,
            is_round: false,
            title: &playlist.name,
            artists: None,
            pills: Vec::new(),
            about: &playlist.description,
            details: joined(&[
                owner_name(&playlist.owner),
                &count(songs.len(), "canción", "canciones"),
                &length(duration),
            ]),
            mark: None,
            year: None,
            menu_on_cover: false,
            buttons: vec![
                (Icon::Play, "Reproducir", play_style(has_songs)),
                (Icon::Shuffle, "Aleatorio", HeaderStyle { enabled: has_songs, ..ONLY_ICON }),
                download_button(progress, has_songs),
                (Icon::More, "Más opciones", AT_END),
            ],
        };
        if let Some(HeaderAction::Press(icon, place)) = self.detail_header(ui, &header) {
            match icon {
                Icon::Play => self.play_playlist(id, Play::Now, false),
                Icon::Shuffle => self.play_playlist(id, Play::Now, true),
                Icon::Download => self.toggle_playlist_download(playlist, songs),
                _ => self.open_menu(Target::Playlist(playlist.clone()), place),
            }
        }
        ui.add_space(GAP);
        if has_songs {
            let movable = !playlist.smart && self.can_edit(playlist);
            let list = SongList { playlist: Some(id), movable, ..SongList::new(songs) };
            self.song_list(ui, &list);
        } else {
            self.note(
                ui,
                "Esta lista está vacía. Para añadir canciones, usa el botón ⋮ de una canción o \
                 de un álbum.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_biography_without_its_source() {
        let html = "Grupo de <b>rock</b> &amp; pop.\n\
                    <a href=\"https://www.last.fm/music/X\" target=\"_blank\">Read more</a>";
        assert_eq!(biography_text(html), "Grupo de rock & pop.");
        assert_eq!(biography_text("Sin <a href=\"x\">etiquetas"), "Sin etiquetas");
    }
}
