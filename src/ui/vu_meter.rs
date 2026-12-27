//! Stereo meter with needles, like the ones of the Philips amplifiers of the 80s.

use super::kit::text;
use super::theme::{BORDER, MUTED, SEMIBOLD, mix};
use super::visualizer::levels;
use eframe::egui::{
    Align2, Color32, CornerRadius, Mesh, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2,
    epaint::PathStroke, epaint::TessellationOptions, epaint::Tessellator, pos2, vec2,
};
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

/// Movement of the needle of a real meter: it takes 0.3 s to reach a new level, and goes a bit
/// further than it before it stops. The frequency is in radians for each second.
const FREQUENCY: f32 = 13.5;
const DAMPING: f32 = 0.81;

/// Furthest place that the needle reaches; the scale goes from 0 to 1.
const STOP: f32 = 1.04;

/// Numbers of the scale, in dB.
const NUMBERS: [i8; 8] = [-20, -10, -6, -4, -2, 0, 2, 4];

/// Size of the panel; the other measures are for this one, and all grow together.
const PANEL: Vec2 = vec2(384.0, 142.0);

/// Corners and size of the windows of the left and right channels.
const WINDOWS: [Pos2; 2] = [pos2(10.0, 10.0), pos2(200.0, 10.0)];
const WINDOW: Vec2 = vec2(174.0, 102.0);

/// Curve of the scale: height of its middle in the window, radius and half of its width. It's
/// flatter than the turn of the needle.
const TOP: f32 = 48.0;
const RADIUS: f32 = 150.0;
const HALF: f32 = 58.0;

/// Height of the axis of the needle in the window, under its bottom.
const AXIS: f32 = 104.0;

/// Colours of the frame, at its top and its bottom, and of the edge of the windows.
const FRAME: [Color32; 2] =
    [Color32::from_rgb(0x35, 0x32, 0x3b), Color32::from_rgb(0x25, 0x23, 0x2a)];
const EDGE: Color32 = Color32::from_rgb(0x17, 0x15, 0x1b);

/// Paper of a window.
enum Paper {
    /// Lit from behind, with its colours from top to bottom.
    Lit([Color32; 3]),
    /// Dark, with a light at the axis of the needle.
    Dark(Color32, Color32),
}

/// Colours of the meters.
pub struct Theme {
    paper: Paper,
    pub ink: Color32,
    pub red: Color32,
    needle: Color32,
    hub: Color32,
}

/// Themes in the order of the list of colours.
pub const THEMES: [Theme; 4] = [
    Theme {
        paper: Paper::Lit([
            Color32::from_rgb(0x8a, 0x72, 0xc4),
            Color32::from_rgb(0xb9, 0xa3, 0xea),
            Color32::from_rgb(0xd9, 0xca, 0xf8),
        ]),
        ink: Color32::from_rgb(0x24, 0x1a, 0x3d),
        red: Color32::from_rgb(0xa3, 0x12, 0x3f),
        needle: Color32::from_rgb(0x1a, 0x12, 0x30),
        hub: Color32::from_rgb(0x4a, 0x3a, 0x78),
    },
    Theme {
        paper: Paper::Dark(
            Color32::from_rgb(0x14, 0x10, 0x1d),
            Color32::from_rgb(0x78, 0x5c, 0xc4),
        ),
        ink: Color32::from_rgb(0xe4, 0xd9, 0xff),
        red: Color32::from_rgb(0xff, 0x8f, 0xa8),
        needle: Color32::WHITE,
        hub: Color32::from_rgb(0x8a, 0x70, 0xcc),
    },
    Theme {
        paper: Paper::Lit([
            Color32::from_rgb(0xb3, 0xa4, 0x8c),
            Color32::from_rgb(0xdd, 0xd0, 0xb8),
            Color32::from_rgb(0xf1, 0xe8, 0xd6),
        ]),
        ink: Color32::from_rgb(0x2a, 0x23, 0x1c),
        red: Color32::from_rgb(0xb0, 0x1e, 0x2e),
        needle: Color32::from_rgb(0x1c, 0x17, 0x12),
        hub: Color32::from_rgb(0x5a, 0x4e, 0x40),
    },
    Theme {
        paper: Paper::Dark(
            Color32::from_rgb(0x08, 0x0d, 0x14),
            Color32::from_rgb(0x1f, 0x7f, 0xa8),
        ),
        ink: Color32::from_rgb(0x7f, 0xe6, 0xea),
        red: Color32::from_rgb(0xff, 0x7a, 0x82),
        needle: Color32::WHITE,
        hub: Color32::from_rgb(0x3f, 0x9f, 0xbe),
    },
];

