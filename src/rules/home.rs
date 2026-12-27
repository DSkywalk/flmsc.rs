//! What the Home page recommends: albums of the day, Genre Mixes and favourite artist.

use super::random::{hash_text, seeded_random, shuffle_with};
use crate::model::{Album, Genre, Named};
use std::collections::HashMap;

/// Albums of the day besides the main one (browsed with the card's arrows).
const DAILY_EXTRA_PICKS: usize = 3;

/// Genre Mixes offered on Home.
const MIX_COUNT: usize = 4;

/// Genres smaller than this aren't offered as random mixes.
const MIX_MIN_SONGS: u32 = 20;

/// Album-artist names servers use for compilations, in lower case and without dots.
const VARIOUS_ARTISTS: [&str; 6] = [
    "various",
    "various artists",
    "varios",
    "varios artistas",
    "va",
    "artistas varios",
];

/// One album of the day and the favourite genre it was chosen from.
#[derive(Clone, Debug, PartialEq)]
pub struct DailyPick {
    pub album: Album,
    pub genre: String,
}

/// Number of the local day that contains a moment; the seed of what changes once a day.
///
/// * `unix_seconds` - The moment.
/// * `offset_seconds` - Seconds that the local time is ahead of UTC.
pub fn day_number(unix_seconds: i64, offset_seconds: i64) -> i32 {
    (unix_seconds + offset_seconds).div_euclid(86_400) as i32
}

/// Ranks keys (genres, artist ids) by how much they appear in the most played albums.
///
/// * `albums` - Most played albums, most played first; earlier albums weigh more.
/// * `keys` - Gives the keys of one album.
pub fn rank_by_plays(albums: &[Album], keys: impl Fn(&Album) -> Vec<String>) -> Vec<String> {
    // Kept in order of appearance, so that ties stay in that order.
    let mut scores: Vec<(String, usize)> = Vec::new();
    for (rank, album) in albums.iter().enumerate() {
        let mut seen: Vec<String> = Vec::new();
        for key in keys(album) {
            if seen.contains(&key) {
                continue;
            }
            seen.push(key.clone());
            let points = albums.len() - rank;
            match scores.iter_mut().find(|(name, _)| *name == key) {
                Some((_, score)) => *score += points,
                None => scores.push((key, points)),
            }
        }
    }
    scores.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
    scores.into_iter().map(|(key, _)| key).collect()
}

/// Favourite genres, most listened first; without plays, the genres with most songs.
pub fn top_genres(most_played: &[Album], genres: &[Genre]) -> Vec<String> {
    let ranked = rank_by_plays(most_played, |album| {
        album.genres.iter().map(|genre| genre.name.clone()).collect()
    });
    if !ranked.is_empty() {
        return ranked;
    }
    let mut sorted: Vec<&Genre> = genres.iter().collect();
    sorted.sort_by_key(|genre| std::cmp::Reverse(genre.song_count));
    sorted.into_iter().map(|genre| genre.name.clone()).collect()
}

/// Genre of each album of the day: the favourite ones, repeating the first when there are few.
pub fn daily_genres(top: &[String]) -> Vec<String> {
    let Some(first) = top.first() else {
        return Vec::new();
    };
    (0..=DAILY_EXTRA_PICKS)
        .map(|slot| top.get(slot).unwrap_or(first).clone())
        .collect()
}

/// Chooses the albums of the day, the same all day long and never the same album twice.
///
/// * `genres` - Genre of each pick, from `daily_genres`.
/// * `albums_by_genre` - Albums of each genre, without special releases.
/// * `day` - Day number.
pub fn pick_daily_albums(
    genres: &[String],
    albums_by_genre: &HashMap<String, Vec<Album>>,
    day: i32,
) -> Vec<DailyPick> {
    let mut picks: Vec<DailyPick> = Vec::new();
    for (slot, genre) in genres.iter().enumerate() {
        let albums: Vec<&Album> = albums_by_genre
            .get(genre)
            .into_iter()
            .flatten()
            .filter(|album| !picks.iter().any(|pick| pick.album.id == album.id))
            .collect();
        if albums.is_empty() {
            continue;
        }
        let seed = i64::from(day) + i64::from(hash_text(genre)) + slot as i64;
        let index = (seeded_random(seed as i32)() * albums.len() as f64) as usize;
        picks.push(DailyPick {
            album: albums[index].clone(),
            genre: genre.clone(),
        });
    }
    picks
}

