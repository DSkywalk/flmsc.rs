//! How playlists are filtered, sorted and grouped by author.

use super::special_albums::normalize_text;
use crate::model::Playlist;

/// Login that owns the playlists made for the whole family, and the name shown for it.
const FAMILY_OWNER: &str = "vader";
const FAMILY_NAME: &str = "flanagan";

/// Playlists of one author. `owner` is empty when the server doesn't say who made them.
#[derive(Debug)]
pub struct PlaylistGroup {
    pub is_family: bool,
    pub owner: String,
    pub playlists: Vec<Playlist>,
}

/// Name to show as the author of a playlist, empty if it has none.
pub fn owner_name(owner: &str) -> &str {
    let owner = owner.trim();
    if owner.to_lowercase() == FAMILY_OWNER {
        FAMILY_NAME
    } else {
        owner
    }
}

/// Filters playlists by name or author and sorts them A-Z.
pub fn filter_playlists(playlists: &[Playlist], text: &str) -> Vec<Playlist> {
    let query = text.trim().to_lowercase();
    let mut found: Vec<Playlist> = playlists
        .iter()
        .filter(|playlist| {
            playlist.name.to_lowercase().contains(&query)
                || owner_name(&playlist.owner).to_lowercase().contains(&query)
        })
        .cloned()
        .collect();
    found.sort_by_cached_key(|playlist| normalize_text(&playlist.name));
    found
}

/// Groups playlists by author A-Z, leaving the family's own ones for the end.
pub fn group_by_owner(playlists: Vec<Playlist>) -> Vec<PlaylistGroup> {
    let mut groups: Vec<PlaylistGroup> = Vec::new();
    for playlist in playlists {
        let owner = owner_name(&playlist.owner).to_owned();
        let key = owner.to_lowercase();
        match groups.iter_mut().find(|group| group.owner.to_lowercase() == key) {
            Some(group) => group.playlists.push(playlist),
            None => groups.push(PlaylistGroup {
                is_family: key == FAMILY_NAME,
                owner,
                playlists: vec![playlist],
            }),
        }
    }
    groups.sort_by_cached_key(|group| (group.is_family, normalize_text(&group.owner)));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Playlists of several authors, unsorted.
    fn all() -> Vec<Playlist> {
        [
            ("Verano", "vader"),
            ("ábaco", "Leia"),
            ("Boda", "ana"),
            ("Coche", "leia"),
            ("Suelta", ""),
        ]
        .map(|(name, owner)| Playlist {
            id: name.into(),
            name: name.into(),
            owner: owner.into(),
            ..Playlist::default()
        })
        .to_vec()
    }

    #[test]
    fn shows_the_family_login_with_its_public_name() {
        assert_eq!(owner_name("Vader"), "flanagan");
        assert_eq!(owner_name(" ana "), "ana");
        assert_eq!(owner_name(""), "");
    }

    #[test]
    fn sorts_and_filters_by_name_or_author() {
        let names = |text: &str| -> Vec<String> {
            filter_playlists(&all(), text).into_iter().map(|p| p.name).collect()
        };
        assert_eq!(names(""), ["ábaco", "Boda", "Coche", "Suelta", "Verano"]);
        assert_eq!(names("LEIA"), ["ábaco", "Coche"]);
        assert_eq!(names("flana"), ["Verano"]);
        assert_eq!(names("bod"), ["Boda"]);
    }

    #[test]
    fn joins_each_author_and_leaves_the_family_for_the_end() {
        let groups = group_by_owner(filter_playlists(&all(), ""));
        let summary: Vec<(&str, bool, usize)> = groups
            .iter()
            .map(|g| (g.owner.as_str(), g.is_family, g.playlists.len()))
            .collect();
        assert_eq!(
            summary,
            [("", false, 1), ("ana", false, 1), ("Leia", false, 2), ("flanagan", true, 1)]
        );
    }
}
