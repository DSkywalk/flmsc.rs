//! Requests of the views: lists, pages, radios and changes of the library.

use super::parse::{self, list, text};
use super::{ApiError, Client};
use crate::model::{Album, Artist, Genre, Named, Playlist, Song};
use crate::player::listens::Listen;
use crate::rules::home::{
    DailyPick, daily_genres, day_number, favourite_artist, pick_daily_albums, pick_mix_genres,
    top_genres,
};
use crate::rules::radio_mix::{RADIO_SIZE, build_radio};
use crate::rules::special_albums::{
    is_special_album, normalize_text, without_special_album_songs, without_special_albums,
};
use crate::rules::tops::{Chart, ChartKind, Place};
use crate::rules::{SongSource, random};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::thread;

/// Items requested each time by the lists that grow while the user goes down.
pub const PAGE_SIZE: usize = 60;

/// Cards of each Home row, as on Android.
const ROW_SIZE: usize = 20;

/// Name of the library in a new installation of Navidrome.
const NEW_LIBRARY: &str = "Music Library";

/// Most played albums that decide the favourite genres and artist.
const TASTE_SAMPLE: usize = 60;

/// Songs requested and queued when a Mix starts.
const MIX_SAMPLE: usize = 50;
const MIX_START: usize = 25;

/// Songs shown in the "Your favourites" section of an artist.
const ARTIST_FAVOURITES: usize = 4;

/// Extra filters of a list, as the server names them.
type Filters<'a> = &'a [(&'a str, String)];

/// A page of a list; `total` counts the server's items, before hiding special albums.
#[derive(Clone, Debug, Default)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub start: usize,
    pub total: usize,
}

/// Orders of the album list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AlbumSort {
    #[default]
    Favourites,
    Name,
    Artist,
    Year,
    Newest,
    Recent,
    Discover,
}

impl AlbumSort {
    /// Name and direction of the order for the server.
    fn server_order(self) -> (&'static str, &'static str) {
        match self {
            Self::Favourites => ("play_count", "DESC"),
            Self::Name => ("name", "ASC"),
            Self::Artist => ("album_artist", "ASC"),
            Self::Year => ("max_year", "DESC"),
            Self::Newest => ("recently_added", "DESC"),
            Self::Recent => ("play_date", "DESC"),
            Self::Discover => ("random", "ASC"),
        }
    }
}

/// Which albums a list shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct AlbumFilter {
    pub sort: AlbumSort,
    pub search: String,
    pub year: Option<i32>,
    pub genre_id: Option<String>,
    pub only_favourites: bool,
}

/// Which artists a list shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ArtistFilter {
    pub by_name: bool,
    pub search: String,
    pub only_favourites: bool,
}

/// Everything the Home page shows; an empty row is hidden by the page.
#[derive(Clone, Debug, Default)]
pub struct Home {
    pub daily: Vec<DailyPick>,
    pub newest: Vec<Album>,
    /// None if the server doesn't have them.
    pub charts: Vec<Chart>,
    pub mix_genres: Vec<String>,
    pub recent: Vec<Album>,
    pub top: Vec<Album>,
    pub discover: Vec<Album>,
    pub top_rated: Vec<Song>,
    pub favourite_artist: Option<Named>,
    /// The last updated first.
    pub playlists: Vec<Playlist>,
}

/// Sections of an artist page.
#[derive(Clone, Debug, Default)]
pub struct ArtistPage {
    pub artist: Artist,
    pub biography: String,
    pub favourites: Vec<Song>,
    pub discography: Vec<Album>,
    pub singles: Vec<Album>,
    pub appears_on: Vec<Album>,
    pub extras: Vec<Album>,
}

/// What a search finds, by kind of item.
#[derive(Clone, Debug, Default)]
pub struct SearchResults {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub songs: Vec<Song>,
}

/// Kinds of items that can be rated or marked as favourites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Song,
    Album,
    Artist,
}

