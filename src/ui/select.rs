//! Field that opens a list of choices.

use super::icons::Icon;
use super::images::Images;
use super::kit::{clickable, focus_ring, text};
use super::theme::*;
use eframe::egui::{
    Align2, Area, Id, Key, Order, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

/// Height of a choice.
const ROW: f32 = 34.0;

/// Draws the field and its list when it's open. Returns the id chosen.
///
/// * `choices` - Id and name of each choice.
pub fn select(
    ui: &Ui,
    images: &mut Images,
    rect: Rect,
    name: &str,
    choices: &[(String, String)],
    current: &str,
) -> Option<String> {
    let id = Id::unique(name);
    let mut is_open = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let response = clickable(ui, rect, name);
    ui.painter().rect_filled(rect, 4.0, SURFACE);
    if is_open {
        ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, OUTLINE), StrokeKind::Inside);
    }
    focus_ring(ui, &response, rect, 4.0);
    let label = choices.iter().find(|(id, _)| id == current).or(choices.first());
    let label = label.map_or("", |(_, label)| label);
    let start = pos2(rect.left() + 14.0, rect.center().y);
    text(label).size(MD).weight(NORMAL).elide(rect.width() - 48.0).paint(
        ui,
        start,
        Align2::LEFT_CENTER,
    );
    let arrow = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(16.0, 16.0));
    images.icon(ui, arrow, Icon::ChevronDown, MUTED, false);

    let mut chosen = None;
    if is_open {
        let height = (choices.len() as f32 * ROW).min(ROW * 6.5) + 8.0;
        let below = rect.bottom() + 4.0;
        let fits = below + height < ui.ctx().content_rect().bottom();
        let top = if fits { below } else { rect.top() - 4.0 - height };
        let area = Area::new(id.with("list")).order(Order::Foreground);
        let list = area.fixed_pos(pos2(rect.left(), top)).show(ui.ctx(), |ui| {
            let (all, _) = ui.allocate_exact_size(vec2(rect.width(), height), Sense::click());
            ui.painter().add(super::dialogs::SHADOW.as_shape(all, 8.0));
            ui.painter().rect_filled(all, 8.0, BACKGROUND);
            ui.painter().rect_stroke(all, 8.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
            super::shell::part(ui, all.shrink(4.0), "choices", |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    for (id, label) in choices {
                        let size = vec2(ui.available_width(), ROW);
                        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
                        let response = clickable(ui, row, id);
                        let is_current = id == current;
                        if response.hovered() || is_current {
                            let color = if is_current { SELECTED } else { SURFACE };
                            ui.painter().rect_filled(row, 4.0, color);
                        }
                        text(label).size(MD).weight(NORMAL).elide(row.width() - 20.0).paint(
                            ui,
                            pos2(row.left() + 10.0, row.center().y),
                            Align2::LEFT_CENTER,
                        );
                        if response.clicked() {
                            chosen = Some(id.clone());
                        }
                    }
                });
            });
        });
        let place = list.response.rect;
        let has_left = ui.input(|input| {
            let outside = input
                .pointer
                .interact_pos()
                .is_some_and(|pointer| !place.contains(pointer) && !rect.contains(pointer));
            input.pointer.any_pressed() && outside || input.key_pressed(Key::Escape)
        });
        if has_left || chosen.is_some() {
            is_open = false;
        }
    }
    if response.clicked() {
        is_open = !is_open;
    }
    ui.data_mut(|data| data.insert_temp(id, is_open));
    chosen
}
