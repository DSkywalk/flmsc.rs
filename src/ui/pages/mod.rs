//! Pages of the app.

pub mod details;
mod downloads;
pub mod home;
pub mod lists;
pub mod login;
pub mod settings;
mod tops;

use super::app::{App, Route};
use super::cards::GAP;
use super::data::{Data, Key, Query};
use super::kit::{paragraph, text};
use super::theme::*;
use eframe::egui::{Margin, Rect, ScrollArea, Ui, UiBuilder, pos2, vec2};
use std::sync::Arc;

/// Widest content of a page.
const MAX_WIDTH: f32 = 1600.0;

/// Time that a page takes to appear.
const FADE_SECONDS: f64 = 0.3;

/// More content is asked for when there are less screens than these left.
const END_MARGIN: f32 = 1.5;

impl App {
    /// Draws the page on screen, which remembers its scroll.
    pub(super) fn page(&mut self, ui: &mut Ui) {
        let visit = self.visit().clone();
        let age = ui.input(|input| input.time) - self.opened_at;
        if age < FADE_SECONDS {
            ui.set_opacity((age / FADE_SECONDS) as f32);
            ui.request_repaint();
        }
        let area = ScrollArea::vertical().id_salt(("page", visit.id)).auto_shrink(false);
        let output = area.show(ui, |ui| {
            let all = ui.available_rect_before_wrap();
            let side = ((all.width() - MAX_WIDTH) / 2.0).max(0.0) + GAP;
            let margin = Margin { left: 0, right: 0, top: GAP as i8, bottom: 24 };
            eframe::egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                let top = ui.cursor().top();
                let content = Rect::from_min_size(
                    pos2(all.left() + side, top),
                    vec2(all.width() - side * 2.0, f32::INFINITY),
                );
                let builder = UiBuilder::new().max_rect(content).id_salt(visit.id);
                ui.scope_builder(builder, |ui| self.page_content(ui, &visit.route));
            });
        });
        let left = output.content_size.y - output.state.clamped_offset().y - output.inner_rect.height();
        if left < output.inner_rect.height() * END_MARGIN
            && let Some(key) = self.growing_list()
        {
            self.load_more(&key);
        }
    }

    /// Draws what a page contains.
    fn page_content(&mut self, ui: &mut Ui, route: &Route) {
        match route {
            Route::Home => self.home_page(ui),
            Route::Search => self.search_page(ui),
            Route::Albums => self.albums_page(ui),
            Route::Playlists => self.playlists_page(ui),
            Route::Artists => self.artists_page(ui),
            Route::Genres => self.genres_page(ui),
            Route::Settings => self.settings_page(ui),
            Route::TopRated => self.top_rated_page(ui),
            Route::Tops => self.tops_page(ui),
            Route::Downloaded => self.downloaded_page(ui),
            Route::Downloads => self.downloads_page(ui),
            Route::Album(id) => self.album_page(ui, id),
            Route::Artist(id) => self.artist_page(ui, id),
            Route::Playlist(id) => self.playlist_page(ui, id),
            Route::Genre(id) => self.genre_page(ui, id),
        }
    }

    /// List of the page on screen that grows at its end.
    fn growing_list(&self) -> Option<Key> {
        let visit = self.visit();
        if visit.params.only_downloaded {
            return None;
        }
        match &visit.route {
            Route::Albums => Some(Key::Albums(lists::album_filter(&visit.params))),
            Route::Artists => Some(Key::Artists(lists::artist_filter(&visit.params))),
            Route::Genre(id) if !visit.params.show_songs => {
                Some(Key::Albums(lists::genre_filter(id)))
            }
            _ => None,
        }
    }

    /// Gives the data that a whole page needs; draws the spinner or the error while it isn't there.
    pub(super) fn page_data(&mut self, ui: &mut Ui, key: &Key) -> Option<Arc<Data>> {
        let query = self.query(key);
        if query.data.is_none() {
            // In the middle of the page.
            ui.add_space((self.ctx.content_rect().height() / 2.0 - 170.0).max(0.0));
            self.waiting(ui, key, query.failed && !query.loading);
        }
        query.data
    }

    /// Draws what goes after a list: the spinner, the error or that there is nothing.
    pub(super) fn list_end(&mut self, ui: &mut Ui, key: &Key, query: &Query, is_empty: bool) {
        if query.loading {
            super::kit::block_spinner(ui);
        } else if query.failed {
            self.waiting(ui, key, true);
        } else if is_empty {
            self.note(ui, "Sin resultados");
        }
    }

    /// Draws a paragraph with a dim colour.
    pub(super) fn note(&self, ui: &mut Ui, message: &str) {
        let width = ui.available_width();
        paragraph(ui, text(message).weight(NORMAL).color(MUTED).line_height(1.4).wrap(width, 10));
    }
}
