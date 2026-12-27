//! Big player over its own blurred cover, with the lyrics or the queue at its side.

use super::app::{App, Route};
use super::icons::Icon;
use super::kit::{LINE_HEIGHT, clickable, focus_ring, shortcut, stars, text, tooltip};
use super::menus::Target;
use super::shell::part;
use super::theme::*;
use crate::model::Song;
use eframe::egui::{
    Align2, Color32, CornerRadius, Id, Key, Rect, Sense, Shadow, Ui, emath::easing::cubic_out,
    pos2, vec2,
};

/// Time that it takes to go up or down.
const SLIDE_SECONDS: f32 = 0.35;

/// Widest content.
const MAX_WIDTH: f32 = 1760.0;

/// Largest and smallest cover.
const COVER: (f32, f32) = (544.0, 128.0);

/// Size of the title.
const TITLE_SIZE: f32 = 28.0;

/// Height of the line with the sound quality.
const QUALITY: f32 = 20.0;

/// Size of the stars.
const STARS: f32 = 36.0;

/// Shadow under the cover.
const SHADOW: Shadow =
    Shadow { offset: [0, 16], blur: 48, spread: 0, color: Color32::from_black_alpha(128) };

/// What is shown next to the cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Lyrics,
    Queue,
}

/// State of the big player.
#[derive(Default)]
pub struct BigPlayer {
    pub open: bool,
    pub panel: Option<Panel>,
}

impl BigPlayer {
    /// How much of it is on screen: 0 is nothing and 1 the whole.
    fn shown(&self, ui: &Ui) -> f32 {
        let id = Id::unique("big-player");
        ui.ctx().animate_bool_with_time_and_easing(id, self.open, SLIDE_SECONDS, cubic_out)
    }

    /// Whether it hides the page completely.
    pub fn covers(&self, ui: &Ui) -> bool {
        self.shown(ui) >= 1.0
    }
}

impl App {
    /// Draws the big player over the page, if it's open or on its way.
    pub(super) fn show_big_player(&mut self, ui: &mut Ui, place: Rect) {
        let song = self.now.song.clone();
        self.big.open &= song.is_some();
        if self.big.open
            && self.dialog.is_none()
            && self.menu.is_none()
            && shortcut(&self.ctx, Key::Escape)
        {
            self.big.open = false;
        }
        let shown = self.big.shown(ui);
        let Some(song) = song.filter(|_| shown > 0.0) else {
            return;
        };
        let rect = place.translate(vec2(0.0, place.height() * (1.0 - shown)));
        part(ui, place, "big-player", |ui| {
            // Nothing below gets the pointer.
            ui.interact(rect, Id::unique("big-player-floor"), Sense::click_and_drag());
            ui.painter().rect_filled(rect, 0.0, BACKGROUND);
            self.images.backdrop(ui, rect.expand(64.0), &song.image_id, 48.0, 0.28, 0.5, None);

            let width = (rect.width().min(MAX_WIDTH) - 96.0).max(1.0);
            let content = Rect::from_x_y_ranges(
                rect.center().x - width / 2.0..=rect.center().x + width / 2.0,
                rect.top() + 72.0..=rect.bottom() - 32.0,
            );
            let half = (width - 48.0) / 2.0;
            let column = match self.big.panel {
                Some(_) => content.with_max_x(content.left() + half),
                None => content,
            };
            self.big_song(ui, column, &song);
            let panel = content.with_min_x(content.right() - half);
            match self.big.panel {
                Some(Panel::Lyrics) => part(ui, panel, "lyrics", |ui| self.show_lyrics(ui)),
                Some(Panel::Queue) => {
                    ui.painter().rect_filled(panel, 16.0, Color32::from_black_alpha(89));
                    if part(ui, panel, "big-queue", |ui| self.queue(ui)) {
                        self.big.panel = None;
                    }
                }
                None => {}
            }
            self.close_pill(ui, rect);
        });
    }

    /// Draws the button that goes back to the page.
    fn close_pill(&mut self, ui: &Ui, rect: Rect) {
        let label = text("Cerrar").weight(NORMAL).color(WHITE);
        let width = label.clone().layout(ui).size().x + 54.0;
        let pill = Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(width, 44.0));
        let response = clickable(ui, pill, "big-close");
        let shade = if response.hovered() { 166 } else { 102 };
        ui.painter().rect_filled(pill, 22.0, Color32::from_black_alpha(shade));
        focus_ring(ui, &response, pill, 22.0);
        let icon = Rect::from_center_size(pos2(pill.left() + 21.0, pill.center().y), vec2(18.0, 18.0));
        self.images.icon(ui, icon, Icon::ChevronDown, WHITE, false);
        label.paint(ui, pos2(pill.left() + 34.0, pill.center().y), Align2::LEFT_CENTER);
        if response.clicked() {
            self.big.open = false;
        }
    }

    /// Draws the cover, the names and the stars of the song.
    fn big_song(&mut self, ui: &mut Ui, column: Rect, song: &Song) {
        let title_height = TITLE_SIZE * 1.4;
        let texts = 20.0 + title_height + (8.0 + LINE_HEIGHT) * 2.0 + QUALITY + 16.0 + STARS;
        let (largest, smallest) = COVER;
        let side = largest.min(column.width()).min(column.height() - texts).max(smallest);
        let x = column.center().x;
        let mut top = column.center().y - (side + texts) / 2.0;
        let cover = Rect::from_min_size(pos2(x - side / 2.0, top), vec2(side, side));
        ui.painter().add(SHADOW.as_shape(cover, CornerRadius::same(16)));
        self.images.cover(ui, cover, 16.0, &song.image_id, Icon::Song, 1.0);
        let target = || Target::Song(song.clone());
        if !song.album_id.is_empty() {
            let response = clickable(ui, cover, "big-cover");
            focus_ring(ui, &response, cover, 16.0);
            self.menu_on(&response, target);
            if tooltip(response, "Ir al álbum").clicked() {
                self.open(Route::Album(song.album_id.clone()));
            }
        }
        top += side + 20.0;

        let width = column.width();
        let title = text(&song.name).size(TITLE_SIZE).weight(BOLD).color(WHITE).line_height(1.4);
        title.elide(width).paint(ui, pos2(x, top), Align2::CENTER_TOP);
        top += title_height + 8.0;
        let style = |name: &str| text(name).size(XL).weight(NORMAL);
        let names: Vec<&str> = song.artists.iter().map(|artist| artist.name.as_str()).collect();
        let names = if names.is_empty() { song.artist.clone() } else { names.join(", ") };
        let used = style(&names).elide(width).layout(ui).size().x;
        let corner = pos2(x - used / 2.0, top);
        let artists = (song.artists.as_slice(), song.artist.as_str());
        self.artist_links(ui, corner, used + 1.0, artists, &style, &target);
        top += LINE_HEIGHT + 8.0;
        let route = (!song.album_id.is_empty()).then(|| Route::Album(song.album_id.clone()));
        let album = style(&song.album).elide(width);
        let used = album.clone().layout(ui).size().x;
        self.text_link(ui, pos2(x - used / 2.0, top), album, route, "big-album", &target);
        top += LINE_HEIGHT + 8.0;
        self.quality_line(ui, pos2(x, top + QUALITY / 2.0), song, alpha(WHITE, 0.6));
        top += QUALITY;
        top += 8.0;
        let corner = pos2(x - STARS * 2.5, top + STARS / 2.0);
        let rating = stars(ui, &mut self.images, corner, STARS, song.rating, true, "big-stars");
        if let Some(rating) = rating {
            self.rate(&song.id, rating);
        }
    }
}
