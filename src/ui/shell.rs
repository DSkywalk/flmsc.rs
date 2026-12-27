//! The window: its bar, the sidebar, the page, the queue and the player.

use super::app::{App, Route, Toast, ToastKind};
use super::big_player::Panel;
use super::data::Key;
use super::icons::Icon;
use super::kit::{
    Look, block_spinner, button, clickable, drag_row, focus_ring, hover_fill, icon_button, joined,
    text, tooltip,
};
use super::menus::Target;
use super::theme::*;
use crate::player::equalizer::Preset;
use crate::player::queue::{Entry, Repeat};
use eframe::egui::{
    self, Align2, Area, Color32, CursorIcon, Id, Mesh, Order, Rect, ResizeDirection, ScrollArea,
    Sense, Stroke, StrokeKind, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};

/// Heights of the bars at the top and the bottom.
const WINDOW_BAR: f32 = 30.0;
const PLAYER_BAR: f32 = 112.0;

/// Width of the sidebar with texts and with only icons.
const SIDEBAR: f32 = 260.0;
const NARROW_SIDEBAR: f32 = 80.0;

/// Below this width the least important things are hidden.
pub const NARROW: f32 = 960.0;

/// Least height of the light after the last song when the DJ is on.
const DJ_LIGHT: f32 = 150.0;

/// Narrowest and widest queue.
const QUEUE_WIDTHS: (f32, f32) = (260.0, 700.0);

/// Height of the visualizer under the queue, and seconds that it takes to change for the equalizer.
const VISUALIZER: f32 = 160.0;
const TURN_SECONDS: f32 = 0.2;

/// Height of a song in the queue.
const QUEUE_ROW: f32 = 66.0;

/// Width of the edge of the window that changes its size.
const EDGE: f32 = 5.0;

/// Lines between the parts of the window.
const LINE: Color32 = Color32::from_rgb(33, 31, 38);

/// Draws in a part of the window, without going out of it.
pub fn part<R>(ui: &mut Ui, rect: Rect, id: &str, draw: impl FnOnce(&mut Ui) -> R) -> R {
    // A scope would move the place where the parent goes on drawing.
    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(id));
    ui.set_clip_rect(rect.intersect(ui.clip_rect()));
    draw(&mut ui)
}

impl App {
    /// Draws the whole window.
    pub(super) fn show_window(&mut self, ui: &mut Ui) {
        let window = ui.max_rect();
        ui.painter().rect_filled(window, 0.0, BACKGROUND);
        let (bar, rest) = window.split_top_bottom_at_y(window.top() + WINDOW_BAR);
        part(ui, bar, "window-bar", |ui| self.window_bar(ui));
        if self.client.is_none() {
            part(ui, rest, "login", |ui| self.login_page(ui));
        } else {
            let (main, player) = rest.split_top_bottom_at_y(rest.bottom() - PLAYER_BAR);
            // What the big player covers isn't drawn.
            if !self.big.covers(ui) {
                self.main(ui, main);
            }
            self.show_big_player(ui, main);
            part(ui, player, "player", |ui| self.player_bar(ui));
        }
        resize_edges(ui, window);
    }

    /// Text of the window bar, which is also the name of the window for the desktop.
    fn title(&self) -> String {
        let Some(song) = &self.now.song else {
            return "FL.music".into();
        };
        let state = if self.now.playing { "" } else { "(Pausado) " };
        let place = format!("({} / {}) ", self.now.current + 1, self.now.entries.len());
        if song.artist.is_empty() {
            format!("{state}{place}{}", song.name)
        } else {
            format!("{state}{place}{} — {} — FL.music", song.name, song.artist)
        }
    }

