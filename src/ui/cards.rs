//! Pieces of the pages: cards, rows, grids, tiles, lists of songs and headers.

use super::app::{App, Params, Route};
use super::downloads::draw_badge;
use super::icons::Icon;
use super::kit::{
    LINE_HEIGHT, Text, clickable, drag_row, duration, focus_ring, hover_fill, icon_button, joined,
    spinner, stars, text, tooltip,
};
use super::menus::Target;
use super::quality::{Mark, mark_width};
use super::shell::NARROW;
use super::theme::*;
use crate::downloads::Progress;
use crate::model::{Album, Artist, Named, Playlist, Song};
use crate::player::queue::Play;
use crate::rules::album_texts::disc_texts;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Rect, Response, Sense, Shadow, Stroke, StrokeKind, Ui,
    pos2, vec2,
};
use std::collections::HashMap;
use std::sync::Arc;

/// Space between the sections of a page.
pub const GAP: f32 = 24.0;

/// Width of the cards of a row.
const CARD: f32 = 176.0;

/// Space around a card, filled when the pointer is over it.
const CARD_PADDING: f32 = 12.0;

/// Space between the columns and the rows of the cards; their backgrounds touch each other.
pub const CARD_GAPS: (f32, f32) = (CARD_PADDING * 2.0, CARD_PADDING * 2.0);

/// Size of the tiles of a row of songs.
pub const SONG_TILE: egui::Vec2 = vec2(272.0, 80.0);

/// Size of the tiles of the genres; they can be wider.
pub const GENRE_TILE: egui::Vec2 = vec2(224.0, 48.0);

/// Radius of the corners of the tiles of the genres.
const GENRE_RADIUS: u8 = 6;

/// Cells of a row that moves sideways.
pub struct Cells {
    pub size: egui::Vec2,
    pub gap: f32,
    /// Space around the row where the cells can also draw.
    pub margin: f32,
    /// Makes the cells wider if they don't fill the row.
    pub wide: bool,
}

impl Cells {
    /// Low tiles of some size.
    pub fn tiles(size: egui::Vec2, wide: bool) -> Self {
        Self { size, gap: 12.0, margin: 0.0, wide }
    }

    /// Cards with some lines of text under the cover.
    pub fn cards(lines: f32) -> Self {
        let size = vec2(CARD, CARD + 4.0 + LINE_HEIGHT * lines);
        Self { size, gap: CARD_GAPS.0, margin: CARD_PADDING, wide: false }
    }
}

/// Widest search box.
const SEARCH: f32 = 640.0;

/// Height of a song in a list.
pub const SONG_ROW: f32 = 60.0;

/// Height of the names of the columns.
const TITLES_ROW: f32 = 40.0;

/// Height of the title of a disc.
const DISC_ROW: f32 = 34.2;

/// Space over and under the explanation of a disc.
const ABOUT_MARGIN: f32 = 6.0;

/// Colour of a genre, always the same and equal to the one that Feishin gives it.
///
/// It's the algorithm of the package `string-to-color`, without its list of names of colours.
/// The colours that would be lost on the dark background are lightened.
fn genre_color(name: &str) -> Color32 {
    const LIMIT: u64 = 0xff_ffff;
    let name = serde_json::Value::from(name);
    let content = format!("{{\"seed\":\"121212\",\"string\":{name}}}");
    let (mut sum, mut highest, mut length) = (1_u64, 0_u64, 0_u64);
    for unit in content.encode_utf16().map(u64::from) {
        highest = highest.max(unit);
        sum = (sum + unit * (LIMIT / highest) * 49_979_693) % LIMIT;
        length += 1;
    }
    let digits = format!("{:x}", sum * length % LIMIT);
    // The short ones are completed by repeating them.
    let digits: String = digits.chars().cycle().take(6).collect();
    let value = u32::from_str_radix(&digits, 16).unwrap_or_default();
    let [_, r, g, b] = value.to_be_bytes();
    let brightest = f32::from(r.max(g).max(b).max(1));
    brightness(Color32::from_rgb(r, g, b), (120.0 / brightest).max(1.0))
}

/// Takes the next space of a page, as wide as it.
pub fn block(ui: &mut Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover()).0
}

/// What a card shows.
pub struct Card {
    pub image_id: String,
    pub empty: Icon,
    pub title: String,
    pub subtitle: String,
    pub is_round: bool,
    pub can_play: bool,
}

/// What the user did with a card.
#[derive(Default)]
pub struct CardAction {
    pub open: bool,
    pub play: bool,
}

/// Which songs a list has and how they are shown.
pub struct SongList<'a> {
    pub songs: &'a [Song],
    pub show_cover: bool,
    pub show_artist: bool,
    /// Uses the number of the track instead of the position.
    pub track_numbers: bool,
    /// Shows the title of each disc.
    pub discs: bool,
    /// Playlist that the songs belong to.
    pub playlist: Option<&'a str>,
    /// Lets the user drag the songs of the playlist to another place.
    pub movable: bool,
    /// Shows the album of each song, if there is room.
    pub show_album: bool,
    /// Shows the names of the columns.
    pub titles: bool,
    /// Shows the plays of each song by everybody, by id.
    pub plays: Option<&'a HashMap<String, u32>>,
}

impl<'a> SongList<'a> {
    /// Starts a list with covers, artists and albums.
    pub fn new(songs: &'a [Song]) -> Self {
        Self {
            songs,
            show_cover: true,
            show_artist: true,
            track_numbers: false,
            discs: false,
            playlist: None,
            movable: false,
            show_album: true,
            titles: true,
            plays: None,
        }
    }

    /// Places of the columns in a row.
    fn columns(&self, row: Rect) -> Columns {
        let title = row.left() + 72.0 + if self.show_cover { 48.0 } else { 0.0 };
        let time = row.right() - 64.0;
        let stars = if self.songs.iter().any(|song| song.rating > 0) { 67.0 } else { 0.0 };
        let plays = self.plays.is_some().then(|| {
            if row.width() >= WIDE_LIST { (time - 110.0, 108.0) } else { (time - 60.0, 44.0) }
        });
        let end = plays.map_or(time - 68.0, |(right, width)| right - width - 12.0) - stars;
        let album = title + (end - title) * 0.55;
        let has_room = self.show_album && end - title >= 340.0;
        Columns { title, album: has_room.then_some((album, end)), plays, time }
    }
}

/// Width that a list needs to write "Reproducciones" over its column, instead of an icon.
const WIDE_LIST: f32 = 620.0;

/// Title of a disc in a list of songs, ready to be drawn.
struct DiscTitle {
    disc: u32,
    title: Arc<egui::Galley>,
    /// Explanation, in a line or whole.
    about: Option<Arc<egui::Galley>>,
    is_open: bool,
    height: f32,
}

/// Name of a disc among what is opened in a page.
fn disc_key(disc: u32) -> String {
    format!("disc-{disc}")
}

/// Places of the columns of a list of songs.
struct Columns {
    /// Left side of the title and the artists.
    title: f32,
    /// Both sides of the album, if it's shown.
    album: Option<(f32, f32)>,
    /// Right side of the plays and room for them, if they are shown.
    plays: Option<(f32, f32)>,
    /// Right side of the duration.
    time: f32,
}

/// Columns of a grid and width of each one, like the CSS function `minmax`.
fn columns(width: f32, narrowest: f32, gap: f32) -> (usize, f32) {
    let count = ((width + gap) / (narrowest + gap)).floor().max(1.0);
    (count as usize, (width - gap * (count - 1.0)) / count)
}