/// Requests a list of the Navidrome API.
///
/// * `resource` - Name of the list.
/// * `order` - Field and direction.
/// * `range` - First item and number of items; 0 asks for all of them.
/// * `filters` - Extra filters.
/// * `convert` - Turns an item of the server into one of the app.
fn fetch_list<T>(
    client: &Client,
    resource: &str,
    order: (&str, &str),
    range: (usize, usize),
    filters: Filters,
    convert: impl Fn(&Value) -> T,
) -> Result<Page<T>, ApiError> {
    let (start, limit) = range;
    let end = if limit == 0 { 0 } else { start + limit };
    let mut params: Vec<(&str, String)> = vec![
        ("_start", start.to_string()),
        ("_end", end.to_string()),
        ("_sort", order.0.to_owned()),
        ("_order", order.1.to_owned()),
    ];
    params.extend(filters.iter().cloned());
    let path = format!("{resource}?{}", super::client::query(&params));
    let (data, total) = client.native("GET", &path, None)?;
    Ok(Page {
        items: list(&data, convert),
        start,
        total,
    })
}

/// Requests albums, special ones included.
fn fetch_albums(
    client: &Client,
    sort: AlbumSort,
    range: (usize, usize),
    filters: Filters,
) -> Result<Page<Album>, ApiError> {
    let mut all = filters.to_vec();
    all.push(("missing", "false".into()));
    fetch_list(client, "album", sort.server_order(), range, &all, parse::album)
}

/// Requests songs, those of special albums included.
fn fetch_songs(
    client: &Client,
    order: (&str, &str),
    limit: usize,
    filters: Filters,
) -> Result<Vec<Song>, ApiError> {
    let mut all = filters.to_vec();
    all.push(("missing", "false".into()));
    fetch_list(client, "song", order, (0, limit), &all, parse::song).map(|page| page.items)
}

/// Waits for the result of a thread of a scope.
fn join<T>(handle: thread::ScopedJoinHandle<T>) -> T {
    handle.join().expect("request thread panicked")
}

/// Page of the album grid; special albums are removed without changing the server's offsets.
pub fn album_page(client: &Client, filter: &AlbumFilter, start: usize) -> Result<Page<Album>, ApiError> {
    let mut params: Vec<(&str, String)> = Vec::new();
    if !filter.search.is_empty() {
        params.push(("name", filter.search.clone()));
    }
    params.extend(filter.year.map(|year| ("year", year.to_string())));
    params.extend(filter.genre_id.clone().map(|id| ("genre_id", id)));
    if filter.only_favourites {
        params.push(("starred", "true".into()));
    }
    let mut page = fetch_albums(client, filter.sort, (start, PAGE_SIZE), &params)?;
    page.items = without_special_albums(page.items);
    Ok(page)
}

/// Page of the artist grid.
pub fn artist_page(client: &Client, filter: &ArtistFilter, start: usize) -> Result<Page<Artist>, ApiError> {
    let order = if filter.by_name { ("name", "ASC") } else { ("playCount", "DESC") };
    let mut params: Vec<(&str, String)> =
        vec![("role", "albumartist".into()), ("missing", "false".into())];
    if !filter.search.is_empty() {
        params.push(("name", filter.search.clone()));
    }
    if filter.only_favourites {
        params.push(("starred", "true".into()));
    }
    fetch_list(client, "artist", order, (start, PAGE_SIZE), &params, parse::artist)
}

/// Name that the owner of the server gave to its first library, which every user can read.
///
/// Returns an empty text if it still has the one of a new installation.
pub fn server_name(client: &Client) -> Result<String, ApiError> {
    let folders = client.subsonic("getMusicFolders", &[])?;
    let name = parse::text(&folders["musicFolders"]["musicFolder"][0], "name");
    Ok(if name == NEW_LIBRARY { String::new() } else { name })
}

/// Every genre of the library, by name.
pub fn genres(client: &Client) -> Result<Vec<Genre>, ApiError> {
    let filters = [("tag_name", "genre".to_owned())];
    let order = ("tagValue", "ASC");
    fetch_list(client, "tag", order, (0, 0), &filters, parse::genre).map(|page| page.items)
}

/// Genres of the last albums played, most recent first; they order the genres page.
pub fn recent_genres(client: &Client) -> Result<Vec<String>, ApiError> {
    let albums = fetch_albums(client, AlbumSort::Recent, (0, 100), &[])?.items;
    let mut names: Vec<String> = Vec::new();
    for album in albums.iter().filter(|album| album.last_played.is_some()) {
        for genre in &album.genres {
            if !names.contains(&genre.name) {
                names.push(genre.name.clone());
            }
        }
    }
    Ok(names)
}

