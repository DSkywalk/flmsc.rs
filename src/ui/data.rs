//! What the views have asked the server for, kept in memory so that going back is instant.

use crate::api::library::{self, AlbumFilter, AlbumSort, ArtistFilter, Home, SearchResults};
use crate::api::{ApiError, Client};
use crate::model::{Album, Artist, Genre, Playlist, Song};
use crate::rules::tops::{Chart, ChartKind, Place};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Things kept at most; the ones not seen for longer are forgotten.
const MAX_SLOTS: usize = 80;

/// Songs in the "Top rated" page.
const TOP_RATED: usize = 100;

/// Something that a view needs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Home,
    Album(String),
    Artist(String),
    Playlist(String),
    Playlists,
    Genres,
    RecentGenres,
    GenreSongs(String),
    TopRated,
    Charts,
    Chart(ChartKind),
    Search(String),
    Albums(AlbumFilter),
    Artists(ArtistFilter),
}

/// A list that grows while the user goes down.
#[derive(Clone, Debug, Default)]
pub struct Paged<T> {
    pub items: Vec<T>,
    /// Position of the next page; None at the end.
    pub next: Option<usize>,
}

/// What the server answered to a [`Key`].
#[derive(Clone, Debug)]
pub enum Data {
    /// The Home page and the day when it was made.
    Home(Box<Home>, i32),
    Album(Box<Album>),
    Artist(Box<library::ArtistPage>),
    Playlist(Playlist, Vec<Song>),
    Playlists(Vec<Playlist>),
    Genres(Vec<Genre>),
    /// Names of genres in order.
    Names(Vec<String>),
    Songs(Vec<Song>),
    Charts(Vec<Chart>),
    Chart(Box<Chart>, Vec<Place>),
    Search(SearchResults),
    Albums(Paged<Album>),
    Artists(Paged<Artist>),
}

