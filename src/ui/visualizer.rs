//! Visualizer of the music under the queue, with several looks and colours for each one.

use super::app::App;
use super::icons::Icon;
use super::kit::{clickable, focus_ring, icon_button, tooltip};
use super::tape_deck::TapeDeck;
use super::theme::{SELECTED, SURFACE};
use super::vu_meter::VuMeter;
use crate::config::VisualizerStyle;
use eframe::egui::{
    Align2, Color32, Mesh, Pos2, Rect, Shape, Ui, emath::TSTransform, epaint::PathShape,
    epaint::PathStroke, pos2, vec2,
};
use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex32};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;
use std::time::Duration;

/// Looks of the visualizer, with their names and the ones of their colours.
pub const STYLES: [(VisualizerStyle, &str, &[&str]); 5] = [
    (VisualizerStyle::Dots, "Puntos", &["Arcoíris", "Lila", "Espectro"]),
    (VisualizerStyle::Bars, "Barras", &["Ecualizador", "Neón"]),
    (VisualizerStyle::Wave, "Onda", &["Lila", "Osciloscopio", "Aurora"]),
    (VisualizerStyle::Retro, "Retro", &["Encendido", "Nocturno", "Marfil", "Nocturno azul"]),
    (VisualizerStyle::Deck, "Pletina", &["Lila", "Alta fidelidad", "Fluorescente"]),
];

/// Seconds of sound analyzed for the low, middle and high notes, and where each part ends, in Hz.
///
/// Low notes need more time to be told apart; for the others a short one follows the rhythm better.
const PARTS: [(f32, f32); 3] = [(0.17, 300.0), (0.042, 1500.0), (0.021, f32::INFINITY)];

/// Limits of the frequencies shown, in Hz, and of the volume of a band, in dB.
const FREQUENCIES: (f32, f32) = (30.0, 16_000.0);
const DECIBELS: (f32, f32) = (-66.0, -14.0);

/// Bands for each octave of the dots, the bars and the wave.
const DOTS: f32 = 6.0;
const BARS: f32 = 4.0;
const WAVE: f32 = 24.0;

/// Part of the height that a band falls in a second; it goes up at once.
const FALL: f32 = 2.2;

/// Time that a picture takes to reach the screen.
const SCREEN_DELAY: Duration = Duration::from_millis(20);

/// Lowest note; the bands start from it.
const FIRST_NOTE: f32 = 16.351_598;

/// Seconds that the bars go on falling after the music stops.
const REST_SECONDS: f64 = 2.0;

/// Seconds that a peak stays, and that it takes to disappear.
const PEAK_HOLD: f32 = 0.5;
const PEAK_FADE: f32 = 0.75;

/// Smallest time between two analyses; the frames in between repeat the last one.
const STEP: f64 = 1.0 / 60.0;

/// Part of its place that the light of a dot and a bar take; the rest is a gap.
const DOT_WIDTH: f32 = 0.42;
const BAR_WIDTH: f32 = 0.65;

/// Distance between two rows of dots, and of lights of the bars.
const DOT_ROW: f32 = 4.0;
const BAR_ROW: f32 = 6.0;

/// Seconds of sound that the oscilloscope shows, and how far it looks for a point to start from.
const SCOPE: f32 = 0.022;
const SCOPE_SEARCH: f32 = 0.012;

/// Distance between the lines of the oscilloscope.
const SCOPE_GRID: f32 = 32.0;

/// Peak of the tone that the meters show as 0 dB: 6 dB under the loudest one possible, so that the
/// loud parts of today's music reach the red zone without staying at its end.
pub const ZERO_PEAK: f32 = 0.501_187_2;

/// Colours from top to bottom.
pub const LILAC: [Color32; 3] = [
    Color32::from_rgb(0xef, 0xb8, 0xc8),
    Color32::from_rgb(0xd0, 0xbc, 0xff),
    Color32::from_rgb(0x67, 0x50, 0xa4),
];
const PRISM: [Color32; 10] = [
    Color32::from_rgb(0xaa, 0x33, 0x55),
    Color32::from_rgb(0xcc, 0x66, 0x66),
    Color32::from_rgb(0xee, 0x99, 0x44),
    Color32::from_rgb(0xee, 0xdd, 0x00),
    Color32::from_rgb(0x99, 0xdd, 0x55),
    Color32::from_rgb(0x44, 0xdd, 0x88),
    Color32::from_rgb(0x22, 0xcc, 0xbb),
    Color32::from_rgb(0x00, 0xbb, 0xcc),
    Color32::from_rgb(0x00, 0x99, 0xcc),
    Color32::from_rgb(0x33, 0x66, 0xbb),
];