/// Draws the cells of a grid that are on screen.
///
/// * `narrowest` - Width that the cells have at least.
/// * `gaps` - Space between columns and between rows.
/// * `height` - Height of a cell of some width.
/// * `cell` - Draws the cell of a position.
pub fn grid(
    ui: &mut Ui,
    count: usize,
    narrowest: f32,
    gaps: (f32, f32),
    height: impl Fn(f32) -> f32,
    mut cell: impl FnMut(&mut Ui, Rect, usize),
) {
    let (columns, width) = columns(ui.available_width(), narrowest, gaps.0);
    let height = height(width);
    let rows = count.div_ceil(columns);
    let all = block(ui, (rows as f32 * (height + gaps.1) - gaps.1).max(0.0));
    let view = ui.clip_rect();
    let pitch = height + gaps.1;
    let first = ((view.top() - all.top()) / pitch).floor().max(0.0) as usize;
    let last = ((view.bottom() - all.top()) / pitch).ceil().max(0.0) as usize;
    for index in first * columns..(last * columns).min(count) {
        let x = all.left() + (index % columns) as f32 * (width + gaps.0);
        let y = all.top() + (index / columns) as f32 * pitch;
        cell(ui, Rect::from_min_size(pos2(x, y), vec2(width, height)), index);
    }
}

/// Draws a grid of cards.
pub fn card_grid(ui: &mut Ui, count: usize, cell: impl FnMut(&mut Ui, Rect, usize)) {
    let height = |width: f32| width + 4.0 + LINE_HEIGHT * 2.0;
    grid(ui, count, 160.0, CARD_GAPS, height, cell);
}

impl App {
    // ---- Cards ----

    /// Draws a card filling the width of a place. Its background appears when the pointer is over
    /// it.
    pub(super) fn card(&mut self, ui: &Ui, rect: Rect, card: &Card) -> CardAction {
        let area = rect.expand(CARD_PADDING);
        if !ui.is_rect_visible(area) {
            return CardAction::default();
        }
        let cover = Rect::from_min_size(rect.min, vec2(rect.width(), rect.width()));
        let id = (rect.min.x as i32, rect.min.y as i32, &card.title);
        let response = clickable(ui, area, ("card", &id));
        let mut action = CardAction { open: response.clicked(), play: false };

        // The button and the links are over the card, and it's still under the pointer there.
        let is_over = ui.rect_contains_pointer(area) || response.has_focus();
        let heat = ui.ctx().animate_bool_with_time(response.id.with("over"), is_over, 0.2);
        ui.painter().rect_filled(area, 16.0, alpha(CARD_FILL, heat));
        let radius = if card.is_round { cover.width() / 2.0 } else { 12.0 };
        let is_over = response.hovered() && ui.rect_contains_pointer(cover);
        let zoom = ui.ctx().animate_bool_with_time(response.id.with("zoom"), is_over, 0.2);
        self.images.cover(ui, cover, radius, &card.image_id, card.empty, 1.0 + 0.04 * zoom);
        focus_ring(ui, &response, cover, radius);

        if card.can_play
            && self.cover_button(ui, cover, 44.0, Icon::Play, ("card-play", &id)).clicked()
        {
            action = CardAction { open: false, play: true };
        }

        let line = |label: Text, y: f32| {
            label.elide(rect.width()).paint(
                ui,
                pos2(rect.center().x, cover.bottom() + 4.0 + y),
                Align2::CENTER_TOP,
            );
        };
        line(text(&card.title).weight(SEMIBOLD), 0.0);
        if !card.subtitle.is_empty() {
            line(text(&card.subtitle).size(SM).weight(NORMAL).color(MUTED), LINE_HEIGHT);
        }
        action
    }

    /// Draws a round button of some size over the lower left corner of a cover.
    pub(super) fn cover_button(
        &mut self,
        ui: &Ui,
        cover: Rect,
        size: f32,
        icon: Icon,
        id: impl egui::AsIdSalt,
    ) -> Response {
        let gap = size * 2.0 / 11.0;
        let corner = cover.left_bottom() + vec2(gap, -gap - size);
        let place = Rect::from_min_size(corner, vec2(size, size));
        let response = clickable(ui, place, id);
        let heat = ui.ctx().animate_bool(response.id.with("hot"), response.hovered());
        let fill = mix(alpha(BACKGROUND, 0.75), PRIMARY, heat);
        ui.painter().circle_filled(place.center(), size / 2.0 * (1.0 + 0.1 * heat), fill);
        let side = (size * 0.4).min(16.0);
        let picture = Rect::from_center_size(place.center(), vec2(side, side));
        let color = mix(WHITE, ON_PRIMARY, heat);
        self.images.icon(ui, picture, icon, color, icon == Icon::Play);
        response
    }

