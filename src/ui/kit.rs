//! Pieces shared by every view: texts, buttons, chips, switches, stars...

use super::icons::Icon;
use super::images::Images;
use super::theme::*;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, Vec2, epaint::text::VariationCoords, pos2, text::LayoutJob,
    text::TextFormat, vec2,
};
use std::sync::Arc;

/// Height of a line of text of any size, unless told otherwise.
pub const LINE_HEIGHT: f32 = 18.2;

/// A text and how to draw it.
#[derive(Clone)]
pub struct Text {
    text: String,
    size: f32,
    weight: f32,
    color: Color32,
    width: f32,
    rows: usize,
    line_height: f32,
    spacing: f32,
    underline: bool,
}

/// Starts a text of normal size, weight and colour.
pub fn text(content: impl Into<String>) -> Text {
    Text {
        text: content.into(),
        size: LG,
        weight: MEDIUM,
        color: FOREGROUND,
        width: f32::INFINITY,
        rows: usize::MAX,
        line_height: LINE_HEIGHT,
        spacing: 0.0,
        underline: false,
    }
}

impl Text {
    /// Changes the size.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Changes the weight.
    pub fn weight(mut self, weight: f32) -> Self {
        self.weight = weight;
        self
    }

    /// Changes the colour.
    pub fn color(mut self, color: Color32) -> Self {
        self.color = color;
        self
    }

    /// Keeps the text in one line, cut with "…" if it's wider.
    pub fn elide(mut self, width: f32) -> Self {
        self.width = width.max(1.0);
        self.rows = 1;
        self
    }

    /// Splits the text in lines, as many as `rows`.
    pub fn wrap(mut self, width: f32, rows: usize) -> Self {
        self.width = width.max(1.0);
        self.rows = rows;
        self
    }

    /// Changes the height of the lines, as a part of the size, which has to be set before.
    pub fn line_height(mut self, line_height: f32) -> Self {
        self.line_height = self.size * line_height;
        self
    }

    /// Adds space between the letters.
    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    /// Underlines the text.
    pub fn underline(mut self, underline: bool) -> Self {
        self.underline = underline;
        self
    }

    /// Prepares the text to be drawn, which also tells its size.
    pub fn layout(self, ui: &Ui) -> Arc<egui::Galley> {
        let format = TextFormat {
            font_id: FontId::proportional(self.size),
            line_height: Some(self.line_height),
            extra_letter_spacing: self.spacing,
            color: self.color,
            coords: font_coords(self.size, self.weight),
            underline: if self.underline {
                Stroke::new(1.0, self.color)
            } else {
                Stroke::NONE
            },
            ..TextFormat::default()
        };
        let mut job = LayoutJob::single_section(self.text, format);
        job.wrap.max_width = self.width;
        job.wrap.max_rows = self.rows;
        job.wrap.break_anywhere = self.rows == 1;
        ui.painter().layout_job(job)
    }

    /// Draws the text; `anchor` says which of its points goes in `position`.
    ///
    /// Returns the place it takes.
    pub fn paint(self, ui: &Ui, position: Pos2, anchor: Align2) -> Rect {
        let galley = self.layout(ui);
        let rect = anchor.anchor_size(position, galley.size());
        ui.painter().galley(rect.min, galley, FOREGROUND);
        rect
    }
}

/// Axes of the font for a size and a weight, the ones a browser would choose.
pub fn font_coords(size: f32, weight: f32) -> VariationCoords {
    VariationCoords::new([(b"wght", weight), (b"opsz", size.clamp(14.0, 32.0))])
}

/// Reacts to the pointer in a place that isn't a widget, with the hand cursor.
pub fn clickable(ui: &Ui, rect: Rect, id: impl egui::AsIdSalt) -> Response {
    ui.interact(rect, ui.scope_id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand)
}

/// Marks where the row being dragged would go, and moves the list near its ends.
///
/// * `all` - Place of all the rows.
/// * `height` - Height of a row.
/// * `from` - Row being dragged.
///
/// Returns the new place of the row when it's dropped.
pub fn drag_row(ui: &Ui, all: Rect, height: f32, count: usize, from: usize) -> Option<usize> {
    let pointer = ui.input(|input| input.pointer.latest_pos())?;
    let gap = ((pointer.y - all.top()) / height).round().clamp(0.0, count as f32);
    let y = all.top() + gap * height;
    ui.painter().hline(all.x_range(), y, Stroke::new(2.0, PRIMARY));
    ui.set_cursor_icon(CursorIcon::Grabbing);
    // Near the ends the list moves on its own.
    let clip = ui.clip_rect();
    for (distance, speed) in [(pointer.y - clip.top(), 8.0), (clip.bottom() - pointer.y, -8.0)] {
        if distance < 40.0 {
            ui.scroll_with_delta(vec2(0.0, speed));
            ui.request_repaint();
        }
    }
    let to = gap as usize;
    let is_dropped = ui.input(|input| input.pointer.any_released());
    is_dropped.then(|| if to > from { to - 1 } else { to })
}

