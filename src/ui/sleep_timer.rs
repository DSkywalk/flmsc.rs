//! Timer that stops the music: its button and the box to choose the time.

use super::app::App;
use super::icons::Icon;
use super::kit::{Look, button, clickable, icon_button, input, text};
use super::theme::*;
use crate::player::SleepTimer;
use eframe::egui::{
    self, Align2, Area, Id, Key, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use std::time::{Duration, Instant};

/// Times offered, in minutes.
const MINUTES: [u64; 9] = [5, 10, 15, 30, 45, 60, 120, 180, 240];

/// Width of the box, without its margins.
const WIDTH: f32 = 320.0;

/// Space around each group.
const PADDING: f32 = 12.0;

/// State of the box.
#[derive(Default)]
pub struct SleepForm {
    open: bool,
    /// Shows the fields to write any time.
    custom: bool,
    /// Hours, minutes and seconds as they are written.
    fields: [String; 3],
}

/// Writes the time left.
fn time_left(end: Instant) -> String {
    let seconds = (end - Instant::now()).as_secs() + 1;
    super::kit::duration(seconds * 1000)
}

/// Draws a button with only its border.
fn outlined(ui: &Ui, rect: Rect, label: &str, enabled: bool) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, ui.scope_id().with(label), sense);
    let opacity = if enabled { 1.0 } else { 0.4 };
    if enabled && response.hovered() {
        ui.painter().rect_filled(rect, 4.0, SURFACE);
    }
    let stroke = Stroke::new(1.0, alpha(BORDER, opacity));
    ui.painter().rect_stroke(rect, 4.0, stroke, StrokeKind::Inside);
    text(label).size(MD).color(alpha(FOREGROUND, opacity)).paint(
        ui,
        rect.center(),
        Align2::CENTER_CENTER,
    );
    response.clicked()
}

impl App {
    /// Draws the button of the timer, and its box when it's open.
    pub(super) fn sleep_button(&mut self, ui: &Ui, rect: Rect) {
        let is_on = self.now.sleep.is_some();
        let icon = if is_on { Icon::Timer } else { Icon::TimerOff };
        let color = if is_on { PRIMARY } else { FOREGROUND };
        let control = icon_button(icon, "Temporizador de apagado").color(color);
        if control.show(ui, &mut self.images, rect) {
            self.sleep.open = !self.sleep.open;
            self.sleep.custom = false;
            self.sleep.fields = ["0", "20", "0"].map(str::to_owned);
        } else if self.sleep.open {
            self.sleep_box(rect);
        }
    }

    /// Draws the box over its button.
    fn sleep_box(&mut self, target: Rect) {
        let ctx = self.ctx.clone();
        let area = Area::new(Id::unique("sleep-timer")).order(Order::Foreground);
        let place = pos2(target.center().x, target.top() - 8.0);
        let area = area.pivot(Align2::CENTER_BOTTOM).fixed_pos(place).constrain(true);
        let rect = area
            .show(&ctx, |ui| {
                let frame = egui::Frame::NONE
                    .fill(BACKGROUND)
                    .stroke(Stroke::new(2.0, BORDER))
                    .corner_radius(8.0)
                    .shadow(super::dialogs::SHADOW)
                .inner_margin(PADDING);
            frame.show(ui, |ui| {
                    ui.set_width(WIDTH);
                    self.sleep_form(ui);
                });
            })
            .response
            .rect;
        let has_left = ctx.input(|input| {
            let clicked = input.pointer.any_pressed();
            let outside = input
                .pointer
                .interact_pos()
                .is_some_and(|pointer| !rect.contains(pointer) && !target.contains(pointer));
            clicked && outside || input.key_pressed(Key::Escape)
        });
        if has_left {
            self.sleep.open = false;
        }
    }

    /// Starts or cancels the timer, and closes the box.
    fn set_sleep(&mut self, timer: Option<SleepTimer>) {
        self.player.set_sleep(timer);
        self.sleep.open = timer.is_none();
        self.sleep.custom = false;
    }

    /// Draws the content of the box.
    fn sleep_form(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 10.0;
        let row = |ui: &mut Ui, height: f32| {
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover()).0
        };
        let place = row(ui, 20.0);
        let title = text("Temporizador de apagado").size(SM).weight(SEMIBOLD);
        title.paint(ui, place.center_top(), Align2::CENTER_TOP);

