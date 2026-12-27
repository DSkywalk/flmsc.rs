//! Game of the weekly chart: some seconds of a covered song sound and the user says which one it is.

use super::app::{App, NO_CONNECTION, ToastKind};
use super::cards::block;
use super::curtain;
use super::dialogs::{Dialog, Next};
use super::icons::Icon;
use super::kit::{clickable, duration, focus_ring, spinner, text};
use super::theme::*;
use crate::api::library::ServerSongs;
use crate::config;
use crate::model::Song;
use crate::player::Player;
use crate::player::clip::{CLIP_MS, Clip};
use crate::rules::tops::{ANSWERS, Chart, Place, pick_answers};
use eframe::egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::time::Duration;

/// Sizes of the question: the column of the cover, the whole and the cover.
const LEFT: f32 = 240.0;
const HEIGHT: f32 = 336.0;
const COVER: f32 = 184.0;

/// Height of an answer and space between them.
const ANSWER: f32 = 64.0;
const ANSWER_GAP: f32 = 10.0;

/// Colours of the right answer and of the wrong one: background, border and mark.
const RIGHT: [Color32; 3] = [
    Color32::from_rgb(29, 58, 40),
    Color32::from_rgb(79, 174, 109),
    Color32::from_rgb(6, 33, 15),
];
const WRONG: [Color32; 3] = [
    Color32::from_rgb(64, 32, 31),
    Color32::from_rgb(192, 97, 90),
    Color32::from_rgb(43, 9, 6),
];

/// Music that was sounding before the game; it goes on when the game ends.
struct Paused(Player);

impl Drop for Paused {
    /// Continues the music.
    fn drop(&mut self) {
        self.0.set_playing(true);
    }
}

/// What the user has said.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Chosen(usize),
    /// The user doesn't know it.
    Unknown,
}

/// A question.
pub struct Guess {
    chart: Chart,
    places: Vec<Place>,
    place: Place,
    clip: Option<Clip>,
    /// Songs offered; empty until they arrive.
    answers: Vec<Song>,
    reply: Option<Reply>,
    /// Moment when the curtain of the number one appeared.
    revealed: Option<f64>,
    paused: Option<Paused>,
}

impl Guess {
    /// Whether an answer is the right one.
    fn is_right(&self, reply: Reply) -> bool {
        matches!(reply, Reply::Chosen(index) if self.answers[index].id == self.place.song.id)
    }
}

impl App {
    /// Asks for a covered song of the weekly chart.
    ///
    /// * `position` - Which one; the last covered one if it isn't given.
    pub(super) fn open_guess(&mut self, chart: &Chart, places: &[Place], position: Option<usize>) {
        let place = match position {
            Some(position) => places.iter().find(|place| place.position == position),
            None => self.game.next(places, usize::MAX),
        };
        if let Some(place) = place.cloned() {
            let paused = self.now.playing.then(|| {
                self.player.set_playing(false);
                Paused(self.player.clone())
            });
            self.ask(chart.clone(), places.to_vec(), place, paused);
        }
    }

    /// Shows a question and starts its clip.
    fn ask(&mut self, chart: Chart, places: Vec<Place>, place: Place, paused: Option<Paused>) {
        let song = place.song.clone();
        let period = chart.period();
        let is_shown = |place: &&Place| !self.game.covers(&period, &place.song.id);
        let shown: Vec<Song> =
            places.iter().filter(is_shown).map(|place| place.song.clone()).collect();
        let id = song.id.clone();
        let clip = Clip::play(&self.player, &self.settings, &song);
        let guess = Guess {
            chart,
            places,
            place,
            clip,
            answers: Vec::new(),
            reply: None,
            revealed: None,
            paused,
        };
        self.dialog = Some(Dialog::Guess(Box::new(guess)));
        self.request(
            move |client| Ok(pick_answers(&song, &shown, &ServerSongs(client))),
            move |app, answers| {
                let Some(Dialog::Guess(guess)) = &mut app.dialog else {
                    return;
                };
                if guess.place.song.id != id {
                    return;
                }
                match answers {
                    Ok(answers) if answers.len() > 1 => guess.answers = answers,
                    _ => {
                        app.dialog = None;
                        app.toast(ToastKind::Error, NO_CONNECTION);
                    }
                }
            },
        );
    }

