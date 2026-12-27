//! Page with the charts of the family, and their row in the Home page.

use crate::config;
use crate::model::Song;
use crate::player::queue::Play;
use crate::rules::random::shuffled;
use crate::rules::tops::{COVERED, Chart, ChartKind, Game, Move, Place};
use crate::ui::app::{App, Params, Route};
use crate::ui::cards::{
    Cells, GAP, HeaderStyle, PLAIN, SONG_ROW, SONG_TILE, block, header_button_width,
};
use crate::ui::data::{Data, Key};
use crate::ui::icons::Icon;
use crate::ui::kit::{
    LINE_HEIGHT, Text, clickable, count, duration, focus_ring, icon_button, joined, length, text,
};
use crate::ui::menus::Target;
use crate::ui::theme::*;
use eframe::egui::{
    Align2, Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2,
};

/// Name of the page and of its row.
const TITLE_TEXT: &str = "Tops del Flanagan";

/// Height of the buttons over a chart.
const BUTTON: f32 = 52.0;

/// Width that the page needs to show the albums, and only the times in the chart.
const WIDE: f32 = 760.0;
const MEDIUM_WIDE: f32 = 600.0;

/// Colour of the new records.
const PREMIERE: Color32 = Color32::from_rgb(255, 158, 207);

/// Marks of the guessed songs: background, drawing and text over the background of the result.
const HIT: Color32 = Color32::from_rgb(31, 90, 53);
const ON_HIT: Color32 = Color32::from_rgb(165, 240, 184);
const RESULT: Color32 = Color32::from_rgb(29, 58, 40);
const ON_RESULT: Color32 = Color32::from_rgb(185, 232, 198);

/// The button that plays a chart.
const PLAY: HeaderStyle = HeaderStyle { main: true, ..PLAIN };

/// Songs of a chart from the last one to the first, as they are played.
fn countdown(chart: &Chart, places: &[Place]) -> Vec<Song> {
    // Only the week has covered songs.
    let period = (chart.kind == ChartKind::Week).then(|| chart.period());
    let song = |place: &Place| Song { chart: period.clone(), ..place.song.clone() };
    places.iter().rev().map(song).collect()
}

/// Text that tells how a song has moved.
fn movement(place: &Place) -> Text {
    let (label, color) = match place.movement() {
        Move::Up(steps) => (format!("▲ {steps}"), SUCCESS),
        Move::Down(steps) => (format!("▼ {steps}"), ERROR),
        Move::Same => ("=".to_owned(), MUTED),
        Move::New => ("NUEVA".to_owned(), PRIMARY),
        Move::Premiere => ("ESTRENO".to_owned(), PREMIERE),
        Move::Back => ("VUELVE".to_owned(), WARNING),
    };
    text(label).size(12.0).weight(BOLD).color(color)
}

impl App {
    /// Whether a song of the queue is still secret.
    pub(in crate::ui) fn is_covered(&self, song: &Song) -> bool {
        song.chart.as_ref().is_some_and(|period| self.game.covers(period, &song.id))
    }

    /// Draws a cover that can't be recognised, with a question mark.
    pub(in crate::ui) fn covered_picture(&self, ui: &Ui, rect: Rect, radius: f32, id: &str) {
        ui.painter().rect_filled(rect, radius, SEGMENT);
        self.images.blurred_card(ui, rect, radius, id, rect.width() / 7.0, 0.7);
        let mark = |color: Color32| {
            text("?").size(rect.width() * 0.4).weight(800.0).line_height(1.0).color(color)
        };
        let shade = rect.center() + vec2(0.0, 2.0);
        mark(alpha(Color32::BLACK, 0.4)).paint(ui, shade, Align2::CENTER_CENTER);
        mark(WHITE).paint(ui, rect.center(), Align2::CENTER_CENTER);
    }

    /// Draws two bars instead of the names of a covered song.
    ///
    /// * `start` - Left side, at half height.
    /// * `number` - Changes their widths.
    pub(in crate::ui) fn covered_lines(&self, ui: &Ui, start: Pos2, number: usize) {
        let widths = [170 + number * 37 % 90, 90 + number * 23 % 50];
        for (width, (y, opacity)) in widths.into_iter().zip([(-15.0, 1.0), (4.0, 0.6)]) {
            let bar = Rect::from_min_size(start + vec2(0.0, y), vec2(width as f32, 11.0));
            ui.painter().rect_filled(bar, 6.0, alpha(SEGMENT, opacity));
        }
    }