    /// Draws the artists of a card in the line of its subtitle, each one a link to its page.
    ///
    /// * `before` - Text at their left, or nothing.
    fn card_artists(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        before: &str,
        artists: Artists,
        target: &dyn Fn() -> Target,
    ) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let style = |name: &str| text(name).size(SM).weight(NORMAL).color(MUTED);
        let names: Vec<&str> = artists.0.iter().map(|artist| artist.name.as_str()).collect();
        let names = if names.is_empty() { artists.1.to_owned() } else { names.join(", ") };
        let used = style(&joined(&[before, &names])).elide(rect.width()).layout(ui).size().x;
        let mut corner =
            pos2(rect.center().x - used / 2.0, rect.top() + rect.width() + 4.0 + LINE_HEIGHT);
        let end = corner.x + used + 1.0;
        if !before.is_empty() {
            let before = if names.is_empty() { before.to_owned() } else { format!("{before} · ") };
            corner.x = style(&before).paint(ui, corner, Align2::LEFT_TOP).right();
        }
        let id = (rect.min.x as i32, rect.min.y as i32);
        ui.push_id(id, |ui| {
            self.artist_links(ui, corner, end - corner.x, artists, &style, target);
        });
    }

    /// Opens a menu on a card.
    pub(super) fn card_menu(&mut self, ui: &Ui, rect: Rect, target: impl FnOnce() -> Target) {
        let pointer = ui.input(|input| {
            input.pointer.secondary_clicked().then(|| input.pointer.interact_pos()).flatten()
        });
        if let Some(position) = pointer
            && ui.rect_contains_pointer(rect)
        {
            self.open_menu(target(), position);
        }
    }

    /// Draws the card of an album.
    ///
    /// * `year` - Shown before the artists, or nothing.
    pub(super) fn album_card(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        album: &Album,
        year: &str,
        show_artist: bool,
    ) {
        let card = Card {
            image_id: album.image_id.clone(),
            empty: Icon::Album,
            title: album.name.clone(),
            subtitle: String::new(),
            is_round: false,
            can_play: true,
        };
        let action = self.card(ui, rect, &card);
        if action.open {
            self.open(Route::Album(album.id.clone()));
        } else if action.play {
            self.play_album(&album.id, Play::Now);
        }
        if album.song_count > 0 && self.saved.library.has_album(&album.id, album.song_count) {
            self.card_badge(ui, rect, Progress::Done);
        }
        let artists: Artists =
            if show_artist { (&album.album_artists, &album.album_artist) } else { (&[], "") };
        let target = || Target::Album(album.clone());
        self.card_artists(ui, rect, year, artists, &target);
        self.card_menu(ui, rect.expand(CARD_PADDING), target);
    }

    /// Draws the card of an artist.
    pub(super) fn artist_card(&mut self, ui: &Ui, rect: Rect, artist: &Artist) {
        let card = Card {
            image_id: artist.image_id.clone(),
            empty: Icon::Artist,
            title: artist.name.clone(),
            subtitle: String::new(),
            is_round: true,
            can_play: false,
        };
        if self.card(ui, rect, &card).open {
            self.open(Route::Artist(artist.id.clone()));
        }
        self.card_menu(ui, rect.expand(CARD_PADDING), || Target::Artist(artist.clone()));
    }

    /// Draws the card of a playlist.
    pub(super) fn playlist_card(
        &mut self,
        ui: &Ui,
        rect: Rect,
        playlist: &Playlist,
        show_owner: bool,
    ) {
        let owner = crate::rules::playlist_groups::owner_name(&playlist.owner);
        let card = Card {
            image_id: playlist.image_id.clone(),
            empty: Icon::Playlist,
            title: playlist.name.clone(),
            subtitle: if show_owner { owner.to_owned() } else { String::new() },
            is_round: false,
            can_play: true,
        };
        let action = self.card(ui, rect, &card);
        if action.open {
            self.open(Route::Playlist(playlist.id.clone()));
        } else if action.play {
            self.play_playlist(&playlist.id, Play::Now, false);
        }
        let saved = self.saved.library.playlist(&playlist.id);
        let songs = saved.into_iter().flat_map(|saved| saved.songs.iter().map(String::as_str));
        if let Some(progress) = self.saved.progress(songs) {
            self.card_badge(ui, rect, progress);
        }
        self.card_menu(ui, rect.expand(CARD_PADDING), || Target::Playlist(playlist.clone()));
    }

    // ---- Sections ----

    /// Draws the title of a section. Returns true if it was clicked; only if it's a link.
    fn section_title(&mut self, ui: &Ui, rect: Rect, title: &str, is_link: bool) -> bool {
        let label = text(title).size(XXL).weight(BOLD).elide(rect.width() - 100.0);
        let start = pos2(rect.left(), rect.center().y);
        if !is_link {
            label.paint(ui, start, Align2::LEFT_CENTER);
            return false;
        }
        let width = label.clone().layout(ui).size().x;
        let place = Rect::from_min_size(
            pos2(rect.left(), rect.center().y - 12.0),
            vec2(width + 24.0, 24.0),
        );
        let response = clickable(ui, place, ("section", title));
        let color = if response.hovered() { PRIMARY } else { FOREGROUND };
        label.color(color).paint(ui, start, Align2::LEFT_CENTER);
        let icon = Rect::from_center_size(place.right_center() - vec2(6.0, 0.0), vec2(16.0, 16.0));
        self.images.icon(ui, icon, Icon::ChevronRight, color, false);
        response.clicked()
    }

    /// Draws a title over the content of a section.
    pub(super) fn section(&mut self, ui: &mut Ui, title: &str) {
        let rect = block(ui, LINE_HEIGHT);
        self.section_title(ui, rect, title, false);
        ui.add_space(12.0);
    }

    /// Draws a row of cards that moves sideways.
    ///
    /// * `link` - Page opened by the title.
    pub(super) fn row(
        &mut self,
        ui: &mut Ui,
        title: &str,
        link: Option<(Route, Params)>,
        count: usize,
        cells: Cells,
        mut cell: impl FnMut(&mut Self, &mut Ui, Rect, usize),
    ) {
        let Cells { size, gap, margin, wide } = cells;
        let available = ui.available_width();
        let gaps = gap * (count.max(1) - 1) as f32;
        let fitted = (available - gaps) / count.max(1) as f32;
        let width = if wide { size.x.max(fitted) } else { size.x };
        let total = width * count as f32 + gaps;
        let farthest = (total - available).max(0.0);

        let has_arrows = farthest > 0.5;
        let header = block(ui, if has_arrows { 40.0 } else { LINE_HEIGHT });
        if self.section_title(ui, header, title, link.is_some())
            && let Some((route, params)) = link
        {
            self.open_with(route, params);
        }
        ui.add_space(12.0);

        let id = ui.scope_id().with(("row", title, self.visit().id));
        let wanted = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(0.0).min(farthest);
        let mut next = wanted;
        if has_arrows {
            let arrows = [
                (Icon::ChevronLeft, "Anterior", 84.0, wanted > 0.5, -1.0),
                (Icon::ChevronRight, "Siguiente", 40.0, wanted < farthest - 0.5, 1.0),
            ];
            for (icon, label, x, is_on, side) in arrows {
                let place =
                    Rect::from_min_size(header.right_top() - vec2(x, 0.0), vec2(40.0, 40.0));
                let label = format!("{label}: {title}");
                // The tooltip would cover the cards, and the arrow is clear enough.
                let arrow = icon_button(icon, "").icon_size(16.0).fill(SURFACE, SELECTED);
                let arrow = arrow.enabled(is_on).disabled_opacity(0.3);
                let clicked = ui.push_id(label, |ui| arrow.show(ui, &mut self.images, place)).inner;
                if clicked {
                    next = wanted + side * available * 0.85;
                }
            }
        }
        let view = block(ui, size.y);
        if ui.rect_contains_pointer(view) {
            let sideways = ui.input(|input| {
                let delta = input.smooth_scroll_delta();
                if input.modifiers.shift && delta.x == 0.0 { delta.y } else { delta.x }
            });
            next -= sideways;
        }
        next = next.clamp(0.0, farthest);
        ui.data_mut(|data| data.insert_temp(id, next));
        let scroll = ui.ctx().animate_value_with_time(id.with("scroll"), next, 0.25);

        if !ui.is_rect_visible(view) {
            return;
        }
        let view = view.expand(margin);
        super::shell::part(ui, view, title, |ui| {
            for index in 0..count {
                let x = view.left() + margin - scroll + (width + gap) * index as f32;
                let place = Rect::from_min_size(pos2(x, view.top() + margin), vec2(width, size.y));
                if place.expand(margin).intersects(view) {
                    cell(self, ui, place, index);
                }
            }
        });
    }

    /// Draws a row of albums, if there are any.
    pub(super) fn album_row(
        &mut self,
        ui: &mut Ui,
        title: &str,
        link: Option<(Route, Params)>,
        albums: &[Album],
    ) {
        if albums.is_empty() {
            return;
        }
        self.row(ui, title, link, albums.len(), Cells::cards(2.0), |app, ui, rect, index| {
            app.album_card(ui, rect, &albums[index], "", true);
        });
        ui.add_space(GAP);
    }

    /// Draws a row of songs.
    pub(super) fn song_cards(
        &mut self,
        ui: &mut Ui,
        title: &str,
        link: Option<(Route, Params)>,
        songs: &[Song],
    ) {
        let cells = Cells::tiles(SONG_TILE, false);
        self.row(ui, title, link, songs.len(), cells, |app, ui, rect, index| {
            app.song_tile(ui, rect, songs, index);
        });
    }

    // ---- Tiles ----

    /// Draws a wide link with a picture at its left.
    pub(super) fn sticker(
        &mut self,
        ui: &Ui,
        rect: Rect,
        image_id: &str,
        empty: Icon,
        is_round: bool,
        title: &str,
    ) -> bool {
        let response = clickable(ui, rect, ("sticker", title));
        let fill = if response.hovered() { CARD_HOVER } else { CARD_FILL };
        ui.painter().rect_filled(rect, 12.0, fill);
        let (picture, radius) = if is_round {
            let corner = pos2(rect.left() + 8.0, rect.center().y - 36.0);
            (Rect::from_min_size(corner, vec2(72.0, 72.0)), 36.0)
        } else {
            let corner = pos2(rect.left(), rect.center().y - 44.0);
            (Rect::from_min_size(corner, vec2(88.0, 88.0)), 0.0)
        };
        if is_round || rect.height() > 90.0 {
            self.images.cover(ui, picture, radius, image_id, empty, 1.0);
        } else {
            // The picture follows the corners of the tile.
            let corners = CornerRadius { nw: 12, sw: 12, ne: 0, se: 0 };
            self.images.cover_with_corners(ui, picture, corners, image_id, empty, 1.0);
        }
        let left = picture.right() + 12.0;
        let title = text(title).weight(SEMIBOLD).line_height(1.3);
        title.wrap(rect.right() - left - 8.0, 2).paint(
            ui,
            pos2(left, rect.center().y),
            Align2::LEFT_CENTER,
        );
        focus_ring(ui, &response, rect, 12.0);
        response.clicked()
    }

    /// Draws a song of a row, low to tell it from the albums: cover, name, artists and stars.
    fn song_tile(&mut self, ui: &mut Ui, rect: Rect, songs: &[Song], index: usize) {
        let song = &songs[index];
        let response = clickable(ui, rect, ("song-tile", index));
        let fill = if response.hovered() { CARD_HOVER } else { CARD_FILL };
        ui.painter().rect_filled(rect, 12.0, fill);
        let cover = Rect::from_min_size(rect.min, vec2(rect.height(), rect.height()));
        let corners = CornerRadius { nw: 12, sw: 12, ne: 0, se: 0 };
        self.images.cover_with_corners(ui, cover, corners, &song.image_id, Icon::Song, 1.0);
        focus_ring(ui, &response, rect, 12.0);
        let play = self.cover_button(ui, cover, 34.0, Icon::Play, ("song-tile-play", index));

        let left = cover.right() + 12.0;
        let width = rect.right() - 12.0 - left;
        // Without stars, the names go in the middle.
        let height = LINE_HEIGHT * 2.0 + if song.rating > 0 { 15.0 } else { 0.0 };
        let top = rect.center().y - height / 2.0;
        text(&song.name).weight(SEMIBOLD).elide(width).paint(
            ui,
            pos2(left, top),
            Align2::LEFT_TOP,
        );
        let target = || Target::Song(song.clone());
        let style = |name: &str| text(name).size(SM).weight(NORMAL).color(MUTED);
        let artists = (song.artists.as_slice(), song.artist.as_str());
        ui.push_id(("song-tile", index), |ui| {
            let corner = pos2(left, top + LINE_HEIGHT);
            self.artist_links(ui, corner, width, artists, &style, &target);
        });
        if song.rating > 0 {
            let corner = pos2(left, top + height - 6.5);
            stars(ui, &mut self.images, corner, 13.0, song.rating, false, "tile-stars");
        }

        if play.clicked() {
            self.play_songs(songs.to_vec(), Some(&song.id), Play::Now);
        } else if response.clicked() {
            self.open(Route::Album(song.album_id.clone()));
        }
        self.card_menu(ui, rect, target);
    }

    /// Draws a genre, or its mix: a dark tile with the colour of the genre at the left.
    ///
    /// * `plays` - Shows that a click plays it, instead of opening its page.
    ///
    /// Returns true if it was clicked.
    pub(super) fn genre_tile(&mut self, ui: &Ui, rect: Rect, name: &str, plays: bool) -> bool {
        let response = clickable(ui, rect, ("genre", name));
        let fill = if response.hovered() { CARD_HOVER } else { CARD_FILL };
        ui.painter().rect_filled(rect, GENRE_RADIUS, fill);
        let stripe = Rect::from_min_size(rect.min, vec2(8.0, rect.height()));
        let corners = CornerRadius { nw: GENRE_RADIUS, sw: GENRE_RADIUS, ne: 0, se: 0 };
        ui.painter().rect_filled(stripe, corners, genre_color(name));
        let mut right = rect.right() - 16.0;
        if plays {
            let center = pos2(right - 7.0, rect.center().y);
            let icon = Rect::from_center_size(center, vec2(14.0, 14.0));
            let color = if response.hovered() { PRIMARY } else { MUTED };
            self.images.icon(ui, icon, Icon::Play, color, true);
            right = icon.left() - 12.0;
        }
        let start = pos2(rect.left() + 24.0, rect.center().y);
        text(name).elide(right - start.x).paint(ui, start, Align2::LEFT_CENTER);
        focus_ring(ui, &response, rect, f32::from(GENRE_RADIUS));
        response.clicked()
    }

    // ---- Songs ----

    /// Draws a list of songs. A click plays them all from the chosen one.
    pub(super) fn song_list(&mut self, ui: &mut Ui, list: &SongList) {
        let songs = list.songs;
        if list.titles && !songs.is_empty() {
            self.column_titles(ui, list);
        }
        let has_title =
            |index: usize| list.discs && (index == 0 || songs[index].disc != songs[index - 1].disc);
        let width = ui.available_width();
        let titles: Vec<DiscTitle> = (0..songs.len())
            .filter(|index| has_title(*index))
            .map(|index| self.disc_title(ui, songs, songs[index].disc, width))
            .collect();
        let titles_height: f32 = titles.iter().map(|title| title.height).sum();
        let all = block(ui, SONG_ROW * songs.len() as f32 + titles_height);
        let view = ui.clip_rect();
        let mut top = all.top();
        let mut start = 0;
        if titles.is_empty() {
            // Without titles the first song on screen is known at once.
            start = (((view.top() - top) / SONG_ROW).floor().max(0.0) as usize).min(songs.len());
            top += SONG_ROW * start as f32;
        }
        let mut titles = titles.into_iter();
        let mut played = None;
        for index in start..songs.len() {
            if top > view.bottom() {
                break;
            }
            if has_title(index)
                && let Some(title) = titles.next()
            {
                let height = title.height;
                let place = Rect::from_min_size(pos2(all.left(), top), vec2(width, height));
                self.draw_disc_title(ui, place, title);
                top += height;
            }
            let row = Rect::from_min_size(pos2(all.left(), top), vec2(all.width(), SONG_ROW));
            top += SONG_ROW;
            if row.bottom() >= view.top() && self.song_row(ui, row, list, index) {
                played = Some(index);
            }
        }
        if let Some(playlist) = list.playlist
            && list.movable
        {
            self.drag_song(ui, all, playlist, songs);
        }
        if let Some(index) = played {
            if let Some(playlist) = list.playlist {
                self.settings.last_playlist = Some(playlist.to_owned());
            }
            self.play_songs(songs.to_vec(), Some(&songs[index].id), Play::Now);
        }
    }

    /// Marks where the song being dragged would go, and moves it there when it's dropped.
    fn drag_song(&mut self, ui: &Ui, all: Rect, playlist: &str, songs: &[Song]) {
        let id = Id::unique("song-drag");
        let Some((song, from)) = ui.data(|data| data.get_temp::<(String, usize)>(id)) else {
            return;
        };
        // Outside the list, or without the button of the mouse, the song stays where it was.
        let (is_held, pointer) = ui.input(|input| {
            let pointer = &input.pointer;
            (pointer.any_down() || pointer.any_released(), pointer.latest_pos())
        });
        if !is_held {
            ui.data_mut(|data| data.remove::<(String, usize)>(id));
        }
        if !is_held || pointer.is_none_or(|pointer| !all.x_range().contains(pointer.x)) {
            return;
        }
        if let Some(to) = drag_row(ui, all, SONG_ROW, songs.len(), from) {
            ui.data_mut(|data| data.remove::<(String, usize)>(id));
            // The list may have been renewed in the meantime.
            if to != from && songs.get(from).is_some_and(|other| other.id == song) {
                self.move_playlist_song(playlist, songs, from, to);
            }
        }
    }

    /// Prepares the title of a disc and its explanation, folded in a line until it's opened.
    fn disc_title(&self, ui: &Ui, songs: &[Song], disc: u32, width: f32) -> DiscTitle {
        let (title, about) = disc_texts(songs, disc);
        let label = |name: &str| text(name).weight(BOLD).color(PRIMARY).wrap(width - 16.0, 2).layout(ui);
        if title.is_empty() {
            // Only the parts without a name are called by their number.
            let title = label(&format!("Disco {disc}"));
            return DiscTitle { disc, title, about: None, is_open: false, height: DISC_ROW };
        }
        let title = label(title);
        let is_open = self.visit().params.opened.contains(&disc_key(disc));
        let about = (!about.is_empty()).then(|| {
            let about = text(about).size(15.0).weight(NORMAL).color(MUTED).line_height(1.45);
            // The room of the arrow is kept at the right.
            let room = width - 48.0;
            if is_open {
                about.wrap(room.min(760.0), usize::MAX).layout(ui)
            } else {
                about.elide(room).layout(ui)
            }
        });
        let below = about.as_ref().map_or(8.0, |about| about.size().y + ABOUT_MARGIN * 2.0 + 8.0);
        let height = 16.0 + title.size().y + below;
        DiscTitle { disc, title, about, is_open, height }
    }

    /// Draws the title of a disc; a click on its explanation shows or hides the whole text.
    fn draw_disc_title(&mut self, ui: &Ui, rect: Rect, title: DiscTitle) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let corner = rect.min + vec2(8.0, if title.about.is_some() { 16.0 } else { 12.0 });
        let bottom = corner.y + title.title.size().y + 2.0;
        ui.painter().galley(corner, title.title, PRIMARY);
        let Some(about) = title.about else {
            return;
        };
        let size = vec2(rect.width(), about.size().y + ABOUT_MARGIN * 2.0);
        let place = Rect::from_min_size(pos2(rect.left(), bottom), size);
        let corner = place.min + vec2(8.0, ABOUT_MARGIN);
        if title.is_open || about.elided {
            let response = clickable(ui, place, ("disc-about", title.disc));
            hover_fill(ui, place, 8.0, response.hovered(), CARD_FILL);
            focus_ring(ui, &response, place, 8.0);
            let center = pos2(place.right() - 20.0, corner.y + 11.0);
            let icon = if title.is_open { Icon::ChevronUp } else { Icon::ChevronDown };
            let icon_place = Rect::from_center_size(center, vec2(18.0, 18.0));
            self.images.icon(ui, icon_place, icon, MUTED, false);
            if response.clicked() {
                let (opened, key) = (&mut self.params().opened, disc_key(title.disc));
                if !opened.remove(&key) {
                    opened.insert(key);
                }
            }
        }
        ui.painter().galley(corner, about, MUTED);
    }

    /// Draws the names of the columns of a list.
    fn column_titles(&mut self, ui: &mut Ui, list: &SongList) {
        let row = block(ui, TITLES_ROW);
        let columns = list.columns(row);
        let y = row.center().y - 2.0;
        let label = |name: &str| text(name).size(MD).weight(NORMAL).color(MUTED);
        label("#").paint(ui, pos2(row.left() + 28.0, y), Align2::CENTER_CENTER);
        let title = if list.show_cover { row.left() + 60.0 } else { columns.title };
        label("Título").paint(ui, pos2(title, y), Align2::LEFT_CENTER);
        if let Some((right, _)) = columns.plays {
            if row.width() >= WIDE_LIST {
                label("Reproducciones").paint(ui, pos2(right, y), Align2::RIGHT_CENTER);
            } else {
                let place = Rect::from_center_size(pos2(right - 8.0, y), vec2(16.0, 16.0));
                self.images.icon(ui, place, Icon::Headphones, MUTED, false);
            }
        }
        if let Some((album, _)) = columns.album {
            label("Álbum").paint(ui, pos2(album, y), Align2::LEFT_CENTER);
        }
        let place = Rect::from_center_size(pos2(columns.time - 8.0, y), vec2(16.0, 16.0));
        self.images.icon(ui, place, Icon::Clock, MUTED, false);
        let line = Stroke::new(1.0, BORDER);
        ui.painter().hline(row.x_range(), row.bottom() - 6.0, line);
    }

    /// Draws a text that opens a page, underlined under the pointer.
    ///
    /// * `label` - Text already cut to its place.
    /// * `route` - Page that it opens; without it, it's only a text.
    /// * `target` - What its menu is about.
    ///
    /// Returns the place it takes.
    pub(super) fn text_link(
        &mut self,
        ui: &Ui,
        corner: egui::Pos2,
        label: Text,
        route: Option<Route>,
        id: impl egui::AsIdSalt,
        target: &dyn Fn() -> Target,
    ) -> Rect {
        let size = label.clone().layout(ui).size();
        let Some(route) = route else {
            return label.paint(ui, corner, Align2::LEFT_TOP);
        };
        let response = clickable(ui, Rect::from_min_size(corner, size), id);
        let is_hot = response.hovered() || response.has_focus();
        let label = if is_hot { label.color(FOREGROUND).underline(true) } else { label };
        let place = label.paint(ui, corner, Align2::LEFT_TOP);
        self.menu_on(&response, target);
        if response.clicked() {
            self.open(route);
        }
        place
    }

    /// Draws the artists of a song or an album, each one a link to its page.
    ///
    /// * `style` - Gives their looks to the names.
    pub(super) fn artist_links(
        &mut self,
        ui: &Ui,
        corner: egui::Pos2,
        width: f32,
        (artists, name): Artists,
        style: &dyn Fn(&str) -> Text,
        target: &dyn Fn() -> Target,
    ) {
        if artists.is_empty() {
            style(name).elide(width).paint(ui, corner, Align2::LEFT_TOP);
            return;
        }
        let end = corner.x + width;
        let mut x = corner.x;
        for (index, artist) in artists.iter().enumerate() {
            if index > 0 {
                // Without room for some letters more, it ends here.
                if end - x < 32.0 {
                    break;
                }
                x = style(", ").paint(ui, pos2(x, corner.y), Align2::LEFT_TOP).right();
            }
            let route = (!artist.id.is_empty()).then(|| Route::Artist(artist.id.clone()));
            let label = style(&artist.name).elide(end - x);
            let id = ("artist", index);
            x = self.text_link(ui, pos2(x, corner.y), label, route, id, target).right();
        }
    }

    /// Draws a song of a list. Returns true if it has to be played.
    fn song_row(&mut self, ui: &mut Ui, row: Rect, list: &SongList, index: usize) -> bool {
        let song = &list.songs[index];
        let mut response = clickable(ui, row, ("song", index));
        if list.movable && !self.is_moving {
            response = response.interact(Sense::click_and_drag());
            if response.drag_started() {
                let drag = (song.id.clone(), index);
                ui.data_mut(|data| data.insert_temp(Id::unique("song-drag"), drag));
            }
        }
        let is_current = self.now.song.as_ref().is_some_and(|current| current.id == song.id);
        let more = Rect::from_center_size(
            pos2(row.right() - 30.0, row.center().y),
            vec2(44.0, 44.0),
        );
        if response.dragged() {
            ui.painter().rect_filled(row, 8.0, SELECTED);
        } else if ui.rect_contains_pointer(row) {
            ui.painter().rect_filled(row, 8.0, SURFACE);
        } else if is_current {
            ui.painter().rect_filled(row, 8.0, alpha(SELECTED, 0.45));
        }
        focus_ring(ui, &response, row, 8.0);
        let target = || match list.playlist {
            Some(playlist) => Target::PlaylistSong(song.clone(), playlist.to_owned()),
            None => Target::Song(song.clone()),
        };

        let center = pos2(row.left() + 28.0, row.center().y);
        if is_current {
            let place = Rect::from_center_size(center - vec2(0.0, 2.0), vec2(16.0, 16.0));
            self.images.icon(ui, place, Icon::VolumeMax, PRIMARY, false);
        } else {
            let number = if list.track_numbers { song.track as usize } else { index + 1 };
            text(number.to_string()).size(MD).weight(NORMAL).color(MUTED).paint(
                ui,
                center,
                Align2::CENTER_CENTER,
            );
        }
        if list.show_cover {
            let corner = pos2(row.left() + 60.0, center.y - 24.0);
            let cover = Rect::from_min_size(corner, vec2(48.0, 48.0));
            self.images.cover(ui, cover, 4.0, &song.image_id, Icon::Song, 1.0);
        }
        let columns = list.columns(row);
        let mut left = columns.title;
        let mut right = columns.time;
        let time = text(duration(song.duration)).weight(NORMAL).color(MUTED);
        right = time.paint(ui, pos2(right, center.y), Align2::RIGHT_CENTER).left() - 12.0;
        if let Some((end, width)) = columns.plays {
            let count = list.plays.and_then(|plays| plays.get(&song.id)).copied().unwrap_or(0);
            if count > 0 {
                let count = text(count.to_string()).weight(NORMAL).color(MUTED);
                let left = count.paint(ui, pos2(end, center.y), Align2::RIGHT_CENTER).left();
                let place = Rect::from_center_size(pos2(left - 14.0, center.y), vec2(14.0, 14.0));
                self.images.icon(ui, place, Icon::Headphones, alpha(MUTED, 0.75), false);
            }
            right = end - width - 12.0;
        }
        if song.rating > 0 {
            right -= 55.0;
            let corner = pos2(right, center.y);
            stars(ui, &mut self.images, corner, 11.0, song.rating, false, "row-stars");
            right -= 12.0;
        }

        if let Some((start, end)) = columns.album {
            // Its place doesn't depend on the time and the stars of this song.
            right = start - 16.0;
            let route = (!song.album_id.is_empty()).then(|| Route::Album(song.album_id.clone()));
            let album = text(&song.album).size(MD).weight(NORMAL).color(MUTED).elide(end - start);
            let height = album.clone().layout(ui).size().y;
            let corner = pos2(start, center.y - height / 2.0);
            ui.push_id(index, |ui| self.text_link(ui, corner, album, route, "album", &target));
        }

        let color = if is_current { PRIMARY } else { FOREGROUND };
        let title = text(&song.name).weight(MEDIUM).color(color).elide(right - left);
        if list.show_artist && !song.artist.is_empty() {
            title.paint(ui, pos2(left, center.y), Align2::LEFT_BOTTOM);
            left += self.song_badge(ui, pos2(left, center.y + 8.0), &song.id);
            let style = |name: &str| text(name).size(SM).weight(NORMAL).color(MUTED);
            let corner = pos2(left, center.y);
            ui.push_id(index, |ui| {
                let artists = (song.artists.as_slice(), song.artist.as_str());
                self.artist_links(ui, corner, right - left, artists, &style, &target);
            });
        } else {
            left += self.song_badge(ui, pos2(left, center.y), &song.id);
            title.elide(right - left).paint(ui, pos2(left, center.y), Align2::LEFT_CENTER);
        }

        self.menu_on(&response, target);
        let control = icon_button(Icon::More, "Más opciones").icon_size(16.0).color(MUTED);
        let is_menu = ui.push_id(index, |ui| control.show(ui, &mut self.images, more)).inner;
        if is_menu {
            self.open_menu(target(), more.left_bottom());
        }
        response.clicked() && !is_menu
    }

    // ---- Headers ----

    /// Draws a round button with an icon and a text, for the headers.
    ///
    /// Returns its response, and None while its action hasn't ended.
    pub(super) fn header_button(
        &mut self,
        ui: &Ui,
        rect: Rect,
        icon: Icon,
        label: &str,
        style: HeaderStyle,
    ) -> Option<Response> {
        let is_busy = self.busy == Some(icon);
        let sense = if style.enabled && !is_busy { Sense::click() } else { Sense::hover() };
        let mut response = ui.interact(rect, ui.scope_id().with(("header", label)), sense);
        if style.enabled {
            response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        let is_hot = style.enabled && response.hovered();
        let (fill, color) = match (style.main, is_hot) {
            (true, true) => (brightness(PRIMARY, 1.1), ON_PRIMARY),
            (true, false) => (PRIMARY, ON_PRIMARY),
            (false, true) => (SELECTED, FOREGROUND),
            (false, false) => (alpha(CARD_HOVER, 0.75), FOREGROUND),
        };
        let opacity = if style.enabled { 1.0 } else { 0.5 };
        ui.painter().rect_filled(rect, rect.height() / 2.0, alpha(fill, opacity));
        focus_ring(ui, &response, rect, rect.height() / 2.0);
        let padding = if style.main { 24.0 } else { 16.0 };
        let x = if style.only_icon { rect.center().x - 8.0 } else { rect.left() + padding };
        let place = Rect::from_min_size(pos2(x, rect.center().y - 8.0), vec2(16.0, 16.0));
        if is_busy {
            spinner(ui, place.center(), 20.0, color);
        } else if let Some(progress) = style.progress {
            let colors = (PRIMARY, ON_PRIMARY);
            draw_badge(ui, &mut self.images, place.center(), 24.0, progress, colors);
        } else {
            let tint = if style.active { PRIMARY } else { color };
            let is_filled = style.active || style.main;
            self.images.icon(ui, place, icon, alpha(tint, opacity), is_filled);
        }
        if style.only_icon {
            response = tooltip(response, label);
        } else {
            let weight = if style.main { BOLD } else { NORMAL };
            text(label).weight(weight).color(alpha(color, opacity)).paint(
                ui,
                pos2(place.right() + 8.0, rect.center().y),
                Align2::LEFT_CENTER,
            );
        }
        (!is_busy).then_some(response)
    }
}

