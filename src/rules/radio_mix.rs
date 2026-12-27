//! Album and artist radios built from the library when the server has no similar songs.

use super::SongSource;
use super::random::shuffled;
use super::special_albums::{song_key, song_moods, without_special_album_songs};
use crate::model::Song;
use std::collections::{HashMap, HashSet};

/// Songs in a radio.
pub const RADIO_SIZE: usize = 20;

/// Most songs per other artist, so the radio has variety.
const MAX_PER_ARTIST: usize = 3;

/// Seeds used to look for other artists.
const SEED_COUNT: usize = 4;

/// Songs of the radio so far, without repeating any.
#[derive(Default)]
struct Picked {
    keys: HashSet<String>,
    songs: Vec<Song>,
}

impl Picked {
    /// Adds songs up to `max`, at most `per_artist` of each artist; returns how many were added.
    fn add(&mut self, songs: impl IntoIterator<Item = Song>, max: usize, per_artist: usize) -> usize {
        let mut artist_counts: HashMap<String, usize> = HashMap::new();
        let mut added = 0;
        for song in songs {
            if added >= max {
                break;
            }
            let key = song_key(&song).unwrap_or_else(|| song.id.clone());
            let artist_count = artist_counts.entry(song.artist.to_lowercase()).or_default();
            if self.keys.contains(&key) || *artist_count >= per_artist {
                continue;
            }
            *artist_count += 1;
            added += 1;
            self.keys.insert(key);
            self.songs.push(song);
        }
        added
    }
}

/// Builds an album or artist radio with the proportions of the Android app.
///
/// Album radio: 20% of the album, 30% other songs of its artist, the rest other artists. Artist
/// radio: 45% of the artist, the rest others.
///
/// * `album_id` - Album of an album radio; None for an artist radio.
/// * `artist_id` - Artist of the album, or the artist of an artist radio.
/// * `favourites` - Most played songs of the album or artist, best first (may be empty).
///
/// Returns the songs in play order, possibly fewer than `RADIO_SIZE`.
pub fn build_radio(
    album_id: Option<&str>,
    artist_id: Option<&str>,
    favourites: &[Song],
    source: &dyn SongSource,
) -> Vec<Song> {
    let album_songs = without_special_album_songs(
        album_id.map_or_else(Vec::new, |id| source.album_songs(id, 200)),
    );
    let mut artist_songs = without_special_album_songs(
        artist_id.map_or_else(Vec::new, |id| source.artist_songs(id, 100)),
    );
    artist_songs.retain(|song| album_id.is_none_or(|id| song.album_id != id));

    let (own_quota, artist_quota) = if album_id.is_some() {
        (RADIO_SIZE / 5, RADIO_SIZE * 3 / 10)
    } else {
        (RADIO_SIZE * 9 / 20, 0)
    };

    // The album or artist itself, its favourites first.
    let favourite_ids: HashSet<&str> = favourites.iter().map(|song| song.id.as_str()).collect();
    let favourites_first = |songs: &[Song]| {
        let mut sorted = songs.to_vec();
        sorted.sort_by_key(|song| !favourite_ids.contains(song.id.as_str()));
        sorted
    };
    let own = if album_id.is_some() { &album_songs } else { &artist_songs };
    let mut picked = Picked::default();
    picked.add(favourites_first(own), own_quota, usize::MAX);
    if album_id.is_some() {
        picked.add(favourites_first(&artist_songs), artist_quota, usize::MAX);
    }

    let mut seeds = if favourites.is_empty() {
        shuffled([album_songs.clone(), artist_songs.clone()].concat())
    } else {
        favourites.to_vec()
    };
    seeds.truncate(SEED_COUNT);
    let moods: HashSet<String> = seeds.iter().flat_map(song_moods).collect();
    let mut genres: Vec<&str> = Vec::new();
    for genre in seeds.iter().filter_map(|seed| seed.genres.first()) {
        if !genres.contains(&genre.name.as_str()) {
            genres.push(&genre.name);
        }
    }
    let own_artist = own.first().map(|song| song.artist.to_lowercase());

    // Keeps the songs of other artists, shuffled.
    let others = |songs: Vec<Song>| -> Vec<Song> {
        let mut kept = without_special_album_songs(songs);
        kept.retain(|song| {
            !song.artists.iter().any(|artist| Some(artist.id.as_str()) == artist_id)
                && Some(song.artist.to_lowercase()) != own_artist
        });
        shuffled(kept)
    };

    let similar: Vec<Song> = seeds
        .iter()
        .flat_map(|seed| source.similar_songs(&seed.id, 20))
        .collect();
    let others_quota = RADIO_SIZE - picked.songs.len();
    let mut added = picked.add(others(similar), others_quota, MAX_PER_ARTIST);
    if added < others_quota {
        let genre_songs: Vec<Song> = genres
            .iter()
            .flat_map(|genre| source.genre_songs(genre, 100))
            .collect();
        let same_mood = genre_songs
            .iter()
            .filter(|song| song_moods(song).iter().any(|mood| moods.contains(mood)))
            .cloned()
            .collect();
        added += picked.add(others(same_mood), others_quota - added, MAX_PER_ARTIST);
        added += picked.add(others(genre_songs), others_quota - added, MAX_PER_ARTIST);
    }
    if added < others_quota {
        let library = source.library_songs(100);
        picked.add(others(library), others_quota - added, MAX_PER_ARTIST);
    }
    // Still short (small library): more of the album or artist.
    let missing = RADIO_SIZE.saturating_sub(picked.songs.len());
    if missing > 0 {
        let more = shuffled([own.clone(), artist_songs.clone()].concat());
        picked.add(more, missing, usize::MAX);
    }

    shuffled(picked.songs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Named;
    use crate::rules::tests_support::{FakeSource, count, songs};

    /// Turns a song into one of the artist of the tests.
    fn own(song: &mut Song) {
        song.artist = "Mecano".into();
        song.artists = vec![Named {
            id: "mecano".into(),
            name: "Mecano".into(),
        }];
    }

    #[test]
    fn mixes_45_percent_of_the_artist_with_other_artists() {
        let source = FakeSource {
            artist: songs("own", 60, own),
            library: songs("lib", 100, |_| ()),
            similar: songs("own", 20, own),
            ..FakeSource::default()
        };
        let radio = build_radio(None, Some("mecano"), &[], &source);
        assert_eq!(radio.len(), 20);
        assert_eq!(count(&radio, "own"), 9);
    }

    #[test]
    fn mixes_the_album_its_artist_and_others() {
        let of_album = |id: &'static str| {
            move |song: &mut Song| {
                own(song);
                song.album_id = id.into();
            }
        };
        let source = FakeSource {
            album: songs("alb", 12, of_album("x")),
            artist: songs("own", 60, of_album("y")),
            genre: songs("gen", 100, |_| ()),
            ..FakeSource::default()
        };
        let radio = build_radio(Some("x"), Some("mecano"), &[], &source);
        assert_eq!(
            ["alb", "own", "gen"].map(|prefix| count(&radio, prefix)),
            [4, 6, 10]
        );
    }

    #[test]
    fn takes_at_most_3_songs_per_other_artist() {
        let source = FakeSource {
            artist: songs("own", 60, own),
            genre: songs("gen", 50, |song| {
                song.artist = "Same".into();
                song.artists.clear();
            }),
            ..FakeSource::default()
        };
        let radio = build_radio(None, Some("mecano"), &[], &source);
        assert_eq!(count(&radio, "gen"), 3);
        assert_eq!(radio.len(), 20);
    }
}
