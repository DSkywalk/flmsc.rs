//! Songs waiting to play and the order in which they do it.

use crate::model::Song;
use crate::rules::random::shuffled;
use serde::{Deserialize, Serialize};

/// What happens at the end of a song.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    None,
    One,
    All,
}

impl Repeat {
    /// Next mode of the repeat button.
    pub fn toggled(self) -> Self {
        match self {
            Self::None => Self::One,
            Self::One => Self::All,
            Self::All => Self::None,
        }
    }
}

/// Where new songs go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Play {
    /// They replace the queue and start now.
    Now,
    /// After the current song.
    Next,
    /// At the end.
    Last,
}

/// A song in the queue; the same song can be several times, each one with its key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub key: u64,
    pub song: Song,
}

/// The queue.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Queue {
    entries: Vec<Entry>,
    /// Playing order as positions of `entries`; empty when it isn't shuffled.
    order: Vec<usize>,
    /// Position of the current song in the playing order.
    index: usize,
    next_key: u64,
    pub repeat: Repeat,
    shuffle: bool,
    /// Milliseconds already heard of the current song when the queue was saved.
    pub position: u64,
}

impl Queue {
    /// Songs as they are shown.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Whether the order is random.
    pub fn is_shuffled(&self) -> bool {
        self.shuffle
    }

    /// Turns a position of the playing order into one of the list.
    fn entry_index(&self, index: usize) -> usize {
        self.order.get(index).copied().unwrap_or(index)
    }

    /// Position of the current song in the list.
    pub fn current_index(&self) -> usize {
        self.entry_index(self.index)
    }

    /// The current song.
    pub fn current(&self) -> Option<&Entry> {
        self.entries.get(self.current_index())
    }

    /// Songs that come after the current one, in playing order.
    pub fn upcoming(&self) -> impl Iterator<Item = &Entry> {
        (self.index + 1..self.entries.len()).map(|index| &self.entries[self.entry_index(index)])
    }

    /// The last song in playing order.
    pub fn last(&self) -> Option<&Entry> {
        let last = self.entries.len().checked_sub(1)?;
        self.entries.get(self.entry_index(last))
    }

    /// Song that will play on its own after the current one.
    pub fn next(&self) -> Option<&Entry> {
        if self.repeat == Repeat::One {
            return self.current();
        }
        self.upcoming().next().or_else(|| {
            let wraps = self.repeat == Repeat::All && !self.entries.is_empty();
            wraps.then(|| &self.entries[self.entry_index(0)])
        })
    }

    /// Gives keys to new songs.
    fn make_entries(&mut self, songs: Vec<Song>) -> Vec<Entry> {
        let first = self.next_key;
        self.next_key += songs.len() as u64;
        songs
            .into_iter()
            .zip(first..)
            .map(|(song, key)| Entry { key, song })
            .collect()
    }

    /// Replaces the queue.
    ///
    /// * `start_id` - Song to start from; the first one if it isn't given.
    pub fn replace(&mut self, songs: Vec<Song>, start_id: Option<&str>) {
        self.entries = self.make_entries(songs);
        let start =
            start_id.and_then(|id| self.entries.iter().position(|entry| entry.song.id == id));
        self.index = start.unwrap_or(0);
        self.order.clear();
        if self.shuffle {
            let first = start.unwrap_or_else(|| fastrand::usize(0..self.entries.len().max(1)));
            self.shuffle_from(first);
        }
    }

    /// Adds songs after the current one or at the end.
    pub fn add(&mut self, songs: Vec<Song>, after_current: bool) {
        if self.entries.is_empty() {
            self.replace(songs, None);
            return;
        }
        let new = self.make_entries(songs);
        let count = new.len();
        let at = if after_current { self.current_index() + 1 } else { self.entries.len() };
        self.entries.splice(at..at, new);
        if !self.shuffle {
            return;
        }
        for position in &mut self.order {
            if *position >= at {
                *position += count;
            }
        }
        if after_current {
            let place = self.index + 1;
            self.order.splice(place..place, at..at + count);
        } else {
            let mut rest = self.order.split_off(self.index + 1);
            rest.extend(at..at + count);
            self.order.extend(shuffled(rest));
        }
    }

    /// Shuffles everything after a song, which becomes the first and current one.
    fn shuffle_from(&mut self, first: usize) {
        let rest: Vec<usize> = (0..self.entries.len()).filter(|index| *index != first).collect();
        self.order = vec![first];
        self.order.extend(shuffled(rest));
        self.index = 0;
    }