    /// Draws a question, or its answer.
    pub(super) fn guess_content(&mut self, ui: &mut Ui, guess: &mut Guess) -> Next {
        if let (1, Some(reply)) = (guess.place.position, guess.reply) {
            return self.guess_reveal(ui, guess, reply);
        }
        let all = block(ui, HEIGHT);
        self.guess_song(ui, all.with_max_x(all.left() + LEFT), guess);
        let list = all.with_min_x(all.left() + LEFT + 28.0);
        if guess.answers.is_empty() {
            spinner(ui, list.center(), 28.0, PRIMARY);
        }
        let count = guess.answers.len().max(ANSWERS) as f32;
        let top = list.center().y - (count * (ANSWER + ANSWER_GAP) - ANSWER_GAP) / 2.0;
        for index in 0..guess.answers.len() {
            let corner = pos2(list.left(), top + (ANSWER + ANSWER_GAP) * index as f32);
            let rect = Rect::from_min_size(corner, vec2(list.width(), ANSWER));
            if self.guess_answer(ui, rect, guess, index) {
                self.reply(guess, Reply::Chosen(index));
            }
        }
        ui.add_space(18.0);

        if guess.reply.is_none() {
            let end = (block(ui, 44.0).right_center(), Align2::RIGHT_CENTER);
            if self.round_button(ui, end, 44.0, None, "No la sé", false).0 {
                self.reply(guess, Reply::Unknown);
            }
            return Next::Stay;
        }
        self.guess_buttons(ui, guess)
    }

    /// Draws the buttons that follow an answer.
    fn guess_buttons(&mut self, ui: &mut Ui, guess: &mut Guess) -> Next {
        let end = (block(ui, 44.0).right_center(), Align2::RIGHT_CENTER);
        let Some(next) = self.game.next(&guess.places, guess.place.position).cloned() else {
            let label = format!("Escuchar del {} al 1", guess.places.len());
            let (plays, button) = self.round_button(ui, end, 44.0, Some(Icon::Play), &label, true);
            let before = (button.left_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER);
            let closes = self.round_button(ui, before, 44.0, None, "Cerrar", false).0;
            if plays {
                guess.clip = None;
                // It takes the place of the music that was waiting.
                self.play_chart(&guess.chart, &guess.places, None);
            }
            return if plays || closes { Next::Close } else { Next::Stay };
        };
        let label = format!("Siguiente: la {}", next.position);
        let (goes_on, button) = self.round_button(ui, end, 44.0, None, &label, true);
        let before = (button.left_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER);
        if self.round_button(ui, before, 44.0, None, "Dejarlo aquí", false).0 {
            return Next::Close;
        }
        if goes_on {
            let (chart, places) = (guess.chart.clone(), std::mem::take(&mut guess.places));
            // The clip of this one ends before the next one starts.
            guess.clip = None;
            let paused = guess.paused.take();
            self.ask(chart, places, next, paused);
        }
        Next::Stay
    }

    /// Uncovers the number one: a curtain opens and, if it was guessed, there is confetti.
    fn guess_reveal(&mut self, ui: &mut Ui, guess: &mut Guess, reply: Reply) -> Next {
        let now = ui.input(|input| input.time);
        let mut time = (now - *guess.revealed.get_or_insert(now)) as f32;
        let all = block(ui, HEIGHT);
        let stage = all.with_max_x(all.left() + HEIGHT.min(all.width() * 0.55));
        // A click opens the curtain without waiting.
        if time < curtain::OPENING && clickable(ui, stage, "curtain").clicked() {
            guess.revealed = Some(now - f64::from(curtain::OPENING));
            time = curtain::OPENING;
        }
        if time < curtain::END {
            ui.request_repaint();
        }
        let song = &guess.place.song;
        self.curtain(ui, stage, song, time);

        let opacity = ui.opacity();
        let side = all.with_min_x(stage.right() + 24.0);
        let (x, y) = (side.center().x, side.center().y);
        let hint = curtain::part(time, 0.1, 0.4) * (1.0 - curtain::part(time, 1.6, 1.9));
        ui.set_opacity(opacity * hint);
        let words = text("Y el número 1 es…").size(22.0).weight(SEMIBOLD);
        words.paint(ui, pos2(x, y), Align2::CENTER_CENTER);
        let shown = curtain::part(time, curtain::RESULT, curtain::RESULT + 0.35);
        ui.set_opacity(opacity * shown);
        let label = text("Número 1 de la semana").weight(SEMIBOLD).color(curtain::GOLD);
        label.paint(ui, pos2(x, y - 84.0), Align2::CENTER_CENTER);
        let name = text(&song.name).size(28.0).weight(BOLD).elide(side.width());
        name.paint(ui, pos2(x, y - 48.0), Align2::CENTER_CENTER);
        let artist = text(&song.artist).weight(NORMAL).color(MUTED).elide(side.width());
        artist.paint(ui, pos2(x, y - 14.0), Align2::CENTER_CENTER);
        self.guess_result(ui, pos2(x, y + 56.0), guess, reply);
        ui.add_space(18.0);
        let next = if shown > 0.0 {
            self.guess_buttons(ui, guess)
        } else {
            block(ui, 44.0);
            Next::Stay
        };
        ui.set_opacity(opacity);
        if guess.is_right(reply) {
            curtain::confetti(ui.painter(), stage, time);
        }
        next
    }

