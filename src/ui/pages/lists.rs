//! Pages with lists: albums, artists, playlists, genres, searches and the best songs.

use crate::api::library::{AlbumFilter, AlbumSort, ArtistFilter};
use crate::model::{Album, Artist, Genre, Playlist};
use crate::rules::playlist_groups::{filter_playlists, group_by_owner};
use crate::rules::special_albums::normalize_text;
use crate::ui::app::{App, Params, Route};
use crate::ui::cards::{
    CARD_GAPS, Cells, GAP, GENRE_TILE, PLAIN, SongList, card_grid, grid, header_button_width,
};
use crate::ui::data::{Data, Key};
use crate::ui::icons::Icon;
use crate::ui::kit::{LINE_HEIGHT, Look, button, count};
use crate::ui::theme::*;
use crate::{player::queue::Play, ui::cards::HeaderStyle};
use eframe::egui::{Align2, Ui, vec2};

/// Orders of the albums, as they are shown.
const ALBUM_SORTS: [(AlbumSort, &str); 7] = [
    (AlbumSort::Favourites, "Tus preferidos"),
    (AlbumSort::Name, "Nombre del álbum"),
    (AlbumSort::Artist, "Por artista"),
    (AlbumSort::Year, "Año del álbum"),
    (AlbumSort::Newest, "Novedades"),
    (AlbumSort::Recent, "Recientes"),
    (AlbumSort::Discover, "Descubrir"),
];

/// Button that plays, for the pages without a big header.
const PLAY: HeaderStyle = HeaderStyle { main: true, ..PLAIN };

/// Albums chosen in the page of albums.
pub fn album_filter(params: &Params) -> AlbumFilter {
    if !params.search.is_empty() {
        return AlbumFilter { search: params.search.clone(), ..AlbumFilter::default() };
    }
    if params.year.is_some() {
        let (sort, year) = (AlbumSort::Artist, params.year);
        return AlbumFilter { sort, year, ..AlbumFilter::default() };
    }
    let (sort, only_favourites) = (params.sort, params.only_favourites);
    AlbumFilter { sort, only_favourites, ..AlbumFilter::default() }
}

/// Artists chosen in the page of artists.
pub fn artist_filter(params: &Params) -> ArtistFilter {
    if !params.search.is_empty() {
        return ArtistFilter { search: params.search.clone(), ..ArtistFilter::default() };
    }
    let (by_name, only_favourites) = (params.by_name, params.only_favourites);
    ArtistFilter { by_name, only_favourites, ..ArtistFilter::default() }
}

/// Albums of a genre.
pub fn genre_filter(id: &str) -> AlbumFilter {
    let genre_id = Some(id.to_owned());
    AlbumFilter { sort: AlbumSort::Name, genre_id, ..AlbumFilter::default() }
}

/// Filters the genres and puts them in order.
///
/// * `recent` - Names of the last genres listened to; None to sort them A-Z.
fn sort_genres(genres: &[Genre], filter: &str, recent: Option<&[String]>) -> Vec<Genre> {
    let filter = filter.trim().to_lowercase();
    let mut shown: Vec<Genre> = genres
        .iter()
        .filter(|genre| genre.name.to_lowercase().contains(&filter))
        .cloned()
        .collect();
    shown.sort_by_cached_key(|genre| normalize_text(&genre.name));
    if let Some(recent) = recent {
        shown.sort_by_key(|genre| {
            recent.iter().position(|name| *name == genre.name).unwrap_or(recent.len())
        });
    }
    shown
}

impl App {
    /// Draws the page of albums.
    pub(super) fn albums_page(&mut self, ui: &mut Ui) {
        let year = self.visit().params.year;
        if let Some(year) = year {
            self.page_title(ui, &format!("Álbumes de {year}"), None, 0.0);
        } else {
            self.page_title(ui, "Álbumes", None, 0.0);
            self.search_with_filters(ui, "Buscar álbumes");
            if self.typed_search(ui).is_empty() {
                self.album_chips(ui);
            }
        }
        if self.visit().params.only_downloaded {
            let local = std::sync::Arc::clone(&self.local);
            let words = normalize_text(&self.visit().params.search);
            let is_shown = |album: &&Album| {
                normalize_text(&format!("{} {}", album.name, album.album_artist)).contains(&words)
            };
            let albums: Vec<&Album> = local.albums.iter().filter(is_shown).collect();
            card_grid(ui, albums.len(), |ui, rect, index| {
                self.album_card(ui, rect, albums[index], "", true);
            });
            self.nothing_downloaded(ui, albums.is_empty());
            return;
        }
        let filter = album_filter(&self.visit().params);
        let shows_year = filter.sort == AlbumSort::Year;
        self.album_list(ui, &Key::Albums(filter), shows_year);
    }

