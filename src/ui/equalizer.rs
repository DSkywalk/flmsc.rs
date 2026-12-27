//! Front of the equalizer, in the place of the visualizer and with its colours.

use super::app::App;
use super::icons::Icon;
use super::kit::{clickable, focus_ring, text, tooltip};
use super::theme::{BOLD, FOREGROUND, MUTED, PRIMARY, SEMIBOLD, SURFACE, SELECTED, WHITE, alpha, mix};
use super::visualizer::{AMBER, GREEN, LILAC, STYLES};
use super::vu_meter::{Panel, THEMES};
use crate::config::VisualizerStyle;
use crate::player::equalizer::{BANDS, MAX_GAIN, Preset};
use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, EventFilter, Id, Key, Mesh, Pos2, Rect, Response,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2, epaint::TessellationOptions, epaint::Tessellator,
    pos2, vec2,
};
use std::sync::Arc;

/// Colours of the scale, and of what is over 0, for each colour of the looks of the visualizer. The
/// ones of the needles are in their themes.
const COLORS: [&[(Color32, Color32)]; STYLES.len()] = [
    &[
        (Color32::from_rgb(0x22, 0xcc, 0xbb), Color32::from_rgb(0xee, 0xdd, 0x00)),
        LILACS,
        (Color32::from_rgb(0x4f, 0xa8, 0xff), AMBER),
    ],
    &[(GREEN, AMBER), (LILAC[1], Color32::from_rgb(0xff, 0x9e, 0xcb))],
    &[
        LILACS,
        (Color32::from_rgb(0x6d, 0xff, 0xb0), Color32::from_rgb(0x6d, 0xff, 0xb0)),
        (Color32::from_rgb(0x5c, 0xc3, 0xcf), Color32::from_rgb(0xe5, 0x8b, 0xb8)),
    ],
    &[],
    &[
        LILACS,
        (GREEN, AMBER),
        (Color32::from_rgb(0x3f, 0xd6, 0xd0), Color32::from_rgb(0xff, 0x8a, 0x8d)),
    ],
];
const LILACS: (Color32, Color32) = (LILAC[1], LILAC[0]);

/// Names of the bands, and of the groups under some of them.
const NAMES: [&str; BANDS] = ["60", "250", "1k", "4k", "16k"];
const GROUPS: [(&str, f32); 4] =
    [("GRAVES", 58.0), ("MEDIOS", 158.0), ("AGUDOS", 258.0), ("AJUSTE", 333.0)];

/// Windows of the bands and of the name of the setting; the measures are the ones of the panel of
/// the needles.
const WINDOW: Rect = Rect { min: pos2(10.0, 10.0), max: pos2(282.0, 112.0) };
const DISPLAY: Rect = Rect { min: pos2(292.0, 10.0), max: pos2(374.0, 44.0) };

/// Buttons: the setting before, the next one, and the way back.
const BEFORE: Rect = Rect { min: pos2(292.0, 50.0), max: pos2(330.0, 78.0) };
const AFTER: Rect = Rect { min: pos2(336.0, 50.0), max: pos2(374.0, 78.0) };
const BACK: Rect = Rect { min: pos2(292.0, 84.0), max: pos2(374.0, 112.0) };

/// Place of the first band, distance to the next one, height of 0 dB and size of 1 dB.
const FIRST: f32 = 58.0;
const DISTANCE: f32 = 50.0;
const ZERO: f32 = 55.0;
const DECIBEL: f32 = 3.3;

/// Size of the handle of a band.
const HANDLE: Vec2 = vec2(26.0, 12.0);

/// Seconds that a handle takes to reach its place with another setting.
const MOVE_SECONDS: f32 = 0.2;

/// Colours of the metal, from top to bottom, and of its edge.
const METAL: [Color32; 2] =
    [Color32::from_rgb(0x4d, 0x49, 0x57), Color32::from_rgb(0x35, 0x32, 0x3b)];
const BRIGHT: [Color32; 2] =
    [Color32::from_rgb(0x7d, 0x78, 0x87), Color32::from_rgb(0x2e, 0x2b, 0x35)];
const EDGE: Color32 = Color32::from_rgb(0x17, 0x15, 0x1b);

