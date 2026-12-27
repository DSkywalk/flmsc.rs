//! Decodes a song in its own thread and converts it to the rate of the sound card.

use super::source::SoundFile;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

/// Blocks of sound that can wait to be played (a few seconds).
const QUEUED_CHUNKS: usize = 48;

/// Frames converted each time.
const RESAMPLE_CHUNK: usize = 2048;

/// Corrupt pieces in a row that are skipped before giving up.
const MAX_DECODE_ERRORS: u32 = 50;

/// Extensions of the files that can't be decoded here; the server has to convert them.
const UNSUPPORTED: [&str; 9] = ["opus", "wma", "ape", "wv", "dsf", "dff", "mpc", "tta", "shn"];

/// What a decoder sends: stereo sound with left and right samples in turns, or why it stopped.
pub type Chunk = Result<Vec<f32>, String>;

/// Tells whether the app can decode a file by its extension.
pub fn is_supported(extension: &str) -> bool {
    !UNSUPPORTED.contains(&extension.to_lowercase().as_str())
}

/// Starts decoding a file.
///
/// * `file` - File, maybe still downloading.
/// * `extension` - Its extension, as a hint of its format.
/// * `start_ms` - Point to start from.
/// * `out_rate` - Frames per second of the sound card.
///
/// Returns the sound in order; the channel closes at the end of the song. Dropping it stops the
/// decoder.
pub fn start(file: SoundFile, extension: String, start_ms: u64, out_rate: u32) -> Receiver<Chunk> {
    let (sender, receiver) = sync_channel(QUEUED_CHUNKS);
    thread::Builder::new()
        .name("audio-decode".into())
        .spawn(move || {
            if let Err(error) = decode(&file, &extension, start_ms, out_rate, &sender) {
                // Nobody listens any more if the song was changed.
                _ = sender.send(Err(error));
            }
        })
        .expect("can't create a thread");
    receiver
}

/// Decodes the whole song; returns early without error if nobody is listening.
fn decode(
    file: &SoundFile,
    extension: &str,
    start_ms: u64,
    out_rate: u32,
    sender: &SyncSender<Chunk>,
) -> Result<(), String> {
    let text = |error: Error| error.to_string();
    let reader = file.reader().map_err(|error| error.to_string())?;
    let stream = MediaSourceStream::new(reader, Default::default());
    let mut hint = Hint::new();
    hint.with_extension(extension);
    let mut format: Box<dyn FormatReader> = symphonia::default::get_probe()
        .probe(&hint, stream, FormatOptions::default(), MetadataOptions::default())
        .map_err(text)?;
    let track = format.default_track(TrackType::Audio).ok_or("no audio in the file")?;
    let track_id = track.id;
    let time_base = track.time_base;
    let params = track.codec_params.as_ref().and_then(|params| params.audio());
    let mut decoder: Box<dyn AudioDecoder> = symphonia::default::get_codecs()
        .make_audio_decoder(params.ok_or("unknown codec")?, &AudioDecoderOptions::default())
        .map_err(text)?;

    // Seconds of sound to drop, because a jump lands on the packet before the asked point.
    let mut skip_seconds = 0.0;
    if start_ms > 0 {
        let time = Time::try_from_secs_f64(start_ms as f64 / 1000.0).unwrap_or_default();
        let to = SeekTo::Time { time, track_id: Some(track_id) };
        let landed = format.seek(SeekMode::Accurate, to).map_err(text)?;
        decoder.reset();
        if let Some(base) = time_base {
            let seconds = |ts| base.calc_time_saturating(ts).as_secs_f64();
            skip_seconds = (seconds(landed.required_ts) - seconds(landed.actual_ts)).max(0.0);
        }
    }

    let mut output: Option<Converter> = None;
    let mut raw: Vec<f32> = Vec::new();
    let mut errors = 0;
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) | Err(Error::ResetRequired) => break,
            Err(error) => return Err(error.to_string()),
        };
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(Error::DecodeError(_) | Error::IoError(_)) if errors < MAX_DECODE_ERRORS => {
                errors += 1;
                continue;
            }
            Err(error) => return Err(error.to_string()),
        };
        errors = 0;
        let rate = decoded.spec().rate();
        let channels = decoded.spec().channels().count().max(1);
        decoded.copy_to_vec_interleaved(&mut raw);

        let mut sound = to_stereo(&raw, channels);
        if skip_seconds > 0.0 {
            let frames = ((skip_seconds * f64::from(rate)).round() as usize).min(sound.len() / 2);
            sound.drain(..frames * 2);
            skip_seconds -= frames as f64 / f64::from(rate);
            if sound.is_empty() {
                continue;
            }
            skip_seconds = 0.0;
        }
        if output.as_ref().is_none_or(|converter| converter.in_rate != rate) {
            output = Some(Converter::new(rate, out_rate)?);
        }
        let sound = output.as_mut().expect("just created").convert(sound)?;
        if !sound.is_empty() && sender.send(Ok(sound)).is_err() {
            return Ok(());
        }
    }
    if let Some(converter) = output {
        // Nobody listens any more if the song was changed.
        _ = sender.send(Ok(converter.finish()?));
    }
    Ok(())
}