/// Colours from the low notes to the high ones.
const NOTES: [Color32; 6] = [
    Color32::from_rgb(0x8f, 0x7b, 0xff),
    Color32::from_rgb(0x4f, 0xa8, 0xff),
    Color32::from_rgb(0x2f, 0xd6, 0xc4),
    Color32::from_rgb(0x8f, 0xe0, 0x6a),
    Color32::from_rgb(0xff, 0xc2, 0x47),
    Color32::from_rgb(0xff, 0x7d, 0x9c),
];
const NEON: [Color32; 3] = [
    Color32::from_rgb(0x8f, 0x7b, 0xff),
    Color32::from_rgb(0xd0, 0xbc, 0xff),
    Color32::from_rgb(0xff, 0x9e, 0xcb),
];

/// Lights of the hi-fi systems.
pub const GREEN: Color32 = Color32::from_rgb(0x3d, 0xdc, 0x84);
pub const AMBER: Color32 = Color32::from_rgb(0xff, 0xc2, 0x47);
pub const RED: Color32 = Color32::from_rgb(0xff, 0x5a, 0x5f);

/// Line of the oscilloscope.
const PHOSPHOR: Color32 = Color32::from_rgb(0x6d, 0xff, 0xb0);

/// Layers of the aurora: colour, bands that it's moved to the side, and part of the height.
const AURORA: [(Color32, isize, f32); 3] = [
    (Color32::from_rgb(0x67, 0x50, 0xa4), 0, 0.9),
    (Color32::from_rgb(0x1f, 0x8f, 0x9c), 28, 0.72),
    (Color32::from_rgb(0xc2, 0x55, 0x8f), -32, 0.61),
];

/// Highest value of a bar and the time it has been there.
#[derive(Clone, Copy, Default)]
struct Peak {
    value: f32,
    age: f32,
}

/// Measure of the frequencies in a piece of sound.
struct Spectrum {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    input: Vec<f32>,
    output: Vec<Complex32>,
    /// Power of each frequency; all together are the one of the sound.
    powers: Vec<f32>,
    /// What multiplies the square of a value to get its power.
    scale: f32,
    /// Distance between two frequencies, in Hz.
    step: f32,
}

impl Spectrum {
    /// Prepares the measure of a piece that lasts some seconds, or a bit more.
    fn new(seconds: f32, rate: f32) -> Self {
        let frames = ((seconds * rate) as usize).next_power_of_two();
        let fft = RealFftPlanner::new().plan_fft_forward(frames);
        // Hann window.
        let window: Vec<f32> =
            (0..frames).map(|i| 0.5 - 0.5 * (TAU * i as f32 / frames as f32).cos()).collect();
        let energy: f32 = window.iter().map(|value| value * value).sum();
        Self {
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            powers: vec![0.0; frames / 2 + 1],
            scale: 2.0 / (frames as f32 * energy),
            step: rate / frames as f32,
            window,
            fft,
        }
    }

    /// Measures the middle of a piece of sound.
    fn measure(&mut self, sound: &[[f32; 2]]) {
        let start = (sound.len() - self.window.len()) / 2;
        let sound = &sound[start..start + self.window.len()];
        for (input, (frame, window)) in self.input.iter_mut().zip(sound.iter().zip(&self.window)) {
            *input = f32::midpoint(frame[0], frame[1]) * window;
        }
        // The sizes of the buffers are the ones that it gave.
        _ = self.fft.process(&mut self.input, &mut self.output);
        for (power, value) in self.powers.iter_mut().zip(&self.output) {
            *power = value.norm_sqr() * self.scale;
        }
    }

    /// Power of the sound between two frequencies.
    fn power(&self, low: f32, high: f32) -> f32 {
        // Each value covers half a step at each side.
        let (low, high) = (low / self.step + 0.5, high / self.step + 0.5);
        let last = (high as usize).min(self.powers.len() - 1);
        (low as usize..=last)
            .map(|index| {
                let covered = high.min(index as f32 + 1.0) - low.max(index as f32);
                self.powers[index] * covered.max(0.0)
            })
            .sum()
    }
}