/// Shows a text next to the pointer when it stays over something.
pub fn tooltip(response: Response, label: &str) -> Response {
    response.on_hover_ui(|ui| {
        let galley = text(label).size(MD).wrap(320.0, 8).layout(ui);
        let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
        ui.painter().galley(rect.min, galley, FOREGROUND);
    })
}

/// Round button with an icon.
pub struct IconButton<'a> {
    icon: Icon,
    label: &'a str,
    icon_size: f32,
    color: Color32,
    fill: Color32,
    hover: Color32,
    filled: bool,
    enabled: bool,
    disabled_opacity: f32,
}

/// Starts a round button without background; `label` is its tooltip.
pub fn icon_button(icon: Icon, label: &str) -> IconButton<'_> {
    IconButton {
        icon,
        label,
        icon_size: 24.0,
        color: FOREGROUND,
        fill: Color32::TRANSPARENT,
        hover: SELECTED,
        filled: false,
        enabled: true,
        disabled_opacity: 0.4,
    }
}

impl IconButton<'_> {
    /// Changes the size of the icon.
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = size;
        self
    }

    /// Changes the colour of the icon.
    pub fn color(mut self, color: Color32) -> Self {
        self.color = color;
        self
    }

    /// Changes the background, normal and under the pointer.
    pub fn fill(mut self, fill: Color32, hover: Color32) -> Self {
        self.fill = fill;
        self.hover = hover;
        self
    }

    /// Fills the shapes of the icon.
    pub fn filled(mut self, filled: bool) -> Self {
        self.filled = filled;
        self
    }

    /// Turns the button off.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Changes the opacity it has when it's off.
    pub fn disabled_opacity(mut self, opacity: f32) -> Self {
        self.disabled_opacity = opacity;
        self
    }

    /// Draws the button and tells whether it was clicked.
    pub fn show(self, ui: &Ui, images: &mut Images, rect: Rect) -> bool {
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let id = ui.scope_id().with((self.label, rect.min.x as i32, rect.min.y as i32));
        let mut response = ui.interact(rect, id, sense);
        if self.enabled {
            response = response.on_hover_cursor(CursorIcon::PointingHand);
        }
        let is_hot = self.enabled && response.hovered();
        let opacity = if self.enabled { 1.0 } else { self.disabled_opacity };
        let fill = if is_hot { self.hover } else { self.fill };
        let radius = rect.height() / 2.0;
        ui.painter().rect_filled(rect, radius, alpha(fill, opacity));
        let place = Rect::from_center_size(rect.center(), Vec2::splat(self.icon_size));
        images.icon(ui, place, self.icon, alpha(self.color, opacity), self.filled);
        focus_ring(ui, &response, rect, radius);
        if self.label.is_empty() {
            response.clicked()
        } else {
            tooltip(response, self.label).clicked()
        }
    }
}

/// Marks what has the keyboard focus.
pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() {
        let stroke = Stroke::new(2.0, PRIMARY);
        ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    }
}

/// Looks of a button with text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The main action.
    Filled,
    Default,
    /// Without background.
    Subtle,
    /// Something that can't be undone.
    Danger,
}

/// Button with text.
pub struct Button<'a> {
    label: &'a str,
    look: Look,
    icon: Option<Icon>,
    height: f32,
    font: f32,
    enabled: bool,
    busy: bool,
}

/// Starts a button of medium size.
pub fn button(label: &str, look: Look) -> Button<'_> {
    Button {
        label,
        look,
        icon: None,
        height: 36.0,
        font: LG,
        enabled: true,
        busy: false,
    }
}

