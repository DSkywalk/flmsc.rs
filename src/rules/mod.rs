//! Rules shared with the Android app: what is hidden, what is recommended and how the DJ chooses.

pub mod album_texts;
pub mod auto_dj;
pub mod home;
pub mod playlist_groups;
pub mod quality;
pub mod radio_mix;
pub mod random;
pub mod special_albums;
pub mod tops;

use crate::model::Song;

/// Where the DJ and the radios get their candidate songs from (the server, or fakes in the tests).
///
/// A source that can't answer returns no songs.
pub trait SongSource: Sync {
    /// Random songs of an album.
    fn album_songs(&self, album_id: &str, limit: usize) -> Vec<Song>;
    /// Random songs of an artist.
    fn artist_songs(&self, artist_id: &str, limit: usize) -> Vec<Song>;
    /// Random songs of a genre.
    fn genre_songs(&self, genre: &str, limit: usize) -> Vec<Song>;
    /// Random songs of the whole library.
    fn library_songs(&self, limit: usize) -> Vec<Song>;
    /// Songs similar to another one, according to the server.
    fn similar_songs(&self, song_id: &str, limit: usize) -> Vec<Song>;
}

#[cfg(test)]
pub mod tests_support {
    //! Song builders and a fake source for the tests of the rules.

    use super::SongSource;
    use crate::model::{Named, Song};

    /// Builds a song with only the fields the rules read.
    pub fn song(id: &str) -> Song {
        Song {
            id: id.into(),
            name: format!("Song {id}"),
            album: "Album".into(),
            album_id: "album".into(),
            artist: format!("Artist {id}"),
            artists: vec![Named {
                id: format!("artist-{id}"),
                name: format!("Artist {id}"),
            }],
            genres: vec![Named {
                id: "rock".into(),
                name: "Rock".into(),
            }],
            ..Song::default()
        }
    }

    /// Builds `count` songs whose ids start with `prefix`, changed by `edit`.
    pub fn songs(prefix: &str, count: usize, edit: impl Fn(&mut Song)) -> Vec<Song> {
        (0..count)
            .map(|i| {
                let mut item = song(&format!("{prefix}{i}"));
                edit(&mut item);
                item
            })
            .collect()
    }

    /// Counts the songs whose id starts with `prefix`.
    pub fn count(songs: &[Song], prefix: &str) -> usize {
        songs.iter().filter(|s| s.id.starts_with(prefix)).count()
    }

    /// Source that answers with fixed lists, whatever is asked.
    #[derive(Default)]
    pub struct FakeSource {
        pub album: Vec<Song>,
        pub artist: Vec<Song>,
        pub genre: Vec<Song>,
        pub library: Vec<Song>,
        pub similar: Vec<Song>,
    }

    impl SongSource for FakeSource {
        fn album_songs(&self, _: &str, _: usize) -> Vec<Song> {
            self.album.clone()
        }
        fn artist_songs(&self, _: &str, _: usize) -> Vec<Song> {
            self.artist.clone()
        }
        fn genre_songs(&self, _: &str, _: usize) -> Vec<Song> {
            self.genre.clone()
        }
        fn library_songs(&self, _: usize) -> Vec<Song> {
            self.library.clone()
        }
        fn similar_songs(&self, _: &str, _: usize) -> Vec<Song> {
            self.similar.clone()
        }
    }
}
