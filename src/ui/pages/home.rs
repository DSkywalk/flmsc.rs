//! First page: recommendations, shortcuts and rows of albums.

use crate::api::library::{AlbumSort, Home};
use crate::model::Playlist;
use crate::player::queue::Play;
use crate::rules::home::DailyPick;
use crate::ui::app::{App, Params, Route};
use crate::ui::cards::{Cells, GAP, GENRE_TILE, block, grid};
use crate::ui::data::{Data, Key};
use crate::ui::dialogs::Dialog;
use crate::ui::icons::Icon;
use crate::ui::kit::{LINE_HEIGHT, clickable, icon_button, joined, text};
use crate::ui::menus::Target;
use crate::ui::shell::part;
use crate::ui::theme::*;
use eframe::egui::{Align2, Color32, Rect, Shadow, Stroke, Ui, pos2, vec2};

/// Side of the cover of the recommendation and space around it.
const DAILY_COVER: f32 = 200.0;
const DAILY_MARGIN: f32 = 24.0;

/// Colour that covers a little the background of the recommendation.
const DAILY_VEIL: Color32 = Color32::from_rgb(79, 55, 139);

/// Sizes of the title of the recommendation; the long ones use the small ones.
const DAILY_TITLES: [f32; 3] = [44.0, 36.0, 28.0];

/// A shortcut: cover, icon without it, if it's round, title and page.
type Shortcut<'a> = (&'a str, Icon, bool, &'a str, Route);

/// Link to the albums in some order.
fn albums_by(sort: AlbumSort) -> Option<(Route, Params)> {
    Some((Route::Albums, Params { sort, ..Params::default() }))
}

impl App {
    /// Draws the page.
    pub(super) fn home_page(&mut self, ui: &mut Ui) {
        self.home_header(ui);
        let query = self.query(&Key::Home);
        if query.data.is_none() && query.failed && !self.local.songs.is_empty() {
            self.offline_home(ui);
            return;
        }
        let Some(data) = self.page_data(ui, &Key::Home) else {
            return;
        };
        let Data::Home(home, _) = &*data else {
            return;
        };
        self.home_top(ui, home);
        self.album_row(ui, "Novedades", albums_by(AlbumSort::Newest), &home.newest);
        self.chart_row(ui, &home.charts);
        if !home.mix_genres.is_empty() {
            let genres = &home.mix_genres;
            self.row(ui, "Mixes", None, genres.len(), Cells::tiles(GENRE_TILE, true), |app, ui, rect, index| {
                if app.genre_tile(ui, rect, &genres[index], true) {
                    app.play_mix(&genres[index]);
                }
            });
            ui.add_space(GAP);
        }
        self.album_row(ui, "Recientes", albums_by(AlbumSort::Recent), &home.recent);
        self.album_row(ui, "Descubrir", albums_by(AlbumSort::Discover), &home.discover);
        if !home.top_rated.is_empty() {
            let link = Some((Route::TopRated, Params::default()));
            self.song_cards(ui, "Mejor valoradas", link, &home.top_rated);
            ui.add_space(GAP);
        }
        self.album_row(ui, "Siempre vuelves", albums_by(AlbumSort::Favourites), &home.top);
        self.downloaded_row(ui);
    }

