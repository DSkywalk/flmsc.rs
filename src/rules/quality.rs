//! Sound quality of the songs, measured and written like in the Android app.

use crate::model::Song;

/// Files that keep the whole sound.
const LOSSLESS: [&str; 9] = ["flac", "alac", "wav", "aif", "aiff", "ape", "wv", "dsf", "dff"];

/// Kilobits per second of the songs compressed on this computer.
const COMPRESSED_RATE: u32 = 320;

/// Mark of a song or an album.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// The whole sound, better than a CD: more than 16 bits or 48 kHz.
    High,
    /// The whole sound, like a CD.
    Cd,
    /// Something was lost: MP3, AAC...
    Low,
}

impl Quality {
    /// Quality of a file of the server; None if there isn't enough data to tell.
    pub fn of(song: &Song) -> Option<Self> {
        let is_lossless =
            LOSSLESS.contains(&song.container.to_lowercase().as_str()) || song.bit_depth > 0;
        if song.container.is_empty() && song.bit_depth == 0 {
            None
        } else if !is_lossless {
            Some(Self::Low)
        } else if song.bit_depth > 16 || song.sample_rate > 48_000 {
            Some(Self::High)
        } else {
            // The queues and downloads saved by older versions don't have the measures.
            (song.sample_rate > 0).then_some(Self::Cd)
        }
    }

    /// Quality that most songs of an album have.
    pub fn of_album(songs: &[Song]) -> Option<Self> {
        let all: Vec<Self> = songs.iter().filter_map(Self::of).collect();
        let count = |quality: Self| all.iter().filter(|other| **other == quality).count();
        let mut best = *all.first()?;
        for quality in &all {
            if count(*quality) > count(best) {
                best = *quality;
            }
        }
        Some(best)
    }
}

/// Measures of a song: "24/96kHz 46ƒb". Each ƒb is 100 kbps.
///
/// * `is_compressed` - It was compressed on this computer, so it's now an MP3.
pub fn describe(song: &Song, is_compressed: bool) -> String {
    let (mut rate, mut bits, mut speed) = (song.sample_rate, song.bit_depth, song.bit_rate);
    if is_compressed {
        // MP3 only has these rates; others are converted.
        if rate > 48_000 {
            rate = if rate.is_multiple_of(44_100) { 44_100 } else { 48_000 };
        }
        (bits, speed) = (0, COMPRESSED_RATE);
    }
    // What has lost something is decoded to 16 bits.
    let bits = if bits > 0 { bits } else { 16 };
    let mut parts = Vec::new();
    if rate > 0 {
        parts.push(format!("{bits}/{}kHz", rate / 1000));
    }
    if speed > 0 {
        parts.push(format!("{}ƒb", (speed / 100).max(1)));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Song with only its measures.
    fn song(container: &str, bit_depth: u32, sample_rate: u32, bit_rate: u32) -> Song {
        Song { container: container.into(), bit_depth, sample_rate, bit_rate, ..Song::default() }
    }

    #[test]
    fn marks_the_songs_like_android() {
        assert_eq!(Quality::of(&song("FLAC", 24, 44_100, 1500)), Some(Quality::High));
        assert_eq!(Quality::of(&song("flac", 16, 96_000, 1500)), Some(Quality::High));
        assert_eq!(Quality::of(&song("flac", 16, 48_000, 900)), Some(Quality::Cd));
        assert_eq!(Quality::of(&song("mp3", 0, 44_100, 320)), Some(Quality::Low));
        assert_eq!(Quality::of(&song("m4a", 16, 44_100, 800)), Some(Quality::Cd));
        assert_eq!(Quality::of(&song("flac", 0, 0, 0)), None);
        assert_eq!(Quality::of(&Song::default()), None);
    }

    #[test]
    fn an_album_has_the_mark_of_most_of_its_songs() {
        let (low, cd) = (song("mp3", 0, 44_100, 320), song("flac", 16, 44_100, 900));
        assert_eq!(Quality::of_album(&[low.clone(), cd.clone(), cd]), Some(Quality::Cd));
        assert_eq!(Quality::of_album(&[]), None);
    }

    #[test]
    fn writes_the_measures_like_android() {
        assert_eq!(describe(&song("flac", 24, 96_000, 4630), false), "24/96kHz 46ƒb");
        assert_eq!(describe(&song("mp3", 0, 44_100, 64), false), "16/44kHz 1ƒb");
        assert_eq!(describe(&song("flac", 24, 88_200, 2900), true), "16/44kHz 3ƒb");
        assert_eq!(describe(&song("flac", 24, 192_000, 2900), true), "16/48kHz 3ƒb");
        assert_eq!(describe(&song("flac", 0, 0, 0), false), "");
    }
}