/// How a button of a header looks.
#[derive(Clone, Copy)]
pub struct HeaderStyle {
    /// The one that plays.
    pub main: bool,
    pub only_icon: bool,
    /// Marks that it's on.
    pub active: bool,
    /// Shows the mark of the downloads instead of the icon.
    pub progress: Option<Progress>,
    pub enabled: bool,
    /// It goes at the right side.
    pub at_end: bool,
}

/// A normal button.
pub const PLAIN: HeaderStyle = HeaderStyle {
    main: false,
    only_icon: false,
    active: false,
    progress: None,
    enabled: true,
    at_end: false,
};

/// Heights of the artists and of the year in a header.
const ARTISTS: f32 = 20.0;
const YEAR: f32 = 24.0;

/// Size of a button of a header that only has an icon.
const ICON_BUTTON: f32 = 48.0;

/// Width of a button of a header.
pub fn header_button_width(ui: &Ui, label: &str, style: HeaderStyle) -> f32 {
    if style.only_icon {
        return ICON_BUTTON;
    }
    let (weight, padding) = if style.main { (BOLD, 24.0) } else { (NORMAL, 16.0) };
    text(label).weight(weight).layout(ui).size().x + 24.0 + padding * 2.0
}

/// A button of a header: icon, text and looks.
pub type HeaderButton = (Icon, &'static str, HeaderStyle);

/// A link of a header.
pub struct Pill {
    pub label: String,
    pub route: Route,
    pub params: Params,
}

/// Artists of something, and the text for when they aren't known one by one.
pub type Artists<'a> = (&'a [Named], &'a str);

/// Content of the header of an album, an artist or a playlist.
pub struct Header<'a> {
    pub image_id: &'a str,
    pub empty: Icon,
    pub is_round: bool,
    pub title: &'a str,
    /// Artists of an album, and what their menu is about.
    pub artists: Option<(Artists<'a>, &'a dyn Fn() -> Target)>,
    pub pills: Vec<Pill>,
    /// Biography of an artist or description of a playlist.
    pub about: &'a str,
    pub details: String,
    /// Sound quality, before the details.
    pub mark: Option<Mark>,
    /// Year of an album, after the details.
    pub year: Option<Pill>,
    /// Puts the button of the menu over the cover.
    pub menu_on_cover: bool,
    pub buttons: Vec<HeaderButton>,
}