    // ---- Home ----

    /// Draws the row of charts, if there are any.
    pub(super) fn chart_row(&mut self, ui: &mut Ui, charts: &[Chart]) {
        if charts.is_empty() {
            return;
        }
        let link = Some((Route::Tops, Params::default()));
        let cells = Cells::tiles(SONG_TILE, false);
        self.row(ui, TITLE_TEXT, link, charts.len(), cells, |app, ui, rect, index| {
            app.chart_tile(ui, rect, &charts[index]);
        });
        ui.add_space(GAP);
    }

    /// Draws a chart of the row, with its number one unless it's a secret.
    fn chart_tile(&mut self, ui: &Ui, rect: Rect, chart: &Chart) {
        let title = chart.kind.title();
        let response = clickable(ui, rect, ("chart-tile", title));
        let fill = if response.hovered() { CARD_HOVER } else { CARD_FILL };
        ui.painter().rect_filled(rect, 12.0, fill);
        let cover = Rect::from_min_size(rect.min, vec2(rect.height(), rect.height()));
        let first = chart.first.clone().unwrap_or_default();
        let period = chart.period();
        // A new chart is covered until its page is opened.
        let is_secret = chart.kind == ChartKind::Week
            && (!self.game.is_of(&period) || self.game.covers(&period, &first.id));
        if is_secret {
            self.covered_picture(ui, cover, 12.0, &first.image_id);
        } else {
            let corners = CornerRadius { nw: 12, sw: 12, ne: 0, se: 0 };
            self.images.cover_with_corners(ui, cover, corners, &first.image_id, Icon::Song, 1.0);
        }
        focus_ring(ui, &response, rect, 12.0);
        let corner = pos2(cover.right() + 12.0, rect.center().y);
        let width = rect.right() - 12.0 - corner.x;
        text(title).weight(SEMIBOLD).elide(width).paint(ui, corner, Align2::LEFT_BOTTOM);
        let small = |content: &str| text(content).size(SM);
        if is_secret {
            let invite = format!("Adivina las {} primeras", COVERED.min(chart.count));
            let invite = small(&invite).weight(SEMIBOLD).color(PRIMARY);
            invite.elide(width).paint(ui, corner, Align2::LEFT_TOP);
        } else if !first.name.is_empty() {
            let one = small("1").weight(BOLD).color(PRIMARY);
            let left = one.paint(ui, corner, Align2::LEFT_TOP).right() + 6.0;
            let name = small(&first.name).weight(NORMAL).color(MUTED);
            name.elide(corner.x + width - left).paint(ui, pos2(left, corner.y), Align2::LEFT_TOP);
        }
        if response.clicked() {
            let params = Params { chart: chart.kind.clone(), ..Params::default() };
            self.open_with(Route::Tops, params);
        }
    }

    // ---- Page ----

    /// Draws the page of the charts.
    pub(super) fn tops_page(&mut self, ui: &mut Ui) {
        self.page_title(ui, TITLE_TEXT, None, 0.0);
        let Some(data) = self.page_data(ui, &Key::Charts) else {
            return;
        };
        let Data::Charts(charts) = &*data else {
            return;
        };
        let chosen = self.visit().params.chart.clone();
        let Some(chosen) = charts.iter().find(|chart| chart.kind == chosen).or(charts.first())
        else {
            self.note(ui, "Todavía no hay ningún top.");
            return;
        };
        let mut options: Vec<Option<&Chart>> = Vec::new();
        let mut chips: Vec<(Option<Icon>, &str, bool)> = Vec::new();
        for chart in charts {
            let label = match &chart.kind {
                ChartKind::Week => "Semana",
                ChartKind::Month => "Mes",
                ChartKind::Genre(name) => {
                    let is_first = !matches!(
                        options.last(),
                        None | Some(Some(Chart { kind: ChartKind::Genre(_), .. }))
                    );
                    if is_first {
                        options.push(None);
                        chips.push((None, "", false));
                    }
                    name
                }
            };
            options.push(Some(chart));
            chips.push((None, label, chart.kind == chosen.kind));
        }
        if let Some(chart) = self.chips(ui, &chips).and_then(|index| options[index]) {
            self.params().chart = chart.kind.clone();
        }

        let Some(data) = self.page_data(ui, &Key::Chart(chosen.kind.clone())) else {
            return;
        };
        let Data::Chart(chart, places) = &*data else {
            return;
        };
        if chart.kind == ChartKind::Week && !self.game.is_of(&chart.period()) {
            self.game = Game::new(chart.period(), places);
            config::save_game(&self.game);
        }
        self.chart_header(ui, chart, places);
        let mut rest = places.as_slice();
        if let Some((podium, others)) = places.split_first_chunk::<3>() {
            self.podium(ui, chart, places, podium);
            rest = others;
        }
        for place in rest {
            let row = block(ui, SONG_ROW);
            if ui.is_rect_visible(row) {
                self.chart_song(ui, row, chart, places, place);
            }
        }
    }

