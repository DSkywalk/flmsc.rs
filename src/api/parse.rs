//! Turns the answers of the server into the items of the app.

use crate::model::{Album, Artist, Genre, Named, Playlist, Song};
use crate::rules::tops::{Chart, ChartKind, Place};
use chrono::DateTime;
use serde_json::Value;

/// Reads a text field; numbers are accepted because some ids are numeric.
pub fn text(item: &Value, key: &str) -> String {
    match &item[key] {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

/// Reads a count or size, 0 when it's missing.
fn number(item: &Value, key: &str) -> u32 {
    item[key].as_f64().map_or(0, |value| value.max(0.0) as u32)
}

/// Reads a length in seconds as milliseconds.
fn millis(item: &Value) -> u64 {
    (item["duration"].as_f64().unwrap_or(0.0) * 1000.0) as u64
}

/// Reads the stars of an item (0 to 5).
fn rating(item: &Value, key: &str) -> u8 {
    number(item, key).min(5) as u8
}

/// Reads a list of `{id, name}` objects.
fn named_list(list: &Value) -> Vec<Named> {
    let items = list.as_array().map_or(&[][..], Vec::as_slice);
    items
        .iter()
        .map(|item| Named {
            id: text(item, "id"),
            name: text(item, "name"),
        })
        .collect()
}

/// Reads a list of texts.
fn texts(list: &Value) -> Vec<String> {
    let items = list.as_array().map_or(&[][..], Vec::as_slice);
    items
        .iter()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

/// Converts every item of an array.
pub fn list<T>(value: &Value, convert: impl Fn(&Value) -> T) -> Vec<T> {
    let items = value.as_array().map_or(&[][..], Vec::as_slice);
    items.iter().map(convert).collect()
}

/// Reads the artists of a song or album for a role, with a fallback for old servers.
fn artists(item: &Value, role: &str, id_key: &str, name_key: &str) -> Vec<Named> {
    let mut found = named_list(&item["participants"][role]);
    let fallback = Named {
        id: text(item, id_key),
        name: text(item, name_key),
    };
    if found.is_empty() && !fallback.id.is_empty() {
        found.push(fallback);
    }
    found
}

/// First year found among some fields: dates ("2003-05-01") or plain years.
fn first_year(item: &Value, keys: &[&str]) -> Option<i32> {
    keys.iter().find_map(|key| {
        let year: i32 = match &item[*key] {
            Value::String(date) => date.get(..4)?.parse().ok()?,
            Value::Number(year) => year.as_i64()? as i32,
            _ => return None,
        };
        (year > 0).then_some(year)
    })
}

/// Converts a song of the Navidrome API, in a list or in a playlist.
pub fn song(item: &Value) -> Song {
    let media_file = text(item, "mediaFileId");
    let (id, playlist_item_id) = if media_file.is_empty() {
        (text(item, "id"), None)
    } else {
        (media_file, Some(text(item, "id")))
    };
    let mut song_artists = artists(item, "artist", "artistId", "artist");
    for remixer in named_list(&item["participants"]["remixer"]) {
        if !song_artists.iter().any(|artist| artist.id == remixer.id) {
            song_artists.push(remixer);
        }
    }
    Song {
        image_id: id.clone(),
        id,
        name: text(item, "title"),
        album: text(item, "album"),
        album_id: text(item, "albumId"),
        album_artist: text(item, "albumArtist"),
        album_artists: artists(item, "albumartist", "albumArtistId", "albumArtist"),
        artist: text(item, "artist"),
        artists: song_artists,
        genres: named_list(&item["genres"]),
        moods: texts(&item["tags"]["mood"]),
        disc: number(item, "discNumber"),
        disc_subtitle: text(item, "discSubtitle"),
        comment: text(item, "comment"),
        track: number(item, "trackNumber"),
        duration: millis(item),
        play_count: number(item, "playCount"),
        favourite: item["starred"].as_bool().unwrap_or(false),
        rating: rating(item, "rating"),
        container: text(item, "suffix"),
        bit_depth: number(item, "bitDepth"),
        sample_rate: number(item, "sampleRate"),
        bit_rate: number(item, "bitRate"),
        playlist_item_id,
        mix_genre: None,
        playlist_id: None,
        chart: None,
    }
}

/// Converts a song of the Subsonic API (radios and random songs).
pub fn subsonic_song(item: &Value) -> Song {
    let mut song_artists = named_list(&item["artists"]);
    if song_artists.is_empty() {
        song_artists.push(Named {
            id: text(item, "artistId"),
            name: text(item, "artist"),
        });
    }
    let album_artists = named_list(&item["albumArtists"]);
    let album_artist = if album_artists.is_empty() {
        text(item, "artist")
    } else {
        let names: Vec<&str> = album_artists.iter().map(|a| a.name.as_str()).collect();
        names.join(", ")
    };
    let mut genres = named_list(&item["genres"]);
    if genres.is_empty() && !text(item, "genre").is_empty() {
        genres.push(Named {
            id: String::new(),
            name: text(item, "genre"),
        });
    }
    Song {
        id: text(item, "id"),
        name: text(item, "title"),
        album: text(item, "album"),
        album_id: text(item, "albumId"),
        album_artist,
        album_artists,
        artist: text(item, "artist"),
        artists: song_artists,
        genres,
        moods: texts(&item["moods"]),
        disc: number(item, "discNumber").max(1),
        disc_subtitle: String::new(),
        comment: text(item, "comment"),
        track: number(item, "track").max(1),
        duration: millis(item),
        play_count: number(item, "playCount"),
        favourite: item["starred"].is_string(),
        rating: rating(item, "userRating"),
        // The id shares its cover with the one of the lists, which avoids downloading it twice.
        image_id: text(item, "id"),
        container: text(item, "suffix"),
        bit_depth: number(item, "bitDepth"),
        sample_rate: number(item, "samplingRate"),
        bit_rate: number(item, "bitRate"),
        playlist_item_id: None,
        mix_genre: None,
        playlist_id: None,
        chart: None,
    }
}

/// Converts an album of the Navidrome API.
pub fn album(item: &Value) -> Album {
    let id = text(item, "id");
    let cover = text(item, "coverArtId");
    let play_date = text(item, "playDate");
    Album {
        name: text(item, "name"),
        album_artist: text(item, "albumArtist"),
        album_artists: artists(item, "albumartist", "albumArtistId", "albumArtist"),
        genres: named_list(&item["genres"]),
        image_id: if cover.is_empty() { id.clone() } else { cover },
        id,
        year: first_year(item, &["releaseDate", "date", "minYear", "originalDate"]),
        release_types: texts(&item["tags"]["releasetype"]),
        song_count: number(item, "songCount"),
        duration: millis(item),
        play_count: number(item, "playCount"),
        last_played: (!play_date.is_empty() && !play_date.contains("0001-")).then_some(play_date),
        favourite: item["starred"].as_bool().unwrap_or(false),
        rating: rating(item, "rating"),
        songs: Vec::new(),
        plays: None,
    }
}

/// Converts an artist of the Navidrome API.
pub fn artist(item: &Value) -> Artist {
    let id = text(item, "id");
    let uploaded = text(item, "uploadedImage");
    let stat = |key: &str| {
        let stats = &item["stats"];
        number(&stats["albumartist"], key)
            .max(number(&stats["artist"], key))
            .max(number(item, key))
    };
    Artist {
        name: text(item, "name"),
        biography: text(item, "biography"),
        // An uploaded picture keeps its id when it changes; the date tells the versions apart.
        image_id: if uploaded.is_empty() {
            id.clone()
        } else {
            format!("{id}&_={}", text(item, "updatedAt"))
        },
        id,
        album_count: stat("albumCount"),
        song_count: stat("songCount"),
        favourite: item["starred"].as_bool().unwrap_or(false),
        rating: rating(item, "rating"),
    }
}

/// Converts a genre, which Navidrome serves as a tag.
pub fn genre(item: &Value) -> Genre {
    Genre {
        id: text(item, "id"),
        name: text(item, "tagValue"),
        album_count: number(item, "albumCount"),
        song_count: number(item, "songCount"),
    }
}

/// Converts a playlist of the Navidrome API.
pub fn playlist(item: &Value) -> Playlist {
    let id = text(item, "id");
    Playlist {
        name: text(item, "name"),
        owner: text(item, "ownerName"),
        owner_id: text(item, "ownerId"),
        description: text(item, "comment"),
        public: item["public"].as_bool().unwrap_or(false),
        // The server draws a new cover when the songs change.
        image_id: format!("{id}&_={}", text(item, "updatedAt")),
        id,
        song_count: number(item, "songCount"),
        duration: millis(item),
        smart: item["rules"].is_object(),
    }
}

/// Converts a chart of the family; None if it can't be understood.
pub fn chart(item: &Value) -> Option<Chart> {
    let date = |key: &str| DateTime::parse_from_rfc3339(item[key].as_str()?).ok();
    let genre = text(item, "genre");
    let kind = match item["period"].as_str()? {
        "week" => ChartKind::Week,
        _ if genre.is_empty() => ChartKind::Month,
        _ => ChartKind::Genre(genre),
    };
    Some(Chart {
        kind,
        from: date("from")?,
        to: date("to")?,
        count: number(item, "count") as usize,
        first: item["first"].is_object().then(|| song(&item["first"])),
    })
}

/// Converts a song of a chart.
pub fn place(item: &Value) -> Place {
    let count = |key: &str| number(item, key) as usize;
    Place {
        position: count("position"),
        previous: count("previous"),
        times: count("times"),
        is_new: item["new"].as_bool().unwrap_or(false),
        song: song(&item["song"]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_song_of_a_playlist() {
        let song = song(&json!({
            "id": "3", "mediaFileId": "abc", "title": "Uno", "duration": 61.5, "rating": 4,
            "starred": true, "artist": "Dúo", "artistId": "z",
            "participants": {
                "artist": [{"id": "a", "name": "A"}],
                "remixer": [{"id": "a", "name": "A"}, {"id": "b", "name": "B"}],
            },
            "tags": {"mood": ["Happy"]},
        }));
        assert_eq!((song.id.as_str(), song.playlist_item_id.as_deref()), ("abc", Some("3")));
        assert_eq!((song.duration, song.rating, song.favourite), (61_500, 4, true));
        assert_eq!(song.artists.len(), 2);
        assert_eq!(song.moods, ["Happy"]);
    }

    #[test]
    fn reads_the_year_of_an_album_from_the_best_field() {
        let year = |item: Value| album(&item).year;
        assert_eq!(year(json!({"releaseDate": "2003-05", "minYear": 1999})), Some(2003));
        assert_eq!(year(json!({"minYear": 1999})), Some(1999));
        assert_eq!(year(json!({"minYear": 0})), None);
    }

    #[test]
    fn ignores_the_empty_play_date() {
        assert_eq!(album(&json!({"playDate": "0001-01-01T00:00:00Z"})).last_played, None);
    }

    #[test]
    fn reads_a_chart() {
        let item = json!({
            "period": "month", "genre": "Rock", "count": 16, "first": null,
            "from": "2026-11-01T00:00:00+01:00", "to": "2026-12-01T00:00:00+01:00",
        });
        let found = chart(&item).unwrap();
        assert_eq!((found.kind, found.count), (ChartKind::Genre("Rock".into()), 16));
        assert_eq!(found.first, None);
        assert_eq!(chart(&json!({"period": "week", "from": "soon"})), None);
        let found = place(&json!({"position": 2, "times": 1, "new": true, "song": {"id": "a"}}));
        assert_eq!((found.position, found.previous, found.is_new), (2, 0, true));
        assert_eq!(found.song.id, "a");
    }
}
