//! Settings: a few that anybody understands, and the advanced ones apart.

use crate::api::client::normalize_url;
use crate::ui::app::{App, UpdateStatus};
use crate::ui::cards::{GAP, block};
use crate::ui::dialogs::Dialog;
use crate::ui::icons::Icon;
use crate::ui::kit::{Look, button, input, paragraph, segmented, segmented_width, switch, text};
use crate::ui::menus::DJ_ABOUT;
use crate::ui::select::select;
use crate::ui::theme::*;
use crate::ui::visualizer::STYLES;
use crate::updater;
use eframe::egui::{Align2, Pos2, Rect, Stroke, Ui, vec2};

/// Sizes of the text.
const ZOOMS: [(f32, &str); 3] = [(1.0, "Normal"), (1.15, "Grande"), (1.3, "Muy grande")];

/// Height of an option.
const OPTION: f32 = 80.0;

/// Width that the name of an option needs; its choices are shown in a list if they leave less.
const LABEL: f32 = 230.0;

/// Draws the background of a group of options and gives the place of each one.
pub(super) fn group(ui: &mut Ui, count: usize) -> Vec<Rect> {
    let all = block(ui, OPTION * count as f32 + (count - 1) as f32);
    let all = all.with_max_x(all.right().min(all.left() + 832.0));
    ui.painter().rect_filled(all, 20.0, CARD_FILL);
    let place = |index: usize| {
        let corner = all.min + vec2(0.0, (OPTION + 1.0) * index as f32);
        Rect::from_min_size(corner, vec2(all.width(), OPTION))
    };
    for index in 1..count {
        let y = place(index).top() - 0.5;
        ui.painter().hline(all.x_range(), y, Stroke::new(1.0, BORDER));
    }
    ui.add_space(GAP);
    (0..count).map(place).collect()
}

/// Draws the name of an option. Returns the point where its control ends.
///
/// * `control` - Width of the control.
pub(super) fn option(ui: &Ui, rect: Rect, label: &str, description: &str, control: f32) -> Pos2 {
    let inner = rect.shrink2(vec2(24.0, 0.0));
    let width = inner.width() - control - 16.0;
    let title = text(label).weight(SEMIBOLD).elide(width).layout(ui);
    let lines = text(description).size(MD).weight(NORMAL).color(MUTED).wrap(width, 2).layout(ui);
    let below = if description.is_empty() { 0.0 } else { lines.size().y };
    let top = inner.center().y - (title.size().y + below) / 2.0;
    let start = Pos2::new(inner.left(), top);
    let below = start + vec2(0.0, title.size().y);
    ui.painter().galley(start, title, FOREGROUND);
    ui.painter().galley(below, lines, FOREGROUND);
    inner.right_center()
}

/// Draws a switch that ends at a point. Returns true if it was clicked.
fn switch_at(ui: &Ui, right: Pos2, on: bool, id: &str) -> bool {
    switch(ui, Align2::RIGHT_CENTER.anchor_size(right, vec2(56.0, 30.0)), on, id)
}

impl App {
    /// Draws an option with some choices, side by side or in a list when there's little room.
    ///
    /// Returns the one that was clicked.
    fn choice(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        label: &str,
        description: &str,
        choices: &[&str],
        current: usize,
    ) -> Option<usize> {
        let width = segmented_width(ui, choices);
        if row.width() - width >= LABEL {
            let right = option(ui, row, label, description, width);
            return segmented(ui, right, choices, current);
        }
        let right = option(ui, row, label, description, 160.0);
        let place = Align2::RIGHT_CENTER.anchor_size(right, vec2(160.0, 42.0));
        let list: Vec<(String, String)> =
            choices.iter().map(|name| ((*name).to_owned(), (*name).to_owned())).collect();
        let chosen = select(ui, &mut self.images, place, label, &list, choices[current])?;
        choices.iter().position(|name| *name == chosen)
    }