impl Theme {
    /// Colour of the paper at a point of the window; both go from 0 to 1.
    fn paper_at(&self, x: f32, y: f32) -> Color32 {
        match &self.paper {
            Paper::Lit([top, middle, _]) if y < 0.4 => mix(*top, *middle, y / 0.4),
            Paper::Lit([_, middle, bottom]) => mix(*middle, *bottom, (y - 0.4) / 0.6),
            Paper::Dark(paper, glow) => {
                let way = vec2(x - 0.5, y - 1.1) * WINDOW;
                let far = (way.length() / 125.0).min(1.0);
                let light = if far < 0.5 { 0.85 - 0.98 * far } else { 0.72 * (1.0 - far) };
                mix(*paper, *glow, light)
            }
        }
    }
}

/// Needle that moves with the sound of a channel.
#[derive(Clone, Copy, Default)]
struct Needle {
    /// Place in the scale: 0 is its start and 1 its end.
    place: f32,
    speed: f32,
}

impl Needle {
    /// Moves the needle during some seconds of a sound with the same level; 1 is 0 dB.
    fn push(&mut self, level: f32, seconds: f32) {
        let force = FREQUENCY * FREQUENCY * (level * place_of(0) - self.place);
        self.speed += (force - 2.0 * DAMPING * FREQUENCY * self.speed) * seconds;
        let place = self.place + self.speed * seconds;
        self.place = place.clamp(0.0, STOP);
        if self.place != place {
            self.speed = 0.0;
        }
    }
}

/// Place in the scale of some dB; the needle moves with the voltage, not with the decibels.
fn place_of(decibels: i8) -> f32 {
    10.0_f32.powf(f32::from(decibels - NUMBERS[NUMBERS.len() - 1]) / 20.0)
}

/// Adds a triangle or a rectangle, given by its corners in order, to a mesh.
fn add_corners<const N: usize>(mesh: &mut Mesh, corners: [(Pos2, Color32); N]) {
    let first = mesh.vertices.len() as u32;
    for (point, color) in corners {
        mesh.colored_vertex(point, color);
    }
    for corner in 2..N as u32 {
        mesh.add_triangle(first, first + corner - 1, first + corner);
    }
}

/// Place and size of the panel in the window of the app, and its colours.
#[derive(Clone, Copy, PartialEq)]
pub struct Panel {
    pub rect: Rect,
    /// Size of the unit of the measures.
    pub unit: f32,
    /// Size of a pixel of the screen.
    pub pixel: f32,
    /// Number of its theme.
    color: usize,
}

impl Panel {
    /// Puts the panel in the middle of a place without changing its shape; what is left stays
    /// empty.
    ///
    /// * `rect` - Place, in whole pixels.
    /// * `pixel` - Size of a pixel.
    pub fn new(rect: Rect, pixel: f32, color: usize) -> Self {
        let width = rect.width().min(rect.height() * PANEL.x / PANEL.y).floor();
        let size = vec2(width, (width * PANEL.y / PANEL.x).round());
        let corner = rect.min + ((rect.size() - size) / 2.0).floor();
        let rect = Rect::from_min_size(corner, size) * pixel;
        Self { rect, unit: width * pixel / PANEL.x, pixel, color }
    }