    /// Plays a chart from a song to the first one.
    pub(in crate::ui) fn play_chart(&mut self, chart: &Chart, places: &[Place], start: Option<&str>) {
        // The order is the point of it.
        if self.now.shuffle {
            self.player.toggle_shuffle();
        }
        self.play_songs(countdown(chart, places), start, Play::Now);
    }

    /// Draws a round button with a text.
    ///
    /// * `anchor` - Which of its points goes in `position`.
    /// * `main` - Fills it, because it's the main action.
    ///
    /// Returns whether it was clicked and its place.
    pub(in crate::ui) fn round_button(
        &mut self,
        ui: &Ui,
        (position, anchor): (Pos2, Align2),
        height: f32,
        icon: Option<Icon>,
        label: &str,
        main: bool,
    ) -> (bool, Rect) {
        let color = if main { ON_PRIMARY } else { PRIMARY };
        let name = text(label).weight(SEMIBOLD).color(color);
        let icon_width = if icon.is_some() { 26.0 } else { 0.0 };
        let width = name.clone().layout(ui).size().x + icon_width + 44.0;
        let rect = anchor.anchor_size(position, vec2(width, height));
        let response = clickable(ui, rect, ("round", label));
        let radius = height / 2.0;
        if main {
            let factor = if response.hovered() { 1.1 } else { 1.0 };
            ui.painter().rect_filled(rect, radius, brightness(PRIMARY, factor));
        } else {
            if response.hovered() {
                ui.painter().rect_filled(rect, radius, alpha(PRIMARY, 0.12));
            }
            let stroke = Stroke::new(1.0, OUTLINE);
            ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);
        }
        let mut left = rect.left() + 22.0;
        if let Some(icon) = icon {
            let place = Rect::from_center_size(pos2(left + 9.0, rect.center().y), vec2(18.0, 18.0));
            self.images.icon(ui, place, icon, color, main);
            left += icon_width;
        }
        name.paint(ui, pos2(left, rect.center().y), Align2::LEFT_CENTER);
        focus_ring(ui, &response, rect, radius);
        (response.clicked(), rect)
    }

    /// Draws the buttons, the dates and the result of the game.
    fn chart_header(&mut self, ui: &mut Ui, chart: &Chart, places: &[Place]) {
        let is_week = chart.kind == ChartKind::Week;
        let left = if is_week { self.game.left() } else { 0 };
        let result = (is_week && left == 0 && self.game.answered > 0)
            .then(|| format!("Has acertado {} de {}", self.game.hits(), self.game.answered));
        let is_wide = ui.available_width() >= WIDE;
        let songs = count(places.len(), "canción", "canciones");
        let total = length(places.iter().map(|place| place.song.duration).sum());
        let about = if left > 0 {
            let all = COVERED.min(places.len());
            format!("Las {all} primeras están tapadas · {} de {all} descubiertas", all - left)
        } else if matches!(chart.kind, ChartKind::Genre(_)) {
            joined(&["Top del mes", &chart.next()])
        } else {
            let result = result.as_deref().filter(|_| !is_wide).unwrap_or_default();
            joined(&[result, &songs, &total, &chart.next()])
        };

        // Without room, the texts go over the buttons.
        let above = if is_wide { None } else { Some(block(ui, 56.0).with_max_y(ui.cursor().top() - 6.0)) };
        let row = block(ui, BUTTON);
        let label = format!("Del {} al 1", places.len());
        let width = header_button_width(ui, &label, PLAY);
        let play = Rect::from_min_size(row.min, vec2(width, BUTTON));
        let response = self.header_button(ui, play, Icon::Play, &label, PLAY);
        if response.is_some_and(|response| response.clicked()) {
            self.play_chart(chart, places, None);
        }
        let next = |rect: Rect| (rect.right_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER);
        let last = if left > 0 {
            let (guesses, guess) = self.round_button(ui, next(play), BUTTON, None, "Adivinar", false);
            let icon = Some(Icon::Eye);
            let (shows, show) = self.round_button(ui, next(guess), BUTTON, icon, "Mostrar todo", false);
            if guesses {
                self.open_guess(chart, places, None);
            } else if shows {
                self.game.uncover_all();
                config::save_game(&self.game);
            }
            show
        } else {
            let place = Align2::LEFT_CENTER.anchor_size(next(play).0, vec2(48.0, 48.0));
            let style = HeaderStyle { only_icon: true, ..PLAIN };
            let response = self.header_button(ui, place, Icon::Shuffle, "Aleatorio", style);
            if response.is_some_and(|response| response.clicked()) {
                self.play_songs(shuffled(countdown(chart, places)), None, Play::Now);
            }
            place
        };
        let mut texts = row.with_min_x(last.right() + 20.0);
        if let Some(result) = result.filter(|_| is_wide) {
            let label = text(result).size(MD).weight(SEMIBOLD).color(ON_RESULT);
            let size = vec2(label.clone().layout(ui).size().x + 54.0, 36.0);
            let pill = Align2::RIGHT_CENTER.anchor_size(row.right_center(), size);
            ui.painter().rect_filled(pill, 18.0, RESULT);
            self.hit_mark(ui, pill.left_center() + vec2(22.0, 0.0));
            let start = pill.left_center() + vec2(38.0, 0.0);
            label.paint(ui, start, Align2::LEFT_CENTER);
            texts = texts.with_max_x(pill.left() - 16.0);
        }
        let place = above.unwrap_or(texts);
        let middle = pos2(place.left(), place.center().y + 1.0);
        let title = text(chart.title()).size(XL).weight(BOLD).line_height(1.3);
        title.elide(place.width()).paint(ui, middle, Align2::LEFT_BOTTOM);
        let about = text(about).size(MD).weight(NORMAL).color(MUTED);
        about.elide(place.width()).paint(ui, middle + vec2(0.0, 3.0), Align2::LEFT_TOP);
        ui.add_space(16.0);
    }

    /// Draws the green mark of a guessed song.
    fn hit_mark(&mut self, ui: &Ui, center: Pos2) {
        ui.painter().circle_filled(center, 10.0, HIT);
        let place = Rect::from_center_size(center, vec2(13.0, 13.0));
        self.images.icon(ui, place, Icon::Check, ON_HIT, false);
    }

    /// Draws the three first songs over a band with the cover of the first one, which goes in the
    /// middle and is bigger.
    fn podium(&mut self, ui: &mut Ui, chart: &Chart, places: &[Place], podium: &[Place; 3]) {
        let is_wide = ui.available_width() >= WIDE;
        let (small, big, gap) = if is_wide { (140.0, 184.0, 64.0) } else { (112.0, 148.0, 40.0) };
        let band = block(ui, 18.0 + big + 8.0 + LINE_HEIGHT * 3.0 + 12.0);
        ui.add_space(10.0);
        if !ui.is_rect_visible(band) {
            return;
        }
        ui.painter().rect_filled(band, 20.0, CARD_FILL);
        self.images.blurred_card(ui, band, 20.0, &podium[0].song.image_id, 44.0, 0.33);
        let bottom = band.top() + 18.0 + big;
        let distance = big / 2.0 + gap + small / 2.0;
        for (place, x, side) in
            [(&podium[1], -distance, small), (&podium[0], 0.0, big), (&podium[2], distance, small)]
        {
            let center = pos2(band.center().x + x, bottom - side / 2.0);
            let cover = Rect::from_center_size(center, vec2(side, side));
            self.podium_song(ui, cover, chart, places, place);
        }
    }

    /// Draws a song of the podium. A click plays it, or asks for it if it's covered.
    fn podium_song(
        &mut self,
        ui: &Ui,
        cover: Rect,
        chart: &Chart,
        places: &[Place],
        place: &Place,
    ) {
        let (song, period) = (&place.song, chart.period());
        let below = pos2(cover.center().x, cover.bottom() + 8.0);
        let whole = cover.with_max_y(below.y + LINE_HEIGHT * 3.0);
        let response = clickable(ui, whole, ("podium", place.position));
        let is_covered = self.game.covers(&period, &song.id);
        if is_covered {
            self.covered_picture(ui, cover, 14.0, &song.image_id);
            for (part, y) in [(0.7, 6.0), (0.45, 26.0)] {
                let size = vec2(cover.width() * part, 11.0);
                let bar = Align2::CENTER_TOP.anchor_size(below + vec2(0.0, y), size);
                ui.painter().rect_filled(bar, 6.0, alpha(WHITE, 0.17));
            }
        } else {
            let zoom = ui.ctx().animate_bool(response.id.with("zoom"), response.hovered());
            self.images.cover(ui, cover, 14.0, &song.image_id, Icon::Song, 1.0 + 0.04 * zoom);
            let is_current = self.now.song.as_ref().is_some_and(|current| current.id == song.id);
            let color = if is_current { PRIMARY } else { FOREGROUND };
            let width = cover.width() + 30.0;
            let line = |label: Text, row: f32| {
                let start = below + vec2(0.0, LINE_HEIGHT * row);
                label.elide(width).paint(ui, start, Align2::CENTER_TOP);
            };
            line(text(&song.name).weight(SEMIBOLD).color(color), 0.0);
            line(text(&song.artist).size(MD).weight(NORMAL).color(MUTED), 1.0);
            line(movement(place), 2.0);
            if self.game.has_guessed(&period, &song.id) {
                self.hit_mark(ui, cover.right_bottom() - vec2(20.0, 24.0));
            }
            self.card_menu(ui, whole, || Target::Song(song.clone()));
        }
        focus_ring(ui, &response, cover, 14.0);
        let badge = cover.left_bottom() + vec2(26.0, -26.0);
        ui.painter().circle_filled(badge, 18.0, alpha(BACKGROUND_ALT, 0.85));
        let number = text(place.position.to_string()).size(XXL).weight(BOLD);
        number.paint(ui, badge, Align2::CENTER_CENTER);
        if response.clicked() && is_covered {
            self.open_guess(chart, places, Some(place.position));
        } else if response.clicked() {
            self.play_chart(chart, places, Some(&song.id));
        }
    }

    /// Draws a song under the podium. A click plays the chart from it, or asks for it if it's
    /// covered.
    fn chart_song(&mut self, ui: &mut Ui, row: Rect, chart: &Chart, places: &[Place], place: &Place) {
        let (song, period) = (&place.song, chart.period());
        let response = clickable(ui, row, ("chart-song", place.position));
        let is_covered = self.game.covers(&period, &song.id);
        let is_current = !is_covered
            && self.now.song.as_ref().is_some_and(|current| current.id == song.id);
        if ui.rect_contains_pointer(row) {
            ui.painter().rect_filled(row, 8.0, SURFACE);
        } else if is_current {
            ui.painter().rect_filled(row, 8.0, alpha(SELECTED, 0.45));
        }
        focus_ring(ui, &response, row, 8.0);
        let y = row.center().y;
        let number = text(place.position.to_string()).size(XXL).weight(BOLD);
        number.paint(ui, pos2(row.left() + 32.0, y), Align2::CENTER_CENTER);
        let cover = Rect::from_min_size(pos2(row.left() + 136.0, y - 24.0), vec2(48.0, 48.0));
        let mut left = cover.right() + 14.0;
        if is_covered {
            self.covered_picture(ui, cover, 4.0, &song.image_id);
            self.covered_lines(ui, pos2(left, y), place.position);
            let label = text("Adivinar").size(MD).weight(SEMIBOLD).color(PRIMARY);
            label.paint(ui, pos2(row.right() - 22.0, y), Align2::RIGHT_CENTER);
            if response.clicked() {
                self.open_guess(chart, places, Some(place.position));
            }
            return;
        }
        movement(place).paint(ui, pos2(row.left() + 64.0, y), Align2::LEFT_CENTER);
        self.images.cover(ui, cover, 4.0, &song.image_id, Icon::Song, 1.0);

        let target = || Target::Song(song.clone());
        let time = text(duration(song.duration)).weight(NORMAL).color(MUTED);
        let mut right = row.right() - 64.0;
        time.paint(ui, pos2(right, y), Align2::RIGHT_CENTER);
        right -= 60.0;
        if row.width() >= MEDIUM_WIDE {
            let units = match chart.kind {
                ChartKind::Week => ("semana", "semanas"),
                _ => ("mes", "meses"),
            };
            let times = text(count(place.times, units.0, units.1)).size(MD).weight(NORMAL);
            times.color(MUTED).paint(ui, pos2(right - 32.0, y), Align2::RIGHT_CENTER);
            right -= 124.0;
        }
        if row.width() >= WIDE {
            let start = left + (right - left) * 0.55;
            let album = text(&song.album).size(MD).weight(NORMAL).color(MUTED);
            let album = album.elide(right - start);
            let corner = pos2(start, y - album.clone().layout(ui).size().y / 2.0);
            let route = (!song.album_id.is_empty()).then(|| Route::Album(song.album_id.clone()));
            ui.push_id(place.position, |ui| {
                self.text_link(ui, corner, album, route, "album", &target);
            });
            right = start - 12.0;
        }
        if is_current {
            let icon = Rect::from_center_size(pos2(right - 14.0, y), vec2(18.0, 18.0));
            self.images.icon(ui, icon, Icon::VolumeMax, PRIMARY, false);
        } else if self.game.has_guessed(&period, &song.id) {
            self.hit_mark(ui, pos2(right - 14.0, y));
        }
        right -= 36.0;
        let color = if is_current { PRIMARY } else { FOREGROUND };
        let title = text(&song.name).weight(MEDIUM).color(color).elide(right - left);
        title.paint(ui, pos2(left, y), Align2::LEFT_BOTTOM);
        left += self.song_badge(ui, pos2(left, y + 8.0), &song.id);
        ui.push_id(place.position, |ui| {
            let style = |name: &str| text(name).size(SM).weight(NORMAL).color(MUTED);
            let artists = (song.artists.as_slice(), song.artist.as_str());
            self.artist_links(ui, pos2(left, y), right - left, artists, &style, &target);
        });

        self.menu_on(&response, target);
        let more = Rect::from_center_size(pos2(row.right() - 30.0, y), vec2(44.0, 44.0));
        let control = icon_button(Icon::More, "Más opciones").icon_size(16.0).color(MUTED);
        let is_menu = ui.push_id(place.position, |ui| control.show(ui, &mut self.images, more)).inner;
        if is_menu {
            self.open_menu(target(), more.left_bottom());
        } else if response.clicked() {
            self.play_chart(chart, places, Some(&song.id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::tests_support::song;
    use chrono::DateTime;

    #[test]
    fn plays_from_the_last_to_the_first() {
        let from = DateTime::parse_from_rfc3339("2026-12-19T08:00:00+01:00").unwrap();
        let place = |position: usize| Place {
            position,
            previous: 0,
            times: 1,
            is_new: false,
            song: song(&position.to_string()),
        };
        let places: Vec<Place> = (1..=3).map(place).collect();
        let mut chart = Chart { kind: ChartKind::Week, from, to: from, count: 3, first: None };
        let songs = countdown(&chart, &places);
        let ids: Vec<&str> = songs.iter().map(|song| song.id.as_str()).collect();
        assert_eq!(ids, ["3", "2", "1"]);
        assert!(songs.iter().all(|song| song.chart == Some(chart.period())));
        // The songs of the other charts aren't a secret.
        chart.kind = ChartKind::Month;
        assert_eq!(countdown(&chart, &places)[0].chart, None);
    }
}