impl Button<'_> {
    /// Puts an icon before the text.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Changes the height and the size of the text.
    pub fn size(mut self, height: f32, font: f32) -> Self {
        self.height = height;
        self.font = font;
        self
    }

    /// Turns the button off.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Shows that its action hasn't ended yet.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Colours of the background and the text.
    fn colors(&self, is_hot: bool) -> (Color32, Color32) {
        match self.look {
            Look::Filled if is_hot => (brightness(PRIMARY, 0.9), Color32::BLACK),
            Look::Filled => (PRIMARY, Color32::BLACK),
            Look::Default if is_hot => (SEGMENT, FOREGROUND),
            Look::Default => (SURFACE, FOREGROUND),
            Look::Subtle if is_hot => (SURFACE, FOREGROUND),
            Look::Subtle => (Color32::TRANSPARENT, FOREGROUND),
            Look::Danger if is_hot => (brightness(ERROR, 0.9), Color32::BLACK),
            Look::Danger => (ERROR, Color32::BLACK),
        }
    }

    /// Radius of its corners.
    fn radius(&self) -> f32 {
        if matches!(self.look, Look::Filled | Look::Danger) { 4.0 } else { 10.0 }
    }

    /// Text and total width.
    fn measure(&self, ui: &Ui) -> (Text, f32) {
        let label = text(self.label).size(self.font).weight(550.0);
        let width = label.clone().layout(ui).size().x;
        let icon = if self.icon.is_some() { self.font + 8.0 } else { 0.0 };
        (label, width + icon + self.height)
    }

    /// Width that it will take.
    pub fn width(&self, ui: &Ui) -> f32 {
        self.measure(ui).1
    }

    /// Draws the button filling a place and tells whether it was clicked.
    pub fn show(self, ui: &Ui, images: &mut Images, rect: Rect) -> bool {
        let is_on = self.enabled && !self.busy;
        let sense = if is_on { Sense::click() } else { Sense::hover() };
        let id = ui.scope_id().with((self.label, rect.min.x as i32, rect.min.y as i32));
        let mut response = ui.interact(rect, id, sense);
        if is_on {
            response = response.on_hover_cursor(CursorIcon::PointingHand);
        }
        let (fill, color) = self.colors(is_on && response.hovered());
        let opacity = if self.enabled { 1.0 } else { 0.5 };
        ui.painter().rect_filled(rect, self.radius(), alpha(fill, opacity));
        // Dark text over a dimmed colour is only legible if it isn't dimmed too.
        let opacity = if self.look == Look::Filled { 1.0 } else { opacity };
        if self.busy {
            spinner(ui, rect.center(), self.font * 1.2, color);
            return false;
        }
        let (label, width) = self.measure(ui);
        let mut x = rect.center().x - (width - self.height) / 2.0;
        if let Some(icon) = self.icon {
            let place = Align2::LEFT_CENTER
                .anchor_size(pos2(x, rect.center().y), Vec2::splat(self.font));
            images.icon(ui, place, icon, alpha(color, opacity), false);
            x += self.font + 8.0;
        }
        label
            .color(alpha(color, opacity))
            .paint(ui, pos2(x, rect.center().y), Align2::LEFT_CENTER);
        focus_ring(ui, &response, rect, self.radius());
        response.clicked()
    }

    /// Draws the button with its natural width, with its right side at a point.
    ///
    /// Returns whether it was clicked and its left side.
    pub fn show_right(self, ui: &Ui, images: &mut Images, right: Pos2) -> (bool, f32) {
        let size = vec2(self.width(ui), self.height);
        let rect = Align2::RIGHT_CENTER.anchor_size(right, size);
        (self.show(ui, images, rect), rect.left())
    }
}

/// Circle that turns while something loads.
pub fn spinner(ui: &Ui, center: Pos2, size: f32, color: Color32) {
    let time = ui.input(|input| input.time);
    let start = (time * 1.4).fract() as f32 * std::f32::consts::TAU;
    let radius = size / 2.0 - 1.5;
    let points: Vec<Pos2> = (0..=24)
        .map(|step| {
            let angle = start + step as f32 / 24.0 * std::f32::consts::PI * 1.4;
            center + radius * Vec2::angled(angle)
        })
        .collect();
    ui.painter().line(points, Stroke::new((size / 12.0).max(2.0), color));
    ui.ctx().request_repaint();
}

