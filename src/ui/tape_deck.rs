//! Stereo meter with two rows of lights, like the ones of the cassette decks of the 80s.

use super::kit::text;
use super::theme::{BOLD, FOREGROUND, MEDIUM, MUTED};
use super::visualizer::{AMBER, Columns, GREEN, LILAC, RED, gradient, levels, paint_pixels};
use eframe::egui::{Align2, Color32, Mesh, Rect, Ui, pos2, vec2};

/// Numbers of the scale, in dB, and their places in it.
const NUMBERS: [(f32, f32, &str); 8] = [
    (-50.0, 0.0, "−50"),
    (-40.0, 0.13, "40"),
    (-30.0, 0.285, "30"),
    (-20.0, 0.445, "20"),
    (-10.0, 0.62, "10"),
    (-5.0, 0.76, "5"),
    (0.0, 0.88, "0"),
    (5.0, 1.0, "+5"),
];

/// Lights of each row, and part of their place that isn't a gap.
const LIGHTS: usize = 51;
const FILLED: f32 = 0.57;

/// Height of a row, and distance from its top to the one of the next row.
const ROW: f32 = 28.0;
const DISTANCE: f32 = 60.0;

/// Room for the letters of the channels.
const LETTERS: f32 = 18.0;

/// Seconds that the circuit takes to follow the level of the sound.
const SMOOTHING: f32 = 0.05;

/// Part of the scale that the lights go down in a second.
const FALL: f32 = 0.9;

/// Seconds that the highest light stays on, and part of the scale that it falls in a second then.
const PEAK_HOLD: f32 = 0.7;
const PEAK_FALL: f32 = 0.5;

/// Colours of the fluorescent lights, from the loudest one.
const AQUA: [Color32; 3] = [
    Color32::from_rgb(0xc8, 0xff, 0xf4),
    Color32::from_rgb(0x3f, 0xd6, 0xd0),
    Color32::from_rgb(0x1b, 0x6f, 0x86),
];

/// Row of lights of a channel.
#[derive(Clone, Copy, Default)]
struct Row {
    level: f32,
    /// Part of the scale that is on.
    place: f32,
    peak: f32,
    /// Seconds since the highest light went on.
    age: f32,
}

impl Row {
    /// Moves the lights during some seconds of a sound with the same level; 1 is 0 dB.
    fn push(&mut self, level: f32, seconds: f32) {
        self.level += (level - self.level) * (seconds / SMOOTHING).min(1.0);
        let new = place_of(20.0 * self.level.max(1e-6).log10());
        self.place = new.max(self.place - FALL * seconds);
        self.age += seconds;
        if self.place >= self.peak {
            self.peak = self.place;
            self.age = 0.0;
        } else if self.age > PEAK_HOLD {
            self.peak = self.place.max(self.peak - PEAK_FALL * seconds);
        }
    }
}

/// Place in the scale of some decibels.
fn place_of(decibels: f32) -> f32 {
    let next = NUMBERS.iter().position(|(number, ..)| decibels < *number);
    let index = next.unwrap_or(NUMBERS.len()).clamp(1, NUMBERS.len() - 1);
    let ((low, start, _), (high, end, _)) = (NUMBERS[index - 1], NUMBERS[index]);
    (start + (end - start) * (decibels - low) / (high - low)).clamp(0.0, 1.0)
}

/// Colour of a light by its place in the scale.
///
/// * `color` - Number of the colours in the list.
fn color_of(color: usize, place: f32) -> Color32 {
    let is_red = place >= place_of(0.0) - 0.005;
    match color {
        0 => gradient(&LILAC, 1.0 - place),
        _ if is_red => RED,
        1 if place < 0.7 => GREEN,
        1 => AMBER,
        _ => gradient(&AQUA, 1.0 - place * 0.75),
    }
}

/// The two rows, left and right channels.
#[derive(Default)]
pub struct TapeDeck {
    rows: [Row; 2],
}

impl TapeDeck {
    /// Moves the lights with the sound heard since the last time.
    pub fn listen(&mut self, sound: &[[f32; 2]], rate: u32) {
        for (levels, seconds) in levels(sound, rate) {
            for (row, level) in self.rows.iter_mut().zip(levels) {
                row.push(level, seconds);
            }
        }
    }

