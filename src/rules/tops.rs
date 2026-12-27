//! The charts of the family: what they say of each song and the game of guessing the first ones.

use super::SongSource;
use super::random::shuffled;
use super::special_albums::{is_special_album, normalize_text};
use crate::model::{Named, Song};
use chrono::{DateTime, Datelike, Days, FixedOffset, Months, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Songs of the week that are covered until the user guesses them.
pub const COVERED: usize = 10;

/// Answers offered for each song, with the right one.
pub const ANSWERS: usize = 4;

/// Similar songs asked to the server to make the wrong answers.
const SIMILAR: usize = 40;

/// Songs asked for when there aren't enough similar ones.
const SAMPLE: usize = 50;

/// Genres of the songs that aren't in the chart of the week if they have no other one.
const BACKGROUND: [&str; 2] = ["soundtrack", "video game"];

const MONTHS: [&str; 12] = [
    "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre",
    "octubre", "noviembre", "diciembre",
];
const WEEKDAYS: [&str; 7] =
    ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];

/// Which chart: the one of the week, the one of the month or the one of a genre, also by months.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum ChartKind {
    #[default]
    Week,
    Month,
    Genre(String),
}

impl ChartKind {
    /// Name of its card.
    pub fn title(&self) -> &str {
        match self {
            Self::Week => "Top de la semana",
            Self::Month => "Top del mes",
            Self::Genre(name) => name,
        }
    }
}

/// A chart, without its songs.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub kind: ChartKind,
    pub from: DateTime<FixedOffset>,
    /// Moment when the next period started.
    pub to: DateTime<FixedOffset>,
    pub count: usize,
    /// The number one, if the server tells it.
    pub first: Option<Song>,
}

impl Chart {
    /// Identifies the period, for the game.
    pub fn period(&self) -> String {
        self.from.to_rfc3339()
    }

    /// Name of the chart with its dates.
    pub fn title(&self) -> String {
        let name = self.kind.title();
        let (from, to) = (self.from, self.to);
        if self.kind != ChartKind::Week {
            return format!("{name} · {}", month(from));
        }
        let start = if from.month() == to.month() { String::new() } else { format!(" de {}", month(from)) };
        format!("{name} · del {}{start} al {} de {}", from.day(), to.day(), month(to))
    }

    /// Tells when the next one comes out.
    pub fn next(&self) -> String {
        if self.kind == ChartKind::Week {
            let next = self.to + Days::new(7);
            let day = WEEKDAYS[next.weekday().num_days_from_monday() as usize];
            let time = format!("{}:{:02}", next.hour(), next.minute());
            return format!("El próximo sale el {day} {} de {} a las {time}", next.day(), month(next));
        }
        let next = self.to + Months::new(1);
        format!("El de {} sale el {} de {}", month(self.to), next.day(), month(next))
    }
}

/// Name of the month of a date.
fn month(date: DateTime<FixedOffset>) -> &'static str {
    MONTHS[date.month0() as usize]
}

/// A song in a chart.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub position: usize,
    /// Position in the period before; 0 if it wasn't there.
    pub previous: usize,
    /// Periods in the chart, with this one.
    pub times: usize,
    /// It went up for being a new record.
    pub is_new: bool,
    pub song: Song,
}

/// How a song has moved since the period before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Up(usize),
    Down(usize),
    Same,
    /// First time in the chart.
    New,
    /// First time, and the record is new too.
    Premiere,
    /// It was in an older chart.
    Back,
}

impl Place {
    /// Compares the position with the one before.
    pub fn movement(&self) -> Move {
        match self.previous {
            0 if self.times > 1 => Move::Back,
            0 if self.is_new => Move::Premiere,
            0 => Move::New,
            previous if previous > self.position => Move::Up(previous - self.position),
            previous if previous < self.position => Move::Down(self.position - previous),
            _ => Move::Same,
        }
    }
}

/// How the game of a week goes. It's kept only on this computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Game {
    /// Period of the chart.
    period: String,
    /// Ids of the songs still covered.
    covered: BTreeSet<String>,
    /// Ids of the ones guessed.
    guessed: BTreeSet<String>,
    /// Questions answered, right or wrong.
    pub answered: usize,
}

impl Game {
    /// Starts the game of a chart.
    pub fn new(period: String, places: &[Place]) -> Self {
        let covered = places.iter().take(COVERED).map(|place| place.song.id.clone()).collect();
        Self { period, covered, ..Self::default() }
    }

    /// Whether it's the game of a period.
    pub fn is_of(&self, period: &str) -> bool {
        self.period == period
    }

    /// Whether a song can't be shown yet.
    ///
    /// * `period` - The one of the chart where the song is.
    pub fn covers(&self, period: &str, id: &str) -> bool {
        self.is_of(period) && self.covered.contains(id)
    }

