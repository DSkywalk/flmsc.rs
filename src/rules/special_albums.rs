//! Special releases (live, orchestral, 8-bit...) and the text keys used to compare songs.

use crate::model::{Album, Song};
use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_normalization::UnicodeNormalization;

/// Returns true when an album title starts with an emoji or pictographic symbol.
///
/// The family library marks special releases with a leading icon such as "📀" or "🎻". Every view
/// except an artist's page hides them and the DJ never plays them. Only the first character of the
/// trimmed title counts: Unicode category So, plus the emoji blocks. Same rule as
/// `isSymbolPrefixedAlbum` in the Android app.
pub fn is_special_album(title: &str) -> bool {
    title.trim_start().chars().next().is_some_and(|first| {
        get_general_category(first) == GeneralCategory::OtherSymbol
            || matches!(u32::from(first), 0x1f000..=0x1faff | 0x2600..=0x27bf)
    })
}

/// Drops special-release albums from an album list.
pub fn without_special_albums(mut albums: Vec<Album>) -> Vec<Album> {
    albums.retain(|album| !is_special_album(&album.name));
    albums
}

/// Drops the songs of special-release albums from a song list.
pub fn without_special_album_songs(mut songs: Vec<Song>) -> Vec<Song> {
    songs.retain(|song| !is_special_album(&song.album));
    songs
}

/// Lower-case, accent-free, trimmed text, used to compare and sort names.
pub fn normalize_text(text: &str) -> String {
    text.nfd()
        .filter(|c| get_general_category(*c) != GeneralCategory::NonspacingMark)
        .collect::<String>()
        .to_lowercase()
        .trim()
        .to_owned()
}

/// Builds a "title|artist" key so other versions of a song (album, compilation...) count as the
/// same one although their ids differ. None when the title is blank.
pub fn song_key(song: &Song) -> Option<String> {
    let title = normalize_text(&song.name);
    (!title.is_empty()).then(|| format!("{title}|{}", normalize_text(&song.artist)))
}

/// Mood tags of a song, trimmed and lower-case so they can be compared.
pub fn song_moods(song: &Song) -> Vec<String> {
    song.moods
        .iter()
        .map(|mood| mood.trim().to_lowercase())
        .filter(|mood| !mood.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a song with a title and an artist.
    fn titled(name: &str, artist: &str) -> Song {
        Song {
            name: name.into(),
            artist: artist.into(),
            ..Song::default()
        }
    }

    #[test]
    fn hides_titles_with_a_leading_symbol() {
        for title in [
            "📀 Loose (Deluxe Edition)",
            "🤖 8Bit version",
            "🎻 Orquestal",
            "🎟 Live",
            "   🎟 Live with leading spaces",
            "★ Star symbol",
            "♫ Music note",
            "🎟️ Ticket with variation selector",
        ] {
            assert!(is_special_album(title), "{title}");
        }
    }

    #[test]
    fn keeps_ordinary_titles() {
        for title in [
            "Loose",
            "1989 (Taylor's Version)",
            "\"Heroes\"",
            "'Til Tuesday",
            "(What's the Story) Morning Glory?",
            "[Untitled]",
            "?",
            "!Action Pact!",
            "Ágape",
            "東京",
            "Perry Como 🎄 Christmas",
            "",
            "   ",
        ] {
            assert!(!is_special_album(title), "{title}");
        }
    }

    #[test]
    fn song_key_ignores_case_accents_and_spaces() {
        assert_eq!(
            song_key(&titled("Como único equipaje", "Revolver")),
            song_key(&titled("COMO UNICO EQUIPAJE ", "revolver"))
        );
        assert_ne!(song_key(&titled("Uno", "A")), song_key(&titled("Uno", "B")));
        assert_ne!(song_key(&titled("Uno", "A")), song_key(&titled("Dos", "A")));
        assert_eq!(song_key(&titled(" ", "A")), None);
    }
}