/// Draws the spinner of a list, as high as itself.
pub fn block_spinner(ui: &mut Ui) {
    let size = vec2(ui.available_width(), 64.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    spinner(ui, rect.center(), 28.0, PRIMARY);
}

/// Draws the five stars; returns the ones clicked, 0 if they were the current ones.
///
/// * `corner` - Left side, at half height.
/// * `editable` - Whether they can be changed.
pub fn stars(
    ui: &Ui,
    images: &mut Images,
    corner: Pos2,
    size: f32,
    value: u8,
    editable: bool,
    id: impl egui::AsIdSalt,
) -> Option<u8> {
    let rect = Align2::LEFT_CENTER.anchor_size(corner, vec2(size * 5.0, size));
    let mut shown = value;
    let mut clicked = None;
    if editable {
        let response = clickable(ui, rect, id);
        if let Some(pointer) = response.hover_pos() {
            let star = ((pointer.x - rect.left()) / size) as u8 + 1;
            shown = star.min(5);
            if response.clicked() {
                clicked = Some(if shown == value { 0 } else { shown });
            }
        }
    }
    for star in 0..5_u8 {
        let place = Rect::from_min_size(
            rect.min + vec2(size * f32::from(star), 0.0),
            Vec2::splat(size),
        )
        .shrink(size * 0.02);
        if star < shown {
            images.icon(ui, place, Icon::Star, STAR, true);
        } else {
            images.icon(ui, place, Icon::ThinStar, FOREGROUND, false);
        }
    }
    clicked
}

/// On/off switch; returns true if it was clicked.
pub fn switch(ui: &Ui, rect: Rect, on: bool, id: impl egui::AsIdSalt) -> bool {
    let response = clickable(ui, rect, id);
    let amount = ui.ctx().animate_bool(response.id.with("on"), on);
    let radius = rect.height() / 2.0;
    ui.painter().rect_filled(rect, radius, mix(SURFACE, PRIMARY, amount));
    let stroke = Stroke::new(1.0, mix(SEGMENT, PRIMARY, amount));
    ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    let x = egui::lerp(rect.left() + radius..=rect.right() - radius, amount);
    let color = mix(FOREGROUND, Color32::BLACK, amount);
    ui.painter().circle_filled(pos2(x, rect.center().y), radius - 4.0, color);
    focus_ring(ui, &response, rect, radius);
    response.clicked()
}

/// Width of each option of a `segmented`.
fn segments(ui: &Ui, options: &[&str]) -> Vec<f32> {
    let label = |label: &&str| text(*label).size(MD).weight(SEMIBOLD).layout(ui).size().x + 28.0;
    options.iter().map(label).collect()
}

/// Width of a `segmented` with some options.
pub fn segmented_width(ui: &Ui, options: &[&str]) -> f32 {
    segments(ui, options).iter().sum::<f32>() + 8.0
}

/// Row of options of which one is chosen; returns the one clicked.
///
/// * `right` - Right side, at half height.
pub fn segmented(ui: &Ui, right: Pos2, options: &[&str], selected: usize) -> Option<usize> {
    const HEIGHT: f32 = 26.0;
    let widths = segments(ui, options);
    let size = vec2(widths.iter().sum::<f32>() + 8.0, HEIGHT + 8.0);
    let rect = Align2::RIGHT_CENTER.anchor_size(right, size);
    ui.painter().rect_filled(rect, 12.0, SURFACE);

    let starts: Vec<f32> = widths
        .iter()
        .scan(rect.left() + 4.0, |x, width| {
            let start = *x;
            *x += width;
            Some(start)
        })
        .collect();
    let id = ui.scope_id().with(("segmented", options[0], options.len()));
    let x = ui.ctx().animate_value_with_time(id.with("x"), starts[selected] - rect.left(), 0.2);
    let width = ui.ctx().animate_value_with_time(id.with("width"), widths[selected], 0.2);
    let thumb = Rect::from_min_size(
        pos2(rect.left() + x, rect.top() + 4.0),
        vec2(width, HEIGHT),
    );
    ui.painter().rect_filled(thumb, 6.0, SEGMENT);

    let mut clicked = None;
    for (index, label) in options.iter().enumerate() {
        let place = Rect::from_min_size(
            pos2(starts[index], rect.top() + 4.0),
            vec2(widths[index], HEIGHT),
        );
        let response = clickable(ui, place, (id, index));
        if index > 0 && index != selected && index != selected + 1 {
            let stroke = Stroke::new(1.0, Color32::from_gray(66));
            ui.painter().vline(place.left(), place.y_range(), stroke);
        }
        let color = if index == selected {
            WHITE
        } else if response.hovered() {
            FOREGROUND
        } else {
            MUTED
        };
        text(*label).size(MD).weight(SEMIBOLD).color(color).paint(
            ui,
            place.center(),
            Align2::CENTER_CENTER,
        );
            if response.clicked() {
                clicked = Some(index);
            }
        }
        clicked
    }

/// Field to write in.
pub struct Input<'a> {
    value: &'a mut String,
    placeholder: &'a str,
    id: Id,
    password: bool,
    focus: bool,
    font: f32,
    /// Space at the left and right for icons.
    margins: (f32, f32),
    round: bool,
    centered: bool,
}