/// Converts any number of channels to stereo, keeping the volume of the centre and the rears.
pub fn to_stereo(samples: &[f32], channels: usize) -> Vec<f32> {
    /// Half of the power: how much of the centre and rear channels goes to each side.
    const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;
    match channels {
        1 => samples.iter().flat_map(|&sample| [sample, sample]).collect(),
        2 => samples.to_vec(),
        _ => samples
            .chunks_exact(channels)
            .flat_map(|frame| {
                let at = |index: usize| frame.get(index).copied().unwrap_or(0.0);
                let (centre, left, right) = match channels {
                    3 => (at(2), 0.0, 0.0),
                    4 => (0.0, at(2), at(3)),
                    _ => (at(2), at(channels - 2), at(channels - 1)),
                };
                [at(0) + HALF * (centre + left), at(1) + HALF * (centre + right)]
            })
            .collect(),
    }
}

/// Converts stereo sound from the rate of the file to the rate of the sound card.
struct Converter {
    in_rate: u32,
    /// None when both rates are equal.
    resampler: Option<Fft<f32>>,
    /// Sound waiting to complete a block.
    pending: Vec<f32>,
    /// Silent frames that the resampler adds at the start, still to be dropped.
    delay: usize,
    /// Frames received and produced, to give back exactly the length of the song.
    received: usize,
    produced: usize,
    ratio: f64,
}

impl Converter {
    /// Prepares the conversion between two rates.
    fn new(in_rate: u32, out_rate: u32) -> Result<Self, String> {
        let resampler = if in_rate == out_rate {
            None
        } else {
            let (from, to) = (in_rate as usize, out_rate as usize);
            let created = Fft::<f32>::new(from, to, RESAMPLE_CHUNK, 2, FixedSync::Input);
            Some(created.map_err(|error| error.to_string())?)
        };
        Ok(Self {
            in_rate,
            delay: resampler.as_ref().map_or(0, Resampler::output_delay),
            resampler,
            pending: Vec::new(),
            received: 0,
            produced: 0,
            ratio: f64::from(out_rate) / f64::from(in_rate),
        })
    }

    /// Converts the sound received so far; what doesn't fill a block waits for the next call.
    fn convert(&mut self, sound: Vec<f32>) -> Result<Vec<f32>, String> {
        let Some(size) = self.resampler.as_ref().map(Resampler::input_frames_next) else {
            return Ok(sound);
        };
        self.received += sound.len() / 2;
        self.pending.extend(sound);
        let mut output = Vec::new();
        let mut used = 0;
        while self.pending.len() - used >= size * 2 {
            let block = self.pending[used..used + size * 2].to_vec();
            self.process(&block, size, &mut output)?;
            used += size * 2;
        }
        self.pending.drain(..used);
        Ok(output)
    }

    /// Converts one block, of which only `frames` are sound, and adds the result to `output`.
    fn process(&mut self, block: &[f32], frames: usize, output: &mut Vec<f32>) -> Result<(), String> {
        let Some(resampler) = &mut self.resampler else {
            return Ok(());
        };
        let size = block.len() / 2;
        let capacity = resampler.output_frames_max();
        let mut converted = vec![0.0; capacity * 2];
        let input = InterleavedSlice::new(block, 2, size).map_err(|e| e.to_string())?;
        let mut target =
            InterleavedSlice::new_mut(&mut converted, 2, capacity).map_err(|e| e.to_string())?;
        let indexing = Indexing {
            partial_len: (frames < size).then_some(frames),
            ..Indexing::default()
        };
        let (_, written) = resampler
            .process_into_buffer(&input, &mut target, Some(&indexing))
            .map_err(|error| error.to_string())?;
        let skipped = self.delay.min(written);
        self.delay -= skipped;
        self.produced += written - skipped;
        output.extend_from_slice(&converted[skipped * 2..written * 2]);
        Ok(())
    }

    /// Gives back the end of the song.
    fn finish(mut self) -> Result<Vec<f32>, String> {
        let Some(size) = self.resampler.as_ref().map(Resampler::input_frames_next) else {
            return Ok(Vec::new());
        };
        let total = (self.received as f64 * self.ratio).round() as usize;
        let mut output = Vec::new();
        let mut block = std::mem::take(&mut self.pending);
        let mut frames = block.len() / 2;
        while self.produced < total {
            let before = self.produced;
            block.resize(size * 2, 0.0);
            self.process(&block, frames, &mut output)?;
            block.clear();
            frames = 0;
            if self.produced == before && self.delay == 0 {
                break;
            }
        }
        let extra = self.produced.saturating_sub(total);
        output.truncate(output.len().saturating_sub(extra * 2));
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_mono_and_surround_to_stereo() {
        assert_eq!(to_stereo(&[0.5, 1.0], 1), [0.5, 0.5, 1.0, 1.0]);
        assert_eq!(to_stereo(&[0.1, 0.2, 0.0, 0.0, 0.0, 0.0], 6), [0.1, 0.2]);
    }

    #[test]
    fn changes_the_rate_without_changing_the_length_nor_the_sound() {
        let tone = |rate: f64, frame: usize| {
            (frame as f64 / rate * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.5
        };
        let mut converter = Converter::new(44_100, 48_000).unwrap();
        let input: Vec<f32> = (0..44_100).flat_map(|i| [tone(44_100.0, i); 2]).collect();
        let mut output = Vec::new();
        for part in input.chunks(1000) {
            output.extend(converter.convert(part.to_vec()).unwrap());
        }
        output.extend(converter.finish().unwrap());
        assert_eq!(output.len() / 2, 48_000);
        for frame in 2_000..46_000 {
            let expected = tone(48_000.0, frame);
            assert!((output[frame * 2] - expected).abs() < 0.01, "frame {frame}");
        }
    }

    #[test]
    fn knows_what_the_server_has_to_convert() {
        assert!(is_supported("FLAC"));
        assert!(!is_supported("Opus"));
    }
}