/// Analysis of the sound.
pub struct Visualizer {
    parts: Vec<Spectrum>,
    /// Left and right channels around the moment being heard.
    sound: Vec<[f32; 2]>,
    rate: u32,
    /// Height of each band, from 0 to 1, as a meter shows it.
    heights: Vec<f32>,
    peaks: Vec<Peak>,
    meter: VuMeter,
    deck: TapeDeck,
    /// Moments of the last analysis and of the last sound.
    last: f64,
    heard: f64,
}

impl Default for Visualizer {
    /// Creates it at rest; it's prepared with the first sound.
    fn default() -> Self {
        Self {
            parts: Vec::new(),
            sound: Vec::new(),
            rate: 0,
            heights: Vec::new(),
            peaks: Vec::new(),
            meter: VuMeter::default(),
            deck: TapeDeck::default(),
            last: 0.0,
            heard: f64::NEG_INFINITY,
        }
    }
}

/// Edges of the bands with a number of parts for each octave.
fn bands(parts: f32) -> Vec<(f32, f32)> {
    let (lowest, highest) = FREQUENCIES;
    let half = 2.0_f32.powf(0.5 / parts);
    let mut bands: Vec<(f32, f32)> = (0..)
        .map(|index| FIRST_NOTE * 2.0_f32.powf(index as f32 / parts))
        .skip_while(|center| *center < lowest)
        .take_while(|center| *center <= highest)
        .map(|center| (center / half, center * half))
        .collect();
    if let Some(first) = bands.first_mut() {
        first.0 = first.0.max(lowest);
    }
    if let Some(last) = bands.last_mut() {
        last.1 = last.1.min(highest);
    }
    bands
}

/// Turns a power into a height from 0 to 1.
fn height_of(power: f32) -> f32 {
    let (quietest, loudest) = DECIBELS;
    ((10.0 * power.max(1e-12).log10() - quietest) / (loudest - quietest)).clamp(0.0, 1.0)
}

/// Colour of a gradient; 0 is its top and 1 its bottom.
pub fn gradient(colors: &[Color32], place: f32) -> Color32 {
    let place = place.clamp(0.0, 1.0) * (colors.len() - 1) as f32;
    let index = (place as usize).min(colors.len() - 2);
    colors[index].lerp_to_gamma(colors[index + 1], place - index as f32)
}

/// Places of some equal columns in whole pixels.
pub struct Columns {
    left: f32,
    /// Distance between the starts of two columns.
    pub step: f32,
    pub width: f32,
}

impl Columns {
    /// Puts the columns in the middle of a place; what doesn't fill a pixel for each one is left
    /// empty at the sides.
    ///
    /// * `rect` - Place, in whole pixels.
    /// * `filled` - Part of each column that isn't a gap.
    pub fn new(rect: Rect, count: usize, filled: f32) -> Self {
        let count = count.max(1) as f32;
        let step = (rect.width() / count).floor().max(2.0);
        let width = (step * filled).round().clamp(1.0, step - 1.0);
        let used = step * count - (step - width);
        Self { left: rect.left() + ((rect.width() - used) / 2.0).floor(), step, width }
    }

    /// Left side of a column.
    pub fn left(&self, index: usize) -> f32 {
        self.left + self.step * index as f32
    }
}

/// Levels of the two channels in each millisecond of a sound, and how long it lasts exactly. A tone
/// at 0 dB has a level of 1.
pub fn levels(sound: &[[f32; 2]], rate: u32) -> impl Iterator<Item = ([f32; 2], f32)> {
    sound.chunks(rate as usize / 1000 + 1).map(move |part| {
        let length = part.len() as f32;
        // The mean of a tone is its peak by 2/π.
        let level = |channel: usize| {
            let sum: f32 = part.iter().map(|frame| frame[channel].abs()).sum();
            sum / length * FRAC_PI_2 / ZERO_PEAK
        };
        ([level(0), level(1)], length / rate as f32)
    })
}

