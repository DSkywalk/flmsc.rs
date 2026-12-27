//! Marks of the sound quality: "HD", "CD" and "LO", like in the Android app.

use super::app::App;
use super::icons::Icon;
use super::kit::text;
use super::theme::{MEDIUM, SM};
use crate::api::library;
use crate::model::Song;
use crate::rules::quality::{Quality, describe};
use eframe::egui::{Align2, Color32, Pos2, Rect, Ui, pos2, vec2};

/// Width of a mark for each unit of its height.
const RATIO: f32 = 47.01 / 24.0;

/// What is shown for a server without name.
const NO_NAME: &str = "Navidrome";

/// What is known about the sound of a song or an album.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// As it is on the server.
    Original(Quality),
    /// Compressed on this computer.
    Compressed,
}

/// Drawing of a quality.
pub fn quality_icon(quality: Quality) -> Icon {
    match quality {
        Quality::High => Icon::QualityHigh,
        Quality::Cd => Icon::QualityCd,
        Quality::Low => Icon::QualityLow,
    }
}

/// Width of a mark with a height.
pub fn mark_width(mark: Mark, height: f32) -> f32 {
    match mark {
        Mark::Original(_) => height * RATIO,
        Mark::Compressed => height * (RATIO + 1.15) + 2.0,
    }
}

impl App {
    /// Draws a mark, with the middle of its left side at a point.
    pub(super) fn draw_mark(&mut self, ui: &Ui, left: Pos2, height: f32, mark: Mark, color: Color32) {
        let (mut x, mut quality) = (left.x, Quality::Low);
        match mark {
            Mark::Original(original) => quality = original,
            Mark::Compressed => {
                let side = height * 1.15;
                let place = Rect::from_center_size(pos2(x + side / 2.0, left.y), vec2(side, side));
                self.images.icon(ui, place, Icon::Compress, color, false);
                x += side + 2.0;
            }
        }
        let side = height * RATIO;
        let place = Rect::from_center_size(pos2(x + side / 2.0, left.y), vec2(side, side));
        self.images.icon(ui, place, quality_icon(quality), color, false);
    }

    /// Mark of a song, as it's going to be heard.
    fn song_mark(&self, song: &Song) -> Option<Mark> {
        if self.saved.library.get(&song.id).is_some_and(|download| download.compressed) {
            return Some(Mark::Compressed);
        }
        Quality::of(song).map(Mark::Original)
    }

    /// Draws the quality of a song and the name of the server in a line, around a point.
    pub(super) fn quality_line(&mut self, ui: &Ui, center: Pos2, song: &Song, color: Color32) {
        const HEIGHT: f32 = 12.0;
        const DOT: f32 = 3.0;
        const SPACE: f32 = 7.0;
        self.ask_quality(song);
        let mark = self.song_mark(song);
        let measures = describe(song, mark == Some(Mark::Compressed));
        let name = self.client.as_ref().map(|client| client.session().server_name);
        let server = name.as_deref().filter(|name| !name.is_empty()).unwrap_or(NO_NAME);
        let label = |value: &str| text(value).size(SM).weight(MEDIUM).color(color).layout(ui);
        let texts: Vec<_> =
            [measures.as_str(), server].into_iter().filter(|t| !t.is_empty()).map(label).collect();
        let mark_space = mark.map_or(0.0, |mark| mark_width(mark, HEIGHT) + SPACE);
        let texts_width: f32 = texts.iter().map(|text| text.size().x).sum();
        let dots = (texts.len() - 1) as f32 * (DOT + SPACE * 2.0);
        let mut x = center.x - (mark_space + texts_width + dots) / 2.0;
        if let Some(mark) = mark {
            self.draw_mark(ui, pos2(x, center.y), HEIGHT, mark, color);
            x += mark_space;
        }
        for (index, text) in texts.into_iter().enumerate() {
            if index > 0 {
                ui.painter().circle_filled(pos2(x + SPACE + DOT / 2.0, center.y), DOT / 2.0, color);
                x += DOT + SPACE * 2.0;
            }
            let place = Align2::LEFT_CENTER.anchor_size(pos2(x, center.y), text.size());
            x = place.right();
            ui.painter().galley(place.min, text, color);
        }
    }

    /// Asks the server for the measures of a song saved by a version that didn't keep them.
    fn ask_quality(&mut self, song: &Song) {
        if song.sample_rate > 0 || self.quality_asked == song.id {
            return;
        }
        self.quality_asked.clone_from(&song.id);
        let id = song.id.clone();
        self.request(
            move |client| library::song(client, &id),
            |app, answer| {
                if let Ok(new) = answer {
                    app.player.update_songs(&new.id, |old| {
                        old.container.clone_from(&new.container);
                        old.bit_depth = new.bit_depth;
                        old.sample_rate = new.sample_rate;
                        old.bit_rate = new.bit_rate;
                    });
                }
            },
        );
    }
}