/// What the user did with a header.
pub enum HeaderAction {
    /// Pressed the button with this icon, which is under this point.
    Press(Icon, egui::Pos2),
    /// Wants to read the whole text.
    ReadAbout,
}

impl App {
    /// Draws the header of an album, an artist or a playlist.
    pub(super) fn detail_header(&mut self, ui: &mut Ui, header: &Header) -> Option<HeaderAction> {
        let is_narrow = self.ctx.content_rect().width() < NARROW;
        let (side, title_size) = match is_narrow {
            // Big texts next to the open queue: the buttons need the room of the cover.
            _ if ui.available_width() < 480.0 => (120.0, 24.0),
            true => (176.0, 24.0),
            false => (240.0, 32.0),
        };
        // It goes over the margins of the page.
        let full = ui.available_width() + GAP * 2.0;
        let width = full - GAP * 3.0 - side;
        let title = text(header.title).size(title_size).weight(BOLD).line_height(1.2);
        let title = title.wrap(width, 2).layout(ui);

        // Everything is measured first, because it's aligned with the bottom.
        let pill_widths: Vec<f32> = header
            .pills
            .iter()
            .map(|pill| (text(&pill.label).weight(NORMAL).layout(ui).size().x + 27.2).min(width))
            .collect();
        let (pills, pills_height) = flow(&pill_widths, 29.4, width);
        let button_widths: Vec<f32> = header
            .buttons
            .iter()
            .map(|(_, label, style)| header_button_width(ui, label, *style))
            .collect();
        let (mut buttons, buttons_height) = flow(&button_widths, 52.0, width);
        if buttons_height <= 52.0 {
            let used = buttons.last().map_or(0.0, |last| last.right());
            for (place, (_, _, style)) in buttons.iter_mut().zip(&header.buttons) {
                if style.at_end {
                    *place = place.translate(vec2(width - used, 0.0));
                }
            }
        }
        let about = (!header.about.is_empty()).then(|| {
            let about = text(header.about).size(MD).weight(NORMAL).line_height(1.5);
            about.wrap(width.min(800.0), 2).layout(ui)
        });
        // The title and the artists make a block, apart from the rest.
        let artists_height = if header.artists.is_some() { 4.0 + ARTISTS + 8.0 } else { 0.0 };
        let mut height = title.size().y + 8.0 + artists_height + buttons_height + 8.0;
        for part in [pills_height, about.as_ref().map_or(0.0, |about| about.size().y)] {
            height += if part > 0.0 { part + 8.0 } else { 0.0 };
        }
        let details_height = match (header.details.is_empty(), &header.year) {
            (true, None) => 0.0,
            (_, None) => LINE_HEIGHT,
            (_, Some(_)) => YEAR,
        };
        height += if details_height > 0.0 { details_height + 8.0 } else { 0.0 };

        let total = (height.max(side) + GAP * 2.0).max(288.0) - GAP;
        let inner = block(ui, total);
        let area = Rect::from_min_max(
            inner.min - vec2(GAP, GAP),
            inner.max + vec2(GAP, 0.0),
        );
        let backdrop = area.expand(32.0);
        let mut painter = ui.new_child(egui::UiBuilder::new().max_rect(area));
        painter.set_clip_rect(area.intersect(ui.clip_rect()));
        let fade = Some((0.3, 0.95));
        self.images.backdrop(&painter, backdrop, header.image_id, 16.0, 0.35, 0.3, fade);
        // Lighter than in other places, to be read over any cover.
        let muted = mix(MUTED, FOREGROUND, 0.6);

        let bottom = area.bottom() - GAP;
        let cover = Rect::from_min_size(
            pos2(area.left() + GAP, bottom - side),
            vec2(side, side),
        );
        let radius = if header.is_round { side / 2.0 } else { 12.0 };
        let shadow = Shadow { offset: [0, 8], blur: 32, spread: 0, color: Color32::from_black_alpha(128) };
        ui.painter().add(shadow.as_shape(cover, radius));
        self.images.cover(ui, cover, radius, header.image_id, header.empty, 1.0);

        let mut action = None;
        if header.menu_on_cover {
            let more = self.cover_button(ui, cover, 44.0, Icon::More, "cover-more");
            focus_ring(ui, &more, more.rect, more.rect.height() / 2.0);
            let more = tooltip(more, "Más opciones");
            if more.clicked() {
                action = Some(HeaderAction::Press(Icon::More, more.rect.left_bottom()));
            }
        }
        let left = cover.right() + GAP;
        let mut top = bottom - height;
        let title_height = title.size().y;
        ui.painter().galley(pos2(left, top), title, FOREGROUND);
        top += title_height + 8.0;
        if let Some((artists, target)) = header.artists {
            let middle = top - 4.0 + ARTISTS / 2.0;
            let icon = Rect::from_center_size(pos2(left + 8.5, middle), vec2(17.0, 17.0));
            self.images.icon(ui, icon, Icon::Artist, muted, false);
            let corner = pos2(icon.right() + 7.0, middle - LINE_HEIGHT / 2.0);
            let style = |name: &str| text(name).weight(NORMAL).color(muted);
            self.artist_links(ui, corner, left + width - corner.x, artists, &style, target);
            top += artists_height;
        }
        if !pills.is_empty() {
            self.draw_pills(ui, pos2(left, top), LG, &pills, &header.pills);
            top += pills_height + 8.0;
        }
        if let Some(about) = about {
            let rect = Rect::from_min_size(pos2(left, top), about.size());
            let is_link = header.is_round;
            let response = is_link.then(|| clickable(ui, rect, "about"));
            ui.painter().galley(rect.min, about, FOREGROUND);
            if response.is_some_and(|response| response.clicked()) {
                action = Some(HeaderAction::ReadAbout);
            }
            top += rect.height() + 8.0;
        }
        if details_height > 0.0 {
            const MARK: f32 = 14.0;
            let mut x = left;
            let middle = top + details_height / 2.0;
            if let Some(mark) = header.mark {
                self.draw_mark(ui, pos2(x, middle), MARK, mark, muted);
                x += mark_width(mark, MARK) + 10.0;
            }
            let details = text(&header.details).weight(NORMAL).color(muted);
            let details = details.elide(left + width - x);
            x = details.paint(ui, pos2(x, middle), Align2::LEFT_CENTER).right();
            if let Some(year) = &header.year {
                let label = text(&year.label).size(MD).weight(NORMAL).layout(ui);
                let size = vec2(label.size().x + 25.0, YEAR);
                let place = Rect::from_min_size(egui::Pos2::ZERO, size);
                let corner = pos2(if x > left { x + 10.0 } else { left }, top);
                self.draw_pills(ui, corner, MD, &[place], std::slice::from_ref(year));
            }
            top += details_height + 8.0;
        }
        top += 8.0;
        for ((icon, label, style), place) in header.buttons.iter().zip(&buttons) {
            let mut rect = place.translate(vec2(left, top));
            if style.only_icon {
                rect = Rect::from_center_size(rect.center(), vec2(ICON_BUTTON, ICON_BUTTON));
            }
            let response = self.header_button(ui, rect, *icon, label, *style);
            if response.is_some_and(|response| response.clicked()) {
                action = Some(HeaderAction::Press(*icon, rect.left_bottom()));
            }
        }
        action
    }