/// Adds a rectangle with a soft light around it to a mesh.
fn add_glow(mesh: &mut Mesh, rect: Rect, radius: f32, color: Color32) {
    let first = mesh.vertices.len() as u32;
    let columns = [rect.left() - radius, rect.left(), rect.right(), rect.right() + radius];
    let rows = [rect.top() - radius, rect.top(), rect.bottom(), rect.bottom() + radius];
    for (row, y) in rows.into_iter().enumerate() {
        for (column, x) in columns.into_iter().enumerate() {
            let is_inside = (1..3).contains(&row) && (1..3).contains(&column);
            let color = if is_inside { color } else { Color32::TRANSPARENT };
            mesh.colored_vertex(pos2(x, y), color);
        }
    }
    for corner in [0, 1, 2, 4, 5, 6, 8, 9, 10].map(|corner| first + corner) {
        mesh.add_triangle(corner, corner + 1, corner + 4);
        mesh.add_triangle(corner + 1, corner + 5, corner + 4);
    }
}

/// Draws a mesh whose positions are pixels of the screen.
pub fn paint_pixels(ui: &Ui, mut mesh: Mesh) {
    mesh.transform(TSTransform::from_scaling(1.0 / ui.pixels_per_point()));
    ui.painter().add(Shape::mesh(mesh));
}

impl Visualizer {
    /// Prepares the analysis for the frames per second of a sound card.
    fn set_rate(&mut self, rate: u32) {
        if self.rate != rate {
            self.rate = rate;
            self.parts =
                PARTS.iter().map(|(seconds, _)| Spectrum::new(*seconds, rate as f32)).collect();
            self.sound = vec![[0.0; 2]; self.parts[0].window.len()];
        }
    }

    /// Measures the sound and moves the bands.
    ///
    /// * `parts` - Bands for each octave.
    fn analyze(&mut self, parts: f32, elapsed: f32) {
        for part in &mut self.parts {
            part.measure(&self.sound);
        }
        let bands = bands(parts);
        self.heights.resize(bands.len(), 0.0);
        for (height, (low, high)) in self.heights.iter_mut().zip(bands) {
            let center = (low * high).sqrt();
            // Narrower bands would have less power: they take some from their neighbours.
            let half = 2.0_f32.powf(0.5 / parts.min(DOTS));
            let part = PARTS.iter().position(|(_, end)| center < *end).unwrap_or(0);
            let new = height_of(self.parts[part].power(center / half, center * half));
            *height = new.max(*height - FALL * elapsed);
        }
    }

    /// Draws columns of small lights with their reflection. All of them have the same size.
    ///
    /// * `rect` - Place, in whole pixels.
    /// * `color` - Number of its colours in the list.
    fn draw_dots(&self, ui: &Ui, rect: Rect, color: usize) {
        let columns = Columns::new(rect, self.heights.len(), DOT_WIDTH);
        let step = (DOT_ROW * ui.pixels_per_point()).round().max(2.0);
        let gap = (step / 2.0).floor();
        let size = vec2(columns.width, step - gap);
        let count = ((rect.height() + gap) / (step * 2.0)).floor();
        let used = count * step * 2.0 - gap;
        // The lowest lights end here, and their reflection starts after a gap.
        let floor = rect.top() + ((rect.height() - used) / 2.0).floor() + count * step - gap;
        let mut mesh = Mesh::default();
        for (index, height) in self.heights.iter().enumerate() {
            let left = columns.left(index);
            let note = gradient(&NOTES, index as f32 / (self.heights.len() - 1) as f32);
            for row in 0..(height * count).round() as usize {
                let up = step * row as f32;
                let place = 1.0 - (row as f32 + 0.5) / count;
                let color = match color {
                    0 => gradient(&PRISM, place),
                    1 => gradient(&LILAC, place),
                    _ => note,
                };
                let place = Rect::from_min_size(pos2(left, floor - up - size.y), size);
                mesh.add_colored_rect(place, color);
                let place = Rect::from_min_size(pos2(left, floor + gap + up), size);
                mesh.add_colored_rect(place, color.gamma_multiply(0.2));
            }
        }
        paint_pixels(ui, mesh);
    }

    /// Moves the marks at the highest points of the bars.
    fn move_peaks(&mut self, elapsed: f32) {
        self.peaks.resize(self.heights.len(), Peak::default());
        for (peak, &height) in self.peaks.iter_mut().zip(&self.heights) {
            peak.age += elapsed;
            if height >= peak.value || peak.age > PEAK_HOLD + PEAK_FADE {
                *peak = Peak { value: height, age: 0.0 };
            }
        }
    }