    /// Draws the search box of the albums or the artists, and the filters of the favourites and the
    /// downloaded ones, which aren't used in a search.
    fn search_with_filters(&mut self, ui: &mut Ui, placeholder: &str) {
        let params = &self.visit().params;
        let filters = [
            (Icon::Favourite, "Favoritos", params.only_favourites),
            (Icon::Download, "Descargados", params.only_downloaded),
        ];
        let are_shown = params.search.is_empty();
        match self.search_line(ui, placeholder, &filters, are_shown) {
            Some(0) => self.params().only_favourites = !filters[0].2,
            Some(_) => self.params().only_downloaded = !filters[1].2,
            None => {}
        }
    }

    /// Draws the orders of the albums.
    fn album_chips(&mut self, ui: &mut Ui) {
        let sort = self.visit().params.sort;
        let chips = ALBUM_SORTS.map(|(value, label)| (None, label, value == sort));
        if let Some(index) = self.chips(ui, &chips) {
            let params = self.params();
            (params.sort, params.only_downloaded) = (ALBUM_SORTS[index].0, false);
        }
    }

    /// Draws a grid of albums that grows at its end.
    fn album_list(&mut self, ui: &mut Ui, key: &Key, shows_year: bool) {
        let query = self.query(key);
        let mut is_empty = true;
        if let Some(Data::Albums(list)) = query.data.as_deref() {
            is_empty = list.items.is_empty();
            card_grid(ui, list.items.len(), |ui, rect, index| {
                let album = &list.items[index];
                let year = album.year.filter(|_| shows_year);
                let year = year.map(|year| year.to_string()).unwrap_or_default();
                self.album_card(ui, rect, album, &year, true);
            });
        }
        self.list_end(ui, key, &query, is_empty);
    }

    /// Says that nothing downloaded can be shown.
    fn nothing_downloaded(&mut self, ui: &mut Ui, is_empty: bool) {
        if is_empty {
            let has_songs = !self.local.songs.is_empty();
            let message = if has_songs { "Sin resultados" } else { "Aún no hay música descargada" };
            self.note(ui, message);
        }
    }

    /// Draws the page of artists.
    pub(super) fn artists_page(&mut self, ui: &mut Ui) {
        self.page_title(ui, "Artistas", None, 0.0);
        self.search_with_filters(ui, "Buscar artistas");
        if self.typed_search(ui).is_empty() {
            let by_name = self.visit().params.by_name;
            let chips =
                [(None, "Tus preferidos", !by_name), (None, "Nombre del artista", by_name)];
            if let Some(index) = self.chips(ui, &chips) {
                let params = self.params();
                (params.by_name, params.only_downloaded) = (index == 1, false);
            }
        }
        let height = |width: f32| width + 4.0 + LINE_HEIGHT;
        if self.visit().params.only_downloaded {
            let local = std::sync::Arc::clone(&self.local);
            let words = normalize_text(&self.visit().params.search);
            let is_shown = |artist: &&Artist| normalize_text(&artist.name).contains(&words);
            let artists: Vec<&Artist> = local.artists.iter().filter(is_shown).collect();
            grid(ui, artists.len(), 160.0, CARD_GAPS, height, |ui, rect, index| {
                self.artist_card(ui, rect, artists[index]);
            });
            self.nothing_downloaded(ui, artists.is_empty());
            return;
        }
        let key = Key::Artists(artist_filter(&self.visit().params));
        let query = self.query(&key);
        let mut is_empty = true;
        if let Some(Data::Artists(list)) = query.data.as_deref() {
            is_empty = list.items.is_empty();
            grid(ui, list.items.len(), 160.0, CARD_GAPS, height, |ui, rect, index| {
                self.artist_card(ui, rect, &list.items[index]);
            });
        }
        self.list_end(ui, &key, &query, is_empty);
    }