    /// Draws the links of a header.
    ///
    /// * `size` - Size of their texts.
    fn draw_pills(
        &mut self,
        ui: &Ui,
        corner: egui::Pos2,
        size: f32,
        places: &[Rect],
        pills: &[Pill],
    ) {
        for (pill, place) in pills.iter().zip(places) {
            let rect = place.translate(corner.to_vec2());
            let response = clickable(ui, rect, ("pill", &pill.label));
            let fill = if response.hovered() {
                Color32::from_rgb(79, 55, 139)
            } else {
                alpha(SELECTED, 0.7)
            };
            ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
            text(&pill.label).size(size).weight(NORMAL).elide(rect.width() - 24.0).paint(
                ui,
                rect.center(),
                Align2::CENTER_CENTER,
            );
            focus_ring(ui, &response, rect, rect.height() / 2.0);
            if response.clicked() {
                self.open_with(pill.route.clone(), pill.params.clone());
            }
        }
    }

    // ---- Filters ----

    /// Draws the title of a page.
    ///
    /// * `right` - Height kept for the buttons that the page draws at the right.
    ///
    /// Returns the place of the whole line.
    pub(super) fn page_title(
        &mut self,
        ui: &mut Ui,
        title: &str,
        count: Option<usize>,
        right: f32,
    ) -> Rect {
        let rect = block(ui, right.max(LINE_HEIGHT));
        let title = text(title).size(TITLE).weight(BOLD).elide(rect.width() * 0.6);
        let title = title.paint(ui, rect.left_center(), Align2::LEFT_CENTER);
        if let Some(count) = count {
            text(count.to_string()).weight(NORMAL).color(MUTED).paint(
                ui,
                pos2(title.right() + 12.0, rect.center().y),
                Align2::LEFT_CENTER,
            );
        }
        ui.add_space(GAP);
        rect
    }