    /// Draws bars of lights, like the ones of an equalizer, with the highest one of each on.
    ///
    /// * `rect` - Place, in whole pixels.
    fn draw_equalizer(&self, ui: &Ui, rect: Rect) {
        let columns = Columns::new(rect, self.heights.len(), BAR_WIDTH);
        let step = (BAR_ROW * ui.pixels_per_point()).round().max(3.0);
        let size = vec2(columns.width, step - (step / 3.0).round());
        let count = ((rect.height() + step - size.y) / step).floor();
        let mut mesh = Mesh::default();
        for (index, (height, peak)) in self.heights.iter().zip(&self.peaks).enumerate() {
            let lit = (height * count).round() as usize;
            let highest = (peak.value * count).round() as usize;
            let opacity = 1.0 - ((peak.age - PEAK_HOLD) / PEAK_FADE).clamp(0.0, 1.0);
            for row in 0..count as usize {
                let color = match (row as f32 + 0.5) / count {
                    ..0.62 => GREEN,
                    ..0.84 => AMBER,
                    _ => RED,
                };
                let light = if row < lit {
                    1.0
                } else if row + 1 == highest {
                    opacity.max(0.08)
                } else {
                    0.08
                };
                let y = rect.bottom() - step * row as f32 - size.y;
                let place = Rect::from_min_size(pos2(columns.left(index), y), size);
                mesh.add_colored_rect(place, color.gamma_multiply(light));
            }
        }
        paint_pixels(ui, mesh);
    }

    /// Draws transparent bars that end in a bright light.
    ///
    /// * `rect` - Place, in whole pixels.
    fn draw_neon(&self, ui: &Ui, rect: Rect) {
        let scale = ui.pixels_per_point();
        let columns = Columns::new(rect, self.heights.len(), BAR_WIDTH);
        let (cap, glow) = ((3.0 * scale).round(), 5.0 * scale);
        let mut mesh = Mesh::default();
        for (index, height) in self.heights.iter().enumerate() {
            let color = gradient(&NEON, index as f32 / (self.heights.len() - 1) as f32);
            let left = columns.left(index);
            let top = rect.bottom() - cap - (height * (rect.height() - cap - glow)).round();
            let first = mesh.vertices.len() as u32;
            for (y, opacity) in [(top, 0.42), (rect.bottom(), 0.04)] {
                mesh.colored_vertex(pos2(left, y), color.gamma_multiply(opacity));
                mesh.colored_vertex(pos2(left + columns.width, y), color.gamma_multiply(opacity));
            }
            mesh.add_triangle(first, first + 1, first + 2);
            mesh.add_triangle(first + 1, first + 3, first + 2);
            let light = Rect::from_min_size(pos2(left, top), vec2(columns.width, cap));
            add_glow(&mut mesh, light, glow, color.gamma_multiply(0.35));
            mesh.add_colored_rect(light, color);
        }
        paint_pixels(ui, mesh);
    }

    /// Draws a wave with the same shape above and below.
    fn draw_wave(&self, ui: &Ui, rect: Rect) {
        let half = rect.height() / 2.0;
        let floor = rect.center().y;
        let step = rect.width() / (self.heights.len().max(2) - 1) as f32;
        let points: Vec<(f32, f32)> = (0..)
            .zip(&self.heights)
            .map(|(index, height)| (rect.left() + step * index as f32, height * half))
            .collect();
        let color = move |distance: f32| gradient(&LILAC, 1.0 - distance / half);
        for side in [-1.0, 1.0] {
            let mut mesh = Mesh::default();
            for (x, height) in &points {
                for level in [0.0, height.min(half / 2.0), *height] {
                    let color = color(level).gamma_multiply(0.35);
                    mesh.colored_vertex(pos2(*x, floor + level * side), color);
                }
            }
            for column in 1..points.len() as u32 {
                let (a, b) = (column * 3 - 3, column * 3);
                for row in 0..2 {
                    mesh.add_triangle(a + row, a + row + 1, b + row);
                    mesh.add_triangle(a + row + 1, b + row + 1, b + row);
                }
            }
            ui.painter().add(Shape::mesh(mesh));
            let line: Vec<Pos2> =
                points.iter().map(|(x, height)| pos2(*x, floor + height * side)).collect();
            let stroke = PathStroke::new_uv(2.0, move |_, point| color((point.y - floor).abs()));
            ui.painter().add(PathShape::line(line, stroke));
        }
    }