/// An item with rating and favourite mark, wherever it is.
pub enum ItemMut<'a> {
    Song(&'a mut Song),
    Album(&'a mut Album),
    Artist(&'a mut Artist),
}

impl Key {
    /// Time during which the data is shown again without asking for it.
    fn fresh_for(&self) -> Duration {
        let minutes = match self {
            Self::Genres | Self::GenreSongs(_) => 10,
            // A random list would change under the user when going back to it.
            Self::Albums(filter) if filter.sort == AlbumSort::Discover => 60,
            _ => 1,
        };
        Duration::from_secs(minutes * 60)
    }

    /// Asks the server for the data.
    ///
    /// * `old` - What there was before, to renew it.
    pub fn fetch(&self, client: &Client, old: Option<&Data>) -> Result<Data, ApiError> {
        Ok(match self {
            Self::Home => {
                let kept = match old {
                    Some(Data::Home(home, day)) => Some((&**home, *day)),
                    _ => None,
                };
                Data::Home(Box::new(library::home(client, kept)?), library::today())
            }
            Self::Album(id) => Data::Album(Box::new(library::album(client, id)?)),
            Self::Artist(id) => Data::Artist(Box::new(library::artist(client, id)?)),
            Self::Playlist(id) => {
                let (playlist, songs) = library::playlist(client, id)?;
                Data::Playlist(playlist, songs)
            }
            Self::Playlists => Data::Playlists(library::playlists(client)?),
            Self::Genres => Data::Genres(library::genres(client)?),
            Self::RecentGenres => Data::Names(library::recent_genres(client)?),
            Self::GenreSongs(id) => Data::Songs(library::genre_songs(client, id)?),
            Self::TopRated => Data::Songs(library::top_rated(client, TOP_RATED)?),
            Self::Charts => Data::Charts(library::charts(client)?),
            Self::Chart(kind) => {
                let (chart, places) = library::chart(client, kind)?;
                Data::Chart(Box::new(chart), places)
            }
            Self::Search(words) => Data::Search(library::search(client, words)?),
            Self::Albums(filter) => {
                let loaded = match old {
                    Some(Data::Albums(list)) => list.next.unwrap_or(list.items.len()),
                    _ => 0,
                };
                Data::Albums(pages(loaded, |start| library::album_page(client, filter, start))?)
            }
            Self::Artists(filter) => {
                let loaded = match old {
                    Some(Data::Artists(list)) => list.next.unwrap_or(list.items.len()),
                    _ => 0,
                };
                Data::Artists(pages(loaded, |start| library::artist_page(client, filter, start))?)
            }
        })
    }

    /// Asks for the next page of a list and joins it to what there was.
    pub fn fetch_more(&self, client: &Client, old: &Data) -> Result<Data, ApiError> {
        let mut data = old.clone();
        match (self, &mut data) {
            (Self::Albums(filter), Data::Albums(list)) => {
                if let Some(start) = list.next {
                    list.join(library::album_page(client, filter, start)?, |album| &album.id);
                }
            }
            (Self::Artists(filter), Data::Artists(list)) => {
                if let Some(start) = list.next {
                    list.join(library::artist_page(client, filter, start)?, |artist| &artist.id);
                }
            }
            _ => {}
        }
        Ok(data)
    }
}

/// Things with an id, for the lists that must not repeat them.
trait Identified {
    /// Id on the server.
    fn id(&self) -> &str;
}

impl Identified for Album {
    /// Gives the id.
    fn id(&self) -> &str {
        &self.id
    }
}

impl Identified for Artist {
    /// Gives the id.
    fn id(&self) -> &str {
        &self.id
    }
}

/// Loads the first page of a list, and the next ones until there are as many items as before.
fn pages<T: Identified>(
    loaded: usize,
    fetch: impl Fn(usize) -> Result<library::Page<T>, ApiError>,
) -> Result<Paged<T>, ApiError> {
    let mut list = Paged { items: Vec::new(), next: Some(0) };
    while let Some(start) = list.next {
        if start > 0 && start >= loaded {
            break;
        }
        list.join(fetch(start)?, |item| item.id());
    }
    Ok(list)
}

impl<T> Paged<T> {
    /// Adds a page. Lists that change can repeat an item in two pages; it's shown once.
    fn join(&mut self, page: library::Page<T>, id: impl Fn(&T) -> &str) {
        for item in page.items {
            if !self.items.iter().any(|other| id(other) == id(&item)) {
                self.items.push(item);
            }
        }
        let next = page.start + library::PAGE_SIZE;
        self.next = (next < page.total).then_some(next);
    }
}

impl Data {
    /// Visits everything that can be rated or marked as favourite.
    pub fn each_item(&mut self, visit: &mut dyn FnMut(ItemMut)) {
        let (mut songs, mut albums, mut artists): (Vec<_>, Vec<_>, Vec<_>) = Default::default();
        match self {
            Self::Home(home, _) => {
                albums.extend([&mut home.newest, &mut home.recent, &mut home.top]);
                albums.push(&mut home.discover);
                songs.push(&mut home.top_rated);
                for pick in &mut home.daily {
                    visit(ItemMut::Album(&mut pick.album));
                }
            }
            Self::Album(album) => {
                for song in &mut album.songs {
                    visit(ItemMut::Song(song));
                }
                visit(ItemMut::Album(album));
            }
            Self::Artist(page) => {
                visit(ItemMut::Artist(&mut page.artist));
                songs.push(&mut page.favourites);
                albums.extend([&mut page.discography, &mut page.singles]);
                albums.extend([&mut page.appears_on, &mut page.extras]);
            }
            Self::Playlist(_, list) | Self::Songs(list) => songs.push(list),
            Self::Chart(_, places) => {
                places.iter_mut().for_each(|place| visit(ItemMut::Song(&mut place.song)));
            }
            Self::Search(found) => {
                songs.push(&mut found.songs);
                albums.push(&mut found.albums);
                artists.push(&mut found.artists);
            }
            Self::Albums(list) => albums.push(&mut list.items),
            Self::Artists(list) => artists.push(&mut list.items),
            Self::Playlists(_) | Self::Genres(_) | Self::Names(_) | Self::Charts(_) => {}
        }
        songs.into_iter().flatten().for_each(|song| visit(ItemMut::Song(song)));
        albums.into_iter().flatten().for_each(|album| visit(ItemMut::Album(album)));
        artists.into_iter().flatten().for_each(|artist| visit(ItemMut::Artist(artist)));
    }
}

/// State of one of the things kept.
#[derive(Default)]
struct Slot {
    data: Option<Arc<Data>>,
    fetched: Option<Instant>,
    loading: bool,
    failed: bool,
    /// Last frame when a view used it.
    seen: u64,
}

/// What a view knows about something it needs.
#[derive(Clone, Default)]
pub struct Query {
    pub data: Option<Arc<Data>>,
    pub loading: bool,
    pub failed: bool,
}

/// Everything kept.
#[derive(Default)]
pub struct Cache {
    slots: HashMap<Key, Slot>,
}

impl Cache {
    /// Gives what there is, and says whether it has to be asked for.
    ///
    /// Old data is renewed only when a view starts to use it.
    ///
    /// * `frame` - Number of the current frame.
    pub fn look(&mut self, key: &Key, frame: u64) -> (Query, bool) {
        if self.slots.len() > MAX_SLOTS && !self.slots.contains_key(key) {
            let oldest = self.slots.iter().filter(|(_, slot)| !slot.loading);
            let oldest = oldest.min_by_key(|(_, slot)| slot.seen).map(|(key, _)| key.clone());
            oldest.map(|key| self.slots.remove(&key));
        }
        let slot = self.slots.entry(key.clone()).or_default();
        let is_new = slot.seen + 2 < frame || slot.seen == 0;
        slot.seen = frame;
        let is_old = slot.fetched.is_none_or(|moment| moment.elapsed() > key.fresh_for());
        let is_needed = slot.fetched.is_none() && !slot.failed || is_new && is_old;
        let ask = is_needed && !slot.loading;
        if ask {
            slot.loading = true;
        }
        let query = Query {
            data: slot.data.clone(),
            loading: slot.loading,
            failed: slot.failed,
        };
        (query, ask)
    }

    /// Gives what there is without asking for it.
    pub fn peek(&self, key: &Key) -> Option<Arc<Data>> {
        self.slots.get(key)?.data.clone()
    }

    /// Marks that something is being asked for; false if it already was.
    pub fn start(&mut self, key: &Key) -> bool {
        let slot = self.slots.entry(key.clone()).or_default();
        !std::mem::replace(&mut slot.loading, true)
    }

    /// Keeps an answer of the server.
    pub fn finish(&mut self, key: &Key, answer: Result<Data, ApiError>) {
        let Some(slot) = self.slots.get_mut(key) else {
            return;
        };
        slot.loading = false;
        slot.failed = answer.is_err();
        if let Ok(data) = answer {
            slot.data = Some(Arc::new(data));
            slot.fetched = Some(Instant::now());
        }
    }

    /// Moves a song of a playlist before the server knows it.
    ///
    /// Returns what there was, to go back if it can't be saved.
    pub fn move_song(&mut self, key: &Key, from: usize, to: usize) -> Option<Arc<Data>> {
        let data = self.slots.get_mut(key)?.data.as_mut()?;
        let before = Arc::clone(data);
        if let Data::Playlist(_, songs) = Arc::make_mut(data) {
            let song = songs.remove(from);
            songs.insert(to, song);
        }
        Some(before)
    }

    /// Puts back what there was before a change that couldn't be saved.
    pub fn restore(&mut self, key: &Key, before: Option<Arc<Data>>) {
        if let (Some(slot), Some(before)) = (self.slots.get_mut(key), before) {
            slot.data = Some(before);
        }
    }

    /// Makes something be asked for again when it's shown.
    pub fn expire(&mut self, key: &Key) {
        if let Some(slot) = self.slots.get_mut(key) {
            slot.fetched = None;
            slot.failed = false;
        }
    }

    /// Changes the items kept, wherever they are.
    pub fn update(&mut self, mut change: impl FnMut(ItemMut)) {
        for slot in self.slots.values_mut() {
            if let Some(data) = &mut slot.data {
                Arc::make_mut(data).each_item(&mut change);
            }
        }
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.slots.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use library::Page;

    /// Album with only an id.
    fn album(id: &str) -> Album {
        Album { id: id.into(), ..Album::default() }
    }

    #[test]
    fn joins_pages_without_repeating() {
        let fetch = |start: usize| {
            let items = if start == 0 { vec![album("a"), album("b")] } else { vec![album("b")] };
            Ok(Page { items, start, total: 70 })
        };
        let first = pages(0, fetch).unwrap();
        assert_eq!((first.items.len(), first.next), (2, Some(60)));
        let all = pages(70, fetch).unwrap();
        assert_eq!((all.items.len(), all.next), (2, None));
    }

    #[test]
    fn asks_once_and_renews_when_expired() {
        let mut cache = Cache::default();
        assert!(cache.look(&Key::Genres, 1).1);
        assert!(!cache.look(&Key::Genres, 2).1);
        cache.finish(&Key::Genres, Ok(Data::Genres(Vec::new())));
        assert!(!cache.look(&Key::Genres, 3).1);
        assert!(!cache.look(&Key::Genres, 90).1);
        cache.expire(&Key::Genres);
        assert!(cache.look(&Key::Genres, 91).1);
        cache.finish(&Key::Genres, Err(ApiError::Unauthorized));
        let (query, ask) = cache.look(&Key::Genres, 92);
        assert!(query.failed && query.data.is_some() && !ask);
    }

    #[test]
    fn moves_a_song_of_a_playlist_and_goes_back() {
        let mut cache = Cache::default();
        let key = Key::Playlist("p".into());
        cache.look(&key, 1);
        let song = |id: &str| Song { id: id.into(), ..Song::default() };
        let songs = ["a", "b", "c", "d"].map(song).to_vec();
        cache.finish(&key, Ok(Data::Playlist(Playlist::default(), songs)));
        let order = |cache: &Cache| {
            let Some(Data::Playlist(_, songs)) = cache.peek(&key).as_deref().cloned() else {
                panic!()
            };
            songs.iter().map(|song| song.id.as_str()).collect::<String>()
        };
        let before = cache.move_song(&key, 0, 2);
        assert_eq!(order(&cache), "bcad");
        cache.restore(&key, before);
        assert_eq!(order(&cache), "abcd");
        cache.move_song(&key, 3, 1);
        assert_eq!(order(&cache), "adbc");
    }

    #[test]
    fn updates_an_album_everywhere() {
        let mut cache = Cache::default();
        let (page, lists) = (Key::Album("a".into()), Key::Albums(AlbumFilter::default()));
        for key in [&page, &lists] {
            cache.look(key, 1);
        }
        cache.finish(&page, Ok(Data::Album(Box::new(album("a")))));
        let list = Paged { items: vec![album("a"), album("b")], next: None };
        cache.finish(&lists, Ok(Data::Albums(list)));
        cache.update(|item| {
            if let ItemMut::Album(album) = item
                && album.id == "a"
            {
                album.rating = 4;
            }
        });
        let Some(Data::Album(album)) = cache.peek(&page).as_deref().cloned() else { panic!() };
        let Some(Data::Albums(list)) = cache.peek(&lists).as_deref().cloned() else { panic!() };
        assert_eq!((album.rating, list.items[0].rating, list.items[1].rating), (4, 4, 0));
    }
}
