//! Bar at the bottom: what is playing and how to control it.

use super::app::{App, Route};
use super::big_player::Panel;
use super::icons::Icon;
use super::kit::{clickable, duration, focus_ring, icon_button, stars, text, tooltip};
use super::menus::Target;
use super::shell::NARROW;
use super::theme::*;
use crate::player::queue::Repeat;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};

/// Background of the bar.
const BAR: Color32 = Color32::from_rgb(18, 16, 22);

/// Empty part of the sliders.
const TRACK: Color32 = Color32::from_rgb(66, 66, 66);

/// Volume changed by each step of the wheel.
const VOLUME_STEP: i32 = 5;

/// What the user is doing with a slider.
struct Slide {
    response: Response,
    /// Place where it is, from 0 to 1, while it's being moved.
    moving: Option<f32>,
    /// Place where it was left.
    released: Option<f32>,
}

/// Draws a slider of 8 units inside a taller place that reacts to the pointer.
fn slider(ui: &Ui, rect: Rect, value: f32, id: &str) -> Slide {
    let place = rect.expand2(vec2(0.0, (20.0 - rect.height()).max(0.0) / 2.0));
    let response = ui.interact(place, Id::unique(id), Sense::click_and_drag());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let at = |x: f32| ((x - rect.left()) / rect.width()).clamp(0.0, 1.0);
    let pointer = response.interact_pointer_pos().map(|pointer| at(pointer.x));
    let is_moving = response.is_pointer_button_down_on();
    let is_released = response.drag_stopped() || response.clicked();
    let moving = pointer.filter(|_| is_moving);
    let shown = moving.or(pointer.filter(|_| is_released)).unwrap_or(value).clamp(0.0, 1.0);

    let is_hot = response.hovered() || is_moving;
    let heat = ui.ctx().animate_bool_with_time(response.id.with("hot"), is_hot, 0.2);
    let radius = rect.height() / 2.0;
    ui.painter().rect_filled(rect, radius, TRACK);
    let x = rect.left() + rect.width() * shown;
    if shown > 0.0 {
        let bar = rect.with_max_x(x.max(rect.left() + rect.height()));
        ui.painter().rect_filled(bar, radius, mix(FOREGROUND, PRIMARY, heat));
    }
    if heat > 0.0 {
        let center = pos2(x, rect.center().y);
        ui.painter().circle(
            center,
            8.0,
            alpha(FOREGROUND, heat),
            Stroke::new(1.0, alpha(PRIMARY, heat)),
        );
    }
    Slide { response, moving, released: pointer.filter(|_| is_released) }
}

/// Shows a text over a point of a slider.
fn bubble(ui: &Ui, center: egui::Pos2, label: String) {
    let galley = text(label).size(MD).weight(550.0).layout(ui);
    let rect = Align2::CENTER_BOTTOM.anchor_size(center, galley.size() + vec2(20.0, 12.0));
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::unique("slider-label"),
    ));
    painter.rect_filled(rect, 4.0, SURFACE);
    painter.galley(rect.min + vec2(10.0, 6.0), galley, FOREGROUND);
}

impl App {
    /// Draws the bar.
    pub(super) fn player_bar(&mut self, ui: &mut Ui) {
        let bar = ui.max_rect();
        ui.painter().rect_filled(bar, 0.0, BAR);
        let inner = bar.shrink2(vec2(12.0, 0.0));
        let is_narrow = bar.width() < NARROW;
        let (song, center) = if is_narrow {
            let free = inner.width() - 206.0 - 24.0;
            ((free / 2.0).min(free - 224.0).max(80.0), (free / 2.0).max(224.0))
        } else {
            let part = (inner.width() - 24.0) / 3.3;
            let center = (part * 1.3).max(320.0);
            ((inner.width() - 24.0 - center) / 2.0, center)
        };
        self.current_song(ui, inner.with_max_x(inner.left() + song));
        let left = inner.left() + song + 12.0;
        self.controls(ui, Rect::from_x_y_ranges(left..=left + center, inner.y_range()));
        self.extras(ui, inner.with_min_x(left + center + 12.0), is_narrow);
    }