        if let Some(timer) = self.now.sleep {
            let label = match timer {
                SleepTimer::EndOfSong => "Fin de la canción actual".to_owned(),
                SleepTimer::EndOfAlbum => "Fin del álbum actual".to_owned(),
                SleepTimer::At(end) => {
                    ui.request_repaint_after(Duration::from_millis(500));
                    time_left(end)
                }
            };
            let place = row(ui, 24.0);
            text(label).size(XXL).weight(BOLD).color(PRIMARY).paint(
                ui,
                place.center(),
                Align2::CENTER_CENTER,
            );
            let place = row(ui, 20.0);
            let cancel = Rect::from_center_size(place.center(), vec2(170.0, 22.0));
            let response = clickable(ui, cancel, "cancel-sleep");
            let label = text("Cancelar temporizador").size(SM).underline(response.hovered());
            label.paint(ui, cancel.center(), Align2::CENTER_CENTER);
            if response.clicked() {
                self.set_sleep(None);
            }
        }

        let place = row(ui, 36.0);
        if outlined(ui, place, "Fin de la canción actual", true) {
            self.set_sleep(Some(SleepTimer::EndOfSong));
        }
        // The songs of an album are scattered when the queue is shuffled.
        let place = row(ui, 36.0);
        if outlined(ui, place, "Fin del álbum actual", !self.now.shuffle) {
            self.set_sleep(Some(SleepTimer::EndOfAlbum));
        }
        for line in MINUTES.chunks(3) {
            let place = row(ui, 42.0);
            let width = (place.width() - 20.0) / 3.0;
            for (index, minutes) in line.iter().enumerate() {
                let left = place.left() + (width + 10.0) * index as f32;
                let cell = Rect::from_min_size(pos2(left, place.top()), vec2(width, 42.0));
                if outlined(ui, cell, &minutes.to_string(), true) {
                    let end = Instant::now() + Duration::from_secs(minutes * 60);
                    self.set_sleep(Some(SleepTimer::At(end)));
                }
            }
        }
        self.custom_sleep(ui);
    }

    /// Fields to write any time.
    fn custom_sleep(&mut self, ui: &mut Ui) {
        let size = vec2(ui.available_width(), 34.0);
        if !self.sleep.custom {
            let (place, _) = ui.allocate_exact_size(size, Sense::hover());
            let custom = button("Personalizado", Look::Default).size(34.0, SM);
            self.sleep.custom = custom.show(ui, &mut self.images, place);
            return;
        }
        let (place, _) = ui.allocate_exact_size(size, Sense::hover());
        let width = (place.width() - 20.0) / 3.0;
        for (index, unit) in ["h", "min", "s"].into_iter().enumerate() {
            let left = place.left() + (width + 10.0) * index as f32;
            let cell = Rect::from_min_size(pos2(left, place.top()), vec2(width, 34.0));
            let value = &mut self.sleep.fields[index];
            input(value, ("sleep", index)).font(MD).margins(10.0, 36.0).show(ui, cell);
            value.retain(|letter| letter.is_ascii_digit());
            value.truncate(2);
            let end = pos2(cell.right() - 10.0, cell.center().y);
            text(unit).size(11.0).color(MUTED).paint(ui, end, Align2::RIGHT_CENTER);
        }
        let (place, _) = ui.allocate_exact_size(size, Sense::hover());
        let (left, right) = place.split_left_right_at_fraction(0.62);
        let start = button("Configurar temporizador", Look::Filled).size(34.0, SM);
        if start.show(ui, &mut self.images, left.with_max_x(left.right() - 5.0)) {
            let number = |text: &String| text.parse::<u64>().unwrap_or(0);
            let [hours, minutes, seconds] = self.sleep.fields.each_ref().map(number);
            let total = hours * 3600 + minutes * 60 + seconds;
            if total > 0 {
                let end = Instant::now() + Duration::from_secs(total);
                self.set_sleep(Some(SleepTimer::At(end)));
            }
        }
        let cancel = button("Cancelar", Look::Default).size(34.0, SM);
        if cancel.show(ui, &mut self.images, right.with_min_x(right.left() + 5.0)) {
            self.sleep.custom = false;
        }
    }
}