    /// Part of the sound that the oscilloscope shows, as some values from -1 to 1.
    ///
    /// It starts where the sound goes up through the middle, so that the notes stay still.
    fn scope(&self, count: usize) -> Vec<f32> {
        let frames = (SCOPE * self.rate as f32) as usize;
        if self.sound.len() < frames * 2 || frames == 0 {
            return vec![0.0; count];
        }
        let value = |index: usize| f32::midpoint(self.sound[index][0], self.sound[index][1]);
        let start = (self.sound.len() - frames) / 2;
        let search = (SCOPE_SEARCH * self.rate as f32) as usize;
        let start = (start - search..start)
            .rev()
            .find(|index| value(*index) < 0.0 && value(index + 1) >= 0.0)
            .unwrap_or(start);
        (0..count)
            .map(|index| {
                let from = start + index * frames / count;
                let to = (start + (index + 1) * frames / count).max(from + 1);
                (from..to).map(value).sum::<f32>() / (to - from) as f32
            })
            .collect()
    }

    /// Draws the shape of the sound, like an oscilloscope.
    ///
    /// * `pixels` - Place, in whole pixels.
    fn draw_scope(&self, ui: &Ui, pixels: Rect) {
        let scale = ui.pixels_per_point();
        let step = (SCOPE_GRID * scale).round();
        let center = pixels.center().round();
        let mut grid = Mesh::default();
        let color = GREEN.gamma_multiply(0.13);
        for side in [-1.0, 1.0] {
            // The lines of the middle are only drawn once.
            let first = u8::from(side > 0.0);
            for line in (first..).map(|line| step * f32::from(line) * side) {
                let (x, y) = (center.x + line, center.y + line);
                let is_in = [pixels.x_range().contains(x), pixels.y_range().contains(y)];
                if is_in == [false, false] {
                    break;
                }
                if is_in[0] {
                    let size = vec2(1.0, pixels.height());
                    grid.add_colored_rect(Rect::from_min_size(pos2(x, pixels.top()), size), color);
                }
                if is_in[1] {
                    let size = vec2(pixels.width(), 1.0);
                    grid.add_colored_rect(Rect::from_min_size(pos2(pixels.left(), y), size), color);
                }
            }
        }
        paint_pixels(ui, grid);

        let rect = pixels / scale;
        let values = self.scope(rect.width() as usize);
        let step = rect.width() / (values.len().max(2) - 1) as f32;
        let line: Vec<Pos2> = (0..)
            .zip(values)
            .map(|(index, value)| {
                let up = value.clamp(-1.0, 1.0) * (rect.height() / 2.0 - 2.0);
                pos2(rect.left() + step * index as f32, rect.center().y - up)
            })
            .collect();
        for (width, opacity) in [(9.0, 0.07), (5.0, 0.16), (2.0, 1.0)] {
            let stroke = PathStroke::new(width, PHOSPHOR.gamma_multiply(opacity));
            ui.painter().add(PathShape::line(line.clone(), stroke));
        }
    }

    /// Draws three waves of light that add their colours.
    fn draw_aurora(&self, ui: &Ui, rect: Rect) {
        const SOFTNESS: usize = 4;
        let count = self.heights.len();
        let soft: Vec<f32> = (0..count)
            .map(|index| {
                let near = &self.heights
                    [index.saturating_sub(SOFTNESS)..(index + SOFTNESS + 1).min(count)];
                near.iter().sum::<f32>() / near.len() as f32
            })
            .collect();
        let step = rect.width() / (count.max(2) - 1) as f32;
        let floor = rect.center().y;
        let pixel = 1.0 / ui.pixels_per_point();
        let mut mesh = Mesh::default();
        for (color, shift, size) in AURORA {
            // Without opacity, a colour is added to what is behind.
            let light = |opacity: f32| {
                let [red, green, blue, _] = color.gamma_multiply(opacity).to_array();
                Color32::from_rgba_premultiplied(red, green, blue, 0)
            };
            let rows = [light(0.34), light(0.62), Color32::TRANSPARENT];
            for side in [-1.0, 1.0] {
                let first = mesh.vertices.len() as u32;
                for index in 0..count {
                    let source = index.saturating_add_signed(shift).min(count - 1);
                    let height = soft[source] * size * rect.height() / 2.0;
                    let x = rect.left() + step * index as f32;
                    for (level, color) in [0.0, height, height + pixel].into_iter().zip(rows) {
                        mesh.colored_vertex(pos2(x, floor + level * side), color);
                    }
                }
                for column in 1..count as u32 {
                    let (a, b) = (first + column * 3 - 3, first + column * 3);
                    for row in 0..2 {
                        mesh.add_triangle(a + row, a + row + 1, b + row);
                        mesh.add_triangle(a + row + 1, b + row + 1, b + row);
                    }
                }
            }
        }
        ui.painter().add(Shape::mesh(mesh));
    }
}