    /// Cover, title and artist of the song.
    fn current_song(&mut self, ui: &Ui, rect: Rect) {
        let Some(song) = self.now.song.clone() else {
            return;
        };
        let whole = ui.interact(rect, Id::unique("bar-song"), Sense::click());
        self.menu_on(&whole, || Target::Song(song.clone()));

        let cover = Rect::from_center_size(
            pos2(rect.left() + 40.0, rect.center().y),
            vec2(80.0, 80.0),
        );
        let response = clickable(ui, cover, "bar-cover");
        self.images.cover(ui, cover, 8.0, &song.image_id, Icon::Song, 1.0);
        let is_hot = response.hovered() || response.has_focus();
        let heat = ui.ctx().animate_bool(response.id, is_hot);
        if heat > 0.0 {
            ui.painter().rect_filled(cover, 8.0, alpha(Color32::from_black_alpha(140), heat));
            let icon = if self.big.open { Icon::ChevronDown } else { Icon::ChevronUp };
            let place = Rect::from_center_size(cover.center(), vec2(32.0, 32.0));
            self.images.icon(ui, place, icon, alpha(WHITE, heat), false);
        }
        let label =
            if self.big.open { "Cerrar reproductor grande" } else { "Ver reproductor grande" };
        self.menu_on(&response, || Target::Song(song.clone()));
        if tooltip(response, label).clicked() {
            self.big.open = !self.big.open;
        }

        let left = cover.right() + 12.0;
        let width = rect.right() - left;
        if width < 20.0 {
            return;
        }
        let top = rect.center().y - 18.2;
        let album = (!song.album_id.is_empty()).then(|| Route::Album(song.album_id.clone()));
        let title = text(&song.name).weight(BOLD).elide(width);
        let target = || Target::Song(song.clone());
        self.text_link(ui, pos2(left, top), title, album, "bar-title", &target);
        let style = |name: &str| text(name).size(MD).weight(NORMAL).color(MUTED);
        let corner = pos2(left, top + 18.2);
        self.artist_links(ui, corner, width, (&song.artists, &song.artist), &style, &target);
    }

    /// Buttons and position of the song.
    fn controls(&mut self, ui: &Ui, rect: Rect) {
        let has_song = self.now.song.is_some();
        let middle = rect.center().x;
        let y = rect.top() + 44.0;
        let place = |offset: f32, size: f32| {
            Rect::from_center_size(pos2(middle + offset, y), vec2(size, size))
        };
        let color = |is_on: bool| if is_on { PRIMARY } else { FOREGROUND };

        let shuffle = self.now.shuffle;
        let control = icon_button(Icon::Shuffle, "Aleatorio").color(color(shuffle)).filled(shuffle);
        if control.show(ui, &mut self.images, place(-110.0, 44.0)) {
            self.player.toggle_shuffle();
        }
        let control = icon_button(Icon::Previous, "Anterior").filled(true).enabled(has_song);
        if control.show(ui, &mut self.images, place(-58.0, 44.0)) {
            self.player.previous();
        }
        let control = icon_button(Icon::Next, "Siguiente").filled(true).enabled(has_song);
        if control.show(ui, &mut self.images, place(58.0, 44.0)) {
            self.player.next();
        }
        let repeat = self.now.repeat;
        let icon = if repeat == Repeat::One { Icon::RepeatOne } else { Icon::Repeat };
        let control = icon_button(icon, "Repetir").color(color(repeat != Repeat::None));
        if control.show(ui, &mut self.images, place(110.0, 44.0)) {
            self.player.toggle_repeat();
        }
        self.main_button(ui, place(0.0, 56.0), has_song);
        self.position(ui, rect, y + 42.0);
    }