/// Colours and frame of the front.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    /// Scale and names.
    ink: Color32,
    /// What is over 0.
    high: Color32,
    /// Whether it has the metal and the paper of the meter with needles.
    has_frame: bool,
}

/// Look that matches the visualizer.
///
/// * `style` - Its place in the list of looks; None when it's off.
/// * `color` - Number of its colours.
fn look_of(style: Option<usize>, color: usize) -> Look {
    if let Some(number) = style
        && STYLES[number].0 == VisualizerStyle::Retro
    {
        let theme = &THEMES[color];
        return Look { ink: theme.ink, high: theme.red, has_frame: true };
    }
    let (ink, high) = style.map_or(LILACS, |number| COLORS[number][color]);
    Look { ink, high, has_frame: false }
}

/// Writes a gain with its sign.
fn signed(gain: i8) -> String {
    match gain {
        1.. => format!("+{gain}"),
        0 => "0".into(),
        _ => format!("−{}", gain.unsigned_abs()),
    }
}

/// Adds a box of metal, lighter at its top.
fn add_metal(pencil: &mut Tessellator, mesh: &mut Mesh, rect: Rect, radius: f32, colors: [Color32; 2]) {
    let first = mesh.vertices.len();
    let corners = CornerRadius::same(radius.round() as u8);
    pencil.tessellate_shape(Shape::rect_filled(rect, corners, Color32::WHITE), mesh);
    for vertex in &mut mesh.vertices[first..] {
        // The soft edge keeps its opacity.
        let opacity = f32::from(vertex.color.a()) / 255.0;
        let place = ((vertex.pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        vertex.color = mix(colors[0], colors[1], place).gamma_multiply(opacity);
    }
}

/// Front of the equalizer in a place of the window.
struct Front {
    panel: Panel,
    look: Look,
}

impl Front {
    /// Point from its measures.
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.panel.rect.min + vec2(x, y) * self.panel.unit
    }

    /// Place from its measures, in whole pixels.
    fn place(&self, rect: Rect) -> Rect {
        let snap = |point: Pos2| (point / self.panel.pixel).round() * self.panel.pixel;
        Rect::from_min_max(
            snap(self.at(rect.left(), rect.top())),
            snap(self.at(rect.right(), rect.bottom())),
        )
    }

    /// Centre of a band at a gain.
    fn point(&self, band: usize, gain: f32) -> Pos2 {
        self.at(FIRST + DISTANCE * band as f32, ZERO - gain * DECIBEL)
    }

    /// Place around a point, in whole pixels and never thinner than one.
    fn around(&self, center: Pos2, size: Vec2) -> Rect {
        let pixel = self.panel.pixel;
        let size = (size * self.panel.unit / pixel).round().max(Vec2::splat(1.0));
        let corner = (center / pixel - size / 2.0).round();
        Rect::from_min_size(corner * pixel, size * pixel)
    }

    /// Prepares all what doesn't move, except the texts.
    fn still(&self) -> Mesh {
        let mut pencil = self.pencil();
        let mut mesh = Mesh::default();
        if self.look.has_frame {
            self.panel.add_frame(&mut pencil, &mut mesh);
            for rect in [WINDOW, DISPLAY].map(|rect| self.place(rect)) {
                self.panel.add_paper(&mut mesh, rect);
                self.panel.add_glass(&mut pencil, &mut mesh, rect);
            }
        }
        let Look { ink, high, has_frame } = self.look;
        for gain in [-10.0, -5.0, 0.0, 5.0, 10.0] {
            let center = pos2(self.at(156.0, 0.0).x, self.point(0, gain).y);
            let light = if gain == 0.0 { 0.42 } else { 0.14 };
            mesh.add_colored_rect(self.around(center, vec2(240.0, 1.0)), alpha(ink, light));
        }
        let rail = match has_frame {
            true => alpha(Color32::BLACK, 0.7),
            false => SURFACE,
        };
        for band in 0..BANDS {
            for gain in (-MAX_GAIN..=MAX_GAIN).step_by(2) {
                let width = if gain % 10 == 0 { 6.0 } else { 4.0 };
                let color = alpha(if gain > 0 { high } else { ink }, if has_frame { 1.0 } else { 0.75 });
                for side in [-1.0, 1.0] {
                    // They start at the same distance of the rail.
                    let aside = vec2(side * (7.0 + width / 2.0), 0.0) * self.panel.unit;
                    let center = self.point(band, f32::from(gain)) + aside;
                    mesh.add_colored_rect(self.around(center, vec2(width, 1.0)), color);
                }
            }
            let rail_place = self.around(self.point(band, 0.0), vec2(5.0, 74.0));
            let shape = Shape::rect_filled(rail_place, rail_place.width() / 2.0, rail);
            pencil.tessellate_shape(shape, &mut mesh);
        }
        mesh
    }

    /// Turns shapes into triangles for this screen.
    fn pencil(&self) -> Tessellator {
        let options = TessellationOptions::default();
        Tessellator::new(1.0 / self.panel.pixel, options, [1, 1], Vec::new())
    }

    /// Writes a text around a point given by its measures.
    fn write(&self, ui: &Ui, content: &str, center: (f32, f32), size: f32, color: Color32) {
        let label = text(content).size(size * self.panel.unit).weight(SEMIBOLD).color(color);
        label.paint(ui, self.at(center.0, center.1), Align2::CENTER_CENTER);
    }

    /// Draws the texts.
    ///
    /// * `busy` - Band that the user is using, that shows its gain.
    fn draw_texts(&self, ui: &Ui, preset: Preset, gains: [i8; BANDS], busy: Option<usize>) {
        let Look { ink, high, has_frame } = self.look;
        for gain in [-10, -5, 0, 5, 10] {
            let center = (24.0, ZERO - f32::from(gain) * DECIBEL);
            self.write(ui, &signed(gain), center, 9.0, if gain > 0 { high } else { ink });
        }
        for (band, name) in NAMES.into_iter().enumerate() {
            let center = (FIRST + DISTANCE * band as f32, 101.5);
            let color = if has_frame { ink } else { MUTED };
            if busy == Some(band) {
                self.write(ui, &format!("{} dB", signed(gains[band])), center, 10.0, color);
            } else {
                self.write(ui, name, center, 10.0, color);
            }
        }
        let size = if has_frame { 12.0 } else { 14.0 } * self.panel.unit;
        let center = DISPLAY.center();
        text(preset.label()).size(size).weight(BOLD).color(ink).paint(
            ui,
            self.at(center.x, center.y),
            Align2::CENTER_CENTER,
        );
        for (name, x) in GROUPS {
            let unit = self.panel.unit;
            let label = text(name).size(10.0 * unit).weight(SEMIBOLD).color(MUTED);
            label.spacing(0.8 * unit).paint(ui, self.at(x, 127.0), Align2::CENTER_CENTER);
        }
    }

    /// Draws the handle of a band.
    fn draw_handle(&self, ui: &Ui, band: usize, gain: f32, is_hot: bool) {
        let unit = self.panel.unit;
        let color = if gain > 0.0 { self.look.high } else { self.look.ink };
        let handle = self.around(self.point(band, gain), HANDLE);
        let zero = self.around(self.point(band, 0.0), vec2(3.0, 1.0));
        let way = Rect::from_x_y_ranges(
            zero.x_range(),
            zero.top().min(handle.center().y)..=zero.bottom().max(handle.center().y),
        );
        ui.painter().rect_filled(way, 0.0, color);
        ui.painter().rect_filled(
            handle.translate(vec2(0.0, 2.0 * unit)),
            3.0 * unit,
            Color32::from_black_alpha(90),
        );
        let mut mesh = Mesh::default();
        let colors = if is_hot { BRIGHT.map(|color| mix(color, WHITE, 0.15)) } else { BRIGHT };
        add_metal(&mut self.pencil(), &mut mesh, handle, 2.5 * unit, colors);
        ui.painter().add(mesh);
        let edge = Stroke::new(self.panel.pixel, EDGE);
        ui.painter().rect_stroke(handle, 2.5 * unit, edge, StrokeKind::Inside);
        let line = self.around(handle.center(), vec2(20.0, 1.6));
        ui.painter().rect_filled(line, 0.0, WHITE);
    }

    /// Draws the background of a button and tells what happens to it.
    fn button(&self, ui: &Ui, rect: Rect, id: &str) -> (Rect, Response) {
        let place = self.place(rect);
        let response = clickable(ui, place, id);
        let is_hot = response.hovered();
        let radius = if self.look.has_frame { 4.0 } else { 6.0 } * self.panel.unit;
        if self.look.has_frame {
            let pixel = self.panel.pixel;
            ui.painter().rect_filled(place, radius, EDGE);
            let top = place.shrink(pixel);
            let is_down = response.is_pointer_button_down_on();
            let colors = match (is_down, is_hot) {
                (true, _) => [METAL[1], METAL[0]],
                (_, true) => METAL.map(|color| mix(color, WHITE, 0.1)),
                _ => METAL,
            };
            let mut mesh = Mesh::default();
            add_metal(&mut self.pencil(), &mut mesh, top, radius - pixel, colors);
            if !is_down {
                let light = Rect::from_min_size(top.min, vec2(top.width(), pixel));
                mesh.add_colored_rect(light.shrink2(vec2(radius, 0.0)), Color32::from_white_alpha(40));
            }
            ui.painter().add(mesh);
        } else {
            ui.painter().rect_filled(place, radius, if is_hot { SELECTED } else { SURFACE });
        }
        focus_ring(ui, &response, place, radius);
        (place, response)
    }
}

/// State of the front.
#[derive(Default)]
pub struct EqualizerView {
    /// Whether it's in the place of the visualizer.
    pub open: bool,
    /// Distance from the pointer to the middle of the handle that is being dragged.
    grab: f32,
    /// What the ready mesh is for.
    key: Option<(Panel, Look)>,
    /// All what doesn't move, ready for the graphics card while the place is the same.
    still: Arc<Mesh>,
}

impl App {
    /// Changes the setting of the equalizer.
    fn set_equalizer(&mut self, preset: Preset) {
        self.settings.equalizer = preset;
        self.player.set_equalizer(self.settings.gains());
    }

    /// Changes a band by hand, which starts from the setting in use.
    fn set_band(&mut self, band: usize, gain: i8) {
        let mut gains = self.settings.gains();
        let gain = gain.clamp(-MAX_GAIN, MAX_GAIN);
        if gains[band] != gain {
            gains[band] = gain;
            self.settings.own_equalizer = gains;
            self.set_equalizer(Preset::Own);
        }
    }

    /// Draws the equalizer and attends its controls.
    pub(super) fn show_equalizer(&mut self, ui: &mut Ui) {
        let style = STYLES.iter().position(|(style, ..)| Some(*style) == self.settings.visualizer);
        let color = style.map_or(0, |number| {
            self.settings.visualizer_colors[number] % STYLES[number].2.len()
        });
        let look = look_of(style, color);
        let scale = ui.pixels_per_point();
        let rect = ui.max_rect().shrink(8.0) * scale;
        let pixels = Rect::from_min_max(rect.min.ceil(), rect.max.floor());
        // Only the frame has the colours of a theme.
        let panel = Panel::new(pixels, 1.0 / scale, if look.has_frame { color } else { 0 });
        let front = Front { panel, look };
        if self.equalizer.key != Some((panel, look)) {
            self.equalizer.key = Some((panel, look));
            self.equalizer.still = Arc::new(front.still());
        }
        ui.painter().add(Shape::Mesh(Arc::clone(&self.equalizer.still)));

        let mut busy = None;
        for band in 0..BANDS {
            if self.show_band(ui, &front, band) {
                busy = Some(band);
            }
        }
        front.draw_texts(ui, self.settings.equalizer, self.settings.gains(), busy);

        for (rect, icon, label, places) in [
            (BEFORE, Icon::ChevronLeft, "Ajuste anterior", -1),
            (AFTER, Icon::ChevronRight, "Ajuste siguiente", 1),
        ] {
            let (place, response) = front.button(ui, rect, label);
            let icon_place = Rect::from_center_size(place.center(), Vec2::splat(16.0 * panel.unit));
            self.images.icon(ui, icon_place, icon, FOREGROUND, false);
            if tooltip(response, label).clicked() {
                self.set_equalizer(self.settings.equalizer.moved(places));
            }
        }
        let (_, response) = front.button(ui, BACK, "equalizer-back");
        let label = if style.is_some() { "Vúmetro" } else { "Cerrar" };
        let center = BACK.center();
        front.write(ui, label, (center.x, center.y), 11.5, FOREGROUND);
        if response.clicked() {
            self.equalizer.open = false;
        }
    }

    /// Draws a band and attends its handle. Returns true while the user is on it.
    fn show_band(&mut self, ui: &Ui, front: &Front, band: usize) -> bool {
        let gain = self.settings.gains()[band];
        let left = FIRST + DISTANCE * (band as f32 - 0.5);
        let area = Rect::from_min_max(pos2(left, 10.0), pos2(left + DISTANCE, 112.0));
        let area = front.place(area);
        let response = ui.interact(area, Id::unique(("equalizer", band)), Sense::click_and_drag());
        let response = response.on_hover_cursor(CursorIcon::ResizeVertical);

        let is_down = response.is_pointer_button_down_on();
        if is_down && let Some(pointer) = response.interact_pointer_pos() {
            if ui.input(|input| input.pointer.primary_pressed()) {
                // The handle doesn't jump when it's taken by its edge.
                let distance = pointer.y - front.point(band, f32::from(gain)).y;
                let is_on_it = distance.abs() <= HANDLE.y * 0.6 * front.panel.unit;
                self.equalizer.grab = if is_on_it { distance } else { 0.0 };
            }
            let up = front.point(band, 0.0).y - (pointer.y - self.equalizer.grab);
            self.set_band(band, (up / (DECIBEL * front.panel.unit)).round() as i8);
        }
        if response.double_clicked() {
            self.set_band(band, 0);
        }
        let is_over = response.contains_pointer();
        if is_over && !is_down {
            // Each notch is worth 1 dB; a touchpad gives them in small pieces.
            let id = Id::unique("equalizer-wheel");
            let sum = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(0.0);
            let sum = sum + self.wheel.take_notches();
            ui.data_mut(|data| data.insert_temp(id, sum.fract()));
            if sum.abs() >= 1.0 {
                self.set_band(band, gain.saturating_add(sum.trunc() as i8));
            }
        }
        if response.has_focus() {
            let filter = EventFilter { vertical_arrows: true, ..Default::default() };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, filter));
            let steps = ui.input(|input| {
                i8::from(input.key_pressed(Key::ArrowUp)) - i8::from(input.key_pressed(Key::ArrowDown))
            });
            self.set_band(band, self.settings.gains()[band] + steps);
        }

        let wanted = f32::from(self.settings.gains()[band]);
        let seconds = if is_down { 0.0 } else { MOVE_SECONDS };
        let shown = ui.ctx().animate_value_with_time(response.id.with("gain"), wanted, seconds);
        front.draw_handle(ui, band, shown, is_over || is_down);
        if response.has_focus() {
            let stroke = Stroke::new(1.0, PRIMARY);
            ui.painter().rect_stroke(area.shrink(2.0), 4.0, stroke, StrokeKind::Inside);
        }
        is_over || is_down || response.has_focus()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_colours_for_every_visualizer() {
        for (number, (style, _, names)) in STYLES.iter().enumerate() {
            let is_retro = *style == VisualizerStyle::Retro;
            assert_eq!(COLORS[number].len(), if is_retro { 0 } else { names.len() });
            for color in 0..names.len() {
                assert_eq!(look_of(Some(number), color).has_frame, is_retro);
            }
        }
        assert!(!look_of(None, 0).has_frame);
    }

    #[test]
    fn writes_the_sign_of_a_gain() {
        assert_eq!([signed(5), signed(0), signed(-3)], ["+5", "0", "−3"]);
    }

    #[test]
    fn puts_everything_inside_the_panel() {
        for pixel in [1.0, 0.5, 0.8] {
            let place = Rect::from_min_size(pos2(10.0, 20.0), vec2(384.0, 144.0) / pixel);
            let panel = Panel::new(place, pixel, 0);
            let front = Front { panel, look: look_of(None, 0) };
            let window = front.place(WINDOW);
            for band in 0..BANDS {
                for gain in [-10.0, 10.0] {
                    let handle = front.around(front.point(band, gain), HANDLE);
                    assert!(window.contains_rect(handle), "{handle} in {window}");
                }
            }
            for rect in [WINDOW, DISPLAY, BEFORE, AFTER, BACK] {
                assert!(panel.rect.contains_rect(front.place(rect)));
            }
        }
    }
}
