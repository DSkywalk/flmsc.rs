//! Tags of the compressed songs: the ones of the original file, written at the start of the MP3.

use crate::model::Song;
use symphonia::core::formats::FormatReader;
use symphonia::core::meta::{StandardTag, StandardVisualKey, Tag, Visual};

/// What is written in the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub year: String,
    pub track: String,
    pub disc: String,
    /// Picture as it was in the file, JPEG or PNG.
    pub cover: Option<Vec<u8>>,
}

impl Tags {
    /// Reads the tags of a file; what it doesn't have is taken from the server's data.
    pub fn read(format: &mut dyn FormatReader, song: &Song) -> Self {
        let mut tags = Self::default();
        let mut metadata = format.metadata();
        // A file can have several groups of tags; the last one is kept inside.
        while let Some(group) = metadata.pop() {
            tags.add(&group.media.tags, &group.media.visuals);
            group.per_track.iter().for_each(|t| tags.add(&t.metadata.tags, &t.metadata.visuals));
        }
        if let Some(group) = metadata.current() {
            tags.add(&group.media.tags, &group.media.visuals);
            group.per_track.iter().for_each(|t| tags.add(&t.metadata.tags, &t.metadata.visuals));
        }
        let number = |value: u32| {
            if value > 0 { value.to_string() } else { String::new() }
        };
        for (field, known) in [
            (&mut tags.title, song.name.clone()),
            (&mut tags.artist, song.artist.clone()),
            (&mut tags.album, song.album.clone()),
            (&mut tags.album_artist, song.album_artist.clone()),
            (&mut tags.track, number(song.track)),
            (&mut tags.disc, number(song.disc)),
        ] {
            if field.is_empty() {
                *field = known;
            }
        }
        tags
    }

    /// Adds a group of tags, without changing what is already known.
    fn add(&mut self, tags: &[Tag], visuals: &[Visual]) {
        let mut found = Self::default();
        for tag in tags.iter().filter_map(|tag| tag.std.as_ref()) {
            use StandardTag as T;
            let (field, value) = match tag {
                T::TrackTitle(text) => (&mut found.title, text.to_string()),
                T::Artist(text) => (&mut found.artist, text.to_string()),
                T::Album(text) => (&mut found.album, text.to_string()),
                T::AlbumArtist(text) => (&mut found.album_artist, text.to_string()),
                T::Genre(text) => (&mut found.genre, text.to_string()),
                T::TrackNumber(number) => (&mut found.track, number.to_string()),
                T::DiscNumber(number) => (&mut found.disc, number.to_string()),
                T::ReleaseYear(year) | T::RecordingYear(year) => {
                    (&mut found.year, year.to_string())
                }
                T::ReleaseDate(date) | T::RecordingDate(date) => (&mut found.year, year_of(date)),
                _ => continue,
            };
            let value = value.trim();
            if field.is_empty() {
                *field = value.to_owned();
            } else if matches!(tag, T::Artist(_) | T::AlbumArtist(_) | T::Genre(_)) {
                // Some formats write each artist apart.
                *field = format!("{field}; {value}");
            }
        }
        let is_front = |visual: &&Visual| visual.usage == Some(StandardVisualKey::FrontCover);
        let cover = visuals.iter().find(is_front).or(visuals.first());
        found.cover = cover.map(|visual| visual.data.to_vec());

        for (field, value) in [
            (&mut self.title, found.title),
            (&mut self.artist, found.artist),
            (&mut self.album, found.album),
            (&mut self.album_artist, found.album_artist),
            (&mut self.genre, found.genre),
            (&mut self.year, found.year),
            (&mut self.track, found.track),
            (&mut self.disc, found.disc),
        ] {
            if field.is_empty() {
                *field = value;
            }
        }
        if self.cover.is_none() {
            self.cover = found.cover;
        }
    }

    /// Builds an ID3v2.3 tag, which goes before the sound.
    pub fn to_id3(&self) -> Vec<u8> {
        let mut frames = Vec::new();
        for (id, text) in [
            (b"TIT2", &self.title),
            (b"TPE1", &self.artist),
            (b"TALB", &self.album),
            (b"TPE2", &self.album_artist),
            (b"TCON", &self.genre),
            (b"TYER", &self.year),
            (b"TRCK", &self.track),
            (b"TPOS", &self.disc),
        ] {
            if !text.trim().is_empty() {
                // UTF-16 with its mark, which every player reads.
                let mut body = vec![1, 0xFF, 0xFE];
                body.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
                add_frame(&mut frames, id, &body);
            }
        }
        if let Some(cover) = &self.cover {
            let is_png = cover.starts_with(b"\x89PNG");
            let kind: &[u8] = if is_png { b"image/png" } else { b"image/jpeg" };
            // Encoding, type of file, front cover and an empty description.
            let body = [&[0], kind, &[0, 3, 0], cover].concat();
            add_frame(&mut frames, b"APIC", &body);
        }
        let size = frames.len();
        let mut tag = b"ID3\x03\x00\x00".to_vec();
        // Each byte of the size has only 7 bits.
        tag.extend([21, 14, 7, 0].map(|bits| (size >> bits & 0x7F) as u8));
        tag.extend(frames);
        tag
    }
}

/// Adds a frame of an ID3v2.3 tag.
fn add_frame(frames: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
    frames.extend(id);
    frames.extend((body.len() as u32).to_be_bytes());
    frames.extend([0, 0]);
    frames.extend(body);
}

/// Finds the year of a date: its first four digits together.
fn year_of(date: &str) -> String {
    let is_year = |part: &&str| part.len() == 4 && *part != "0000";
    date.split(|c: char| !c.is_ascii_digit()).find(is_year).unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_year_of_a_date() {
        assert_eq!(year_of("2003-05-01"), "2003");
        assert_eq!(year_of("01/05/1999"), "1999");
        assert_eq!(year_of("0000"), "");
    }

    #[test]
    fn the_size_of_the_tag_is_right() {
        let tags = Tags { cover: Some(vec![7; 300]), ..Tags::default() };
        let tag = tags.to_id3();
        let size = tag[6..10].iter().fold(0, |size, byte| size << 7 | usize::from(*byte));
        assert_eq!(size, tag.len() - 10);
    }
}