/// Chooses today's Genre Mixes: the 2 favourite genres, then random ones that change every day.
pub fn pick_mix_genres(top: &[String], genres: &[Genre], day: i32) -> Vec<String> {
    let mut mixes: Vec<String> = top.iter().take(2).cloned().collect();
    let mut candidates: Vec<String> = genres
        .iter()
        .filter(|genre| genre.song_count >= MIX_MIN_SONGS && !mixes.contains(&genre.name))
        .map(|genre| genre.name.clone())
        .collect();
    shuffle_with(&mut candidates, seeded_random(day));
    mixes.extend(candidates);
    mixes.truncate(MIX_COUNT);
    mixes
}

/// The most listened album artist, ignoring compilation placeholders ("Varios Artistas"...).
pub fn favourite_artist(most_played: &[Album]) -> Option<Named> {
    let is_real = |artist: &Named| {
        let name = artist.name.trim().to_lowercase().replace('.', "");
        !VARIOUS_ARTISTS.contains(&name.as_str())
    };
    let ranked = rank_by_plays(most_played, |album| {
        let real = album.album_artists.iter().filter(|artist| is_real(artist));
        real.map(|artist| artist.id.clone()).collect()
    });
    let id = ranked.first()?;
    most_played
        .iter()
        .flat_map(|album| &album.album_artists)
        .find(|artist| artist.id == *id)
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds an album with only the fields the rules read.
    fn album(id: &str, genre: &str, artist: &str) -> Album {
        let named = |name: &str| Named {
            id: name.into(),
            name: name.into(),
        };
        Album {
            id: id.into(),
            name: format!("Album {id}"),
            album_artists: vec![named(artist)],
            genres: vec![named(genre)],
            ..Album::default()
        }
    }

    /// Builds a genre with a number of songs.
    fn genre(name: &str, song_count: u32) -> Genre {
        Genre {
            name: name.into(),
            song_count,
            ..Genre::default()
        }
    }

    /// Albums from most to least played.
    fn most_played() -> Vec<Album> {
        vec![
            album("1", "Rock", "Varios Artistas"),
            album("2", "Pop", "Artist 2"),
            album("3", "Pop", "Artist 3"),
        ]
    }

    /// Genres of the library; "Folk" is too small for a mix.
    fn genres() -> Vec<Genre> {
        ["Rock", "Pop", "Jazz", "Disco", "Folk"]
            .map(|name| genre(name, if name == "Folk" { 5 } else { 30 }))
            .to_vec()
    }

    #[test]
    fn ranks_genres_by_plays_and_falls_back_to_the_largest_ones() {
        assert_eq!(top_genres(&most_played(), &genres()), ["Rock", "Pop"]);
        let mut all = genres();
        all.push(genre("Big", 99));
        assert_eq!(top_genres(&[], &all)[0], "Big");
    }

    #[test]
    fn picks_four_different_albums_that_stay_the_same_all_day() {
        let albums = ["a", "b", "c", "d", "e"].map(|id| album(id, "Rock", "x")).to_vec();
        let by_genre = HashMap::from([("Rock".to_owned(), albums)]);
        let slots = daily_genres(&["Rock".to_owned()]);
        let picks = pick_daily_albums(&slots, &by_genre, 20_000);
        let mut ids: Vec<&str> = picks.iter().map(|pick| pick.album.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 4);
        assert_eq!(picks, pick_daily_albums(&slots, &by_genre, 20_000));
    }

    #[test]
    fn offers_the_two_favourite_genres_and_two_random_ones_with_enough_songs() {
        let mut mixes = pick_mix_genres(&["Rock".into(), "Pop".into()], &genres(), 20_000);
        assert_eq!(mixes[..2], ["Rock", "Pop"]);
        mixes[2..].sort();
        assert_eq!(mixes[2..], ["Disco", "Jazz"]);
    }

    #[test]
    fn ignores_compilation_placeholders_as_favourite_artist() {
        assert_eq!(favourite_artist(&most_played()).unwrap().name, "Artist 2");
        assert_eq!(favourite_artist(&[]), None);
    }

    #[test]
    fn counts_days_in_local_time() {
        let midnight = 1_766_617_200; // 2025-12-25 00:00 at UTC+1
        assert_eq!(day_number(midnight, 3600), day_number(midnight + 86_399, 3600));
        assert_eq!(day_number(midnight - 1, 3600), day_number(midnight, 3600) - 1);
    }
}