/// Starts a field; `id` tells it apart from the others.
pub fn input(value: &mut String, id: impl egui::AsIdSalt) -> Input<'_> {
    Input {
        value,
        placeholder: "",
        id: Id::unique(id),
        password: false,
        focus: false,
        font: LG,
        margins: (12.0, 12.0),
        round: false,
        centered: false,
    }
}

impl<'a> Input<'a> {
    /// Text shown while it's empty.
    pub fn placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = placeholder;
        self
    }

    /// Hides what is written.
    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    /// Gives it the keyboard the first time it's shown.
    pub fn focus(mut self) -> Self {
        self.focus = true;
        self
    }

    /// Changes the size of the text.
    pub fn font(mut self, font: f32) -> Self {
        self.font = font;
        self
    }

    /// Leaves space at both sides.
    pub fn margins(mut self, left: f32, right: f32) -> Self {
        self.margins = (left, right);
        self
    }

    /// Uses round sides and no background.
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    /// Centres the text.
    pub fn centered(mut self) -> Self {
        self.centered = true;
        self
    }

    /// Draws the field; the response tells whether it changed.
    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let has_focus = ui.memory(|memory| memory.has_focus(self.id));
        let radius = if self.round { rect.height() / 2.0 } else { 4.0 };
        if !self.round {
            ui.painter().rect_filled(rect, radius, SURFACE);
        }
        let stroke = match (has_focus, self.round) {
            (true, true) => Stroke::new(2.0, PRIMARY),
            (true, false) => Stroke::new(1.0, OUTLINE),
            (false, true) => Stroke::new(1.0, OUTLINE),
            (false, false) => Stroke::NONE,
        };
        ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);

        // The whole field takes the keyboard, not only the line of text.
        // It must not stop the Tab key, so it can't be focused.
        let around = ui.interact(rect, self.id.with("around"), Sense::CLICK);
        let is_clicked = around.on_hover_cursor(CursorIcon::Text).clicked();
        let inner = Rect::from_x_y_ranges(
            rect.left() + self.margins.0..=rect.right() - self.margins.1,
            rect.y_range(),
        );
        let (font, color) = (self.font, FOREGROUND);
        let password = self.password;
        let mut layouter = move |ui: &Ui, content: &dyn egui::TextBuffer, _width: f32| {
            let content = content.as_str();
            let shown = if password { "•".repeat(content.chars().count()) } else { content.into() };
            text(shown).size(font).weight(NORMAL).color(color).line_height(1.2).layout(ui)
        };
        if self.value.is_empty() {
            let (x, anchor) = if self.centered {
                (inner.center().x, Align2::CENTER_CENTER)
            } else {
                (inner.left(), Align2::LEFT_CENTER)
            };
            text(self.placeholder)
                .size(font)
                .weight(NORMAL)
                .color(MUTED)
                .elide(inner.width())
                .paint(ui, pos2(x, inner.center().y), anchor);
        }
        let align = if self.centered { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER };
        let edit = egui::TextEdit::singleline(self.value)
            .id(self.id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(FontId::proportional(font))
            .align(align)
            .desired_width(inner.width())
            .layouter(&mut layouter);
        let line = Rect::from_center_size(
            inner.center(),
            vec2(inner.width(), LINE_HEIGHT.max(font * 1.2)),
        );
        // The parent has already taken the space of the whole field.
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(line).id_salt(self.id));
        let response = inside.put(line, edit);
        // The line gives up the keyboard when the click is out of it, so this goes after it.
        if is_clicked {
            response.request_focus();
        }
        let seen = self.id.with("seen");
        let pass = ui.ctx().cumulative_pass_nr();
        let last: Option<u64> = ui.data(|data| data.get_temp(seen));
        ui.data_mut(|data| data.insert_temp(seen, pass));
        if self.focus && last.is_none_or(|last| last + 3 < pass) {
            response.request_focus();
        }
        response
    }
}