    /// Bar with the title and the buttons of the window; it's used to move it.
    fn window_bar(&mut self, ui: &mut Ui) {
        let bar = ui.max_rect();
        ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, LINE));

        let drag = ui.interact(bar, Id::unique("window-drag"), Sense::click_and_drag());
        let is_maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
        if drag.double_clicked() {
            ui.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) {
            ui.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        let title = self.title();
        let known = Id::unique("window-title");
        if ui.data(|data| data.get_temp::<String>(known)).as_ref() != Some(&title) {
            ui.data_mut(|data| data.insert_temp(known, title.clone()));
            ui.send_viewport_cmd(ViewportCommand::Title(title.clone()));
        }
        let logo = Rect::from_center_size(pos2(24.0, bar.center().y), vec2(16.0, 16.0));
        self.images.logo(ui, logo, 3.0);
        text(title).size(SM).weight(NORMAL).elide(bar.width() - 40.0 - 150.0).paint(
            ui,
            pos2(40.0, bar.center().y),
            Align2::LEFT_CENTER,
        );

        let width = 130.0 / 3.0;
        for (index, name) in ["Minimizar", "Maximizar", "Cerrar"].into_iter().enumerate() {
            let left = bar.right() - 130.0 + width * index as f32;
            let place = Rect::from_min_size(pos2(left, bar.top()), vec2(width, WINDOW_BAR));
            let response = ui.interact(place, Id::unique(name), Sense::click());
            if response.hovered() {
                let gray = Color32::from_rgba_unmultiplied(125, 125, 125, 77);
                let color = if index == 2 { ERROR } else { gray };
                ui.painter().rect_filled(place, 0.0, color);
            }
            let center = place.center();
            let stroke = Stroke::new(1.5, FOREGROUND);
            match index {
                0 => {
                    let x = center.x - 5.5..=center.x + 5.5;
                    ui.painter().hline(x, center.y, stroke);
                }
                1 => {
                    let square = Rect::from_center_size(center, vec2(10.0, 10.0));
                    let stroke = Stroke::new(1.2, FOREGROUND);
                    ui.painter().rect_stroke(square, 0.0, stroke, StrokeKind::Middle);
                }
                _ => {
                    let arm = 4.7;
                    for side in [-arm, arm] {
                        let ends = [center + vec2(-side, -arm), center + vec2(side, arm)];
                        ui.painter().line_segment(ends, stroke);
                    }
                }
            }
            if response.clicked() {
                ui.send_viewport_cmd(match index {
                    0 => ViewportCommand::Minimized(true),
                    1 => ViewportCommand::Maximized(!is_maximized),
                    _ => ViewportCommand::Close,
                });
            }
        }
    }

    /// Sidebar, page and queue.
    fn main(&mut self, ui: &mut Ui, rect: Rect) {
        let is_narrow = rect.width() < NARROW;
        let sidebar = if is_narrow { NARROW_SIDEBAR } else { SIDEBAR };
        let (sidebar, rest) = rect.split_left_right_at_x(rect.left() + sidebar);
        part(ui, sidebar, "sidebar", |ui| self.sidebar(ui, is_narrow));
        if !self.settings.queue_open {
            part(ui, rest, "page", |ui| self.page(ui));
            return;
        }
        let limit = if is_narrow { rect.width() * 0.45 } else { rect.width() * 0.6 };
        let width = self.settings.queue_width.min(limit);
        let (page, queue) = rest.split_left_right_at_x(rest.right() - width);
        part(ui, page, "page", |ui| self.page(ui));
        part(ui, queue, "queue", |ui| self.side_queue(ui));

        let handle = queue.with_max_x(queue.left() + 6.0);
        let response = ui.interact(handle, Id::unique("queue-width"), Sense::drag());
        let response = response.on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
        if let Some(pointer) = response.interact_pointer_pos() {
            let (narrowest, widest) = QUEUE_WIDTHS;
            self.settings.queue_width = (rest.right() - pointer.x).clamp(narrowest, widest);
        }
        if response.hovered() || response.dragged() {
            let stroke = Stroke::new(2.0, PRIMARY);
            ui.painter().vline(queue.left() + 1.0, queue.y_range(), stroke);
        }
    }

    /// Links to the pages and the playlists of the user.
    fn sidebar(&mut self, ui: &mut Ui, is_narrow: bool) {
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, BACKGROUND_ALT);
        let inner = all.shrink2(vec2(8.0, 12.0));
        let mut top = inner.top();

        let (can_back, can_forward) = self.can_move();
        let is_stacked = is_narrow;
        let first = if is_stacked { inner.center().x - 20.0 } else { inner.left() + 4.0 };
        let places = if is_stacked { [(0.0, 0.0), (0.0, 44.0)] } else { [(0.0, 0.0), (44.0, 0.0)] };
        let arrows = [
            (Icon::ArrowLeft, "Atrás", can_back),
            (Icon::ArrowRight, "Adelante", can_forward),
        ];
        for ((icon, label, is_on), (x, y)) in arrows.into_iter().zip(places) {
            let place = Rect::from_min_size(pos2(first + x, top + y), vec2(40.0, 40.0));
            let control = icon_button(icon, label).enabled(is_on).disabled_opacity(0.35);
            if control.show(ui, &mut self.images, place) {
                if icon == Icon::ArrowLeft { self.back() } else { self.forward() }
            }
        }
        top += if is_stacked { 88.0 } else { 44.0 };

        let links = [
            (Icon::Home, "Inicio", Route::Home),
            (Icon::Search, "Buscar", Route::Search),
            (Icon::Artist, "Artistas", Route::Artists),
            (Icon::Album, "Álbumes", Route::Albums),
            (Icon::Genre, "Géneros", Route::Genres),
            (Icon::Playlist, "Listas", Route::Playlists),
            (Icon::Download, "Descargadas", Route::Downloaded),
        ];
        // They get closer in low windows.
        let step = ((inner.bottom() - top) / links.len() as f32).clamp(28.0, 52.0);
        for (icon, label, route) in links {
            let size = vec2(inner.width(), step - 4.0);
            let place = Rect::from_min_size(pos2(inner.left(), top), size);
            self.sidebar_link(ui, place, icon, label, route, is_narrow);
            top += step;
        }

        let block = Rect::from_min_max(pos2(inner.left(), top + 8.0), inner.max);
        if block.height() > 60.0 {
            self.own_playlists(ui, block, is_narrow);
        }
    }

    /// One of the links of the sidebar.
    fn sidebar_link(
        &mut self,
        ui: &Ui,
        rect: Rect,
        icon: Icon,
        label: &str,
        route: Route,
        is_narrow: bool,
    ) {
        let response = clickable(ui, rect, label);
        let is_active = route.section() == self.visit().route.section();
        let color = if is_active {
            ui.painter().rect_filled(rect, 24.0, SELECTED);
            ON_SELECTED
        } else {
            hover_fill(ui, rect, 24.0, response.hovered(), SURFACE);
            FOREGROUND
        };
        let x = if is_narrow { rect.center().x - 12.0 } else { rect.left() + 12.0 };
        let place = Rect::from_min_size(pos2(x, rect.center().y - 12.0), vec2(24.0, 24.0));
        self.images.icon(ui, place, icon, color, false);
        focus_ring(ui, &response, rect, 24.0);
        if !is_narrow {
            let start = pos2(rect.left() + 48.0, rect.center().y);
            text(label).weight(SEMIBOLD).color(color).paint(ui, start, Align2::LEFT_CENTER);
        }
        let response = if is_narrow { tooltip(response, label) } else { response };
        if response.clicked() {
            self.open(route);
        }
    }

    /// Playlists of the user, with the button to create one.
    fn own_playlists(&mut self, ui: &mut Ui, rect: Rect, is_narrow: bool) {
        ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, BORDER));
        let header = rect.with_min_y(rect.top() + 9.0).with_max_y(rect.top() + 49.0);
        let add = if is_narrow { header.center().x - 20.0 } else { header.right() - 44.0 };
        if !is_narrow {
            let start = pos2(header.left() + 12.0, header.center().y);
            text("Tus listas").weight(BOLD).color(MUTED).paint(ui, start, Align2::LEFT_CENTER);
        }
        let place = Rect::from_min_size(pos2(add, header.top()), vec2(40.0, 40.0));
        if icon_button(Icon::Add, "Nueva lista").icon_size(18.0).show(ui, &mut self.images, place) {
            self.open_create_playlist();
        }

        let user = self.client.as_ref().map(|client| client.session().user_id);
        let mut own = self.playlists();
        own.retain(|playlist| Some(&playlist.owner_id) == user.as_ref());
        let list = rect.with_min_y(header.bottom() + 4.0);
        part(ui, list, "own-playlists", |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for playlist in own {
                    let size = vec2(ui.available_width(), 52.0);
                    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    let response = clickable(ui, row, &playlist.id);
                    let is_active = self.visit().route == Route::Playlist(playlist.id.clone());
                    let color = if is_active { SELECTED } else { SURFACE };
                    hover_fill(ui, row, 8.0, is_active || response.hovered(), color);
                    let left = if is_narrow { row.center().x - 22.0 } else { row.left() + 8.0 };
                    let corner = pos2(left, row.top() + 4.0);
                    let cover = Rect::from_min_size(corner, vec2(44.0, 44.0));
                    self.images.cover(ui, cover, 6.0, &playlist.image_id, Icon::Playlist, 1.0);
                    if !is_narrow {
                        text(&playlist.name).size(MD).elide(row.right() - cover.right() - 20.0).paint(
                            ui,
                            pos2(cover.right() + 12.0, row.center().y),
                            Align2::LEFT_CENTER,
                        );
                    }
                    if response.clicked() {
                        self.open(Route::Playlist(playlist.id.clone()));
                    }
                    self.menu_on(&response, || Target::Playlist(playlist.clone()));
                }
            });
        });
    }

    /// Queue at the right of the window, with the visualizer or the equalizer.
    fn side_queue(&mut self, ui: &mut Ui) {
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, BACKGROUND_ALT);
        ui.painter().vline(all.left() + 0.5, all.y_range(), Stroke::new(1.0, LINE));
        let has_visualizer = self.settings.visualizer.is_some();
        let has_panel = (has_visualizer || self.equalizer.open) && self.now.song.is_some();
        let height = if has_panel { VISUALIZER } else { 0.0 };
        let (queue, visualizer) = all.split_top_bottom_at_y(all.bottom() - height);
        part(ui, queue, "queue-list", |ui| {
            if self.queue(ui) {
                self.settings.queue_open = false;
            }
        });
        if has_panel {
            // The equalizer comes from below and takes the visualizer away.
            let id = Id::unique("equalizer-turn");
            let is_open = self.equalizer.open;
            let ease = egui::emath::easing::cubic_out;
            let turn =
                ui.ctx().animate_bool_with_time_and_easing(id, is_open, TURN_SECONDS, ease);
            let turn = if has_visualizer { turn } else { 1.0 };
            let up = (height * turn * ui.pixels_per_point()).round() / ui.pixels_per_point();
            part(ui, visualizer, "panel", |ui| {
                if up < height {
                    let place = visualizer.translate(vec2(0.0, -up));
                    part(ui, place, "visualizer", |ui| self.show_visualizer(ui));
                }
                if up > 0.0 {
                    let place = visualizer.translate(vec2(0.0, height - up));
                    part(ui, place, "equalizer", |ui| self.show_equalizer(ui));
                }
            });
            ui.painter().hline(visualizer.x_range(), visualizer.top(), Stroke::new(1.0, BORDER));
        }
    }

    /// Songs in the queue. Returns true if it has to be closed.
    pub(super) fn queue(&mut self, ui: &mut Ui) -> bool {
        let all = ui.max_rect();
        let header = all.with_max_y(all.top() + 66.0);
        let start = pos2(header.left() + 17.0, header.center().y);
        let title = text("Cola").size(XXL).weight(BOLD);
        let dj = if self.settings.dj { "DJ activado" } else { "" };
        let equalizer = match self.settings.equalizer {
            Preset::Flat => String::new(),
            preset => format!("Ecualizador: {}", preset.label()),
        };
        let about = joined(&[dj, &equalizer]);
        if !about.is_empty() {
            title.paint(ui, start + vec2(0.0, 4.0), Align2::LEFT_BOTTOM);
            let about = text(about).size(SM).weight(MEDIUM).color(PRIMARY);
            let about = about.elide(header.width() - 17.0 - 94.0);
            about.paint(ui, start + vec2(0.0, 5.0), Align2::LEFT_TOP);
        } else {
            title.paint(ui, start, Align2::LEFT_CENTER);
        }
        let close = Rect::from_center_size(
            pos2(header.right() - 33.0, header.center().y),
            vec2(34.0, 34.0),
        );
        let control = icon_button(Icon::Close, "Cerrar").icon_size(18.0);
        let is_closed = control.show(ui, &mut self.images, close);
        let more = close.translate(vec2(-38.0, 0.0));
        let fill = if self.has_queue_menu() { SELECTED } else { Color32::TRANSPARENT };
        let control = icon_button(Icon::More, "Más opciones").icon_size(18.0).fill(fill, SELECTED);
        if control.show(ui, &mut self.images, more) {
            // There is no room at its right, so it opens under both buttons.
            self.open_menu(Target::QueueOptions, close.right_bottom() + vec2(0.0, 9.0));
        }

        if self.now.song.is_none() {
            text("La cola está vacía. Elige algo para escuchar.")
                .weight(NORMAL)
                .color(MUTED)
                .wrap(all.width() - 32.0, 5)
                .paint(ui, pos2(all.left() + 17.0, header.bottom() + 16.0), Align2::LEFT_TOP);
            return is_closed;
        }
        let list = all.with_min_y(header.bottom());
        part(ui, list, "songs", |ui| self.queue_songs(ui));
        is_closed
    }

    /// The list of the queue; its songs can be dragged to another place.
    fn queue_songs(&mut self, ui: &mut Ui) {
        let entries = std::sync::Arc::clone(&self.now.entries);
        let known = ui.scope_id().with("current");
        // When the song changes, or the first time, the list goes to it.
        let last: Option<Option<u64>> = ui.data(|data| data.get_temp(known));
        let has_changed = last != Some(self.now.key);
        ui.data_mut(|data| data.insert_temp(known, self.now.key));

        let view = ui.max_rect();
        let height = QUEUE_ROW * entries.len() as f32;
        // The DJ doesn't add songs to a queue that repeats.
        let goes_on = self.settings.dj && self.now.repeat == Repeat::None;
        let light = if goes_on { DJ_LIGHT.max(view.height() - height) } else { 0.0 };
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let size = vec2(ui.available_width(), height + light);
            let (content, _) = ui.allocate_exact_size(size, Sense::hover());
            let (all, end) = content.split_top_bottom_at_y(content.top() + height);
            if goes_on {
                let radius = if self.big.open { 16.0 } else { 0.0 };
                draw_dj_light(ui, end, view, radius);
            }
            let row_at = |index: usize| {
                let corner = pos2(all.left(), all.top() + QUEUE_ROW * index as f32);
                Rect::from_min_size(corner, vec2(all.width(), QUEUE_ROW))
            };
            if has_changed {
                let row = row_at(self.now.current);
                if row.top() < view.top() || row.bottom() > view.bottom() {
                    ui.scroll_to_rect(row, Some(egui::Align::Center));
                }
            }
            let clip = ui.clip_rect();
            let first = ((clip.top() - all.top()) / QUEUE_ROW).max(0.0) as usize;
            let last = ((clip.bottom() - all.top()) / QUEUE_ROW).ceil().max(0.0) as usize;
            for index in first..last.min(entries.len()) {
                self.queue_song(ui, row_at(index), &entries[index], index);
            }
            self.drag_queue_song(ui, all, entries.len());
        });
    }

    /// Draws a song of the queue.
    fn queue_song(&mut self, ui: &Ui, row: Rect, entry: &Entry, index: usize) {
        let response = ui.interact(row, ui.scope_id().with(entry.key), Sense::click_and_drag());
        let song = &entry.song;
        let is_current = Some(entry.key) == self.now.key;
        hover_fill(ui, row, 0.0, is_current, alpha(SELECTED, 0.45));
        hover_fill(ui, row, 0.0, response.hovered(), SURFACE);
        if response.dragged() {
            ui.painter().rect_filled(row, 0.0, SELECTED);
        }
        let cover = Rect::from_min_size(row.min + vec2(9.5, 5.0), vec2(56.0, 56.0));
        // Songs of the weekly chart that the user hasn't guessed yet.
        let is_covered = self.is_covered(song);
        if response.double_clicked() {
            self.player.play_entry(entry.key);
        }
        if response.drag_started() {
            ui.data_mut(|data| data.insert_temp(Id::unique("queue-drag"), (entry.key, index)));
        }
        if is_covered {
            self.covered_picture(ui, cover, 4.0, &song.image_id);
        } else {
            self.images.cover(ui, cover, 4.0, &song.image_id, Icon::Song, 1.0);
        }
        text(crate::ui::kit::duration(song.duration)).size(MD).weight(NORMAL).color(MUTED).paint(
            ui,
            pos2(row.right() - 23.0, row.center().y),
            Align2::RIGHT_CENTER,
        );
        let left = cover.right() + 9.0;
        if is_covered {
            self.covered_lines(ui, pos2(left, row.center().y), index);
            return;
        }
        let width = row.right() - 100.0 - left;
        let color = if is_current { PRIMARY } else { FOREGROUND };
        let title = text(&song.name).size(MD).weight(NORMAL).color(color).line_height(1.3);
        let title = title.wrap(width, 2).layout(ui);
        let artist = text(&song.artist).size(SM).weight(NORMAL).color(MUTED);
        let artist = artist.elide(width - 19.0).layout(ui);
        let height = title.size().y + 3.0 + artist.size().y;
        let start = pos2(left, row.center().y - height / 2.0);
        let mut below = start + vec2(0.0, title.size().y + 3.0);
        let middle = below + vec2(0.0, artist.size().y / 2.0);
        below.x += self.song_badge(ui, middle, &song.id);
        ui.painter().galley(start, title, FOREGROUND);
        ui.painter().galley(below, artist, FOREGROUND);

        self.menu_on(&response, || Target::Queue(entry.clone()));
    }

    /// Marks where the song being dragged would go, and moves it there when it's dropped.
    fn drag_queue_song(&mut self, ui: &Ui, all: Rect, count: usize) {
        let id = Id::unique("queue-drag");
        let Some((key, from)) = ui.data(|data| data.get_temp::<(u64, usize)>(id)) else {
            return;
        };
        if let Some(to) = drag_row(ui, all, QUEUE_ROW, count, from) {
            ui.data_mut(|data| data.remove::<(u64, usize)>(id));
            self.player.move_entry(key, to);
        }
    }

    /// Shows or hides the queue: at the side, or inside the big player if it's open.
    pub(super) fn toggle_queue(&mut self) {
        if self.big.open {
            let is_shown = self.big.panel == Some(Panel::Queue);
            self.big.panel = (!is_shown).then_some(Panel::Queue);
        } else {
            self.settings.queue_open = !self.settings.queue_open;
        }
    }

    /// Draws the spinner or the error of something that can't be shown yet.
    pub(super) fn waiting(&mut self, ui: &mut Ui, key: &Key, has_failed: bool) {
        if !has_failed {
            return block_spinner(ui);
        }
        let size = vec2(ui.available_width(), 100.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        text(super::app::NO_CONNECTION).paint(ui, rect.center_top(), Align2::CENTER_TOP);
        let retry = button("Reintentar", Look::Filled).size(42.0, LG);
        let place = Align2::CENTER_BOTTOM
            .anchor_size(rect.center_bottom(), vec2(retry.width(ui), 42.0));
        if retry.show(ui, &mut self.images, place) {
            self.retry(key);
        }
    }

    /// Draws the messages at the bottom.
    ///
    /// * `seconds` - Time that each one stays.
    pub(super) fn show_toasts(&mut self, seconds: f64) {
        let ctx = self.ctx.clone();
        let time = ctx.input(|input| input.time);
        self.toasts.retain(|toast| toast.since.is_none_or(|since| time - since < seconds));
        let mut bottom = ctx.content_rect().bottom() - 16.0;
        let mut closed = None;
        for (index, toast) in self.toasts.iter_mut().enumerate().rev() {
            let since = *toast.since.get_or_insert(time);
            ctx.request_repaint_after_secs((seconds - (time - since)).max(0.0) as f32);
            let area = Area::new(Id::unique(("toast", index))).order(Order::Tooltip);
            let place = pos2(ctx.content_rect().center().x - 150.0, bottom);
            let area = area.pivot(Align2::LEFT_BOTTOM).fixed_pos(place);
            let response = area.show(&ctx, |ui| draw_toast(ui, toast)).response;
            if response.interact(Sense::click()).clicked() {
                closed = Some(index);
            }
            bottom -= response.rect.height() + 12.0;
        }
        if let Some(index) = closed {
            self.toasts.remove(index);
        }
    }
}