    /// Turns the random order on or off; the current song stays.
    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        let current = self.current_index();
        self.shuffle = on;
        self.order.clear();
        self.index = current;
        if on && !self.entries.is_empty() {
            self.shuffle_from(current);
        }
    }

    /// Goes to the next song because the user asks; the repeated song doesn't hold it.
    ///
    /// Returns false if there are no more: then the first one becomes the current one.
    pub fn skip_next(&mut self) -> bool {
        if self.index + 1 < self.entries.len() {
            self.index += 1;
            return true;
        }
        if self.repeat != Repeat::One {
            self.index = 0;
        }
        self.repeat != Repeat::None
    }

    /// Goes to the previous song.
    pub fn skip_previous(&mut self) {
        if self.index > 0 {
            self.index -= 1;
        } else if self.repeat == Repeat::All {
            self.index = self.entries.len().saturating_sub(1);
        }
    }

    /// Makes a song the current one. Returns false if it isn't in the queue.
    pub fn select(&mut self, key: u64) -> bool {
        let Some(position) = self.entries.iter().position(|entry| entry.key == key) else {
            return false;
        };
        self.index = match self.order.iter().position(|index| *index == position) {
            Some(index) => index,
            None => position,
        };
        true
    }

    /// Removes a song. The next one becomes the current one if it was playing.
    pub fn remove(&mut self, key: u64) {
        let Some(position) = self.entries.iter().position(|entry| entry.key == key) else {
            return;
        };
        let place = self.order.iter().position(|index| *index == position).unwrap_or(position);
        self.entries.remove(position);
        if self.shuffle {
            self.order.remove(place);
            for index in &mut self.order {
                if *index > position {
                    *index -= 1;
                }
            }
        }
        if place < self.index {
            self.index -= 1;
        }
        if self.index >= self.entries.len() {
            self.index = 0;
        }
    }

    /// Moves a song to another place of the list; the current one keeps playing.
    ///
    /// * `to` - Position in which it has to be, counted before moving it.
    pub fn move_to(&mut self, key: u64, to: usize) {
        let Some(from) = self.entries.iter().position(|entry| entry.key == key) else {
            return;
        };
        let current = self.current().map(|entry| entry.key);
        let ordered: Vec<u64> =
            self.order.iter().map(|index| self.entries[*index].key).collect();
        let entry = self.entries.remove(from);
        let to = if to > from { to - 1 } else { to };
        self.entries.insert(to.min(self.entries.len()), entry);
        self.order = ordered
            .iter()
            .filter_map(|key| self.entries.iter().position(|entry| entry.key == *key))
            .collect();
        if let Some(current) = current {
            self.select(current);
        }
    }

    /// Empties the queue.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.index = 0;
    }

    /// Changes the songs with an id, to update their stars or favourite.
    pub fn update_songs(&mut self, id: &str, change: impl Fn(&mut Song)) {
        for entry in self.entries.iter_mut().filter(|entry| entry.song.id == id) {
            change(&mut entry.song);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::tests_support::songs;

    /// Queue with songs "a0", "a1"...
    fn queue(count: usize) -> Queue {
        let mut queue = Queue::default();
        queue.replace(songs("a", count, |_| ()), None);
        queue
    }

    /// Ids of the songs as they are shown.
    fn ids(queue: &Queue) -> Vec<&str> {
        queue.entries().iter().map(|entry| entry.song.id.as_str()).collect()
    }

    /// Id of the current song.
    fn current(queue: &Queue) -> &str {
        &queue.current().unwrap().song.id
    }

    #[test]
    fn starts_at_the_chosen_song_and_ends_at_the_first() {
        let mut queue = Queue::default();
        queue.replace(songs("a", 3, |_| ()), Some("a1"));
        assert_eq!(current(&queue), "a1");
        assert!(queue.skip_next());
        assert!(queue.next().is_none());
        assert!(!queue.skip_next());
        assert_eq!(current(&queue), "a0");
    }

    #[test]
    fn repeats_one_or_all() {
        let mut queue = queue(2);
        queue.repeat = Repeat::One;
        assert_eq!(queue.next().unwrap().song.id, "a0");
        assert!(queue.skip_next());
        assert_eq!(current(&queue), "a1");
        queue.repeat = Repeat::All;
        assert_eq!(queue.next().unwrap().song.id, "a0");
        queue.skip_next();
        queue.skip_previous();
        assert_eq!(current(&queue), "a1");
    }

    #[test]
    fn adds_songs_next_and_last() {
        let mut queue = queue(2);
        queue.add(songs("n", 1, |_| ()), true);
        queue.add(songs("l", 1, |_| ()), false);
        assert_eq!(ids(&queue), ["a0", "n0", "a1", "l0"]);
    }

    #[test]
    fn shuffles_without_losing_songs_nor_the_current_one() {
        let mut queue = queue(20);
        queue.skip_next();
        queue.set_shuffle(true);
        assert_eq!(current(&queue), "a1");
        queue.add(songs("n", 2, |_| ()), true);
        let next: Vec<String> = queue.upcoming().take(2).map(|e| e.song.id.clone()).collect();
        assert_eq!(next, ["n0", "n1"]);
        queue.add(songs("l", 3, |_| ()), false);
        let mut played: Vec<u64> = queue.upcoming().map(|entry| entry.key).collect();
        played.sort_unstable();
        played.dedup();
        assert_eq!(played.len(), 24);
        queue.set_shuffle(false);
        assert_eq!(current(&queue), "a1");
        assert_eq!(ids(&queue)[..5], ["a0", "a1", "n0", "n1", "a2"]);
    }

    #[test]
    fn removes_and_moves_songs_keeping_the_current_one() {
        for shuffle in [false, true] {
            let mut queue = queue(5);
            queue.select(2);
            queue.set_shuffle(shuffle);
            queue.remove(0);
            assert_eq!(current(&queue), "a2");
            queue.move_to(4, 0);
            assert_eq!(ids(&queue), ["a4", "a1", "a2", "a3"]);
            assert_eq!(current(&queue), "a2");
            queue.move_to(4, 3);
            assert_eq!(ids(&queue), ["a1", "a2", "a4", "a3"]);
            queue.remove(2);
            assert_ne!(current(&queue), "a2");
            assert_eq!(queue.entries().len(), 3);
        }
    }
}
