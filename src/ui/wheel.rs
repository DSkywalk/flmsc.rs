//! Motion given by the wheel of the mouse: soft when it turns slowly, and with some inertia when it
//! turns fast.
//!
//! The library moves the same distance with each notch and always takes the same time. Here the
//! notches become the small movements of a touchpad, which the library follows as they are.

use eframe::egui::{
    Event, Modifiers, MouseWheelSource, MouseWheelUnit, Pos2, RawInput, TouchPhase, Vec2, lerp,
    remap_clamp,
};
use std::ops::RangeInclusive;

/// Notches per second between a slow turn and a fast one.
const RATE: RangeInclusive<f32> = 7.0..=25.0;

/// Distance moved by each notch, in points, in a slow turn and in a fast one.
const STEP: RangeInclusive<f32> = 80.0..=150.0;

/// How quickly the motion ends, in a slow turn and in a fast one: it takes about 4 / pace seconds.
const PACE: RangeInclusive<f32> = 20.0..=13.0;

/// Seconds without notches after which a turn is a new one.
const PAUSE: f64 = 0.3;

/// Longest time that a frame moves, in seconds, so that a late frame doesn't jump.
const LONGEST_FRAME: f32 = 0.05;

/// Distance that the pointer can move before the motion stops, so that it doesn't go on in another
/// list.
const REACH: f32 = 100.0;

/// Distance and speed, in points and seconds, under which the motion ends.
const STILL: (f32, f32) = (0.5, 30.0);

/// Turns the notches of the wheel into motion.
#[derive(Default)]
pub struct Wheel {
    /// Distance left to move.
    left: Vec2,
    /// Current speed, in points per second.
    speed: Vec2,
    /// How fast the wheel turns, from 0 to 1.
    flow: f32,
    /// Keys held with the last notch; they choose the direction.
    modifiers: Modifiers,
    /// Moment of the last notch.
    turned_at: f64,
    /// Place of the pointer in the last notch.
    turned_from: Pos2,
    pointer: Pos2,
    /// Moment of the last frame.
    time: f64,
    /// Notches of this frame, for what moves by steps. Positive when turning up.
    notches: f32,
}

