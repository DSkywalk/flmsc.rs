//! Equalizer of five bands, for the sound that goes to the sound card.

use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

/// Number of bands.
pub const BANDS: usize = 5;

/// Middle of each band, in Hz. There are two octaves between them.
const CENTERS: [f64; BANDS] = [60.0, 250.0, 1_000.0, 4_000.0, 16_000.0];

/// Width of a band that covers two octaves.
const Q: f64 = 0.667;

/// Largest change of a band, in dB.
pub const MAX_GAIN: i8 = 10;

/// Frames between two steps of a change, and how fast it goes, in dB for each second.
const STEP_FRAMES: u32 = 64;
const SPEED: f64 = 100.0;

/// What a filter can still have inside, relative to the full volume, when it's put away.
const SILENCE: f64 = 1e-6;

/// Seconds that the limiter takes to give back all the volume.
const RELEASE: f32 = 0.3;

/// Settings that are ready to use, and the one of the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    /// The sound as it is.
    Flat,
    Bass,
    Voices,
    Classical,
    Rock,
    /// What the user did by hand.
    Own,
}

impl Preset {
    /// All of them, in the order in which they are offered.
    const ALL: [Self; 6] =
        [Self::Flat, Self::Bass, Self::Voices, Self::Classical, Self::Rock, Self::Own];

    /// Name for the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Plano",
            Self::Bass => "Graves",
            Self::Voices => "Voces",
            Self::Classical => "Clásica",
            Self::Rock => "Rock",
            Self::Own => "Tu ajuste",
        }
    }

    /// Change of each band, in dB.
    ///
    /// * `own` - What the user did by hand.
    pub fn gains(self, own: [i8; BANDS]) -> [i8; BANDS] {
        match self {
            Self::Flat => [0; BANDS],
            Self::Bass => [7, 4, 0, 0, 0],
            Self::Voices => [-3, 0, 4, 3, 0],
            Self::Classical => [3, 1, 0, 2, 4],
            Self::Rock => [5, 2, -2, 3, 5],
            Self::Own => own,
        }
    }

    /// The one that is some places after this one, going around.
    pub fn moved(self, places: isize) -> Self {
        let index = Self::ALL.iter().position(|preset| *preset == self).unwrap_or(0) as isize;
        Self::ALL[(index + places).rem_euclid(Self::ALL.len() as isize) as usize]
    }
}

/// Filter that raises or lowers the frequencies around one: the «peaking EQ» of the Audio EQ
/// Cookbook, by Robert Bristow-Johnson.
#[derive(Clone, Copy, Default)]
struct Filter {
    /// Factors of the last three inputs and of the last two outputs.
    input: [f64; 3],
    output: [f64; 2],
    /// What the last frames leave for the next ones, in each channel.
    left: [[f64; 2]; 2],
}

impl Filter {
    /// Changes the frequency and the gain without a jump in the sound.
    ///
    /// * `center` - In Hz.
    /// * `gain` - In dB.
    fn set(&mut self, center: f64, gain: f64, rate: f64) {
        let amplitude = 10.0_f64.powf(gain / 40.0);
        let (sin, cos) = (TAU * center / rate).sin_cos();
        let alpha = sin / (2.0 * Q);
        let whole = 1.0 + alpha / amplitude;
        let side = -2.0 * cos / whole;
        let ends = [1.0 + alpha * amplitude, 1.0 - alpha * amplitude].map(|value| value / whole);
        self.input = [ends[0], side, ends[1]];
        self.output = [side, (1.0 - alpha / amplitude) / whole];
    }

    /// Passes a sample of a channel.
    fn pass(&mut self, sample: f64, channel: usize) -> f64 {
        let left = &mut self.left[channel];
        let result = self.input[0] * sample + left[0];
        left[0] = self.input[1] * sample - self.output[0] * result + left[1];
        left[1] = self.input[2] * sample - self.output[1] * result;
        result
    }

    /// Whether nothing would be heard of what it has inside.
    fn is_quiet(&self) -> bool {
        self.left.iter().flatten().all(|value| value.abs() < SILENCE)
    }
}

