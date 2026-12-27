//! Turns a downloaded song into an MP3 of 320 kbps, with LAME.

use super::tags::Tags;
use crate::model::Song;
use crate::player::decode::to_stereo;
use std::ffi::c_int;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// Bits per second of the compressed songs.
pub const BITRATE: u64 = 320_000;

/// Balance between speed and quality, from 0 (the best) to 9.
const QUALITY: c_int = 3;

/// Bytes that LAME can need besides 1.25 for each frame of sound.
const EXTRA_BYTES: usize = 7200;

/// Rates that an MP3 can have.
const RATES: [u32; 9] = [48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000];

/// Encoder of LAME.
#[repr(C)]
struct LameFlags {
    _private: [u8; 0],
}

// From `lame.h`. Most of them return a negative number when they fail.
unsafe extern "C" {
    fn lame_init() -> *mut LameFlags;
    fn lame_close(flags: *mut LameFlags) -> c_int;
    fn lame_set_in_samplerate(flags: *mut LameFlags, rate: c_int) -> c_int;
    fn lame_set_out_samplerate(flags: *mut LameFlags, rate: c_int) -> c_int;
    fn lame_set_num_channels(flags: *mut LameFlags, channels: c_int) -> c_int;
    fn lame_set_brate(flags: *mut LameFlags, kbps: c_int) -> c_int;
    fn lame_set_quality(flags: *mut LameFlags, quality: c_int) -> c_int;
    fn lame_set_mode(flags: *mut LameFlags, mode: c_int) -> c_int;
    fn lame_init_params(flags: *mut LameFlags) -> c_int;
    fn lame_encode_buffer_ieee_float(
        flags: *mut LameFlags,
        left: *const f32,
        right: *const f32,
        frames: c_int,
        output: *mut u8,
        size: c_int,
    ) -> c_int;
    fn lame_encode_flush(flags: *mut LameFlags, output: *mut u8, size: c_int) -> c_int;
    fn lame_get_lametag_frame(flags: *const LameFlags, output: *mut u8, size: usize) -> usize;
}

/// Encoder of one song.
struct Encoder {
    /// Never null.
    flags: *mut LameFlags,
    output: Vec<u8>,
}

impl Encoder {
    /// Prepares an encoder of constant bit rate.
    ///
    /// * `rate` - Frames per second of the sound; LAME converts it if an MP3 can't have it.
    /// * `is_mono` - Whether it has only one channel.
    fn new(rate: u32, is_mono: bool) -> Result<Self, String> {
        /// Values of `MPEG_mode`.
        const JOINT_STEREO: c_int = 1;
        const MONO: c_int = 3;
        let out_rate = match rate {
            rate if RATES.contains(&rate) => rate,
            rate if rate % 44_100 == 0 => 44_100,
            _ => 48_000,
        };
        // SAFETY: the encoder is used only if LAME could create it, and `drop` closes it.
        unsafe {
            let flags = lame_init();
            if flags.is_null() {
                return Err("no memory for the encoder".into());
            }
            let encoder = Self { flags, output: Vec::new() };
            let settings = [
                lame_set_in_samplerate(flags, rate as c_int),
                lame_set_out_samplerate(flags, out_rate as c_int),
                lame_set_num_channels(flags, if is_mono { 1 } else { 2 }),
                lame_set_mode(flags, if is_mono { MONO } else { JOINT_STEREO }),
                lame_set_brate(flags, (BITRATE / 1000) as c_int),
                lame_set_quality(flags, QUALITY),
                lame_init_params(flags),
            ];
            if settings.iter().any(|result| *result < 0) {
                return Err(format!("the encoder doesn't accept {rate} Hz"));
            }
            Ok(encoder)
        }
    }

    /// Encodes some sound; both sides must have the same length.
    fn encode(&mut self, left: &[f32], right: &[f32]) -> Result<&[u8], String> {
        assert_eq!(left.len(), right.len());
        self.output.resize(left.len() * 5 / 4 + EXTRA_BYTES, 0);
        let size = self.output.len() as c_int;
        // SAFETY: the lengths are the ones of the buffers, and there is room for the worst case.
        let written = unsafe {
            let (left_data, right_data) = (left.as_ptr(), right.as_ptr());
            let output = self.output.as_mut_ptr();
            let frames = left.len() as c_int;
            lame_encode_buffer_ieee_float(self.flags, left_data, right_data, frames, output, size)
        };
        self.written(written)
    }

    /// Gives the end of the song.
    fn finish(&mut self) -> Result<&[u8], String> {
        self.output.resize(EXTRA_BYTES, 0);
        let size = self.output.len() as c_int;
        // SAFETY: LAME writes at most the size of the buffer.
        let written = unsafe { lame_encode_flush(self.flags, self.output.as_mut_ptr(), size) };
        self.written(written)
    }