    /// Draws the logo, the name of the user and the buttons of updates and settings.
    fn home_header(&mut self, ui: &mut Ui) {
        let rect = block(ui, 52.0);
        let logo = Rect::from_min_size(rect.min, vec2(52.0, 52.0));
        self.images.logo(ui, logo, 12.0);
        let gear = Rect::from_min_size(rect.right_top() - vec2(48.0, -2.0), vec2(48.0, 48.0));
        let control = icon_button(Icon::Settings, "Ajustes").icon_size(18.0);
        let control = control.fill(Color32::TRANSPARENT, CARD_HOVER);
        if control.show(ui, &mut self.images, gear) {
            self.open(Route::Settings);
        }
        let mut right = gear.left() - 12.0;
        if self.updates.available.is_some() {
            let label = text("(!) Actualizar").weight(BOLD).color(ON_PRIMARY);
            let width = label.clone().layout(ui).size().x + 32.0;
            let corner = pos2(right - width, rect.center().y - 20.0);
            let badge = Rect::from_min_size(corner, vec2(width, 40.0));
            ui.painter().rect_filled(badge, 20.0, PRIMARY);
            label.paint(ui, badge.center(), Align2::CENTER_CENTER);
            if clickable(ui, badge, "update").clicked() {
                self.dialog = Some(Dialog::Update);
            }
            right = badge.left() - 12.0;
        }
        let name = self.client.as_ref().map(|client| client.session().username);
        let left = logo.right() + 12.0;
        let name = text(name.unwrap_or_default()).size(TITLE).weight(BOLD).line_height(1.4);
        let start = pos2(left, rect.center().y);
        let name = name.elide(right - left).paint(ui, start, Align2::LEFT_CENTER);
        if clickable(ui, name, "user").clicked() {
            self.open(Route::Settings);
        }
        ui.add_space(GAP);
    }

    /// Draws the albums of the day and the shortcuts.
    fn home_top(&mut self, ui: &mut Ui, home: &Home) {
        let last = self.settings.last_playlist.as_ref();
        let last = home.playlists.iter().find(|playlist| Some(&playlist.id) == last);
        let shortcuts = shortcuts(home, last.or(home.playlists.first()));
        let width = ui.available_width() - 24.0;
        let has_daily = !home.daily.is_empty();
        if !has_daily && shortcuts.is_empty() {
            return;
        }
        if has_daily {
            let rect = block(ui, DAILY_COVER + DAILY_MARGIN * 2.0);
            self.daily_card(ui, rect.shrink2(vec2(12.0, 0.0)), &home.daily);
            ui.add_space(GAP);
        }
        let rows = shortcuts.len().div_ceil(sticker_columns(width, shortcuts.len()));
        let rect = block(ui, (rows as f32 * 100.0 - 12.0).max(0.0));
        self.stickers(ui, rect.shrink2(vec2(12.0, 0.0)), &shortcuts);
        ui.add_space(GAP);
    }

    /// Draws the shortcuts filling a place.
    fn stickers(&mut self, ui: &mut Ui, rect: Rect, shortcuts: &[Shortcut]) {
        let columns = sticker_columns(rect.width(), shortcuts.len());
        let narrowest = (rect.width() - 12.0 * (columns - 1) as f32) / columns as f32 - 0.5;
        part(ui, rect, "stickers", |ui| {
            let count = shortcuts.len();
            grid(ui, count, narrowest, (12.0, 12.0), |_| 88.0, |ui, rect, index| {
                let (image, empty, is_round, title, route) = &shortcuts[index];
                if self.sticker(ui, rect, image, *empty, *is_round, title) {
                    self.open(route.clone());
                }
            });
        });
    }