/// Songs of a genre, by title.
pub fn genre_songs(client: &Client, genre_id: &str) -> Result<Vec<Song>, ApiError> {
    let filters = [("genre_id", genre_id.to_owned())];
    fetch_songs(client, ("title", "ASC"), 500, &filters).map(without_special_album_songs)
}

/// Every playlist the user can see, the last updated first.
pub fn playlists(client: &Client) -> Result<Vec<Playlist>, ApiError> {
    let order = ("updatedAt", "DESC");
    fetch_list(client, "playlist", order, (0, 0), &[], parse::playlist).map(|page| page.items)
}

/// Every rated song, best first.
pub fn top_rated(client: &Client, limit: usize) -> Result<Vec<Song>, ApiError> {
    let mut songs = fetch_songs(client, ("rating", "DESC"), limit, &[])?;
    songs.retain(|song| song.rating > 0);
    Ok(songs)
}

/// Searches artists, albums and songs by name, the most played first.
pub fn search(client: &Client, words: &str) -> Result<SearchResults, ApiError> {
    thread::scope(|scope| {
        let artists = scope.spawn(|| {
            let filters = [
                ("role", "albumartist".to_owned()),
                ("missing", "false".into()),
                ("name", words.to_owned()),
            ];
            fetch_list(client, "artist", ("playCount", "DESC"), (0, 12), &filters, parse::artist)
        });
        let albums = scope.spawn(|| {
            fetch_albums(client, AlbumSort::Favourites, (0, 40), &[("name", words.to_owned())])
        });
        let songs = fetch_songs(client, ("playCount", "DESC"), 60, &[("title", words.to_owned())]);

        let mut found = SearchResults {
            artists: join(artists)?.items,
            albums: without_special_albums(join(albums)?.items),
            songs: without_special_album_songs(songs?),
        };
        found.albums.truncate(ROW_SIZE);
        found.songs.truncate(30);
        Ok(found)
    })
}

/// An album with its songs in order.
pub fn album(client: &Client, id: &str) -> Result<Album, ApiError> {
    thread::scope(|scope| {
        let songs = scope.spawn(|| album_songs(client, id));
        let (data, _) = client.native("GET", &format!("album/{id}"), None)?;
        let mut album = parse::album(&data);
        album.songs = join(songs)?;
        // It's something more: the album is shown without it.
        album.plays = plays(client, &album.songs).ok();
        Ok(album)
    })
}

/// Songs whose plays are asked for at once, for the address not to be too long.
const PLAYS_GROUP: usize = 200;

/// Plays of some songs by everybody, by id. Songs without them aren't there.
///
/// Fails if the server doesn't count them.
fn plays(client: &Client, songs: &[Song]) -> Result<HashMap<String, u32>, ApiError> {
    let mut found = HashMap::new();
    for group in songs.chunks(PLAYS_GROUP) {
        let ids: Vec<(&str, String)> = group.iter().map(|song| ("id", song.id.clone())).collect();
        let path = format!("flmusic/plays?{}", super::client::query(&ids));
        let (data, _) = client.native("GET", &path, None)?;
        let counts = data.as_object().into_iter().flatten();
        found.extend(counts.map(|(id, count)| (id.clone(), count.as_u64().unwrap_or(0) as u32)));
    }
    Ok(found)
}

/// Charts of the last finished week and month, in the order of the server.
pub fn charts(client: &Client) -> Result<Vec<Chart>, ApiError> {
    let (data, _) = client.native("GET", "flmusic/charts", None)?;
    Ok(list(&data, parse::chart).into_iter().flatten().collect())
}

/// A chart with its songs.
pub fn chart(client: &Client, kind: &ChartKind) -> Result<(Chart, Vec<Place>), ApiError> {
    let (period, genre) = match kind {
        ChartKind::Week => ("week", ""),
        ChartKind::Month => ("month", ""),
        ChartKind::Genre(name) => ("month", name.as_str()),
    };
    let params = [("period", period.to_owned()), ("genre", genre.to_owned())];
    let path = format!("flmusic/chart?{}", super::client::query(&params));
    let (data, _) = client.native("GET", &path, None)?;
    let chart = parse::chart(&data);
    let chart = chart.ok_or_else(|| ApiError::Server("a chart can't be understood".into()))?;
    Ok((chart, list(&data["songs"], parse::place)))
}