impl Wheel {
    /// Replaces the notches that arrived for this frame with the motion that the frame has to show.
    ///
    /// The library draws another frame after each one with events, so the motion goes on by itself
    /// and nothing is drawn when it ends.
    pub fn attend(&mut self, input: &mut RawInput) {
        let was_still = self.left == Vec2::ZERO;
        let mut turned = Vec2::ZERO;
        self.notches = 0.0;
        input.events.retain(|event| match event {
            Event::MouseWheel { unit: MouseWheelUnit::Line, delta, modifiers, .. } => {
                if *modifiers != self.modifiers {
                    self.stop();
                    self.modifiers = *modifiers;
                }
                turned += *delta;
                false
            }
            // A touchpad has its own motion.
            Event::MouseWheel { delta, .. } => {
                self.stop();
                self.notches += (delta.x + delta.y) / STEP.start();
                true
            }
            Event::PointerButton { pressed: true, .. } | Event::PointerGone => {
                self.stop();
                true
            }
            Event::PointerMoved(place) => {
                self.pointer = *place;
                true
            }
            _ => true,
        });
        let time = input.time.unwrap_or(self.time + f64::from(input.predicted_dt));
        if turned != Vec2::ZERO {
            self.notches += turned.x + turned.y;
            self.turn(turned, time);
        } else if self.pointer.distance(self.turned_from) > REACH {
            self.stop();
        }
        let elapsed = if was_still { input.predicted_dt } else { (time - self.time) as f32 };
        self.time = time;
        if self.left != Vec2::ZERO {
            let moved = self.advance(elapsed.min(LONGEST_FRAME));
            // The movements after a start are followed without smoothing them again.
            for (phase, delta) in [(TouchPhase::Start, Vec2::ZERO), (TouchPhase::Move, moved)] {
                input.events.push(Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta,
                    phase,
                    source: MouseWheelSource::Wheel,
                    modifiers: self.modifiers,
                });
            }
        }
    }

    /// Takes the notches of this frame, which may be a fraction with a touchpad. Positive when
    /// turning up.
    pub fn take_notches(&mut self) -> f32 {
        std::mem::take(&mut self.notches)
    }

    /// Stops the motion where it is.
    fn stop(&mut self) {
        (self.left, self.speed, self.flow) = (Vec2::ZERO, Vec2::ZERO, 0.0);
    }

    /// How quickly the motion ends now.
    fn pace(&self) -> f32 {
        lerp(PACE, self.flow)
    }

    /// Adds the notches that arrived at a moment, in seconds.
    fn turn(&mut self, notches: Vec2, time: f64) {
        let gap = time - self.turned_at;
        if gap > PAUSE || notches.dot(self.left) < 0.0 {
            // Turning back answers at once: what was left to move is forgotten.
            self.stop();
        }
        let count = notches.length();
        let rate = count / (gap as f32).max(0.001);
        self.flow = lerp(self.flow..=remap_clamp(rate, RATE, 0.0..=1.0), 1.0 - 0.5_f32.powf(count));
        self.left += notches * lerp(STEP, self.flow);
        // The speed that it already has takes it at least this far.
        for axis in 0..2 {
            let glide = self.speed[axis] / self.pace();
            if glide.abs() > self.left[axis].abs() {
                self.left[axis] = glide;
            }
        }
        self.turned_at = time;
        self.turned_from = self.pointer;
    }

    /// Moves during some seconds and returns the distance, as a spring that never goes too far.
    fn advance(&mut self, seconds: f32) -> Vec2 {
        let pace = self.pace();
        let before = self.left;
        let push = before * pace - self.speed;
        let decay = (-pace * seconds).exp();
        self.left = (before + push * seconds) * decay;
        self.speed = (self.speed + push * pace * seconds) * decay;
        if self.left.length() < STILL.0 && self.speed.length() < STILL.1 {
            (self.left, self.speed) = (Vec2::ZERO, Vec2::ZERO);
        }
        before - self.left
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{PointerButton, pos2, vec2};

    /// Seconds between frames.
    const FRAME: f64 = 1.0 / 60.0;

    /// Creates the event of some notches, positive when turning up.
    fn notch(count: f32) -> Event {
        Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0.0, count),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }
    }

    /// Runs a frame and returns the distance that it moves.
    fn frame(wheel: &mut Wheel, index: usize, events: Vec<Event>) -> f32 {
        let time = Some(10.0 + index as f64 * FRAME);
        let mut input = RawInput { time, events, ..Default::default() };
        wheel.attend(&mut input);
        input.events.iter().fold(0.0, |sum, event| match event {
            Event::MouseWheel { delta, .. } => sum + delta.y,
            _ => sum,
        })
    }

    /// Turns the wheel down some notches, one each some frames, and returns what each frame moves
    /// until three seconds later.
    fn swipe(notches: usize, every: usize) -> Vec<f32> {
        let mut wheel = Wheel::default();
        (0..notches * every + 180)
            .map(|index| {
                let turns = index % every == 0 && index / every < notches;
                -frame(&mut wheel, index, if turns { vec![notch(-1.0)] } else { Vec::new() })
            })
            .collect()
    }

    /// Frames until the motion ends.
    fn length(moves: &[f32]) -> usize {
        moves.iter().rposition(|moved| *moved != 0.0).map_or(0, |last| last + 1)
    }

    #[test]
    fn a_notch_starts_and_ends_softly() {
        let moves = swipe(1, 1);
        let total: f32 = moves.iter().sum();
        assert!((total - STEP.start()).abs() < 0.1, "moves {total}");
        let fastest = moves.iter().copied().fold(0.0, f32::max);
        assert!(moves[0] > 0.0 && moves[0] < fastest * 0.75, "starts with {} of {fastest}", moves[0]);
        assert!(moves.iter().all(|moved| *moved >= 0.0), "goes back");
        assert!((15..30).contains(&length(&moves)), "takes {} frames", length(&moves));
    }

    #[test]
    fn a_fast_turn_goes_further_and_glides() {
        let (slow, fast) = (swipe(8, 12), swipe(8, 2));
        let (slow_total, fast_total): (f32, f32) = (slow.iter().sum(), fast.iter().sum());
        assert!((slow_total - 8.0 * STEP.start()).abs() < 1.0, "slow: {slow_total}");
        assert!(fast_total > slow_total * 1.5 && fast_total <= 8.0 * STEP.end(), "{fast_total}");
        let (slow_glide, fast_glide) = (length(&slow) - 7 * 12, length(&fast) - 7 * 2);
        assert!(fast_glide > slow_glide * 3 / 2, "{slow_glide} and {fast_glide} frames");
        assert!(fast_glide < 75, "glides for {fast_glide} frames");
        assert!(fast.iter().all(|moved| *moved >= 0.0), "goes back");
    }

    #[test]
    fn turning_back_answers_at_once() {
        let mut wheel = Wheel::default();
        for index in 0..10 {
            frame(&mut wheel, index, vec![notch(-1.0)]);
        }
        assert!(frame(&mut wheel, 10, vec![notch(1.0)]) > 0.0);
    }

    #[test]
    fn a_click_or_moving_away_stops_it() {
        let press = Event::PointerButton {
            pos: pos2(0.0, 0.0),
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        for event in [press, Event::PointerMoved(pos2(0.0, 300.0)), Event::PointerGone] {
            let mut wheel = Wheel::default();
            frame(&mut wheel, 0, vec![notch(-3.0)]);
            assert!(frame(&mut wheel, 1, Vec::new()) < 0.0);
            assert_eq!(frame(&mut wheel, 2, vec![event]), 0.0);
            assert_eq!(frame(&mut wheel, 3, Vec::new()), 0.0);
        }
    }

    #[test]
    fn the_notches_are_exact_and_taken_once() {
        let mut wheel = Wheel::default();
        frame(&mut wheel, 0, vec![notch(1.0), notch(1.0)]);
        assert_eq!(wheel.take_notches(), 2.0);
        assert_eq!(wheel.take_notches(), 0.0);
        frame(&mut wheel, 1, Vec::new());
        assert_eq!(wheel.take_notches(), 0.0);
    }
}