    /// Whether the user guessed a song.
    pub fn has_guessed(&self, period: &str, id: &str) -> bool {
        self.is_of(period) && self.guessed.contains(id)
    }

    /// Number of songs still covered.
    pub fn left(&self) -> usize {
        self.covered.len()
    }

    /// Number of songs guessed.
    pub fn hits(&self) -> usize {
        self.guessed.len()
    }

    /// Shows a song without having guessed it. Returns whether it was covered.
    pub fn uncover(&mut self, id: &str) -> bool {
        self.covered.remove(id)
    }

    /// Shows every song.
    pub fn uncover_all(&mut self) {
        self.covered.clear();
    }

    /// Notes the answer of the user, which uncovers the song.
    pub fn answer(&mut self, id: &str, is_right: bool) {
        if self.uncover(id) {
            self.answered += 1;
            if is_right {
                self.guessed.insert(id.to_owned());
            }
        }
    }

    /// Song to ask for after another one: the covered one before it in the list, going to the
    /// first, or the last covered one if there are none.
    ///
    /// * `after` - Position of the last song asked for.
    pub fn next<'a>(&self, places: &'a [Place], after: usize) -> Option<&'a Place> {
        let is_covered = |place: &&Place| self.covered.contains(&place.song.id);
        let mut covered = places.iter().rev().filter(is_covered);
        covered.clone().find(|place| place.position < after).or_else(|| covered.next())
    }
}

/// Title of a song without what tells its versions apart: "Uno (Live) - Remastered" gives "uno".
fn plain_title(song: &Song) -> String {
    let title = normalize_text(&song.name);
    let end = ["(", "[", " - "].iter().filter_map(|mark| title.find(mark)).min();
    let plain = title[..end.unwrap_or(title.len())].trim();
    if plain.is_empty() { title } else { plain.to_owned() }
}

/// Whether a song only has genres that never enter the chart of the week, as the server decides:
/// the user would discard it at once.
fn is_background(song: &Song) -> bool {
    let mut names = song.genres.iter().map(|genre| normalize_text(&genre.name)).peekable();
    names.peek().is_some() && names.all(|name| BACKGROUND.contains(&name.as_str()))
}