/// Songs of an album, by disc and track.
pub fn album_songs(client: &Client, id: &str) -> Result<Vec<Song>, ApiError> {
    fetch_songs(client, ("album", "ASC"), 0, &[("album_id", id.to_owned())])
}

/// A song.
pub fn song(client: &Client, id: &str) -> Result<Song, ApiError> {
    let (data, _) = client.native("GET", &format!("song/{id}"), None)?;
    Ok(parse::song(&data))
}

/// A playlist with its songs in order.
pub fn playlist(client: &Client, id: &str) -> Result<(Playlist, Vec<Song>), ApiError> {
    thread::scope(|scope| {
        let songs = scope.spawn(|| playlist_songs(client, id));
        let (data, _) = client.native("GET", &format!("playlist/{id}"), None)?;
        Ok((parse::playlist(&data), join(songs)?))
    })
}

/// Songs of a playlist, in order.
pub fn playlist_songs(client: &Client, id: &str) -> Result<Vec<Song>, ApiError> {
    let resource = format!("playlist/{id}/tracks");
    let filters = [("missing", "false".to_owned())];
    let mut songs =
        fetch_list(client, &resource, ("id", "ASC"), (0, 0), &filters, parse::song)?.items;
    for song in &mut songs {
        song.playlist_id = Some(id.to_owned());
    }
    Ok(songs)
}

/// Loads the sections of an artist page, with their albums grouped as on Android.
pub fn artist(client: &Client, id: &str) -> Result<ArtistPage, ApiError> {
    thread::scope(|scope| {
        let info = scope.spawn(|| client.subsonic("getArtistInfo2", &[("id", id.to_owned())]));
        let albums = scope.spawn(|| {
            fetch_albums(client, AlbumSort::Year, (0, 500), &[("artist_id", id.to_owned())])
        });
        let songs = scope.spawn(|| most_played_songs(client, ("artists_id", id.to_owned())));
        let (data, _) = client.native("GET", &format!("artist/{id}"), None)?;
        let artist = parse::artist(&data);

        let mut newest_first = join(albums)?.items;
        newest_first.sort_by_cached_key(|album| {
            (std::cmp::Reverse(album.year.unwrap_or(0)), normalize_text(&album.name))
        });
        let (own, appears_on): (Vec<Album>, Vec<Album>) = newest_first
            .into_iter()
            .partition(|album| album.album_artists.iter().any(|artist| artist.id == id));
        let (extras, regular): (Vec<Album>, Vec<Album>) =
            own.into_iter().partition(|album| is_special_album(&album.name));
        let (singles, discography) = regular.into_iter().partition(|album: &Album| {
            album.release_types.iter().any(|kind| kind.eq_ignore_ascii_case("single"))
        });

        let mut favourites = without_special_album_songs(join(songs));
        favourites.truncate(ARTIST_FAVOURITES);
        let info = join(info).unwrap_or_default();
        let biography = text(&info["artistInfo2"], "biography");
        Ok(ArtistPage {
            biography: if biography.is_empty() { artist.biography.clone() } else { biography },
            artist,
            favourites,
            discography,
            singles,
            appears_on,
            extras,
        })
    })
}

/// Songs with plays of an album or artist, most played first; none if the server can't tell.
fn most_played_songs(client: &Client, filter: (&str, String)) -> Vec<Song> {
    let mut songs = fetch_songs(client, ("playCount", "DESC"), 25, &[filter]).unwrap_or_default();
    songs.retain(|song| song.play_count > 0);
    songs
}

/// Number of the current local day.
pub fn today() -> i32 {
    let now = chrono::Local::now();
    day_number(now.timestamp(), i64::from(now.offset().local_minus_utc()))
}