    /// Turns the lights off.
    pub fn rest(&mut self) {
        self.rows = Default::default();
    }

    /// Draws the lights with their scale.
    ///
    /// * `rect` - Place, in whole pixels.
    /// * `color` - Number of the colours in the list.
    pub fn draw(&self, ui: &Ui, rect: Rect, color: usize) {
        let scale = ui.pixels_per_point();
        let place = rect.with_min_x(rect.left() + (LETTERS * scale).round());
        let columns = Columns::new(place, LIGHTS, FILLED);
        let size = vec2(columns.width, (ROW * scale).round());
        let distance = (DISTANCE * scale).round();
        let top = (rect.center().y - (distance + size.y) / 2.0).round();
        let mut mesh = Mesh::default();
        for (index, row) in self.rows.iter().enumerate() {
            let y = top + distance * index as f32;
            let lit = (row.place * LIGHTS as f32).round() as usize;
            let highest = (row.peak * LIGHTS as f32).round() as usize;
            for light in 0..LIGHTS {
                let color = color_of(color, light as f32 / (LIGHTS - 1) as f32);
                let is_on = light < lit || light + 1 == highest;
                let color = if is_on { color } else { color.gamma_multiply(0.12) };
                let place = Rect::from_min_size(pos2(columns.left(light), y), size);
                mesh.add_colored_rect(place, color);
            }
            let center = pos2(rect.left() / scale + 7.0, (y + size.y / 2.0) / scale);
            let letter = text(["L", "R"][index]).size(13.0).weight(BOLD).color(FOREGROUND);
            letter.paint(ui, center, Align2::CENTER_CENTER);
        }
        paint_pixels(ui, mesh);
        let y = (top + (distance + size.y) / 2.0) / scale;
        for (decibels, place, number) in NUMBERS {
            let start = columns.left(0) + columns.width / 2.0;
            let x = (start + place * columns.step * (LIGHTS - 1) as f32) / scale;
            let red = if color == 0 { LILAC[0] } else { RED };
            let color = if decibels >= 0.0 { red } else { MUTED };
            let label = text(number).size(11.0).weight(MEDIUM).color(color);
            label.paint(ui, pos2(x, y), Align2::CENTER_CENTER);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::visualizer::ZERO_PEAK;
    use super::*;
    use std::f32::consts::TAU;

    /// The rows after some seconds of a tone in each channel, given by its peak.
    fn play(deck: &mut TapeDeck, peaks: [f32; 2], seconds: f32) {
        let sound: Vec<[f32; 2]> = (0..(seconds * 48_000.0) as usize)
            .map(|frame| (TAU * 1000.0 * frame as f32 / 48_000.0).sin())
            .map(|value| peaks.map(|peak| peak * value))
            .collect();
        deck.listen(&sound, 48_000);
    }

    #[test]
    fn measures_each_channel_and_keeps_its_peak() {
        let mut deck = TapeDeck::default();
        play(&mut deck, [ZERO_PEAK, ZERO_PEAK * 0.1], 1.0);
        assert!((deck.rows[0].place - place_of(0.0)).abs() < 0.01);
        assert!((deck.rows[1].place - place_of(-20.0)).abs() < 0.01);
        play(&mut deck, [0.0, 0.0], 0.5);
        assert!(deck.rows[0].place < 0.5 && deck.rows[0].peak > 0.85);
        play(&mut deck, [0.0, 0.0], 3.0);
        assert!(deck.rows.iter().all(|row| row.place == 0.0 && row.peak == 0.0));
    }

    #[test]
    fn places_each_number_in_the_scale() {
        for (decibels, place, _) in NUMBERS {
            assert!((place_of(decibels) - place).abs() < 1e-6);
        }
        assert_eq!([place_of(-120.0), place_of(40.0)], [0.0, 1.0]);
        assert_eq!(color_of(1, place_of(0.0)), RED);
        assert_eq!(color_of(1, place_of(-5.0)), AMBER);
        assert_eq!(color_of(1, place_of(-10.0)), GREEN);
    }
}