impl Route {
    /// Link of the sidebar that a page belongs to; empty if none does.
    fn section(&self) -> &'static str {
        match self {
            Self::Home | Self::Tops => "home",
            Self::Search => "search",
            Self::Albums | Self::Album(_) => "albums",
            Self::Playlists | Self::Playlist(_) => "playlists",
            Self::Artists | Self::Artist(_) => "artists",
            Self::Genres | Self::Genre(_) => "genres",
            Self::Downloaded => "downloaded",
            Self::Settings | Self::Downloads | Self::TopRated => "",
        }
    }
}

/// Draws the end of a queue that the DJ will continue: a light that grows towards the bottom.
///
/// * `rect` - Place after the last song.
/// * `view` - Visible part of the queue; the light is stronger the closer the end of the list is
///   to its lower side.
/// * `radius` - Of the lower corners of the queue.
fn draw_dj_light(ui: &Ui, rect: Rect, view: Rect, radius: f32) {
    let bottom = view.bottom();
    let shown = ((bottom - rect.top()) / rect.height()).clamp(0.0, 1.0);
    if shown == 0.0 {
        return;
    }
    let strength = shown.powf(1.3);
    let middle = alpha(Color32::from_rgb(127, 90, 220), 0.16 * strength);
    let strongest = alpha(PRIMARY, 0.42 * strength);

    // Lines from side to side; near the corners there is one in each pixel to follow their curve.
    let end = rect.bottom().min(bottom);
    let curve = (0..=radius as u32).rev().map(|up| end - up as f32).filter(|y| *y >= rect.top());
    let lines = [rect.top(), rect.center().y].into_iter().filter(|y| *y < end - radius);
    let mut mesh = Mesh::default();
    for (index, y) in lines.chain(curve).enumerate() {
        let part = (y - rect.top()) / rect.height() * 2.0;
        let color = if part < 1.0 {
            mix(Color32::TRANSPARENT, middle, part)
        } else {
            mix(middle, strongest, part - 1.0)
        };
        let up = (radius - (bottom - y)).max(0.0);
        let inset = radius - (radius * radius - up * up).sqrt();
        mesh.colored_vertex(pos2(rect.left() + inset, y), color);
        // Next to the scroll bar there is no corner.
        let right = rect.right().min(view.right() - inset);
        mesh.colored_vertex(pos2(right, y), color);
        if index > 0 {
            let first = index as u32 * 2;
            mesh.add_triangle(first - 2, first - 1, first);
            mesh.add_triangle(first - 1, first, first + 1);
        }
    }
    // Bright line at the bottom, that fades at both sides.
    let first = mesh.vertices.len() as u32;
    let bright = alpha(PRIMARY, strength);
    for (x, color) in [
        (rect.left() + radius, Color32::TRANSPARENT),
        (rect.center().x, bright),
        (rect.right() - radius, Color32::TRANSPARENT),
    ] {
        mesh.colored_vertex(pos2(x, rect.bottom() - 2.0), color);
        mesh.colored_vertex(pos2(x, rect.bottom()), color);
    }
    for corner in [first, first + 2] {
        mesh.add_triangle(corner, corner + 1, corner + 2);
        mesh.add_triangle(corner + 1, corner + 2, corner + 3);
    }
    ui.painter().add(mesh);

    let color = alpha(Color32::from_rgb(234, 221, 255), strength);
    let about = text("El DJ seguirá con música parecida").size(SM).weight(MEDIUM).color(color);
    about.elide(rect.width() - 32.0).paint(
        ui,
        rect.center_bottom() - vec2(0.0, 22.0),
        Align2::CENTER_BOTTOM,
    );
}