/// Loads everything the Home page shows, together so that it appears at once.
///
/// `kept` is the previous Home of the same session, if there is one: its random row stays still
/// and its albums of the day are used again while they are valid.
pub fn home(client: &Client, kept: Option<(&Home, i32)>) -> Result<Home, ApiError> {
    let day = today();
    thread::scope(|scope| {
        let albums = |sort: AlbumSort, limit: usize| {
            scope.spawn(move || {
                fetch_albums(client, sort, (0, limit), &[])
                    .map(|page| without_special_albums(page.items))
            })
        };
        let newest = albums(AlbumSort::Newest, ROW_SIZE * 2);
        let recent = albums(AlbumSort::Recent, ROW_SIZE * 2);
        let most_played = albums(AlbumSort::Favourites, TASTE_SAMPLE);
        let kept_discover = kept.map(|(home, _)| home.discover.clone()).filter(|d| !d.is_empty());
        let discover = if kept_discover.is_some() {
            None
        } else {
            Some(albums(AlbumSort::Discover, ROW_SIZE * 2))
        };
        let rated = scope.spawn(|| top_rated(client, ROW_SIZE));
        let charts = scope.spawn(|| charts(client));
        let genre_list = scope.spawn(|| genres(client));
        let playlist_list = scope.spawn(|| playlists(client));

        let newest = join(newest)?;
        let mut played = join(most_played).unwrap_or_default();
        played.retain(|album| album.play_count > 0);
        let genre_list = join(genre_list).unwrap_or_default();
        let top_names = top_genres(&played, &genre_list);
        let slots = daily_genres(&top_names);

        let kept_daily = kept
            .filter(|(home, kept_day)| *kept_day == day && !home.daily.is_empty())
            .map(|(home, _)| home.daily.clone());
        let daily = kept_daily.unwrap_or_else(|| {
            pick_daily_albums(&slots, &albums_of(client, &slots, &genre_list), day)
        });

        let first = |mut albums: Vec<Album>| {
            albums.truncate(ROW_SIZE);
            albums
        };
        let mut recent = join(recent).unwrap_or_default();
        recent.retain(|album| album.last_played.is_some());
        let discover = kept_discover
            .or_else(|| discover.and_then(|handle| join(handle).ok()))
            .unwrap_or_default();
        Ok(Home {
            daily,
            newest: first(newest),
            charts: join(charts).unwrap_or_default(),
            mix_genres: pick_mix_genres(&top_names, &genre_list, day),
            recent: first(recent),
            favourite_artist: favourite_artist(&played),
            top: first(played),
            discover: first(discover),
            top_rated: join(rated).unwrap_or_default(),
            playlists: join(playlist_list).unwrap_or_default(),
        })
    })
}

/// Albums of some genres, without special releases.
fn albums_of(client: &Client, names: &[String], all: &[Genre]) -> HashMap<String, Vec<Album>> {
    let mut unique = names.to_vec();
    unique.sort();
    unique.dedup();
    thread::scope(|scope| {
        let handles: Vec<_> = unique
            .into_iter()
            .map(|name| {
                scope.spawn(move || {
                    let id = all.iter().find(|genre| genre.name == name).map(|g| g.id.clone());
                    let albums = id.map_or_else(Vec::new, |id| {
                        fetch_albums(client, AlbumSort::Name, (0, 500), &[("genre_id", id)])
                            .map(|page| page.items)
                            .unwrap_or_default()
                    });
                    (name, without_special_albums(albums))
                })
            })
            .collect();
        handles.into_iter().map(join).collect()
    })
}

/// Song source of the DJ and the radios for a server.
pub struct ServerSongs<'a>(pub &'a Client);

impl ServerSongs<'_> {
    /// Random songs of the library, or of a genre.
    fn random(&self, genre: Option<&str>, limit: usize) -> Vec<Song> {
        let mut params = vec![("size", limit.to_string())];
        params.extend(genre.map(|genre| ("genre", genre.to_owned())));
        let answer = self.0.subsonic("getRandomSongs", &params).unwrap_or_default();
        list(&answer["randomSongs"]["song"], parse::subsonic_song)
    }

    /// Random songs that match a filter.
    fn random_by(&self, filter: (&str, String), limit: usize) -> Vec<Song> {
        fetch_songs(self.0, ("random", "ASC"), limit, &[filter]).unwrap_or_default()
    }

    /// Songs that the server finds similar to an item.
    ///
    /// * `endpoint` - `getSimilarSongs` for songs and albums, `getSimilarSongs2` for artists.
    fn similar(&self, endpoint: &str, id: &str, limit: usize) -> Vec<Song> {
        let params = [("id", id.to_owned()), ("count", limit.to_string())];
        let answer = self.0.subsonic(endpoint, &params).unwrap_or_default();
        let key = endpoint.trim_start_matches("getS");
        list(&answer[format!("s{key}")]["song"], parse::subsonic_song)
    }
}