    /// Draws the search box of a page.
    pub(super) fn search_box(&mut self, ui: &mut Ui, placeholder: &str, focus: bool) {
        let row = block(ui, 52.0);
        self.search_field(ui, row.with_max_x(row.right().min(row.left() + SEARCH)), placeholder, focus);
        ui.add_space(GAP);
    }

    /// Draws the search box of a page with its filters at the right side of the same line.
    ///
    /// * `filters` - Icon, text and whether each one is on. Without room, only their icons.
    /// * `are_shown` - Whether they can be used now; their place is kept.
    ///
    /// Returns the filter clicked.
    pub(super) fn search_line(
        &mut self,
        ui: &mut Ui,
        placeholder: &str,
        filters: &[(Icon, &str, bool)],
        are_shown: bool,
    ) -> Option<usize> {
        const HEIGHT: f32 = 40.0;
        let row = block(ui, 52.0);
        let total = |widths: &[f32]| widths.iter().map(|width| width + 8.0).sum::<f32>() + 8.0;
        let mut widths: Vec<f32> =
            filters.iter().map(|(icon, label, _)| chip_width(ui, Some(*icon), label)).collect();
        let only_icons = row.width() - total(&widths) < 260.0;
        if only_icons {
            widths.fill(HEIGHT);
        }
        let mut left = row.right() - total(&widths) + 16.0;
        let end = (left - 16.0).min(row.left() + SEARCH);
        self.search_field(ui, row.with_max_x(end), placeholder, false);
        let mut clicked = None;
        for (index, ((icon, label, is_on), width)) in filters.iter().zip(widths).enumerate() {
            let corner = pos2(left, row.center().y - HEIGHT / 2.0);
            let rect = Rect::from_min_size(corner, vec2(width, HEIGHT));
            left += width + 8.0;
            if are_shown
                && self.chip(ui, rect, (Some(*icon), label, *is_on), HEIGHT / 2.0, only_icons)
            {
                clicked = Some(index);
            }
        }
        ui.add_space(GAP);
        clicked
    }

