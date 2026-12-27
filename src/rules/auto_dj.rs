//! Automatic DJ: chooses what plays when the queue is running out.

use super::SongSource;
use super::random::shuffled;
use super::special_albums::{is_special_album, song_key, song_moods};
use crate::model::Song;
use std::cell::OnceCell;
use std::collections::HashSet;

/// The DJ adds songs when fewer upcoming tracks than this remain.
pub const DJ_MIN_REMAINING: usize = 3;

/// Songs added each time.
pub const DJ_BATCH_SIZE: usize = 8;

/// How many ids and keys of played songs are remembered during the session.
pub const DJ_HISTORY_SIZE: usize = 500;

/// Songs chosen so far and everything that can't be chosen again.
struct Batch {
    selected: Vec<Song>,
    used: HashSet<String>,
}

impl Batch {
    /// Tells whether there is nothing left to choose.
    fn is_full(&self) -> bool {
        self.selected.len() >= DJ_BATCH_SIZE
    }

    /// Runs one stage unless the batch is already full: its songs, shuffled, take the free slots.
    fn stage(&mut self, fetch: impl FnOnce() -> Vec<Song>) {
        if self.is_full() {
            return;
        }
        for song in shuffled(fetch()) {
            if self.is_full() {
                break;
            }
            let key = song_key(&song);
            if is_special_album(&song.album)
                || self.used.contains(&song.id)
                || key.as_ref().is_some_and(|key| self.used.contains(key))
            {
                continue;
            }
            self.used.insert(song.id.clone());
            self.used.extend(key);
            self.selected.push(song);
        }
    }
}

/// Chooses the songs that follow `seed`, with the staged rules of the Android app.
///
/// Similar songs come first, then songs sharing a mood (genre, artist, library), the genre, the
/// artist and finally the library. Each stage only fills the slots left empty. Songs already heard
/// or queued and special releases are skipped.
///
/// * `mix_genre` - Genre of a Genre Mix: only that genre is used, then the library if it runs dry.
/// * `exclude` - Ids and song keys already queued or played in this session.
///
/// Returns up to `DJ_BATCH_SIZE` songs in play order.
pub fn pick_dj_songs(
    seed: &Song,
    mix_genre: Option<&str>,
    exclude: HashSet<String>,
    source: &dyn SongSource,
) -> Vec<Song> {
    let mut batch = Batch {
        selected: Vec::new(),
        used: exclude,
    };

    if let Some(genre) = mix_genre {
        batch.stage(|| source.genre_songs(genre, 50));
        batch.stage(|| source.library_songs(50));
        return batch.selected;
    }

    let seed_moods: HashSet<String> = song_moods(seed).into_iter().collect();

    // Candidate pools, requested once and shared by the mood stages and the plain ones.
    let (genre_cell, artist_cell, library_cell) =
        (OnceCell::new(), OnceCell::new(), OnceCell::new());
    let genre_pool = || -> &Vec<Song> {
        genre_cell.get_or_init(|| {
            seed.genres
                .first()
                .map_or_else(Vec::new, |genre| source.genre_songs(&genre.name, 50))
        })
    };
    let artist_pool = || -> &Vec<Song> {
        artist_cell.get_or_init(|| {
            seed.artists
                .first()
                .map_or_else(Vec::new, |artist| source.artist_songs(&artist.id, 50))
        })
    };
    // A mood is rarer than a genre, so matching moods needs a larger sample.
    let library_pool = || -> &Vec<Song> {
        library_cell
            .get_or_init(|| source.library_songs(if seed_moods.is_empty() { 50 } else { 200 }))
    };

    batch.stage(|| source.similar_songs(&seed.id, DJ_BATCH_SIZE * 4));

    if !seed_moods.is_empty() {
        let same_mood = |songs: &[Song]| -> Vec<Song> {
            songs
                .iter()
                .filter(|song| song_moods(song).iter().any(|m| seed_moods.contains(m)))
                .cloned()
                .collect()
        };
        batch.stage(|| same_mood(genre_pool()));
        batch.stage(|| same_mood(artist_pool()));
        batch.stage(|| same_mood(library_pool()));
    }

    batch.stage(|| genre_pool().clone());
    batch.stage(|| artist_pool().clone());
    batch.stage(|| library_pool().clone());

    batch.selected
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::tests_support::{FakeSource, count, song, songs};

    #[test]
    fn prefers_similar_songs_and_adds_a_batch() {
        let source = FakeSource {
            library: songs("lib", 50, |_| ()),
            similar: songs("sim", 32, |_| ()),
            ..FakeSource::default()
        };
        let picked = pick_dj_songs(&song("seed"), None, HashSet::new(), &source);
        assert_eq!(count(&picked, "sim"), DJ_BATCH_SIZE);
    }

    #[test]
    fn fills_the_free_slots_with_the_next_stages() {
        let source = FakeSource {
            artist: songs("art", 2, |_| ()),
            genre: songs("gen", 3, |_| ()),
            library: songs("lib", 50, |_| ()),
            ..FakeSource::default()
        };
        let picked = pick_dj_songs(&song("seed"), None, HashSet::new(), &source);
        assert_eq!(
            ["gen", "art", "lib"].map(|prefix| count(&picked, prefix)),
            [3, 2, 3]
        );
    }

    #[test]
    fn puts_songs_with_the_same_mood_before_the_rest_of_the_genre() {
        let mut genre = songs("other", 40, |_| ());
        genre.extend(songs("mood", 8, |s| s.moods = vec!["energetic".into()]));
        let mut seed = song("seed");
        seed.moods = vec![" Energetic ".into()];
        let source = FakeSource {
            genre,
            ..FakeSource::default()
        };
        let picked = pick_dj_songs(&seed, None, HashSet::new(), &source);
        assert_eq!(count(&picked, "mood"), DJ_BATCH_SIZE);
    }

    #[test]
    fn never_repeats_songs_nor_plays_special_releases() {
        let mut special = song("c");
        special.album = "🎻 Orquestal".into();
        let mut twin = song("d2");
        twin.artist = "ARTIST D".into();
        twin.name = "Sóng d".into();
        let source = FakeSource {
            library: vec![song("a"), song("b"), special, song("d"), twin],
            ..FakeSource::default()
        };
        let exclude = HashSet::from(["a".to_owned(), "song b|artist b".to_owned()]);
        let picked = pick_dj_songs(&song("seed"), None, exclude, &source);
        assert_eq!(picked.len(), 1);
        assert!(["d", "d2"].contains(&picked[0].id.as_str()));
    }

    #[test]
    fn stays_in_the_genre_of_a_mix() {
        let source = FakeSource {
            genre: songs("mix", 50, |_| ()),
            similar: songs("sim", 32, |_| ()),
            ..FakeSource::default()
        };
        let picked = pick_dj_songs(&song("seed"), Some("Disco"), HashSet::new(), &source);
        assert_eq!(count(&picked, "mix"), DJ_BATCH_SIZE);
    }
}