    /// Theme of the panel.
    fn theme(&self) -> &'static Theme {
        &THEMES[self.color]
    }

    /// Window of a channel, in whole pixels.
    fn window(&self, channel: usize) -> Rect {
        let snap = |point: Pos2| (point / self.pixel).round() * self.pixel;
        let corner = snap(self.rect.min + WINDOWS[channel].to_vec2() * self.unit);
        Rect::from_min_max(corner, snap(corner + WINDOW * self.unit))
    }

    /// Point of a window from its measures.
    fn inside(&self, channel: usize, x: f32, y: f32) -> Pos2 {
        self.window(channel).min + vec2(x, y) * self.unit
    }

    /// Point at a height over a place of the scale, in the line from the axis of the needle.
    fn point(&self, channel: usize, place: f32, up: f32) -> Pos2 {
        let x = (place * 2.0 - 1.0) * HALF;
        let y = TOP + RADIUS - (RADIUS * RADIUS - x * x).sqrt();
        let way = vec2(x, y - AXIS);
        let point = way * (1.0 + up / way.length());
        self.inside(channel, WINDOW.x / 2.0 + point.x, AXIS + point.y)
    }

    /// Colour of the frame at a height.
    fn frame_at(&self, y: f32) -> Color32 {
        mix(FRAME[0], FRAME[1], ((y - self.rect.top()) / self.rect.height()).clamp(0.0, 1.0))
    }

    /// Adds the frame, of brushed metal.
    pub fn add_frame(&self, pencil: &mut Tessellator, mesh: &mut Mesh) {
        let radius = 12.0 * self.unit;
        let corners = CornerRadius::same(radius.round() as u8);
        pencil.tessellate_shape(Shape::rect_filled(self.rect, corners, Color32::WHITE), mesh);
        for vertex in &mut mesh.vertices {
            // The soft edge keeps its opacity.
            let opacity = f32::from(vertex.color.a()) / 255.0;
            vertex.color = self.frame_at(vertex.pos.y).gamma_multiply(opacity);
        }
        for row in 0..(self.rect.height() / self.pixel).round() as u32 {
            let y = row as f32 * self.pixel;
            let near = (radius - y.min(self.rect.height() - y - self.pixel)).max(0.0);
            let inset = radius - (radius * radius - near * near).max(0.0).sqrt();
            // Always the same numbers, without an order.
            let light = 3 + (row.wrapping_mul(2_654_435_761) >> 29) as u8;
            let corner = self.rect.min + vec2(inset, y);
            let size = vec2(self.rect.width() - inset * 2.0, self.pixel);
            mesh.add_colored_rect(
                Rect::from_min_size(corner, size),
                Color32::from_white_alpha(light),
            );
        }
        let edge = Stroke::new(self.pixel, BORDER);
        let edge = Shape::rect_stroke(self.rect, corners, edge, StrokeKind::Inside);
        pencil.tessellate_shape(edge, mesh);
    }

    /// Adds the paper of a window with its shadows.
    pub fn add_paper(&self, mesh: &mut Mesh, rect: Rect) {
        const COLUMNS: u32 = 24;
        const ROWS: u32 = 15;
        let first = mesh.vertices.len() as u32;
        for row in 0..=ROWS {
            for column in 0..=COLUMNS {
                let (x, y) = (column as f32 / COLUMNS as f32, row as f32 / ROWS as f32);
                mesh.colored_vertex(rect.lerp_inside(vec2(x, y)), self.theme().paper_at(x, y));
            }
        }
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let corner = first + row * (COLUMNS + 1) + column;
                let below = corner + COLUMNS + 1;
                mesh.add_triangle(corner, corner + 1, below);
                mesh.add_triangle(corner + 1, below + 1, below);
            }
        }
        let (dark, none) = (Color32::from_black_alpha(75), Color32::TRANSPARENT);
        let (x, y) = (rect.left() + 8.0 * self.unit, rect.top() + 12.0 * self.unit);
        let (top, left) = (rect.with_max_y(y), rect.with_max_x(x));
        let shadow = [
            (top.left_top(), dark),
            (top.right_top(), dark),
            (top.right_bottom(), none),
            (top.left_bottom(), none),
        ];
        add_corners(mesh, shadow);
        let shadow = [
            (left.left_top(), dark),
            (left.right_top(), none),
            (left.right_bottom(), none),
            (left.left_bottom(), dark),
        ];
        add_corners(mesh, shadow);
    }

    /// Marks of the scale of a channel.
    fn scale(&self, channel: usize) -> Vec<Shape> {
        let Theme { ink, red, .. } = *self.theme();
        let zero = place_of(0);
        let arc = |from: f32, to: f32, color: Color32| {
            let place = |step: u8| from + (to - from) * f32::from(step) / 24.0;
            let points = (0..=24).map(|step| self.point(channel, place(step), 0.0)).collect();
            Shape::line(points, PathStroke::new(4.0 * self.unit, color))
        };
        let mark = |place: f32, heights: [f32; 2], width: f32, color: Color32| {
            let line = heights.map(|up| self.point(channel, place, up));
            Shape::line_segment(line, Stroke::new((width * self.unit).max(self.pixel), color))
        };
        let mut shapes = vec![arc(0.0, zero, ink), arc(zero + 0.012, 1.0, red)];
        for number in NUMBERS {
            let color = if number > 0 { red } else { ink };
            shapes.push(mark(place_of(number), [0.0, 7.0], 2.0, color));
        }
        for index in 0..=40_u8 {
            let place = 0.02 + f32::from(index) * 0.0245;
            let color = if place > zero { red } else { ink };
            shapes.push(mark(place, [10.0, 14.5], 1.0, color));
        }
        shapes
    }

    /// Prepares all what doesn't move, except the texts.
    fn still(&self) -> Mesh {
        let options = TessellationOptions::default();
        let mut pencil = Tessellator::new(1.0 / self.pixel, options, [1, 1], Vec::new());
        let mut mesh = Mesh::default();
        self.add_frame(&mut pencil, &mut mesh);
        for channel in 0..WINDOWS.len() {
            let rect = self.window(channel);
            self.add_paper(&mut mesh, rect);
            for shape in self.scale(channel) {
                pencil.tessellate_shape(shape, &mut mesh);
            }
            self.add_glass(&mut pencil, &mut mesh, rect);
        }
        mesh
    }

    /// Adds the glass of a window and its round edge, over what is painted on the paper.
    pub fn add_glass(&self, pencil: &mut Tessellator, mesh: &mut Mesh, rect: Rect) {
        let is_dark = matches!(self.theme().paper, Paper::Dark(..));
        let light = Color32::from_white_alpha(if is_dark { 9 } else { 18 });
        let reflection = [(0.52, 0.0), (0.86, 0.0), (0.62, 1.0), (0.28, 1.0)]
            .map(|(x, y)| (rect.lerp_inside(vec2(x, y)), light));
        add_corners(mesh, reflection);
        // The frame covers the corners of the paper.
        let radius = 4.0 * self.unit;
        let center = rect.shrink(radius);
        for (corner, middle) in [
            (rect.left_top(), center.left_top()),
            (rect.right_top(), center.right_top()),
            (rect.right_bottom(), center.right_bottom()),
            (rect.left_bottom(), center.left_bottom()),
        ] {
            let side = corner - middle;
            let color = self.frame_at(corner.y);
            let arc = |step: u8| {
                let angle = FRAC_PI_2 * f32::from(step) / 4.0;
                middle + side * vec2(angle.cos(), angle.sin())
            };
            for step in 0..4 {
                add_corners(mesh, [corner, arc(step), arc(step + 1)].map(|p| (p, color)));
            }
        }
        let corners = CornerRadius::same(radius.round() as u8);
        let edge = Stroke::new(self.pixel, EDGE);
        let edge = Shape::rect_stroke(rect, corners, edge, StrokeKind::Inside);
        pencil.tessellate_shape(edge, mesh);
    }

    /// Draws the numbers and the letters.
    fn draw_texts(&self, ui: &Ui) {
        let Theme { ink, red, .. } = *self.theme();
        let write = |content: &str, size: f32, spacing: f32, color: Color32, center: Pos2| {
            let label = text(content).size(size * self.unit).weight(SEMIBOLD).color(color);
            label.spacing(spacing * self.unit).paint(ui, center, Align2::CENTER_CENTER);
        };
        for (channel, name) in ["IZQUIERDO", "DERECHO"].into_iter().enumerate() {
            for number in NUMBERS {
                let color = if number > 0 { red } else { ink };
                let center = self.point(channel, place_of(number), 21.5);
                write(&number.unsigned_abs().to_string(), 10.0, 0.0, color, center);
            }
            write("−", 12.0, 0.0, ink, self.inside(channel, 17.0, 65.0));
            write("+", 12.0, 0.0, red, self.inside(channel, WINDOW.x - 17.0, 65.0));
            let middle = WINDOW.x / 2.0;
            write("NIVEL dB", 9.0, 0.6, ink, self.inside(channel, middle, 70.0));
            write(name, 10.0, 0.8, MUTED, self.inside(channel, middle, 117.0));
        }
    }

    /// Draws the needle of a channel, behind the edge of its window.
    fn draw_needle(&self, ui: &Ui, channel: usize, needle: Needle) {
        let theme = self.theme();
        let painter = ui.painter().with_clip_rect(self.window(channel).intersect(ui.clip_rect()));
        let axis = self.inside(channel, WINDOW.x / 2.0, AXIS);
        let line = [axis, self.point(channel, needle.place, 13.0)];
        if matches!(theme.paper, Paper::Lit(_)) {
            let shadow = Stroke::new(2.0 * self.unit, Color32::from_black_alpha(46));
            painter.line_segment(line.map(|point| point + Vec2::splat(2.0 * self.unit)), shadow);
        }
        painter.line_segment(line, Stroke::new(1.7 * self.unit, theme.needle));
        painter.circle_filled(axis, 12.0 * self.unit, theme.hub);
    }
}