    /// Draws the field where the text to search is written.
    fn search_field(&mut self, ui: &mut Ui, rect: Rect, placeholder: &str, focus: bool) {
        let id = self.visit().id;
        let mut value = std::mem::take(&mut self.params().text);
        let field = super::kit::input(&mut value, ("search", id));
        let field = field.placeholder(placeholder).margins(48.0, 48.0).round();
        let field = if focus { field.focus() } else { field };
        let mut has_changed = field.show(ui, rect).changed();
        let icon = Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(16.0, 16.0));
        self.images.icon(ui, icon, Icon::Search, FOREGROUND, false);
        if !value.is_empty() {
            let place = Rect::from_center_size(
                pos2(rect.right() - 28.0, rect.center().y),
                vec2(40.0, 40.0),
            );
            let clear = icon_button(Icon::Close, "Limpiar").icon_size(16.0);
            if clear.show(ui, &mut self.images, place) {
                value.clear();
                has_changed = true;
            }
        }
        let time = ui.input(|input| input.time);
        let params = self.params();
        params.text = value;
        if has_changed {
            params.typed_at = time;
        }
    }

    /// Uses the text of the search box once the user stops writing.
    ///
    /// Returns the text to search.
    pub(super) fn typed_search(&mut self, ui: &Ui) -> String {
        const DELAY: f64 = 0.3;
        let time = ui.input(|input| input.time);
        let params = self.params();
        if params.text.trim() != params.search {
            let left = params.typed_at + DELAY - time;
            if left <= 0.0 {
                params.search = params.text.trim().to_owned();
            } else {
                ui.request_repaint_after_secs(left as f32);
            }
        }
        params.search.clone()
    }

    /// Draws some options in as many lines as needed. Returns the one clicked.
    ///
    /// * `chips` - Icon, text and whether each one is on. One without text is a separator.
    pub(super) fn chips(&mut self, ui: &mut Ui, chips: &[(Option<Icon>, &str, bool)]) -> Option<usize> {
        let widths: Vec<f32> =
            chips.iter().map(|(icon, label, _)| chip_width(ui, *icon, label)).collect();
        let (places, height) = flow(&widths, 40.0, ui.available_width());
        let all = block(ui, height);
        let mut clicked = None;
        for (index, (chip, place)) in chips.iter().zip(places).enumerate() {
            let place = place.translate(all.min.to_vec2());
            if chip.1.is_empty() {
                let line = Stroke::new(1.0, BORDER);
                ui.painter().vline(place.center().x, place.shrink(8.0).y_range(), line);
            } else if self.chip(ui, place, *chip, 8.0, false) {
                clicked = Some(index);
            }
        }
        ui.add_space(GAP);
        clicked
    }

    /// Draws a button that can be on. Returns true if it was clicked.
    ///
    /// * `radius` - Of its corners.
    /// * `only_icon` - Shows its text only when the pointer is over it.
    fn chip(
        &mut self,
        ui: &Ui,
        rect: Rect,
        (icon, label, is_on): (Option<Icon>, &str, bool),
        radius: f32,
        only_icon: bool,
    ) -> bool {
        let response = clickable(ui, rect, ("chip", label));
        let color = if is_on { ON_SELECTED } else { FOREGROUND };
        if is_on {
            ui.painter().rect_filled(rect, radius, SELECTED);
        } else {
            hover_fill(ui, rect, radius, response.hovered(), SURFACE);
            let stroke = Stroke::new(1.0, BORDER);
            ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);
        }
        let mut left = rect.left() + 13.0;
        if let Some(icon) = icon {
            let corner = pos2(left, rect.center().y - 7.0);
            let place = Rect::from_min_size(corner, vec2(14.0, 14.0));
            let color = if is_on { PRIMARY } else { FOREGROUND };
            self.images.icon(ui, place, icon, color, false);
            left += 20.4;
        }
        focus_ring(ui, &response, rect, radius);
        if only_icon {
            return tooltip(response, label).clicked();
        }
        let start = pos2(left, rect.center().y);
        text(label).weight(NORMAL).color(color).paint(ui, start, Align2::LEFT_CENTER);
        response.clicked()
    }
}

/// Width of a button that can be on.
fn chip_width(ui: &Ui, icon: Option<Icon>, label: &str) -> f32 {
    if label.is_empty() {
        return 9.0;
    }
    let icon_width = if icon.is_some() { 20.4 } else { 0.0 };
    text(label).weight(NORMAL).layout(ui).size().x + 26.0 + icon_width
}

/// Places things one after another in as many lines as needed, 8 units apart.
///
/// Returns their places from the corner and the total height.
fn flow(widths: &[f32], height: f32, available: f32) -> (Vec<Rect>, f32) {
    let (mut x, mut y) = (0.0, 0.0);
    let mut places = Vec::with_capacity(widths.len());
    for width in widths {
        if x > 0.0 && x + width > available + 0.5 {
            (x, y) = (0.0, y + height + 8.0);
        }
        places.push(Rect::from_min_size(pos2(x, y), vec2(*width, height)));
        x += width + 8.0;
    }
    let total = if places.is_empty() { 0.0 } else { y + height };
    (places, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_the_columns_like_a_browser() {
        assert_eq!(columns(720.0, 160.0, 12.0), (4, 171.0));
        assert_eq!(columns(100.0, 160.0, 12.0).0, 1);
    }

    #[test]
    fn continues_in_another_line_when_there_is_no_room() {
        let (places, height) = flow(&[60.0, 60.0, 60.0], 40.0, 130.0);
        assert_eq!((places[1].left(), places[2].left()), (68.0, 0.0));
        assert_eq!((places[2].top(), height), (48.0, 88.0));
        assert_eq!(flow(&[], 40.0, 100.0).1, 0.0);
    }

    #[test]
    fn gives_the_genres_the_colours_of_feishin() {
        assert_eq!(genre_color("Power Metal"), Color32::from_rgb(0xa1, 0x03, 0x47));
        assert_eq!(genre_color("Dance & DJ"), Color32::from_rgb(0xa4, 0xd6, 0x9c));
        assert_eq!(genre_color("Clásica"), Color32::from_rgb(0xbb, 0x8f, 0x7e));
        // It would be too dark.
        assert_eq!(genre_color("Hard Rock"), Color32::from_rgb(48, 48, 120));
    }
}