/// The equalizer, with a limiter so that a raised band doesn't distort at full volume.
pub struct Equalizer {
    rate: f64,
    filters: [Filter; BANDS],
    /// Gains now and the ones they are going to, in dB.
    gains: [f64; BANDS],
    wanted: [f64; BANDS],
    /// Frames until the next step of a change.
    wait: u32,
    /// Whether the sound goes through the filters.
    is_on: bool,
    /// What the limiter multiplies the sound by.
    limit: f32,
}

impl Equalizer {
    /// Creates it for the frames per second of a sound card, with every band at 0.
    pub fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate),
            filters: Default::default(),
            gains: [0.0; BANDS],
            wanted: [0.0; BANDS],
            wait: 0,
            is_on: false,
            limit: 1.0,
        }
    }

    /// Changes the gains, in dB; the sound gets there little by little.
    pub fn set(&mut self, gains: [i8; BANDS]) {
        self.wanted = gains.map(f64::from);
        self.is_on |= self.wanted != self.gains;
    }

    /// Moves the gains a step, and turns itself off when it has nothing to do.
    fn step(&mut self) {
        let most = SPEED * f64::from(STEP_FRAMES) / self.rate;
        for (index, filter) in self.filters.iter_mut().enumerate() {
            let gain = &mut self.gains[index];
            *gain += (self.wanted[index] - *gain).clamp(-most, most);
            // A sound card with few frames per second doesn't have the highest notes.
            let can_sound = CENTERS[index] < self.rate * 0.45;
            filter.set(CENTERS[index], if can_sound { *gain } else { 0.0 }, self.rate);
        }
        let is_flat = self.gains == [0.0; BANDS] && self.wanted == [0.0; BANDS];
        if is_flat && self.filters.iter().all(Filter::is_quiet) {
            self.filters = Default::default();
            self.is_on = false;
        }
    }

    /// Changes a frame, the left channel and the right one. With every band at 0 it stays the same.
    pub fn apply(&mut self, frame: [f32; 2]) -> [f32; 2] {
        if !self.is_on {
            return frame;
        }
        if self.wait == 0 {
            self.step();
            self.wait = STEP_FRAMES;
            if !self.is_on {
                self.wait = 0;
                return frame;
            }
        }
        self.wait -= 1;
        let mut channel = 0;
        frame.map(|sample| {
            let pass = |sample, filter: &mut Filter| filter.pass(sample, channel);
            let result = self.filters.iter_mut().fold(f64::from(sample), pass);
            channel += 1;
            result as f32
        })
    }

    /// Lowers a frame, already with its volume, that the sound card would cut.
    pub fn limit(&mut self, frame: [f32; 2]) -> [f32; 2] {
        if !self.is_on && self.limit >= 1.0 {
            return frame;
        }
        self.limit = (self.limit + 1.0 / (RELEASE * self.rate as f32)).min(1.0);
        let peak = frame[0].abs().max(frame[1].abs());
        if peak * self.limit > 1.0 {
            self.limit = 1.0 / peak;
        }
        frame.map(|sample| sample * self.limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// A tone of a frequency in the left channel, with silence in the right one.
    fn tone(frequency: f64, rate: u32, frames: usize) -> impl Iterator<Item = [f32; 2]> {
        (0..frames).map(move |frame| {
            [(TAU * frequency * frame as f64 / f64::from(rate)).sin() as f32 * 0.25, 0.0]
        })
    }

    /// Change of a tone in dB, once the equalizer has settled.
    fn change(gains: [i8; BANDS], frequency: f64, rate: u32) -> f64 {
        let mut equalizer = Equalizer::new(rate);
        equalizer.set(gains);
        let second = rate as usize;
        let power = |sound: &[[f32; 2]]| {
            sound.iter().map(|frame| f64::from(frame[0]).powi(2)).sum::<f64>()
        };
        let before: Vec<_> = tone(frequency, rate, second * 2).collect();
        let after: Vec<_> = before.iter().map(|frame| equalizer.apply(*frame)).collect();
        assert!(after.iter().all(|frame| frame[1] == 0.0));
        10.0 * (power(&after[second..]) / power(&before[second..])).log10()
    }

    #[test]
    fn changes_each_band_what_it_says() {
        for rate in [44_100, 48_000, 96_000] {
            for (band, center) in CENTERS.into_iter().enumerate() {
                for gain in [-10, 4, 10] {
                    let mut gains = [0; BANDS];
                    gains[band] = gain;
                    let result = change(gains, center, rate);
                    assert!((result - f64::from(gain)).abs() < 0.1, "{center} Hz, {gain}: {result}");
                    // Two bands away there is almost nothing.
                    let far = CENTERS[(band + 2) % BANDS];
                    assert!(change(gains, far, rate).abs() < 1.0, "{center} Hz at {far}");
                }
            }
        }
    }

    #[test]
    fn has_no_holes_between_the_bands() {
        for frequency in [60.0, 125.0, 500.0, 2_000.0, 8_000.0] {
            let result = change([6; BANDS], frequency, RATE);
            // The highest band is narrower, next to the end of what the sound card has.
            assert!((4.0..10.0).contains(&result), "{frequency} Hz: {result}");
        }
    }

    #[test]
    fn leaves_the_sound_as_it_is_when_it_is_flat() {
        let mut equalizer = Equalizer::new(RATE);
        let is_same = |equalizer: &mut Equalizer| {
            tone(440.0, RATE, 480).all(|frame| {
                let louder = frame.map(|sample| sample * 5.0);
                equalizer.apply(frame) == frame && equalizer.limit(louder) == louder
            })
        };
        assert!(is_same(&mut equalizer));
        equalizer.set(Preset::Rock.gains([0; BANDS]));
        assert!(!is_same(&mut equalizer));
        equalizer.set([0; BANDS]);
        tone(440.0, RATE, RATE as usize).for_each(|frame| _ = equalizer.apply(frame));
        tone(440.0, RATE, RATE as usize).for_each(|frame| _ = equalizer.limit(frame));
        assert!(!equalizer.is_on && is_same(&mut equalizer));
    }

    #[test]
    fn changes_without_clicks() {
        let mut equalizer = Equalizer::new(RATE);
        let mut last = 0.0;
        for (number, frame) in tone(100.0, RATE, RATE as usize * 2).enumerate() {
            match number {
                10_000 => equalizer.set([10; BANDS]),
                40_000 => equalizer.set([-10; BANDS]),
                70_000 => equalizer.set([0; BANDS]),
                _ => {}
            }
            let [sample, _] = equalizer.apply(frame);
            // The steepest part of the loudest tone.
            assert!((sample - last).abs() < 0.03, "{number}: {last} to {sample}");
            last = sample;
        }
    }

    #[test]
    fn never_goes_over_the_full_volume() {
        let mut equalizer = Equalizer::new(RATE);
        equalizer.set([10; BANDS]);
        for frame in tone(60.0, RATE, RATE as usize) {
            let raised = equalizer.apply(frame.map(|sample| sample * 4.0));
            let [left, _] = equalizer.limit(raised);
            assert!(left.abs() <= 1.0 + 1e-6, "{left}");
        }
    }

    #[test]
    fn works_with_the_few_frames_of_a_headset() {
        let mut equalizer = Equalizer::new(16_000);
        equalizer.set([10; BANDS]);
        let sound = tone(1_000.0, 16_000, 32_000).map(|frame| equalizer.apply(frame)[0]);
        assert!(sound.into_iter().all(|sample| sample.abs() < 2.0));
    }

    #[test]
    fn goes_around_the_settings() {
        assert_eq!(Preset::Flat.moved(-1), Preset::Own);
        assert_eq!(Preset::Own.moved(1), Preset::Flat);
        assert_eq!(Preset::Bass.moved(1), Preset::Voices);
        assert_eq!(Preset::Own.gains([1, 2, 3, 4, 5]), [1, 2, 3, 4, 5]);
        for preset in Preset::ALL {
            assert!(preset.gains([0; BANDS]).iter().all(|gain| gain.abs() <= MAX_GAIN));
        }
    }
}