/// Panel with the two meters.
#[derive(Default)]
pub struct VuMeter {
    /// Left and right channels.
    needles: [Needle; 2],
    panel: Option<Panel>,
    /// All what doesn't move, ready for the graphics card while the panel is the same.
    still: Arc<Mesh>,
}

impl VuMeter {
    /// Moves the needles with the sound heard since the last time.
    pub fn listen(&mut self, sound: &[[f32; 2]], rate: u32) {
        for (levels, seconds) in levels(sound, rate) {
            for (needle, level) in self.needles.iter_mut().zip(levels) {
                needle.push(level, seconds);
            }
        }
    }

    /// Leaves the needles still, at the start of the scale.
    pub fn rest(&mut self) {
        self.needles = Default::default();
    }

    /// Draws the meters.
    ///
    /// * `rect` - Place, in whole pixels.
    /// * `color` - Number of its theme.
    pub fn draw(&mut self, ui: &Ui, rect: Rect, color: usize) {
        let panel = Panel::new(rect, 1.0 / ui.pixels_per_point(), color);
        if self.panel != Some(panel) {
            self.panel = Some(panel);
            self.still = Arc::new(panel.still());
        }
        ui.painter().add(Shape::Mesh(Arc::clone(&self.still)));
        panel.draw_texts(ui);
        for (channel, needle) in self.needles.into_iter().enumerate() {
            panel.draw_needle(ui, channel, needle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::visualizer::{STYLES, ZERO_PEAK};
    use super::*;
    use crate::config::VisualizerStyle;
    use std::f32::consts::TAU;

    /// Places of the needles each 10 ms with a tone in each channel, given by its peak.
    fn places(peaks: [f32; 2], seconds: f32) -> Vec<[f32; 2]> {
        let mut meter = VuMeter::default();
        let sound: Vec<[f32; 2]> = (0..(seconds * 48_000.0) as usize)
            .map(|frame| (TAU * 1000.0 * frame as f32 / 48_000.0).sin())
            .map(|value| peaks.map(|peak| peak * value))
            .collect();
        let mut places = Vec::new();
        for part in sound.chunks(480) {
            meter.listen(part, 48_000);
            places.push(meter.needles.map(|needle| needle.place));
        }
        places
    }

    #[test]
    fn moves_like_the_needle_of_a_real_meter() {
        let places: Vec<f32> = places([ZERO_PEAK, 0.0], 2.0).iter().map(|both| both[0]).collect();
        let zero = place_of(0);
        let arrival = places.iter().position(|place| *place >= zero * 0.99).unwrap();
        assert!((27..=33).contains(&arrival), "{arrival}0 ms");
        let highest = places.iter().copied().fold(0.0, f32::max) / zero;
        assert!((1.008..1.018).contains(&highest), "{highest}");
        assert!((places.last().unwrap() / zero - 1.0).abs() < 0.005);
    }

    #[test]
    fn measures_each_channel_on_its_own() {
        // Ten decibels less, and too loud.
        let last = *places([ZERO_PEAK * 0.316_23, 1.0], 2.0).last().unwrap();
        assert!((last[0] - place_of(-10)).abs() < 0.005, "{last:?}");
        assert_eq!(last[1], STOP);
        assert_eq!(places([0.0, 0.0], 0.5).last(), Some(&[0.0, 0.0]));
    }

    #[test]
    fn never_changes_the_shape_of_the_panel() {
        for (width, height) in [(244.0, 144.0), (384.0, 144.0), (684.0, 144.0), (500.0, 187.0)] {
            let place = Rect::from_min_size(pos2(10.0, 20.0), vec2(width, height));
            let panel = Panel::new(place, 1.0, 0).rect;
            assert!(place.contains_rect(panel));
            assert!((panel.aspect_ratio() - PANEL.x / PANEL.y).abs() < 0.03, "{panel}");
            assert!(panel.width() == width || panel.height() == height, "{panel}");
        }
    }

    #[test]
    fn has_a_theme_for_each_colour_of_the_list() {
        let retro = STYLES.iter().find(|(style, ..)| *style == VisualizerStyle::Retro).unwrap();
        assert_eq!(retro.2.len(), THEMES.len());
    }
}