    /// Big button that plays and pauses.
    fn main_button(&mut self, ui: &Ui, rect: Rect, has_song: bool) {
        let sense = if has_song { Sense::click() } else { Sense::hover() };
        let mut response = ui.interact(rect, Id::unique("play-pause"), sense);
        if has_song {
            response = response.on_hover_cursor(CursorIcon::PointingHand);
        }
        let scale = if has_song && response.hovered() { 1.05 } else { 1.0 };
        let opacity = if has_song { 1.0 } else { 0.4 };
        let center = rect.center();
        ui.painter().circle_filled(center, 28.0 * scale, alpha(FOREGROUND, opacity));
        let (icon, label) =
            if self.now.playing { (Icon::Pause, "Pausa") } else { (Icon::Play, "Reproducir") };
        let place = Rect::from_center_size(center, vec2(32.0, 32.0) * scale);
        self.images.icon(ui, place, icon, alpha(BACKGROUND, opacity), true);
        focus_ring(ui, &response, rect, 28.0);
        if tooltip(response, label).clicked() {
            self.player.toggle_playing();
        }
    }

    /// Slider with the position of the song and its times.
    fn position(&mut self, ui: &Ui, rect: Rect, y: f32) {
        let has_times = ui.ctx().content_rect().width() >= 768.0;
        let sides = if has_times { 84.0 } else { 0.0 };
        let width = rect.width() * 0.95 - sides * 2.0;
        let bar = Rect::from_center_size(pos2(rect.center().x, y), vec2(width, 8.0));
        let total = self.now.song.as_ref().map_or(0, |song| song.duration);
        let position = self.player.position().min(total);
        let value = if total > 0 { position as f32 / total as f32 } else { 0.0 };
        let slide = slider(ui, bar, value, "position");
        let at = |part: f32| (part * total as f32) as u64;
        let shown = slide.moving.map_or(position, at);
        if total > 0 {
            let pointer = slide.response.hover_pos().map(|pointer| pointer.x);
            if let Some(x) = pointer.map(|x| x.clamp(bar.left(), bar.right())) {
                let time = at((x - bar.left()) / bar.width());
                bubble(ui, pos2(x, bar.top() - 10.0), duration(time));
            }
            if let Some(part) = slide.released {
                self.player.seek(at(part));
            }
        }
        if !has_times {
            return;
        }
        let small = |label: String| text(label).size(11.0).weight(SEMIBOLD).color(MUTED);
        let left = pos2(bar.left() - 8.0, y);
        small(duration(shown)).paint(ui, left, Align2::RIGHT_CENTER);
        let label = if self.settings.show_time_left {
            format!("-{}", duration(total - shown))
        } else {
            duration(total)
        };
        let right = small(label).paint(ui, pos2(bar.right() + 8.0, y), Align2::LEFT_CENTER);
        if clickable(ui, right.expand(4.0), "time-left").clicked() {
            self.settings.show_time_left = !self.settings.show_time_left;
        }
    }

