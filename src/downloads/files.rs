//! Names and places of the downloaded files, the same as in Android.

use crate::model::Song;
use std::fs;
use std::path::{Path, PathBuf};

/// Characters that can't be in a file name in some system.
const FORBIDDEN: &str = "\\/:*?\"<>|";

/// Bytes that a name can have, leaving room for the extension; the systems accept 255.
const MAX_NAME: usize = 200;

/// Turns a text into a valid name of a file or folder.
pub fn valid_name(text: &str) -> String {
    let clean = |c: char| {
        if FORBIDDEN.contains(c) || (c as u32) < 0x20 { '_' } else { c }
    };
    let mut name: String = text.trim().chars().map(clean).collect();
    while name.len() > MAX_NAME {
        name.pop();
    }
    let name = name.trim_end_matches(['.', ' ']);
    if name.is_empty() { "_".into() } else { name.into() }
}

/// Place of a song of an album inside the downloads folder, without extension.
pub fn album_path(song: &Song) -> String {
    let title = format!("{} - {}", song.name, song.artist);
    format!("{}/{}", valid_name(&song.album), valid_name(&title))
}

/// Place of a song of a playlist inside the downloads folder, without extension.
///
/// * `index` - Position of the song in the playlist, from 1.
pub fn playlist_path(playlist: &str, index: usize, song: &Song) -> String {
    let title = format!("{index}. {} - {}", song.name, song.artist);
    format!("{}/{}", valid_name(playlist), valid_name(&title))
}

/// Whole path of a file of the downloads folder that doesn't replace any other file.
///
/// * `path` - Place inside the folder, without extension.
/// * `own` - File that can be replaced, because it's the same song.
pub fn free_path(folder: &Path, path: &str, extension: &str, own: Option<&Path>) -> PathBuf {
    let numbered = |number: u32| match number {
        1 => folder.join(format!("{path}.{extension}")),
        _ => folder.join(format!("{path} ({number}).{extension}")),
    };
    let is_free = |file: &PathBuf| own == Some(file.as_path()) || !file.exists();
    (1..).map(numbered).find(is_free).expect("some number is free")
}

/// Downloads folder where a file was saved, that may not be the one in use now.
///
/// * `path` - Place inside the folder, as given to [`free_path`].
pub fn root_of<'a>(file: &'a Path, path: &str) -> Option<&'a Path> {
    file.ancestors().nth(path.split('/').count())
}

/// Deletes a file, and then its folders if nothing is left in them.
pub fn delete(file: &Path, path: &str) {
    if let Err(error) = fs::remove_file(file) {
        eprintln!("Can't delete {}: {error}", file.display());
    }
    delete_empty_folders(file, path);
}

/// Deletes the folders of a file that isn't there if they are empty, up to the downloads folder.
pub fn delete_empty_folders(file: &Path, path: &str) {
    let root = root_of(file, path);
    let folders = file.ancestors().skip(1);
    for folder in folders.take_while(|folder| root.is_some_and(|root| *folder != root)) {
        // It fails when the folder has something, which is what stops it.
        if fs::remove_dir(folder).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_valid_everywhere() {
        assert_eq!(valid_name(" AC/DC: Live? "), "AC_DC_ Live_");
        assert_eq!(valid_name("Vol. 1..."), "Vol. 1");
        assert_eq!(valid_name(".."), "_");
        assert_eq!(valid_name("a\nb"), "a_b");
        assert!(valid_name(&"ñ".repeat(300)).len() <= MAX_NAME);
    }

    #[test]
    fn places_songs_like_android() {
        let song = Song {
            name: "Uno/Dos".into(),
            artist: "Ella".into(),
            album: "Disco".into(),
            ..Song::default()
        };
        assert_eq!(album_path(&song), "Disco/Uno_Dos - Ella");
        assert_eq!(playlist_path("Fiesta!", 3, &song), "Fiesta!/3. Uno_Dos - Ella");
    }
}