/// Chooses the answers offered for a song, in any order: the right one, another one of the same
/// artist and two of other artists, all of them similar according to the server. As the DJ does, it
/// uses the genre and then the library if there aren't enough.
///
/// * `shown` - Songs that can be seen in the list, which nobody would choose.
pub fn pick_answers(song: &Song, shown: &[Song], source: &dyn SongSource) -> Vec<Song> {
    let is_same_artist = |other: &Song| {
        normalize_text(&song.artist) == normalize_text(&other.artist)
            || song
                .artists
                .iter()
                .any(|one| !one.id.is_empty() && other.artists.iter().any(|two| one.id == two.id))
    };
    let mut used: BTreeSet<String> = shown.iter().map(plain_title).collect();
    used.insert(plain_title(song));
    let mut answers = vec![song.clone()];
    let mut add = |pool: Vec<Song>, same_artist: bool, limit: usize| {
        for other in shuffled(pool) {
            // The others are of different artists.
            let is_repeated = !same_artist
                && answers.iter().any(|answer| answer.artist == other.artist);
            if answers.len() < limit
                && is_same_artist(&other) == same_artist
                && !is_repeated
                && !is_special_album(&other.album)
                && !is_background(&other)
                && used.insert(plain_title(&other))
            {
                answers.push(other);
            }
        }
        answers.len() < limit
    };
    let similar = source.similar_songs(&song.id, SIMILAR);
    let mut needs_more = add(similar.clone(), true, 2);
    for artist in song.artists.iter().filter(|artist| !artist.id.is_empty()) {
        if needs_more {
            needs_more = add(source.artist_songs(&artist.id, SAMPLE), true, 2);
        }
    }
    needs_more = add(similar, false, ANSWERS);
    let is_listened = |genre: &&Named| !BACKGROUND.contains(&normalize_text(&genre.name).as_str());
    if needs_more && let Some(genre) = song.genres.iter().find(is_listened) {
        needs_more = add(source.genre_songs(&genre.name, SAMPLE), false, ANSWERS);
    }
    if needs_more {
        add(source.library_songs(SAMPLE), false, ANSWERS);
    }
    shuffled(answers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::tests_support::{FakeSource, count, song, songs};

    /// Builds a chart between two dates.
    fn chart(kind: ChartKind, from: &str, to: &str) -> Chart {
        let date = |text: &str| DateTime::parse_from_rfc3339(text).unwrap();
        Chart { kind, from: date(from), to: date(to), count: 40, first: None }
    }

    /// Builds a place of a chart.
    fn place(position: usize, previous: usize, times: usize, is_new: bool) -> Place {
        Place { position, previous, times, is_new, song: song(&format!("s{position}")) }
    }

    #[test]
    fn writes_the_dates() {
        let week = chart(ChartKind::Week, "2026-12-19T08:00:00+01:00", "2026-12-26T08:00:00+01:00");
        assert_eq!(week.title(), "Top de la semana · del 19 al 26 de diciembre");
        assert_eq!(week.next(), "El próximo sale el sábado 2 de enero a las 8:00");
        let week = chart(ChartKind::Week, "2026-11-28T08:00:00+01:00", "2026-12-05T08:00:00+01:00");
        assert_eq!(week.title(), "Top de la semana · del 28 de noviembre al 5 de diciembre");
        let (from, to) = ("2026-11-01T00:00:00+01:00", "2026-12-01T00:00:00+01:00");
        let month = chart(ChartKind::Month, from, to);
        assert_eq!(month.title(), "Top del mes · noviembre");
        assert_eq!(month.next(), "El de diciembre sale el 1 de enero");
        assert_eq!(chart(ChartKind::Genre("Rock".into()), from, to).title(), "Rock · noviembre");
    }

    #[test]
    fn tells_how_the_songs_move() {
        assert_eq!(place(3, 5, 2, false).movement(), Move::Up(2));
        assert_eq!(place(5, 3, 2, true).movement(), Move::Down(2));
        assert_eq!(place(3, 3, 4, false).movement(), Move::Same);
        assert_eq!(place(3, 0, 1, false).movement(), Move::New);
        assert_eq!(place(3, 0, 1, true).movement(), Move::Premiere);
        assert_eq!(place(3, 0, 2, true).movement(), Move::Back);
    }

    #[test]
    fn plays_from_the_tenth_to_the_first() {
        let places: Vec<Place> = (1..=12).map(|position| place(position, 0, 1, false)).collect();
        let mut game = Game::new("week".into(), &places);
        assert!(game.covers("week", "s10") && !game.covers("week", "s11"));
        assert!(!game.covers("other", "s10"));
        let next = |game: &Game, after: usize| game.next(&places, after).map(|place| place.position);
        assert_eq!(next(&game, usize::MAX), Some(10));
        game.answer("s10", true);
        game.answer("s9", false);
        // Answering again doesn't count.
        game.answer("s9", true);
        assert_eq!((game.hits(), game.answered, game.left()), (1, 2, 8));
        assert_eq!(next(&game, 9), Some(8));
        game.answer("s1", true);
        assert_eq!(next(&game, 1), Some(8));
        game.uncover("s8");
        assert_eq!((next(&game, 8), game.answered), (Some(7), 3));
        game.uncover_all();
        assert_eq!(next(&game, 8), None);
    }

    /// Makes a song be by an artist.
    fn by(artist: &str) -> impl Fn(&mut Song) {
        move |song| {
            song.artist = artist.into();
            song.artists = vec![Named { id: artist.into(), name: artist.into() }];
        }
    }

    #[test]
    fn offers_one_of_the_same_artist_and_two_of_others() {
        let mut right = song("right");
        by("me")(&mut right);
        let mut similar = songs("same", 3, by("me"));
        similar.extend(songs("other", 10, |_| {}));
        // Two of one artist can't be there.
        similar.extend(songs("one", 10, by("one")));
        let source = FakeSource { similar, ..FakeSource::default() };
        for _ in 0..50 {
            let answers = pick_answers(&right, &[], &source);
            assert_eq!((answers.len(), count(&answers, "right"), count(&answers, "same")), (4, 1, 1));
            assert!(count(&answers, "one") <= 1);
        }
    }

    #[test]
    fn uses_the_artist_and_the_genre_without_similar_songs() {
        let mut right = song("right");
        by("me")(&mut right);
        let source = FakeSource {
            artist: songs("artist", 5, by("me")),
            genre: songs("genre", 1, |_| {}),
            library: songs("library", 5, |_| {}),
            ..FakeSource::default()
        };
        let answers = pick_answers(&right, &[], &source);
        let found = ["right", "artist", "genre", "library"].map(|prefix| count(&answers, prefix));
        assert_eq!(found, [1, 1, 1, 1]);
    }

    #[test]
    fn never_offers_versions_nor_songs_of_the_list() {
        let mut right = song("right");
        right.name = "Uno (Remix)".into();
        let named = |name: &'static str| move |song: &mut Song| song.name = name.into();
        let mut similar = songs("version", 1, named("UNO - Live"));
        similar.extend(songs("listed", 1, named("Dos")));
        similar.extend(songs("special", 1, |song| song.album = "🎻 Orquestal".into()));
        similar.extend(songs("game", 1, |song| song.genres[0].name = "Video Game".into()));
        similar.extend(songs("good", 2, |_| {}));
        let source = FakeSource { similar, ..FakeSource::default() };
        let shown = songs("shown", 1, named("Dos [2011]"));
        let answers = pick_answers(&right, &shown, &source);
        assert_eq!((answers.len(), count(&answers, "good")), (3, 2));
    }
}