impl SongSource for ServerSongs<'_> {
    /// Songs of an album.
    fn album_songs(&self, album_id: &str, limit: usize) -> Vec<Song> {
        self.random_by(("album_id", album_id.to_owned()), limit)
    }
    /// Songs of an artist.
    fn artist_songs(&self, artist_id: &str, limit: usize) -> Vec<Song> {
        self.random_by(("artists_id", artist_id.to_owned()), limit)
    }
    /// Songs of a genre.
    fn genre_songs(&self, genre: &str, limit: usize) -> Vec<Song> {
        self.random(Some(genre), limit)
    }
    /// Songs from anywhere, by chance.
    fn library_songs(&self, limit: usize) -> Vec<Song> {
        self.random(None, limit)
    }
    /// Songs that the server finds alike.
    fn similar_songs(&self, song_id: &str, limit: usize) -> Vec<Song> {
        let mut songs = self.similar("getSimilarSongs", song_id, limit);
        songs.retain(|song| song.id != song_id);
        songs
    }
}

/// Songs that start a Genre Mix, marked with the genre so that the DJ keeps the mix going.
pub fn mix_songs(client: &Client, genre: &str) -> Vec<Song> {
    let mut songs =
        without_special_album_songs(ServerSongs(client).genre_songs(genre, MIX_SAMPLE));
    songs.truncate(MIX_START);
    for song in &mut songs {
        song.mix_genre = Some(genre.to_owned());
    }
    songs
}

/// Songs of an album or artist radio, in playing order.
///
/// It's the server's own radio, or a mix built from the library if the server has none.
///
/// * `album_id` - Album of the radio, if it's of an album.
/// * `artist_id` - The artist, or the artist of the album.
pub fn radio_songs(client: &Client, album_id: Option<&str>, artist_id: Option<&str>) -> Vec<Song> {
    let source = ServerSongs(client);
    let from_server = match (album_id, artist_id) {
        (Some(id), _) => source.similar("getSimilarSongs", id, RADIO_SIZE),
        (None, Some(id)) => source.similar("getSimilarSongs2", id, RADIO_SIZE),
        (None, None) => Vec::new(),
    };
    let from_server = without_special_album_songs(from_server);
    if !from_server.is_empty() {
        return from_server;
    }
    let filter = match album_id {
        Some(id) => ("album_id", id.to_owned()),
        None => ("artists_id", artist_id.unwrap_or_default().to_owned()),
    };
    build_radio(album_id, artist_id, &most_played_songs(client, filter), &source)
}

/// Random songs of a genre for its shuffle button.
pub fn shuffled_genre(client: &Client, genre: &str, count: usize) -> Vec<Song> {
    random::shuffled(without_special_album_songs(
        ServerSongs(client).genre_songs(genre, count),
    ))
}

/// Songs of several albums, one album after another in the given order.
pub fn albums_songs(client: &Client, albums: &[Album]) -> Result<Vec<Song>, ApiError> {
    let mut songs: Vec<Song> = Vec::new();
    for group in albums.chunks(100) {
        let filters: Vec<(&str, String)> =
            group.iter().map(|album| ("album_id", album.id.clone())).collect();
        songs.extend(fetch_songs(client, ("album", "ASC"), 0, &filters)?);
    }
    let order: HashMap<&str, usize> =
        albums.iter().enumerate().map(|(index, album)| (album.id.as_str(), index)).collect();
    songs.sort_by_key(|song| {
        let position = order.get(song.album_id.as_str()).copied().unwrap_or(albums.len());
        (position, song.disc, song.track)
    });
    Ok(songs)
}

/// Gives stars to an item (0 removes them).
pub fn set_rating(client: &Client, id: &str, rating: u8) -> Result<(), ApiError> {
    let params = [("id", id.to_owned()), ("rating", rating.to_string())];
    client.subsonic("setRating", &params).map(drop)
}

