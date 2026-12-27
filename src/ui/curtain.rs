//! Curtain that uncovers the number one at the end of the game of the weekly chart: a few rectangles
//! and circles that move for some seconds and then stay still.

use super::app::App;
use super::icons::Icon;
use super::kit::text;
use super::theme::*;
use crate::model::Song;
use eframe::egui::{
    Align2, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2,
};
use std::f32::consts::{PI, TAU};

/// Seconds since the answer when the curtain starts to open and when it's open.
pub(super) const OPENING: f32 = 1.5;
const OPEN: f32 = 2.6;
/// Second when the result appears.
pub(super) const RESULT: f32 = 2.4;
/// Seconds when the papers are thrown and when the last one disappears: nothing moves after it.
const THROWN: f32 = 2.05;
pub(super) const END: f32 = 4.5;

/// Height of the stage in the units of the drawing.
const HEIGHT: f32 = 372.0;
/// Folds of each half of the curtain, their widths when it's open and the side of the cover.
const FOLDS: usize = 5;
const FOLDED: f32 = 34.0;
const COVER: f32 = 206.0;
const PAPERS: usize = 40;

const STAGE: Color32 = Color32::from_rgb(16, 14, 20);
const LIGHT: Color32 = Color32::from_rgb(255, 225, 160);
const CLOTH: [Color32; 2] = [Color32::from_rgb(185, 43, 60), Color32::from_rgb(143, 29, 44)];
const TOP: [Color32; 2] = [Color32::from_rgb(204, 53, 71), Color32::from_rgb(163, 36, 52)];
pub(super) const GOLD: Color32 = Color32::from_rgb(255, 209, 102);
const PAPER: [Color32; 4] = [
    GOLD,
    Color32::from_rgb(207, 188, 255),
    Color32::from_rgb(111, 207, 139),
    Color32::from_rgb(255, 158, 207),
];

/// Part of a stretch of time that has passed, from 0 to 1.
pub(super) fn part(time: f32, start: f32, end: f32) -> f32 {
    ((time - start) / (end - start)).clamp(0.0, 1.0)
}

/// Starts and ends slowly.
fn ease(part: f32) -> f32 {
    if part < 0.5 { 4.0 * part.powi(3) } else { 1.0 - (2.0 - 2.0 * part).powi(3) / 2.0 }
}

impl App {
    /// Draws the stage with the cover of the number one behind the curtain.
    ///
    /// * `time` - Seconds since the answer.
    pub(super) fn curtain(&mut self, ui: &Ui, rect: Rect, song: &Song, time: f32) {
        let scale = rect.height() / HEIGHT;
        let middle = rect.center().x;
        let half = rect.width() / 2.0 / scale;
        // Position of a point, measured from the middle of the top.
        let at = |x: f32, y: f32| pos2(middle + x * scale, rect.top() + y * scale);
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));

        painter.rect_filled(rect, 0.0, STAGE);
        let light = part(time, 1.4, 2.2);
        let beam = vec![at(-30.0, 0.0), at(30.0, 0.0), at(132.0, 358.0), at(-132.0, 358.0)];
        painter.add(Shape::convex_polygon(beam, alpha(LIGHT, 0.17 * light), Stroke::NONE));
        let floor = vec2(132.0, 14.0) * scale;
        painter.add(Shape::ellipse_filled(at(0.0, 356.0), floor, alpha(LIGHT, 0.2 * light)));
        let cover = Rect::from_center_size(at(0.0, 232.0), Vec2::splat(COVER * scale));
        self.images.cover(ui, cover, 14.0 * scale, &song.image_id, Icon::Song, 1.0);

        let open = ease(part(time, OPENING, OPEN));
        let fold = ((half + 1.0) * (1.0 - open) + FOLDED * open) / FOLDS as f32;
        for index in 0..FOLDS {
            let bottom = HEIGHT - 5.0 * (index % 2) as f32;
            for side in [-1.0, 1.0] {
                let x = side * (half - fold * (index as f32 + 0.5));
                let size = vec2(fold / 2.0 + 0.5, bottom / 2.0) * scale;
                let round = (fold * scale / 2.0).min(255.0) as u8;
                let round = CornerRadius { nw: 0, ne: 0, sw: round, se: round };
                let cloth = Rect::from_center_size(at(x, bottom / 2.0), size * 2.0);
                painter.rect_filled(cloth, round, CLOTH[index % 2]);
            }
        }
        spotlight(ui, &painter, at, scale, time);

        let count = (half * 2.0 / 60.0).round().max(1.0);
        let width = half * 2.0 / count;
        for index in 0..count as usize {
            let (x, color) = (width * (index as f32 + 0.5) - half, TOP[index % 2]);
            painter.circle_filled(at(x, 20.0), width / 2.0 * scale, color);
            let top = Rect::from_min_max(at(x - width / 2.0, 0.0), at(x + width / 2.0, 20.0));
            painter.rect_filled(top, 0.0, color);
        }
        let braid = Rect::from_min_max(at(-half, 17.0), at(half, 20.0));
        painter.rect_filled(braid, 0.0, GOLD);
    }
}