    /// Gives the first frame of the file, which tells the exact length of the song. It lets the
    /// players join it to the next one without a gap.
    fn header(&mut self) -> &[u8] {
        self.output.resize(EXTRA_BYTES, 0);
        let size = self.output.len();
        // SAFETY: LAME writes nothing if the buffer is too small, and returns the size it needs.
        let written = unsafe { lame_get_lametag_frame(self.flags, self.output.as_mut_ptr(), size) };
        &self.output[..if written > size { 0 } else { written }]
    }

    /// Part of the buffer that LAME has filled, or its error.
    fn written(&self, written: c_int) -> Result<&[u8], String> {
        let size = usize::try_from(written).map_err(|_| format!("encoder error {written}"))?;
        Ok(&self.output[..size])
    }
}

impl Drop for Encoder {
    /// Frees the encoder.
    fn drop(&mut self) {
        // SAFETY: it was created by LAME and nobody uses it afterwards.
        unsafe { lame_close(self.flags) };
    }
}

/// Compresses a song, keeping its tags and its cover.
///
/// * `file` - File to compress.
/// * `song` - What the server says about it, for the tags that the file doesn't have.
/// * `output` - File to write; it must be deleted if this fails.
/// * `progress` - Gets the percentage done, and returns false to stop.
///
/// Returns the size of the new file, or None if `progress` stopped it.
pub fn compress(
    file: &Path,
    song: &Song,
    output: &Path,
    mut progress: impl FnMut(u8) -> bool,
) -> Result<Option<u64>, String> {
    let text = |error: Error| error.to_string();
    let io = |error: std::io::Error| error.to_string();
    let source = Box::new(File::open(file).map_err(io)?);
    let stream = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = file.extension() {
        hint.with_extension(&extension.to_string_lossy());
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, stream, FormatOptions::default(), MetadataOptions::default())
        .map_err(text)?;
    let tags = Tags::read(&mut *format, song).to_id3();
    let track = format.default_track(TrackType::Audio).ok_or("no audio in the file")?;
    let (track_id, length) = (track.id, track.num_frames);
    let params = track.codec_params.as_ref().and_then(|params| params.audio());
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params.ok_or("unknown codec")?, &AudioDecoderOptions::default())
        .map_err(text)?;

    let mut output = BufWriter::new(File::create(output).map_err(io)?);
    output.write_all(&tags).map_err(io)?;
    let mut encoder: Option<(Encoder, u32, usize)> = None;
    let (mut samples, mut left, mut right) = (Vec::<f32>::new(), Vec::new(), Vec::new());
    let (mut done, mut last_percent) = (0_u64, None);
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) | Err(Error::ResetRequired) => break,
            Err(error) => return Err(text(error)),
        };
        if packet.track_id != track_id {
            continue;
        }
        // Unlike the player, it doesn't skip what is broken: the original is still good for
        // something, and it's going to be deleted.
        let decoded = decoder.decode(&packet).map_err(text)?;
        let (rate, channels) = (decoded.spec().rate(), decoded.spec().channels().count().max(1));
        decoded.copy_to_vec_interleaved(&mut samples);
        if encoder.is_none() {
            encoder = Some((Encoder::new(rate, channels == 1)?, rate, channels));
        }
        let (lame, first_rate, first_channels) = encoder.as_mut().expect("just created");
        if (*first_rate, *first_channels) != (rate, channels) {
            return Err("the sound changes in the middle of the song".into());
        }
        let frames = samples.len() / channels;
        let sound = if channels == 1 {
            lame.encode(&samples, &samples)?
        } else {
            let stereo = to_stereo(&samples, channels);
            left.clear();
            right.clear();
            let (frames, _) = stereo.as_chunks::<2>();
            left.extend(frames.iter().map(|frame| frame[0].clamp(-1.0, 1.0)));
            right.extend(frames.iter().map(|frame| frame[1].clamp(-1.0, 1.0)));
            lame.encode(&left, &right)?
        };
        output.write_all(sound).map_err(io)?;

        done += frames as u64;
        let known = song.duration * u64::from(rate) / 1000;
        let percent = (done * 100 / length.unwrap_or(known).max(1)).min(100) as u8;
        if last_percent != Some(percent) {
            last_percent = Some(percent);
            if !progress(percent) {
                return Ok(None);
            }
        }
    }
    let (mut encoder, rate, _) = encoder.ok_or("there is no sound in the file")?;
    if length.is_some_and(|length| done + u64::from(rate) < length) {
        return Err("the file is cut".into());
    }
    output.write_all(encoder.finish()?).map_err(io)?;
    let size = output.stream_position().map_err(io)?;
    // LAME left room for this frame at the start.
    output.seek(SeekFrom::Start(tags.len() as u64)).map_err(io)?;
    output.write_all(encoder.header()).map_err(io)?;
    output.into_inner().map_err(|error| error.to_string())?.sync_all().map_err(io)?;
    Ok(Some(size))
}
