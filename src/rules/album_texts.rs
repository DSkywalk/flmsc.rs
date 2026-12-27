//! Texts that the family writes in the tags of the albums: what each one is about, and each of its
//! parts.

use crate::model::Song;

/// What separates the title of a part from its explanation.
const DASH: &str = " — ";

/// Description of an album: the comment that all its songs share.
///
/// The comments of only some songs aren't about the album; most of them come from other programs.
pub fn album_description(songs: &[Song]) -> &str {
    let first = songs.first().map_or("", |song| song.comment.trim());
    if songs.iter().all(|song| song.comment.trim() == first) { first } else { "" }
}

/// Title and explanation of a disc, empty if it doesn't have them.
///
/// Some songs may only have the title, so the longest text of the disc is used, as on Android.
pub fn disc_texts(songs: &[Song], disc: u32) -> (&str, &str) {
    let of_disc = songs.iter().filter(|song| song.disc == disc);
    let longest = of_disc.map(|song| song.disc_subtitle.trim()).max_by_key(|text| text.len());
    let text = longest.unwrap_or_default();
    text.split_once(DASH).map_or((text, ""), |(title, about)| (title.trim(), about.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a song with the texts of its tags.
    fn song(disc: u32, disc_subtitle: &str, comment: &str) -> Song {
        let (disc_subtitle, comment) = (disc_subtitle.into(), comment.into());
        Song { disc, disc_subtitle, comment, ..Song::default() }
    }

    #[test]
    fn describes_an_album_only_with_what_all_its_songs_say() {
        let songs = |comments: [&str; 2]| comments.map(|comment| song(1, "", comment));
        assert_eq!(album_description(&songs(["Un ballet.", " Un ballet. "])), "Un ballet.");
        assert_eq!(album_description(&songs(["Un ballet.", ""])), "");
        assert_eq!(album_description(&songs(["", "(Bonus Track)"])), "");
        assert_eq!(album_description(&[]), "");
    }

    #[test]
    fn splits_the_longest_text_of_a_disc() {
        let songs = [
            song(1, "Act One", ""),
            song(1, "Act One — La fiesta — de noche.", ""),
            song(2, "Act Two", ""),
            song(3, "", ""),
        ];
        assert_eq!(disc_texts(&songs, 1), ("Act One", "La fiesta — de noche."));
        assert_eq!(disc_texts(&songs, 2), ("Act Two", ""));
        assert_eq!(disc_texts(&songs, 3), ("", ""));
    }
}