    /// Notes what the user has said, which uncovers the song.
    fn reply(&mut self, guess: &mut Guess, reply: Reply) {
        guess.reply = Some(reply);
        self.game.answer(&guess.place.song.id, guess.is_right(reply));
        // The number one sounds until the user leaves it.
        if let (1, Some(clip)) = (guess.place.position, &guess.clip) {
            clip.play_on();
        }
        config::save_game(&self.game);
    }

    /// Draws the position, the cover and, under them, the clip or the result.
    fn guess_song(&mut self, ui: &Ui, rect: Rect, guess: &Guess) {
        let song = &guess.place.song;
        let x = rect.center().x;
        let label = text("Número").size(15.0).weight(SEMIBOLD).color(MUTED);
        label.paint(ui, pos2(x, rect.top()), Align2::CENTER_TOP);
        let number = text(guess.place.position.to_string()).size(52.0).weight(800.0);
        number.line_height(1.08).paint(ui, pos2(x, rect.top() + 18.0), Align2::CENTER_TOP);
        let cover = Rect::from_center_size(
            pos2(x, rect.top() + 88.0 + COVER / 2.0),
            vec2(COVER, COVER),
        );
        let middle = cover.bottom() + 42.0;
        let Some(reply) = guess.reply else {
            self.covered_picture(ui, cover, 14.0, &song.image_id);
            self.guess_clip(ui, rect.shrink2(vec2(12.0, 0.0)), middle, guess);
            return;
        };
        self.images.cover(ui, cover, 14.0, &song.image_id, Icon::Song, 1.0);
        self.guess_result(ui, pos2(x, middle), guess, reply);
    }

    /// Tells whether the answer was right and how the game goes.
    ///
    /// * `middle` - Point between both lines.
    fn guess_result(&self, ui: &Ui, middle: Pos2, guess: &Guess, reply: Reply) {
        let (message, color) = match reply {
            _ if guess.is_right(reply) => ("¡Acertaste!", SUCCESS),
            Reply::Chosen(_) => ("¡Casi!", WARNING),
            Reply::Unknown => ("Era esta", FOREGROUND),
        };
        let message = text(message).size(22.0).weight(BOLD).color(color).line_height(1.27);
        message.paint(ui, middle, Align2::CENTER_BOTTOM);
        let verb = if self.game.left() > 0 { "Llevas" } else { "Has acertado" };
        let result = format!("{verb} {} de {}", self.game.hits(), self.game.answered);
        let result = text(result).weight(NORMAL).color(MUTED);
        result.paint(ui, middle + vec2(0.0, 4.0), Align2::CENTER_TOP);
    }