/// Draws the light that looks for the middle of the closed curtain, and the question mark.
///
/// * `at` - Position of a point of the stage.
fn spotlight(ui: &Ui, painter: &Painter, at: impl Fn(f32, f32) -> Pos2, scale: f32, time: f32) {
    let opacity = part(time, 0.1, 0.4) * (1.0 - part(time, OPENING, 1.9));
    if opacity <= 0.0 {
        return;
    }
    let way = part(time, 0.25, 1.4);
    let x = (way * PI * 2.5).sin() * 95.0 * (1.0 - way);
    let light = Color32::from_rgb(255, 240, 196);
    painter.circle_filled(at(x, 232.0), (46.0 + 38.0 * way) * scale, alpha(light, 0.22 * opacity));
    let mark = part(time, 0.9, 1.3) * (1.0 - part(time, 1.45, 1.6));
    if mark > 0.0 {
        let mark = text("?").size(76.0 * scale).weight(BOLD).color(alpha(WHITE, mark));
        mark.line_height(1.0).paint(ui, at(0.0, 234.0), Align2::CENTER_CENTER);
    }
}

/// Draws the papers thrown from both sides of the stage: they go up and come down with their weight.
///
/// * `stage` - Place of the stage.
/// * `time` - Seconds since the answer.
pub(super) fn confetti(painter: &Painter, stage: Rect, time: f32) {
    let scale = stage.height() / HEIGHT;
    let opacity = 1.0 - part(time, 3.9, END);
    for index in 0..PAPERS {
        let time = time - THROWN - (index * 37 % PAPERS) as f32 / PAPERS as f32 * 0.4;
        if time <= 0.0 || opacity <= 0.0 {
            continue;
        }
        let side = if index % 2 == 0 { 1.0 } else { -1.0 };
        let own = (index % 5) as f32 - 2.0;
        let x = 20.0 + (index * 47 % 190) as f32 * time - 6.0 * time;
        let sway = (time * 4.0 + own).sin() * 8.0;
        let y = HEIGHT - (300 + index * 71 % 330) as f32 * time + 260.0 * time * time;
        let edge = if side > 0.0 { stage.left() } else { stage.right() };
        let center = pos2(edge + (x * side + sway) * scale, stage.top() + y * scale);
        // It turns while it falls, so it looks narrower and wider.
        let tall = 8.0 * (time * 6.0 + own).cos().abs() + 1.0;
        let (sin, cos) = (time * (3.0 + own) % TAU).sin_cos();
        let corner = |x: f32, y: f32| center + vec2(x * cos - y * sin, x * sin + y * cos) * scale;
        let corners = [(-6.0, -tall), (6.0, -tall), (6.0, tall), (-6.0, tall)];
        let corners = corners.map(|(x, y)| corner(x, y)).to_vec();
        let color = alpha(PAPER[index / 2 % PAPER.len()], opacity);
        painter.add(Shape::convex_polygon(corners, color, Stroke::NONE));
    }
}