/// Draws a message.
fn draw_toast(ui: &mut Ui, toast: &Toast) {
    let message = text(&toast.message).size(MD).wrap(250.0, 6).layout(ui);
    let size = vec2(300.0, message.size().y + 28.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let color = match toast.kind {
        ToastKind::Success => SUCCESS,
        ToastKind::Info => PRIMARY,
        ToastKind::Error => ERROR,
    };
    ui.painter().rect_filled(rect, 8.0, SURFACE);
    ui.painter().rect_stroke(rect, 8.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    let line = Rect::from_min_size(rect.min + vec2(8.0, 10.0), vec2(5.0, rect.height() - 20.0));
    ui.painter().rect_filled(line, 2.5, color);
    ui.painter().galley(rect.min + vec2(28.0, 14.0), message, FOREGROUND);
}

/// Changes the size of the window when its edges are dragged; it has no frame of the desktop.
fn resize_edges(ui: &Ui, window: Rect) {
    if ui.input(|input| input.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let Some(pointer) = ui.input(|input| input.pointer.hover_pos()) else {
        return;
    };
    let near = |distance: f32| (0.0..EDGE).contains(&distance);
    let (north, south) = (near(pointer.y - window.top()), near(window.bottom() - pointer.y));
    let (west, east) = (near(pointer.x - window.left()), near(window.right() - pointer.x));
    let (direction, cursor) = match (north, south, west, east) {
        (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
        (true, _, _, true) => (ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
        (_, true, true, _) => (ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
        (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
        (true, ..) => (ResizeDirection::North, CursorIcon::ResizeNorth),
        (_, true, ..) => (ResizeDirection::South, CursorIcon::ResizeSouth),
        (_, _, true, _) => (ResizeDirection::West, CursorIcon::ResizeWest),
        (_, _, _, true) => (ResizeDirection::East, CursorIcon::ResizeEast),
        _ => return,
    };
    ui.set_cursor_icon(cursor);
    if ui.input(|input| input.pointer.primary_pressed()) {
        ui.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}