    /// Draws the button of the clip and how much of it has sounded.
    ///
    /// * `y` - Middle of the line.
    fn guess_clip(&mut self, ui: &Ui, rect: Rect, y: f32, guess: &Guess) {
        let Some(clip) = guess.clip.as_ref().filter(|clip| !clip.has_failed()) else {
            let message = text("No se ha podido reproducir").size(MD).color(WARNING);
            message.paint(ui, pos2(rect.center().x, y), Align2::CENTER_CENTER);
            return;
        };
        let button = Rect::from_center_size(pos2(rect.left() + 22.0, y), vec2(44.0, 44.0));
        let response = clickable(ui, button, "clip");
        let factor = if response.hovered() { 1.1 } else { 1.0 };
        ui.painter().circle_filled(button.center(), 22.0, brightness(PRIMARY, factor));
        let icon = if clip.is_playing() { Icon::Pause } else { Icon::Play };
        let place = Rect::from_center_size(button.center(), vec2(18.0, 18.0));
        self.images.icon(ui, place, icon, ON_PRIMARY, true);
        focus_ring(ui, &response, button, 22.0);
        if response.clicked() {
            clip.toggle();
        }
        let elapsed = clip.elapsed();
        let time = text(duration(elapsed)).size(MD).weight(NORMAL).color(MUTED);
        time.paint(ui, pos2(rect.right(), y), Align2::RIGHT_CENTER);
        let bar = Rect::from_min_max(
            pos2(button.right() + 12.0, y - 4.0),
            pos2(rect.right() - 40.0, y + 4.0),
        );
        ui.painter().rect_filled(bar, 4.0, BORDER);
        let part = elapsed as f32 / CLIP_MS as f32;
        if part > 0.0 {
            let heard = bar.with_max_x(bar.left() + bar.width() * part);
            ui.painter().rect_filled(heard, 4.0, PRIMARY);
        }
        if clip.is_playing() {
            ui.request_repaint_after(Duration::from_millis(50));
        }
    }

    /// Draws one of the answers. Returns true if the user chooses it.
    fn guess_answer(&mut self, ui: &Ui, rect: Rect, guess: &Guess, index: usize) -> bool {
        let song = &guess.answers[index];
        let look = match guess.reply {
            None => None,
            Some(_) if song.id == guess.place.song.id => Some((RIGHT, Icon::Check)),
            Some(Reply::Chosen(chosen)) if chosen == index => Some((WRONG, Icon::Close)),
            Some(_) => None,
        };
        let opacity = if guess.reply.is_some() && look.is_none() { 0.45 } else { 1.0 };
        let sense = if guess.reply.is_none() { Sense::click() } else { Sense::hover() };
        let response = ui.interact(rect, ui.scope_id().with(("answer", index)), sense);
        let is_hot = guess.reply.is_none() && response.hovered();
        if is_hot {
            ui.set_cursor_icon(eframe::egui::CursorIcon::PointingHand);
        }
        let (fill, border) = match look {
            Some(([fill, border, _], _)) => (fill, border),
            None if is_hot => (CARD_HOVER, OUTLINE),
            None => (Color32::TRANSPARENT, alpha(BORDER, opacity)),
        };
        ui.painter().rect_filled(rect, 14.0, fill);
        ui.painter().rect_stroke(rect, 14.0, Stroke::new(1.0, border), StrokeKind::Inside);
        focus_ring(ui, &response, rect, 14.0);
        let mark = pos2(rect.left() + 30.0, rect.center().y);
        if let Some(([_, border, color], icon)) = look {
            ui.painter().circle_filled(mark, 14.0, border);
            let place = Rect::from_center_size(mark, vec2(14.0, 14.0));
            self.images.icon(ui, place, icon, color, false);
        } else {
            ui.painter().circle_filled(mark, 14.0, alpha(SEGMENT, opacity));
            let letter = text(["A", "B", "C", "D"][index]).size(SM).weight(BOLD);
            letter.color(alpha(FOREGROUND, opacity)).paint(ui, mark, Align2::CENTER_CENTER);
        }
        let left = rect.left() + 58.0;
        let width = rect.right() - 16.0 - left;
        let start = pos2(left, rect.center().y);
        let title = text(&song.name).weight(SEMIBOLD).color(alpha(FOREGROUND, opacity));
        title.elide(width).paint(ui, start, Align2::LEFT_BOTTOM);
        let artist = text(&song.artist).size(MD).weight(NORMAL).color(alpha(MUTED, opacity));
        artist.elide(width).paint(ui, start + vec2(0.0, 2.0), Align2::LEFT_TOP);
        response.clicked()
    }
}