impl App {
    /// Draws the visualizer; a click changes its look, and a button its colours.
    pub(super) fn show_visualizer(&mut self, ui: &mut Ui) {
        let chosen = self.settings.visualizer;
        let Some(number) = STYLES.iter().position(|(style, ..)| Some(*style) == chosen) else {
            return;
        };
        let (style, _, colors) = STYLES[number];
        let color = self.settings.visualizer_colors[number] % colors.len();
        let all = ui.max_rect();
        let response = clickable(ui, all, "visualizer");
        focus_ring(ui, &response, all.shrink(2.0), 0.0);
        let corner = all.right_top() + vec2(-14.0, 14.0);
        let palette = Align2::RIGHT_TOP.anchor_size(corner, vec2(34.0, 34.0));
        let equalizer = palette.translate(vec2(-40.0, 0.0));
        // The buttons have their own texts.
        let is_on_button = ui.rect_contains_pointer(palette.union(equalizer));
        let response =
            if is_on_button { response } else { tooltip(response, "Cambiar el estilo del vúmetro") };
        if response.clicked() {
            self.settings.visualizer = Some(STYLES[(number + 1) % STYLES.len()].0);
        }

        let time = ui.input(|input| input.time);
        let view = &mut self.visualizer;
        if self.now.playing {
            view.heard = time;
        }
        let is_moving = time - view.heard < REST_SECONDS;
        let elapsed = (time - view.last).clamp(0.0, 0.1) as f32;
        if is_moving && time - view.last >= STEP * 0.8 {
            view.last = time;
            view.set_rate(self.player.rate());
            self.player.copy_sound(&mut view.sound, SCREEN_DELAY);
            // The meters move with all what has sounded since the last time.
            let now = view.sound.len() / 2;
            let frames = ((elapsed * view.rate as f32) as usize).min(now);
            let heard = &view.sound[now - frames..now];
            match style {
                VisualizerStyle::Dots => view.analyze(DOTS, elapsed),
                VisualizerStyle::Bars => {
                    view.analyze(BARS, elapsed);
                    view.move_peaks(elapsed);
                }
                VisualizerStyle::Wave if color == 1 => {}
                VisualizerStyle::Wave => view.analyze(WAVE, elapsed),
                VisualizerStyle::Retro => view.meter.listen(heard, view.rate),
                VisualizerStyle::Deck => view.deck.listen(heard, view.rate),
            }
        }
        if is_moving {
            ui.request_repaint();
        } else {
            view.heights.clear();
            view.peaks.clear();
            view.meter.rest();
            view.deck.rest();
        }
        let scale = ui.pixels_per_point();
        let rect = all.shrink(8.0) * scale;
        let pixels = Rect::from_min_max(rect.min.ceil(), rect.max.floor());
        match (style, color) {
            (VisualizerStyle::Dots, _) => view.draw_dots(ui, pixels, color),
            (VisualizerStyle::Bars, 0) => view.draw_equalizer(ui, pixels),
            (VisualizerStyle::Bars, _) => view.draw_neon(ui, pixels),
            (VisualizerStyle::Wave, 0) => view.draw_wave(ui, pixels / scale),
            (VisualizerStyle::Wave, 1) => view.draw_scope(ui, pixels),
            (VisualizerStyle::Wave, _) => view.draw_aurora(ui, pixels / scale),
            (VisualizerStyle::Retro, _) => view.meter.draw(ui, pixels, color),
            (VisualizerStyle::Deck, _) => view.deck.draw(ui, pixels, color),
        }

        if ui.rect_contains_pointer(all) {
            let button = icon_button(Icon::Palette, "Cambiar el color").icon_size(19.0);
            if button.fill(SURFACE, SELECTED).show(ui, &mut self.images, palette) {
                self.settings.visualizer_colors[number] = (color + 1) % colors.len();
            }
            let button = icon_button(Icon::Equalizer, "Ecualizador").icon_size(19.0);
            if button.fill(SURFACE, SELECTED).show(ui, &mut self.images, equalizer) {
                self.equalizer.open = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Heights of the bands of the dots with a sound.
    fn heights(sound: impl Fn(f32) -> f32) -> Vec<f32> {
        let mut view = Visualizer::default();
        view.set_rate(48_000);
        let middle = view.sound.len() as f32 / 2.0;
        for (index, sample) in view.sound.iter_mut().enumerate() {
            *sample = [sound((index as f32 - middle) / 48_000.0); 2];
        }
        view.analyze(DOTS, 1.0);
        view.heights
    }

    #[test]
    fn splits_the_frequencies_in_bands() {
        let bands = bands(DOTS);
        assert!((53..=55).contains(&bands.len()));
        assert!(bands[0].0 >= 30.0 && bands.last().is_some_and(|band| band.1 <= 16_000.0));
        assert!(bands.windows(2).all(|pair| (pair[0].1 / pair[1].0 - 1.0).abs() < 1e-3));
    }

    #[test]
    fn shows_each_note_in_its_band_with_the_same_height() {
        for note in [110.0, 440.0, 1000.0, 5000.0, 10_000.0] {
            let heights = heights(|time| (TAU * note * time).sin() * 0.1);
            let loudest = (0..heights.len()).max_by(|a, b| heights[*a].total_cmp(&heights[*b]));
            let (low, high) = bands(DOTS)[loudest.unwrap()];
            assert!(low < note * 1.03 && high > note * 0.97, "{note} in {low}-{high}");
            // A tenth of the full volume is 23 dB under the loudest one.
            let expected = height_of(0.1 * 0.1 / 2.0);
            assert!((heights[loudest.unwrap()] - expected).abs() < 0.07, "{note}");
            assert!(heights.iter().filter(|height| **height > 0.4).count() < 12, "{note}");
        }
    }

    #[test]
    fn follows_the_rhythm_and_not_what_sounded_before() {
        let hit = |time: f32| {
            if time < -0.03 { (TAU * 3000.0 * time).sin() } else { 0.0 }
        };
        assert!(heights(hit).into_iter().skip(30).all(|height| height < 0.05));
        assert!(heights(|_| 0.0).into_iter().all(|height| height == 0.0));
    }

    #[test]
    fn shows_the_shape_of_the_sound_from_the_same_point() {
        for delay in [0.0, 0.0004, 0.0011] {
            let mut view = Visualizer::default();
            view.set_rate(48_000);
            for (index, sample) in view.sound.iter_mut().enumerate() {
                *sample = [(TAU * 200.0 * (index as f32 / 48_000.0 + delay)).sin() * 0.5; 2];
            }
            let values = view.scope(384);
            assert!(values[0].abs() < 0.05 && values[10] > 0.05, "{:?}", &values[..11]);
            let highest = values.iter().copied().fold(0.0, f32::max);
            assert!((highest - 0.5).abs() < 0.01, "{highest}");
        }
        assert_eq!(Visualizer::default().scope(3), [0.0; 3]);
    }

    #[test]
    fn has_all_the_looks_once() {
        for (index, (style, ..)) in STYLES.iter().enumerate() {
            assert_eq!(STYLES.iter().position(|(other, ..)| other == style), Some(index));
        }
    }

    #[test]
    fn puts_equal_columns_in_whole_pixels() {
        for width in 200..900 {
            for (count, filled) in [(54, DOT_WIDTH), (37, BAR_WIDTH)] {
                let rect = Rect::from_min_size(pos2(1048.0, 0.0), vec2(width as f32, 144.0));
                let columns = Columns::new(rect, count, filled);
                let (left, right) = (columns.left(0), columns.left(count - 1) + columns.width);
                assert!([left, columns.step, columns.width].iter().all(|value| value.fract() == 0.0));
                assert!(columns.width >= 1.0 && columns.width < columns.step);
                assert!(left >= rect.left() && right <= rect.right(), "{width}");
                let (before, after) = (left - rect.left(), rect.right() - right);
                assert!((after - before).abs() <= 1.0, "{width}: {before} and {after}");
            }
        }
    }

    #[test]
    fn mixes_the_colours_in_order() {
        assert_eq!(gradient(&LILAC, 0.0), LILAC[0]);
        assert_eq!(gradient(&LILAC, 0.5), LILAC[1]);
        assert_eq!(gradient(&LILAC, 1.0), LILAC[2]);
    }
}