    /// Draws the page of playlists.
    pub(super) fn playlists_page(&mut self, ui: &mut Ui) {
        let Some(data) = self.page_data(ui, &Key::Playlists) else {
            return;
        };
        let Data::Playlists(all) = &*data else {
            return;
        };
        let title = self.page_title(ui, "Listas", Some(all.len()), 42.0);
        let create = button("Nueva lista", Look::Filled).icon(Icon::Add).size(42.0, MD);
        if create.show_right(ui, &mut self.images, title.right_center()).0 {
            self.open_create_playlist();
        }
        let by_owner = self.settings.playlists_by_owner;
        let only_downloaded = self.visit().params.only_downloaded;
        let filters = [(Icon::Download, "Descargadas", only_downloaded)];
        if self.search_line(ui, "Buscar por nombre o autor", &filters, true).is_some() {
            self.params().only_downloaded = !only_downloaded;
        }
        let chips = [(None, "Nombre", !by_owner), (None, "Usuario", by_owner)];
        if let Some(index) = self.chips(ui, &chips) {
            self.settings.playlists_by_owner = index == 1;
        }

        let mut playlists = filter_playlists(all, &self.visit().params.text);
        if only_downloaded {
            let library = &self.saved.library;
            playlists.retain(|playlist| library.playlist(&playlist.id).is_some());
        }
        if playlists.is_empty() {
            self.note(ui, "Sin resultados");
        } else if !by_owner {
            card_grid(ui, playlists.len(), |ui, rect, index| {
                self.playlist_card(ui, rect, &playlists[index], true);
            });
        } else {
            for (index, group) in group_by_owner(playlists).iter().enumerate() {
                if index > 0 {
                    ui.add_space(GAP);
                }
                if group.is_family && index > 0 {
                    let line = crate::ui::cards::block(ui, 1.0 + 16.0);
                    let stroke = eframe::egui::Stroke::new(1.0, BORDER);
                    ui.painter().hline(line.x_range(), line.center().y, stroke);
                    ui.add_space(GAP);
                }
                let owner = if group.owner.is_empty() { "Sin autor" } else { &group.owner };
                self.section(ui, owner);
                self.playlist_group(ui, &group.playlists);
            }
        }
    }

    /// Draws the playlists of an author.
    fn playlist_group(&mut self, ui: &mut Ui, playlists: &[Playlist]) {
        let height = |width: f32| width + 4.0 + LINE_HEIGHT;
        grid(ui, playlists.len(), 160.0, CARD_GAPS, height, |ui, rect, index| {
            self.playlist_card(ui, rect, &playlists[index], false);
        });
    }

    /// Draws the page of genres.
    pub(super) fn genres_page(&mut self, ui: &mut Ui) {
        let Some(data) = self.page_data(ui, &Key::Genres) else {
            return;
        };
        let Data::Genres(genres) = &*data else {
            return;
        };
        let recent = self.query(&Key::RecentGenres).data;
        self.page_title(ui, "Géneros", Some(genres.len()), 0.0);
        self.search_box(ui, "Filtrar géneros", false);
        let by_name = self.settings.genres_by_name;
        if let Some(index) =
            self.chips(ui, &[(None, "Recientes", !by_name), (None, "A-Z", by_name)])
        {
            self.settings.genres_by_name = index == 1;
        }
        let recent = match recent.as_deref() {
            Some(Data::Names(names)) if !by_name => Some(names.as_slice()),
            _ => None,
        };
        let shown = sort_genres(genres, &self.visit().params.text, recent);
        grid(ui, shown.len(), GENRE_TILE.x, (12.0, 12.0), |_| GENRE_TILE.y, |ui, rect, index| {
            if self.genre_tile(ui, rect, &shown[index].name, false) {
                self.open(Route::Genre(shown[index].id.clone()));
            }
        });
    }

    /// Draws the page of a genre.
    pub(super) fn genre_page(&mut self, ui: &mut Ui, id: &str) {
        let Some(data) = self.page_data(ui, &Key::Genres) else {
            return;
        };
        let genre = match &*data {
            Data::Genres(genres) => genres.iter().find(|genre| genre.id == id).cloned(),
            _ => None,
        };
        let genre = genre.unwrap_or_default();
        let songs_key = Key::GenreSongs(id.to_owned());
        let songs_query = self.query(&songs_key);
        let songs = match songs_query.data.as_deref() {
            Some(Data::Songs(songs)) => songs.as_slice(),
            _ => &[],
        };

        let title = self.page_title(ui, &genre.name, None, 52.0);
        let width = header_button_width(ui, "Aleatorio", PLAIN);
        let shuffle = Align2::RIGHT_CENTER.anchor_size(title.right_center(), vec2(width, 52.0));
        let response = self.header_button(ui, shuffle, Icon::Shuffle, "Aleatorio", PLAIN);
        if response.is_some_and(|response| response.clicked()) {
            self.busy = Some(Icon::Shuffle);
            self.shuffle_genre(&genre.name);
        }
        if self.play_button(ui, shuffle.left_center() - vec2(8.0, 0.0), !songs.is_empty()) {
            self.play_songs(songs.to_vec(), None, Play::Now);
        }

        let mut parts = Vec::new();
        if genre.album_count > 0 {
            parts.push(count(genre.album_count as usize, "álbum", "álbumes"));
        }
        if genre.song_count > 0 {
            parts.push(count(genre.song_count as usize, "canción", "canciones"));
        }
        self.note(ui, &parts.join(" · "));
        ui.add_space(GAP);
        let show_songs = self.visit().params.show_songs;
        let chips = [(None, "Álbumes", !show_songs), (None, "Canciones", show_songs)];
        if let Some(index) = self.chips(ui, &chips) {
            self.params().show_songs = index == 1;
        }
        if show_songs {
            self.song_list(ui, &SongList::new(songs));
            self.list_end(ui, &songs_key, &songs_query, songs.is_empty());
        } else {
            self.album_list(ui, &Key::Albums(genre_filter(id)), false);
        }
    }