    /// Draws the album of the day chosen over its own cover blurred, with arrows to see the others.
    fn daily_card(&mut self, ui: &Ui, rect: Rect, picks: &[DailyPick]) {
        let count = picks.len();
        let DailyPick { album, genre } = &picks[self.visit().params.daily % count];
        let card = clickable(ui, rect, "daily");
        ui.painter().rect_filled(rect, 16.0, CARD_FILL);
        self.images.blurred_card(ui, rect, 16.0, &album.image_id, 48.0, 0.5);
        // Without it, the covers in black and white would give a plain grey card.
        ui.painter().rect_filled(rect, 16.0, alpha(DAILY_VEIL, 0.3));

        let corner = rect.min + vec2(DAILY_MARGIN + 8.0, DAILY_MARGIN);
        let cover = Rect::from_min_size(corner, vec2(DAILY_COVER, DAILY_COVER));
        let shadow = Shadow { offset: [0, 6], blur: 20, spread: 0, color: alpha(Color32::BLACK, 0.5) };
        ui.painter().add(shadow.as_shape(cover, 8.0));
        self.images.cover(ui, cover, 8.0, &album.image_id, Icon::Album, 1.0);
        let play = self.cover_button(ui, cover, 44.0, Icon::Play, "daily-play");

        // The texts go up from the bottom of the cover.
        let left = cover.right() + DAILY_MARGIN;
        let width = (rect.right() - 40.0 - left).max(1.0);
        let other = album.genres.iter().map(|other| other.name.as_str()).find(|other| other != genre);
        let year = album.year.map(|year| year.to_string()).unwrap_or_default();
        let about = joined(&[genre, other.unwrap_or_default(), &year]);
        let about = text(about).size(MD).weight(SEMIBOLD).color(WHITE).elide(width);
        let mut bottom = about.paint(ui, pos2(left, cover.bottom()), Align2::LEFT_BOTTOM).top();
        bottom -= 8.0 + LINE_HEIGHT * 1.3;
        let style = |name: &str| text(name).size(XXL).weight(BOLD).color(WHITE).line_height(1.2);
        let artists = (album.album_artists.as_slice(), album.album_artist.as_str());
        let target = || Target::Album(album.clone());
        self.artist_links(ui, pos2(left, bottom), width, artists, &style, &target);
        let title = |size: f32| {
            let title = text(&album.name).size(size).weight(900.0).color(WHITE).line_height(1.1);
            title.wrap(width, 2).layout(ui)
        };
        let fits = DAILY_TITLES.iter().map(|size| title(*size)).find(|title| !title.elided);
        let title = fits.unwrap_or_else(|| title(DAILY_TITLES[DAILY_TITLES.len() - 1]));
        let corner = pos2(left, bottom - 10.0 - title.size().y);
        let shade = alpha(Color32::BLACK, 0.35);
        let under = corner + vec2(0.0, 2.0);
        ui.painter().galley_with_override_text_color(under, title.clone(), shade);
        ui.painter().galley(corner, title, WHITE);

        if play.clicked() {
            self.play_album(&album.id, Play::Now);
        } else if card.clicked() {
            self.open(Route::Album(album.id.clone()));
        }

        if count > 1 {
            let arrows = [
                (Icon::ChevronLeft, "Recomendación anterior", rect.left() + 8.0, count - 1),
                (Icon::ChevronRight, "Siguiente recomendación", rect.right() - 8.0, 1),
            ];
            for (icon, label, x, step) in arrows {
                let place = Rect::from_center_size(pos2(x, rect.center().y), vec2(40.0, 40.0));
                let arrow = icon_button(icon, label).icon_size(18.0).color(WHITE);
                let arrow = arrow.fill(alpha(Color32::BLACK, 0.55), alpha(Color32::BLACK, 0.85));
                if arrow.show(ui, &mut self.images, place) {
                    let params = self.params();
                    params.daily = (params.daily + step) % count;
                }
                let stroke = Stroke::new(1.0, alpha(WHITE, 0.3));
                ui.painter().circle_stroke(place.center(), 19.5, stroke);
            }
        }
    }
}

/// Columns of the shortcuts: as many as fit, without empty ones.
fn sticker_columns(width: f32, count: usize) -> usize {
    (((width + 12.0) / 244.0) as usize).clamp(1, count.max(1))
}

/// Shortcuts: the last albums, the favourite artist and the last playlist.
fn shortcuts<'a>(home: &'a Home, playlist: Option<&'a Playlist>) -> Vec<Shortcut<'a>> {
    let mut all: Vec<Shortcut> = Vec::new();
    for album in home.recent.iter().take(2) {
        let route = Route::Album(album.id.clone());
        all.push((&album.image_id, Icon::Album, false, &album.name, route));
    }
    if let Some(artist) = &home.favourite_artist {
        all.push((&artist.id, Icon::Artist, true, &artist.name, Route::Artist(artist.id.clone())));
    }
    if let Some(playlist) = playlist {
        let route = Route::Playlist(playlist.id.clone());
        all.push((&playlist.image_id, Icon::Playlist, false, &playlist.name, route));
    }
    all
}