/// Text field with a title above.
pub fn labeled_input(ui: &mut Ui, label: &str, field: Input, font: f32) -> Response {
    let height = 50.0;
    let size = vec2(ui.available_width(), height + LINE_HEIGHT + 4.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    text(label).size(font).weight(SEMIBOLD).paint(ui, rect.min, Align2::LEFT_TOP);
    let place = Rect::from_min_max(pos2(rect.left(), rect.bottom() - height), rect.max);
    field.font(XL).show(ui, place)
}

/// Draws a text of several lines, taking the space it needs.
pub fn paragraph(ui: &mut Ui, content: Text) {
    let galley = content.layout(ui);
    let size = vec2(ui.available_width(), galley.size().y);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().galley(rect.min, galley, FOREGROUND);
}

/// Fills a place with the hover colour when the pointer is on it.
pub fn hover_fill(ui: &Ui, rect: Rect, radius: impl Into<CornerRadius>, is_hot: bool, color: Color32) {
    if is_hot {
        ui.painter().rect_filled(rect, radius, color);
    }
}

/// Tells whether a key was pressed, unless somebody is writing.
pub fn shortcut(ctx: &egui::Context, key: Key) -> bool {
    !ctx.egui_wants_keyboard_input() && ctx.input(|input| input.key_pressed(key))
}

/// Writes a length as "3:07" or "1:02:03".
pub fn duration(millis: u64) -> String {
    let seconds = millis / 1000;
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{rest:02}")
    } else {
        format!("{minutes}:{rest:02}")
    }
}

/// Writes a long length as "1 h 12 min".
pub fn length(millis: u64) -> String {
    let minutes = (millis + 30_000) / 60_000;
    match minutes / 60 {
        0 => format!("{minutes} min"),
        hours => format!("{hours} h {} min", minutes % 60),
    }
}

/// Writes a number of things with the right word.
pub fn count(number: usize, one: &str, many: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { many })
}

/// Writes the size of a file: "35 MB", "1,2 GB".
pub fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    if megabytes >= 1000.0 {
        format!("{:.1} GB", megabytes / 1000.0).replace('.', ",")
    } else if megabytes >= 10.0 {
        format!("{megabytes:.0} MB")
    } else {
        format!("{megabytes:.1} MB").replace('.', ",")
    }
}

/// Joins the texts that aren't empty with " · ".
pub fn joined(parts: &[&str]) -> String {
    let parts: Vec<&str> = parts.iter().copied().filter(|part| !part.is_empty()).collect();
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_lengths() {
        assert_eq!(duration(187_900), "3:07");
        assert_eq!(duration(3_723_000), "1:02:03");
        assert_eq!(length(4_320_000), "1 h 12 min");
        assert_eq!(length(150_000), "3 min");
    }

    #[test]
    fn joins_only_what_there_is() {
        assert_eq!(joined(&["2001", "", "Mecano"]), "2001 · Mecano");
        assert_eq!(count(1, "canción", "canciones"), "1 canción");
    }

    /// Clicks on a point of a field and tells whether it takes the keyboard.
    fn takes_keyboard(field: Rect, point: Pos2) -> bool {
        let ctx = egui::Context::default();
        apply(&ctx);
        let button = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut value = String::new();
        let frames = [vec![], vec![egui::Event::PointerMoved(point)], vec![button(true)]];
        for events in frames.into_iter().chain([vec![button(false)], vec![], vec![]]) {
            let raw = egui::RawInput { events, ..Default::default() };
            let mut output = ctx.run_ui(raw, |ui| _ = input(&mut value, "field").show(ui, field));
            // Nobody draws here, and the library complains if the textures are ignored.
            output.textures_delta.clear();
        }
        ctx.memory(|memory| memory.has_focus(Id::unique("field")))
    }

    #[test]
    fn the_whole_field_takes_the_keyboard() {
        let field = Rect::from_min_size(pos2(20.0, 20.0), vec2(400.0, 50.0));
        assert!(takes_keyboard(field, field.center()));
        assert!(takes_keyboard(field, field.center_top() + vec2(0.0, 5.0)));
        assert!(takes_keyboard(field, field.center_bottom() - vec2(0.0, 5.0)));
        assert!(takes_keyboard(field, field.left_center() + vec2(4.0, 0.0)));
        assert!(!takes_keyboard(field, field.center_bottom() + vec2(0.0, 20.0)));
    }
}