/// Adds an item to the favourites or removes it.
pub fn set_favourite(client: &Client, kind: ItemKind, id: &str, on: bool) -> Result<(), ApiError> {
    let key = match kind {
        ItemKind::Song => "id",
        ItemKind::Album => "albumId",
        ItemKind::Artist => "artistId",
    };
    let endpoint = if on { "star" } else { "unstar" };
    client.subsonic(endpoint, &[(key, id.to_owned())]).map(drop)
}

/// Tells the server that a song is playing.
pub fn now_playing(client: &Client, id: &str) -> Result<(), ApiError> {
    let params = [("id", id.to_owned()), ("submission", "false".to_owned())];
    client.subsonic("scrobble", &params).map(drop)
}

/// Tells the server that a song has been listened to. Servers that don't know the parameter of
/// the playlist ignore it.
pub fn scrobble(client: &Client, listen: &Listen) -> Result<(), ApiError> {
    let mut params = vec![
        ("id", listen.song_id.clone()),
        ("submission", "true".to_owned()),
        ("time", listen.started.to_string()),
    ];
    params.extend(listen.playlist.clone().map(|id| ("playlistId", id)));
    client.subsonic("scrobble", &params).map(drop)
}

/// Creates a playlist and returns its id.
pub fn create_playlist(client: &Client, name: &str, public: bool) -> Result<String, ApiError> {
    let body = json!({"name": name, "public": public, "comment": ""});
    let (data, _) = client.native("POST", "playlist", Some(&body))?;
    Ok(text(&data, "id"))
}

/// Changes the name and the visibility of a playlist.
pub fn update_playlist(client: &Client, playlist: &Playlist) -> Result<(), ApiError> {
    let body = json!({
        "name": playlist.name,
        "public": playlist.public,
        "comment": playlist.description,
        "ownerId": playlist.owner_id,
    });
    client.native("PUT", &format!("playlist/{}", playlist.id), Some(&body)).map(drop)
}

/// Changes the picture of a playlist.
///
/// * `kind` - Type of the picture ("image/png"...).
pub fn set_playlist_image(
    client: &Client,
    id: &str,
    kind: &str,
    picture: &[u8],
) -> Result<(), ApiError> {
    client.upload_image(&format!("playlist/{id}/image"), kind, picture)
}

/// Deletes a playlist.
pub fn delete_playlist(client: &Client, id: &str) -> Result<(), ApiError> {
    client.native("DELETE", &format!("playlist/{id}"), None).map(drop)
}

/// Adds songs at the end of a playlist, skipping the ones it already has.
///
/// Returns how many were added.
pub fn add_to_playlist(client: &Client, id: &str, song_ids: &[String]) -> Result<usize, ApiError> {
    let current = playlist_songs(client, id)?;
    let mut new: Vec<&String> = Vec::new();
    for song_id in song_ids {
        if !current.iter().any(|song| song.id == *song_id) && !new.contains(&song_id) {
            new.push(song_id);
        }
    }
    if !new.is_empty() {
        let body = json!({ "ids": new });
        client.native("POST", &format!("playlist/{id}/tracks"), Some(&body))?;
    }
    Ok(new.len())
}

/// Moves a song of a playlist to the place of another one.
///
/// * `shown` - Ids of the songs in the order that the user sees.
///
/// Returns false, without moving anything, if the playlist isn't like that any more: the server
/// only knows its songs by their position.
pub fn move_in_playlist(
    client: &Client,
    id: &str,
    shown: &[String],
    from: usize,
    to: usize,
) -> Result<bool, ApiError> {
    let current = playlist_songs(client, id)?;
    if !current.iter().map(|song| &song.id).eq(shown) {
        return Ok(false);
    }
    let place = |index: usize| current[index].playlist_item_id.clone().unwrap_or_default();
    let body = json!({ "insert_before": place(to) });
    client.native("PUT", &format!("playlist/{id}/tracks/{}", place(from)), Some(&body))?;
    Ok(true)
}

/// Removes an entry of a playlist.
pub fn remove_from_playlist(client: &Client, id: &str, item_id: &str) -> Result<(), ApiError> {
    let path = format!("playlist/{id}/tracks?id={}", super::client::encode(item_id));
    client.native("DELETE", &path, None).map(drop)
}