    /// Download, stars, timer, lyrics, queue and volume.
    fn extras(&mut self, ui: &Ui, rect: Rect, is_narrow: bool) {
        let upper = rect.center().y - 22.0;
        let lower = rect.center().y + 22.0;
        let right = rect.right();
        let square =
            |x: f32, y: f32, size: f32| Rect::from_center_size(pos2(x, y), vec2(size, size));
        if !is_narrow {
            if let Some(song) = self.now.song.clone() {
                let corner = pos2(right - 108.0, upper);
                let images = &mut self.images;
                if let Some(rating) = stars(ui, images, corner, 21.6, song.rating, true, "bar-stars")
                {
                    self.rate(&song.id, rating);
                }
            }
            self.download_button(ui, square(right - 134.0, upper, 36.0));
            self.sleep_button(ui, square(right - 218.0, lower, 36.0));
        }
        let shown = if self.big.open { self.big.panel } else { None };
        let color = |is_on: bool| if is_on { PRIMARY } else { FOREGROUND };
        let is_on = shown == Some(Panel::Lyrics);
        let control = icon_button(Icon::Lyrics, "Letra").filled(is_on).color(color(is_on));
        if control.show(ui, &mut self.images, square(right - 177.0, lower, 40.0)) {
            self.big.panel = (!is_on).then_some(Panel::Lyrics);
            self.big.open = self.now.song.is_some();
        }
        let is_on =
            if self.big.open { shown == Some(Panel::Queue) } else { self.settings.queue_open };
        let label = if self.settings.dj { "Cola (DJ activado)" } else { "Cola" };
        let control = icon_button(Icon::Queue, label).color(color(is_on));
        let place = square(right - 134.0, lower, 40.0);
        if control.show(ui, &mut self.images, place) {
            self.toggle_queue();
        }
        if self.settings.dj {
            // Tells that the DJ is on also when the queue is hidden.
            let mark = text("DJ").size(10.0).weight(BOLD).color(ON_PRIMARY);
            let size = vec2(mark.clone().layout(ui).size().x + 8.0, 15.0);
            let badge = Rect::from_min_size(place.center() + vec2(3.0, -18.0), size);
            ui.painter().rect_filled(badge.expand(2.0), 9.5, BAR);
            ui.painter().rect_filled(badge, 7.5, PRIMARY);
            mark.paint(ui, badge.center(), Align2::CENTER_CENTER);
        }
        self.volume(ui, square(right - 90.0, lower, 36.0), right);
    }

    /// Turns the automatic DJ on or off.
    pub(super) fn set_dj(&mut self, on: bool) {
        self.settings.dj = on;
        self.player.set_dj(on);
    }

    /// Button that mutes and slider of the volume; both follow the wheel.
    fn volume(&mut self, ui: &Ui, button: Rect, right: f32) {
        let (volume, muted) = (self.settings.volume, self.settings.muted);
        let icon = match volume {
            _ if muted => Icon::VolumeMute,
            51.. => Icon::VolumeMax,
            _ => Icon::VolumeNormal,
        };
        let label = if muted { "Silencio".to_owned() } else { volume.to_string() };
        let color = if muted { MUTED } else { FOREGROUND };
        let control = icon_button(icon, &label).color(color);
        let mut wanted = (volume, muted);
        if control.show(ui, &mut self.images, button) {
            wanted.1 = !muted;
        }
        let bar = Rect::from_x_y_ranges(
            button.right() + 2.0..=right,
            button.center().y - 4.0..=button.center().y + 4.0,
        );
        let slide = slider(ui, bar, volume as f32 / 100.0, "volume");
        if let Some(part) = slide.moving.or(slide.released) {
            wanted = ((part * 100.0).round() as u32, false);
        }
        let area = button.union(bar).expand2(vec2(0.0, 8.0));
        if ui.rect_contains_pointer(area) {
            // Each notch is worth one step; a touchpad gives them in small pieces.
            let id = Id::unique("volume-wheel");
            let sum = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(0.0);
            let sum = sum + self.wheel.take_notches();
            let steps = sum.trunc();
            ui.data_mut(|data| data.insert_temp(id, sum - steps));
            if steps != 0.0 {
                let level = volume as i32 + steps as i32 * VOLUME_STEP;
                wanted = (level.clamp(0, 100) as u32, false);
            }
            if ui.input(|input| input.pointer.secondary_clicked()) {
                self.open_devices_menu();
            }
        }
        if wanted != (volume, muted) {
            (self.settings.volume, self.settings.muted) = wanted;
            self.player.set_volume(wanted.0, wanted.1);
        }
        if ui.memory(|memory| memory.has_focus(slide.response.id)) {
            ui.painter().rect_stroke(bar, 4.0, Stroke::new(1.0, PRIMARY), StrokeKind::Outside);
        }
    }
}