    /// Draws the page.
    pub(super) fn settings_page(&mut self, ui: &mut Ui) {
        self.page_title(ui, "Ajustes", None, 0.0);

        self.section(ui, "Apariencia");
        let style = STYLES.iter().position(|(style, ..)| Some(*style) == self.settings.visualizer);
        let rows = group(ui, if style.is_some() { 3 } else { 2 });
        let current = ZOOMS.iter().position(|(zoom, _)| *zoom == self.settings.zoom).unwrap_or(0);
        let labels = ZOOMS.map(|(_, label)| label);
        if let Some(index) = self.choice(ui, rows[0], "Tamaño del texto", "", &labels, current) {
            self.settings.zoom = ZOOMS[index].0;
            ui.ctx().set_zoom_factor(self.settings.zoom);
        }
        let description = "Se mueve con la música";
        let mut labels = STYLES.map(|(_, label, _)| label).to_vec();
        labels.push("Apagado");
        let current = style.unwrap_or(STYLES.len());
        if let Some(index) = self.choice(ui, rows[1], "Vúmetro", description, &labels, current) {
            self.settings.visualizer = STYLES.get(index).map(|(style, ..)| *style);
        }
        if let Some(style) = style {
            let labels = STYLES[style].2;
            let current = self.settings.visualizer_colors[style] % labels.len();
            let label = "Color del vúmetro";
            if let Some(index) = self.choice(ui, rows[2], label, "", labels, current) {
                self.settings.visualizer_colors[style] = index;
            }
        }

        self.section(ui, "Reproducción");
        // A Mac doesn't attend the icon next to the clock without a window.
        let can_stay = !cfg!(target_os = "macos");
        let rows = group(ui, 1 + usize::from(can_stay));
        let right = option(ui, rows[0], "DJ automático", DJ_ABOUT, 56.0);
        if switch_at(ui, right, self.settings.dj, "dj") {
            self.set_dj(!self.settings.dj);
        }
        if can_stay {
            let label = "Seguir sonando al cerrar la ventana";
            let description = "La música sigue y el icono queda junto al reloj";
            let right = option(ui, rows[1], label, description, 56.0);
            if switch_at(ui, right, self.settings.keep_playing, "keep-playing") {
                self.settings.keep_playing = !self.settings.keep_playing;
            }
        }

        self.section(ui, "Cuenta");
        let rows = group(ui, 1);
        let name = self.client.as_ref().map(|client| client.session().username);
        let right = option(ui, rows[0], &name.unwrap_or_default(), "", 156.0);
        let sign_out = button("Cerrar sesión", Look::Default).icon(Icon::SignOut).size(42.0, MD);
        if sign_out.show_right(ui, &mut self.images, right).0 {
            self.sign_out();
            return;
        }

        self.section(ui, "Almacenamiento");
        self.storage_options(ui);

        self.section(ui, "Actualizaciones");
        self.update_option(ui);

        if self.fold(ui, "Avanzado") {
            ui.add_space(GAP);
            let warning = "Cambia estos ajustes solo si sabes lo que haces: un servidor mal \
                           configurado puede dejar sin música.";
            let width = ui.available_width().min(832.0);
            paragraph(ui, text(warning).size(MD).weight(NORMAL).color(WARNING).wrap(width, 4));
            ui.add_space(GAP);
            self.advanced_options(ui);
        } else {
            ui.add_space(GAP);
        }
    }

    /// Draws the version and the button to look for updates.
    fn update_option(&mut self, ui: &mut Ui) {
        let rows = group(ui, 1);
        let available = self.updates.available.as_ref();
        let description = match available {
            Some(update) => format!("Hay una versión nueva: {}", update.version),
            None if updater::is_supported() => String::new(),
            None => "En este sistema se actualiza a mano, desde GitHub".to_owned(),
        };
        let has_update = available.is_some();
        let label = format!("Versión {}", updater::VERSION);
        let right = option(ui, rows[0], &label, &description, 200.0);
        if has_update {
            let install = button("Actualizar", Look::Filled).size(42.0, MD);
            if install.show_right(ui, &mut self.images, right).0 {
                self.dialog = Some(Dialog::Update);
            }
        } else {
            let check = button("Buscar actualizaciones", Look::Default).size(42.0, MD);
            let check = check.enabled(updater::is_supported());
            let check = check.busy(self.updates.status == UpdateStatus::Checking);
            if check.show_right(ui, &mut self.images, right).0 {
                self.check_updates(true);
            }
        }
    }

    /// Draws the server, the output of sound and the cache.
    fn advanced_options(&mut self, ui: &mut Ui) {
        let rows = group(ui, 3);
        let current = self.client.as_ref().map(|client| client.session().url).unwrap_or_default();

        let right = option(ui, rows[0], "Servidor", "", 424.0);
        // The text of the search box isn't used in this page, so it keeps the address.
        if self.visit().params.text.is_empty() && self.visit().params.typed_at == 0.0 {
            self.params().text = current.clone();
            self.params().typed_at = 1.0;
        }
        let mut url = std::mem::take(&mut self.params().text);
        let new_url = normalize_url(&url);
        let is_new = !url.trim().is_empty() && new_url != current;
        let save = button("Guardar", Look::Default).size(42.0, MD).enabled(is_new);
        let (is_saved, left) = save.show_right(ui, &mut self.images, right);
        let place = Align2::RIGHT_CENTER
            .anchor_size(Pos2::new(left - 8.0, right.y), vec2(320.0, 42.0));
        input(&mut url, "server").font(MD).show(ui, place);
        self.params().text = url;
        if is_saved {
            self.params().text.clone_from(&new_url);
            self.change_server(&new_url);
        }

        let right = option(ui, rows[1], "Salida de audio", "", 320.0);
        if self.devices.is_none() {
            self.devices = Some(Vec::new());
            self.load_devices();
        }
        let mut choices = vec![(String::new(), "La del sistema".to_owned())];
        choices.extend(self.devices.iter().flatten().cloned());
        let current = self.settings.audio_device.clone().unwrap_or_default();
        let place = Align2::RIGHT_CENTER.anchor_size(right, vec2(320.0, 42.0));
        if let Some(id) = select(ui, &mut self.images, place, "audio-output", &choices, &current) {
            self.set_device((!id.is_empty()).then_some(id));
        }

        let description = "Carátulas y listados guardados en este equipo";
        let right = option(ui, rows[2], "Caché", description, 130.0);
        let clear = button("Vaciar caché", Look::Default).size(42.0, MD);
        if clear.show_right(ui, &mut self.images, right).0 {
            self.clear_cache();
        }
    }
}