    /// Draws the button that plays the songs of a page, with its right side at a point.
    ///
    /// Returns true if it was clicked.
    pub(super) fn play_button(
        &mut self,
        ui: &Ui,
        right: eframe::egui::Pos2,
        enabled: bool,
    ) -> bool {
        let style = HeaderStyle { enabled, ..PLAY };
        let size = vec2(header_button_width(ui, "Reproducir", style), 52.0);
        let rect = Align2::RIGHT_CENTER.anchor_size(right, size);
        let response = self.header_button(ui, rect, Icon::Play, "Reproducir", style);
        response.is_some_and(|response| response.clicked())
    }

    /// Draws the page of the best rated songs.
    pub(super) fn top_rated_page(&mut self, ui: &mut Ui) {
        let Some(data) = self.page_data(ui, &Key::TopRated) else {
            return;
        };
        let Data::Songs(songs) = &*data else {
            return;
        };
        let title = self.page_title(ui, "Mejor valoradas", Some(songs.len()), 52.0);
        if self.play_button(ui, title.right_center(), !songs.is_empty()) {
            self.play_songs(songs.clone(), None, Play::Now);
        }
        if songs.is_empty() {
            self.note(ui, "Sin resultados");
        }
        self.song_list(ui, &SongList::new(songs));
    }

    /// Draws the page of searches.
    pub(super) fn search_page(&mut self, ui: &mut Ui) {
        self.page_title(ui, "Buscar", None, 0.0);
        self.search_box(ui, "Canciones, álbumes, artistas o listas", true);
        let words = self.typed_search(ui);
        if words.is_empty() {
            return;
        }
        let key = Key::Search(words.clone());
        let query = self.query(&key);
        // The last results stay while the new ones arrive.
        let last = ui.scope_id().with("last-search");
        let shown = match &query.data {
            Some(_) => {
                ui.data_mut(|data| data.insert_temp(last, words.clone()));
                query.data.clone()
            }
            None => {
                let previous = ui.data(|data| data.get_temp::<String>(last));
                previous.and_then(|words| self.cache.peek(&Key::Search(words)))
            }
        };
        let playlists = filter_playlists(&self.playlists(), &words);
        let found = match shown.as_deref() {
            Some(Data::Search(found)) => found.clone(),
            _ => Default::default(),
        };
        let artists = &found.artists;
        if !artists.is_empty() {
            let count = artists.len();
            self.row(ui, "Artistas", None, count, Cells::cards(1.0), |app, ui, rect, index| {
                app.artist_card(ui, rect, &artists[index]);
            });
            ui.add_space(GAP);
        }
        self.album_row(ui, "Álbumes", None, &found.albums);
        if !playlists.is_empty() {
            self.row(ui, "Listas", None, playlists.len(), Cells::cards(2.0), |app, ui, rect, index| {
                app.playlist_card(ui, rect, &playlists[index], true);
            });
            ui.add_space(GAP);
        }
        if !found.songs.is_empty() {
            self.section(ui, "Canciones");
            self.song_list(ui, &SongList { titles: false, ..SongList::new(&found.songs) });
        }
        let is_empty = artists.is_empty()
            && found.albums.is_empty()
            && playlists.is_empty()
            && found.songs.is_empty();
        self.list_end(ui, &key, &query, is_empty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_ignores_the_other_filters() {
        let params = Params {
            search: "queen".into(),
            sort: AlbumSort::Year,
            only_favourites: true,
            ..Params::default()
        };
        let filter = album_filter(&params);
        assert_eq!((filter.sort, filter.only_favourites), (AlbumSort::Favourites, false));
        assert_eq!(filter.search, "queen");
    }

    #[test]
    fn sorts_genres_by_use_and_then_by_name() {
        let genre = |name: &str| Genre { name: name.into(), ..Genre::default() };
        let genres = [genre("Rock"), genre("Ópera"), genre("Pop"), genre("Jazz")];
        let names = |recent: Option<&[String]>| {
            let sorted = sort_genres(&genres, "", recent);
            sorted.into_iter().map(|genre| genre.name).collect::<Vec<_>>()
        };
        assert_eq!(names(None), ["Jazz", "Ópera", "Pop", "Rock"]);
        assert_eq!(names(Some(&["Rock".into()])), ["Rock", "Jazz", "Ópera", "Pop"]);
        assert_eq!(sort_genres(&genres, "  JA", None).len(), 1);
    }
}
