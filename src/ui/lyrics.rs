//! Lyrics of the song being played, which follow the music.

use super::app::{App, ToastKind};
use super::dialogs::Dialog;
use super::icons::Icon;
use super::kit::{Look, button, icon_button, input, spinner, text};
use super::theme::*;
use crate::api::lyrics::{Lyrics, find_lyrics};
use crate::model::Song;
use eframe::egui::{Align2, Color32, CursorIcon, Id, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use std::time::Duration;

/// Sizes of the lines that follow the music and of the ones that don't.
const SYNCED_SIZE: f32 = 32.0;
const PLAIN_SIZE: f32 = 28.0;

/// Space between lines, and at their sides.
const GAP: f32 = 24.0;
const SIDE: f32 = 16.0;

/// Milliseconds that a line lights up before being sung.
const LEAD: i64 = 800;

/// Opacity of the lines that aren't being sung.
const DIM: f32 = 0.5;

/// Seconds that a line takes to light up.
const LIGHT_SECONDS: f32 = 0.6;

/// Seconds without following the music after the user scrolls.
const SCROLL_PAUSE: f64 = 2.0;

/// Part of the height at each end where the lines fade out.
const FADE: f32 = 0.15;

/// Milliseconds moved by the buttons of the offset.
const OFFSET_STEP: i64 = 50;

/// Lyrics on screen.
#[derive(Default)]
pub struct LyricsView {
    /// Song they belong to.
    song_id: String,
    lyrics: Option<Lyrics>,
    loading: bool,
    /// Milliseconds that they go ahead of the music.
    offset: i64,
    offset_text: String,
    /// Moment until which the scroll belongs to the user.
    free_until: f64,
    /// Scroll position while following the music.
    scroll: f32,
}

/// Index of the line sung at a time, None before the first one.
fn line_at(lyrics: &Lyrics, time: i64) -> Option<usize> {
    lyrics.lines.partition_point(|line| line.start <= time).checked_sub(1)
}

/// Opacity of something by its height in the panel, from 0 (top) to 1 (bottom).
fn fade_at(height: f32) -> f32 {
    (height.min(1.0 - height) / FADE).clamp(0.0, 1.0)
}

impl LyricsView {
    /// Shows other lyrics for the same song.
    pub fn replace(&mut self, lyrics: Option<Lyrics>) {
        self.lyrics = lyrics;
        self.offset = 0;
        self.offset_text = "0".into();
        self.scroll = 0.0;
        self.free_until = 0.0;
    }

    /// Moves the lines ahead or behind the music.
    fn set_offset(&mut self, offset: i64) {
        self.offset = offset;
        self.offset_text = offset.to_string();
    }
}

impl App {
    /// Draws the lyrics filling the panel.
    pub(super) fn show_lyrics(&mut self, ui: &mut Ui) {
        let Some(song) = self.now.song.clone() else {
            return;
        };
        if self.lyrics.song_id != song.id {
            self.load_lyrics(&song);
        }
        let panel = ui.max_rect();
        if self.lyrics.loading {
            spinner(ui, panel.center(), 32.0, FOREGROUND);
        } else if let Some(lyrics) = self.lyrics.lyrics.take() {
            self.lyric_lines(ui, panel, &lyrics);
            self.lyrics.lyrics = Some(lyrics);
        } else {
            let message = text("Sin letras").color(MUTED);
            message.paint(ui, panel.center(), Align2::CENTER_CENTER);
        }
        if !self.lyrics.loading && ui.rect_contains_pointer(panel) {
            self.lyric_actions(ui, panel, &song);
        }
    }

    /// Asks for the lyrics of a song.
    fn load_lyrics(&mut self, song: &Song) {
        self.lyrics = LyricsView { song_id: song.id.clone(), loading: true, ..LyricsView::default() };
        let wanted = song.clone();
        self.request(
            move |client| Ok((find_lyrics(client, &wanted), wanted.id)),
            |app, answer| {
                let (lyrics, id) = answer.unwrap_or_default();
                if app.lyrics.song_id == id || id.is_empty() {
                    app.lyrics.loading = false;
                    app.lyrics.replace(lyrics);
                }
            },
        );
    }

    /// Draws the lines, moving them with the music.
    fn lyric_lines(&mut self, ui: &mut Ui, panel: Rect, lyrics: &Lyrics) {
        let size = if lyrics.synced { SYNCED_SIZE } else { PLAIN_SIZE };
        let time = self.player.position() as i64 + self.lyrics.offset;
        let current = line_at(lyrics, time + LEAD).filter(|_| lyrics.synced);
        // The window is the one that gives the size of the margins, as in a web page.
        let window = ui.ctx().content_rect().height();
        let (above, below) = (window * 0.1, window * 0.5);

        let width = panel.width() - 12.0 - SIDE * 2.0;
        let rows: Vec<_> = lyrics
            .lines
            .iter()
            .map(|line| {
                let line = text(&line.text).size(size).weight(SEMIBOLD).line_height(1.2);
                line.color(Color32::PLACEHOLDER).wrap(width, usize::MAX).layout(ui)
            })
            .collect();
        let mut tops = Vec::with_capacity(rows.len());
        let mut height = above;
        for row in &rows {
            tops.push(height);
            // An empty line is a pause: it only leaves space.
            height += if row.text().is_empty() { 0.0 } else { row.size().y } + GAP;
        }
        height += below - GAP;

        let now = ui.input(|input| input.time);
        let is_free = now < self.lyrics.free_until;
        let mut area = ScrollArea::vertical().id_salt(&self.lyrics.song_id).auto_shrink(false);
        if let Some(line) = current.filter(|_| !is_free) {
            // The line being sung goes to the middle.
            let middle = tops[line] + rows[line].size().y / 2.0 - panel.height() / 2.0;
            let target = middle.min(tops[line]).clamp(0.0, (height - panel.height()).max(0.0));
            let step = ui.input(|input| input.stable_dt).min(0.1);
            let left = target - self.lyrics.scroll;
            self.lyrics.scroll = if left.abs() < 0.5 {
                target
            } else {
                ui.request_repaint();
                self.lyrics.scroll + left * (1.0 - (-step * 7.0).exp())
            };
            area = area.vertical_scroll_offset(self.lyrics.scroll);
        }

        let output = area.show(ui, |ui| {
            let size = vec2(ui.available_width(), height);
            let (all, _) = ui.allocate_exact_size(size, Sense::hover());
            for (index, row) in rows.into_iter().enumerate() {
                let corner = pos2(all.left() + SIDE, all.top() + tops[index]);
                let place = Rect::from_min_size(corner, vec2(width, row.size().y)).expand2(vec2(SIDE, 0.0));
                let id = Id::unique(("lyric", index));
                let is_lit = !lyrics.synced || current == Some(index);
                let light = ui.ctx().animate_bool_with_time(id, is_lit, LIGHT_SECONDS);
                if !ui.is_rect_visible(place) {
                    continue;
                }
                let fade = fade_at((place.center().y - panel.top()) / panel.height());
                let color = alpha(FOREGROUND, (DIM + (1.0 - DIM) * light) * fade);
                ui.painter().galley(corner, row, color);
                if lyrics.synced {
                    let response = ui.interact(place, id, Sense::click());
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        let start = lyrics.lines[index].start - self.lyrics.offset;
                        self.player.seek(start.max(0) as u64);
                        self.lyrics.free_until = 0.0;
                    }
                }
            }
        });
        let moved = (output.state.clamped_offset().y - self.lyrics.scroll).abs() > 1.0;
        if moved && current.is_some() && !is_free || is_free && ui.input(|input| {
            input.pointer.primary_down() || input.smooth_scroll_delta().y != 0.0
        }) {
            self.lyrics.free_until = now + SCROLL_PAUSE;
            ui.request_repaint_after(Duration::from_secs_f64(SCROLL_PAUSE));
        }
        self.lyrics.scroll = output.state.clamped_offset().y;

        // A frame is needed when the next line has to light up.
        if self.now.playing
            && let Some(next) = lyrics.lines.get(current.map_or(0, |line| line + 1))
            && lyrics.synced
        {
            let wait = (next.start - LEAD - time).max(0) as u64;
            ui.request_repaint_after(Duration::from_millis(wait.min(250)));
        }
    }

    /// Draws the buttons at the bottom of the lyrics.
    fn lyric_actions(&mut self, ui: &mut Ui, panel: Rect, song: &Song) {
        let area = panel.with_min_y(panel.bottom() - 74.0);
        let is_near = ui.rect_contains_pointer(area);
        ui.scope(|ui| {
            ui.set_opacity(if is_near { 1.0 } else { 0.6 });
            let center = panel.center().x;
            if let Some(lyrics) = &self.lyrics.lyrics {
                let export = button("EXPORTAR LETRAS", Look::Subtle).size(26.0, MD);
                let size = vec2(export.width(ui), 26.0);
                let place = Align2::CENTER_TOP.anchor_size(pos2(center, area.top()), size);
                if export.show(ui, &mut self.images, place) {
                    let content = lyrics.to_file(self.lyrics.offset);
                    let extension = if lyrics.synced { "lrc" } else { "txt" };
                    self.export_lyrics(&song.name, &song.artist, extension, content);
                }
            }

            let search = button("BUSCAR", Look::Subtle).size(36.0, MD);
            let is_empty = self.lyrics.lyrics.is_none();
            let clear = if is_empty { "ACTUALIZAR" } else { "LIMPIAR" };
            let clear = button(clear, Look::Subtle).size(36.0, MD);
            let widths = [search.width(ui), 36.0, 70.0, 36.0, clear.width(ui)];
            let total: f32 = widths.iter().sum::<f32>() + 32.0;
            let mut left = center - total / 2.0;
            let mut places = widths.iter().map(|width| {
                let corner = pos2(left, panel.bottom() - 36.0);
                left += width + 8.0;
                Rect::from_min_size(corner, vec2(*width, 36.0))
            });
            let mut place = || places.next().unwrap_or(Rect::NOTHING);
            if search.show(ui, &mut self.images, place()) {
                self.dialog = Some(Dialog::search_lyrics(&song.name, &song.artist));
            }
            if icon_button(Icon::Minus, "Más lento").show(ui, &mut self.images, place()) {
                self.lyrics.set_offset(self.lyrics.offset - OFFSET_STEP);
            }
            let field = input(&mut self.lyrics.offset_text, "lyrics-offset").font(MD).centered();
            if field.show(ui, place()).changed()
                && let Ok(offset) = self.lyrics.offset_text.trim().parse()
            {
                self.lyrics.offset = offset;
            }
            if icon_button(Icon::Add, "Más rápido").show(ui, &mut self.images, place()) {
                self.lyrics.set_offset(self.lyrics.offset + OFFSET_STEP);
            }
            if clear.show(ui, &mut self.images, place()) {
                if is_empty {
                    self.load_lyrics(song);
                } else {
                    self.lyrics.replace(None);
                }
            }
        });
    }

    /// Saves lyrics in a file, asking where.
    pub(super) fn export_lyrics(&mut self, name: &str, artist: &str, kind: &str, content: String) {
        let name = format!("{artist} - {name}.{kind}").replace(['/', '\\', ':'], "_");
        self.spawn(
            move || -> std::io::Result<bool> {
                let Some(path) = rfd::FileDialog::new().set_file_name(&name).save_file() else {
                    return Ok(false);
                };
                std::fs::write(path, content).map(|()| true)
            },
            |app, result| match result {
                Ok(true) => app.toast(ToastKind::Success, "Letra guardada"),
                Ok(false) => {}
                Err(error) => {
                    eprintln!("The lyrics couldn't be saved: {error}");
                    app.toast(ToastKind::Error, "No se ha podido guardar la letra.");
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_line_being_sung() {
        let lyrics = Lyrics::parse("[00:01.00]Uno\n[00:03.00]Dos");
        assert_eq!(line_at(&lyrics, 999), None);
        assert_eq!(line_at(&lyrics, 1000), Some(0));
        assert_eq!(line_at(&lyrics, 9000), Some(1));
    }

    #[test]
    fn fades_only_the_ends() {
        assert_eq!([fade_at(0.0), fade_at(0.5), fade_at(1.0)], [0.0, 1.0, 0.0]);
        assert!((fade_at(0.075) - 0.5).abs() < 0.001);
    }
}
