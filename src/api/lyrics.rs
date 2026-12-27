//! Lyrics of a song: the ones of the server first, then LRCLIB.

use super::Client;
use super::client::query;
use super::parse::text;
use crate::model::Song;
use crate::rules::special_albums::normalize_text;
use serde_json::Value;
use std::time::Duration;

const LRCLIB: &str = "https://lrclib.net/api";

/// Results less alike than this to what was asked are ignored (0 to 1).
const MIN_LIKENESS: f64 = 0.55;

/// One line of a song; `start` is in milliseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LyricLine {
    pub start: i64,
    pub text: String,
}

/// Lyrics ready to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    /// True when each line knows when it's sung.
    pub synced: bool,
}

/// A song found in LRCLIB by the search dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricMatch {
    pub name: String,
    pub artist: String,
    pub lyrics: Lyrics,
}

impl Lyrics {
    /// Reads a text in LRC format, or plain text if it has no times.
    pub fn parse(source: &str) -> Self {
        let mut lines: Vec<LyricLine> = Vec::new();
        for raw in source.lines() {
            let mut rest = raw.trim();
            let mut starts: Vec<i64> = Vec::new();
            while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
                let Some(start) = parse_time(tag) else { break };
                starts.push(start);
                rest = after.trim_start();
            }
            lines.extend(starts.into_iter().map(|start| LyricLine {
                start,
                text: rest.to_owned(),
            }));
        }
        if lines.is_empty() {
            let plain = source.trim().lines().map(|line| LyricLine {
                start: 0,
                text: line.trim().to_owned(),
            });
            return Self {
                lines: plain.collect(),
                synced: false,
            };
        }
        lines.sort_by_key(|line| line.start);
        Self { lines, synced: true }
    }

    /// Writes the lyrics as a file: LRC if they are synced, plain text if not.
    ///
    /// * `offset` - Milliseconds added to every line.
    pub fn to_file(&self, offset: i64) -> String {
        let lines: Vec<String> = self
            .lines
            .iter()
            .map(|line| {
                if !self.synced {
                    return line.text.clone();
                }
                let time = (line.start - offset).max(0);
                let (minutes, rest) = (time / 60_000, time % 60_000);
                format!("[{minutes:02}:{:02}.{:02}]{}", rest / 1000, rest % 1000 / 10, line.text)
            })
            .collect();
        lines.join("\n") + "\n"
    }
}

/// Reads a time such as "01:02.35" as milliseconds; None if it's another kind of tag.
fn parse_time(tag: &str) -> Option<i64> {
    let (minutes, seconds) = tag.split_once(':')?;
    let minutes: i64 = minutes.trim().parse().ok()?;
    let seconds: f64 = seconds.trim().replace(':', ".").parse().ok()?;
    Some(minutes * 60_000 + (seconds * 1000.0).round() as i64)
}

/// Likeness of two texts from 0 (nothing in common) to 1 (equal), by edit distance.
fn likeness(a: &str, b: &str) -> f64 {
    let (a, b) = (normalize_text(a), normalize_text(b));
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 1.0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, from) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, to) in b.iter().enumerate() {
            let cost = diagonal + usize::from(from != to);
            diagonal = row[j + 1];
            row[j + 1] = cost.min(row[j] + 1).min(diagonal + 1);
        }
    }
    1.0 - row[b.len()] as f64 / longest as f64
}

/// Lyrics stored in the server for a song, preferring the synced ones.
fn from_server(client: &Client, song_id: &str) -> Option<Lyrics> {
    let answer = client.subsonic("getLyricsBySongId", &[("id", song_id.to_owned())]).ok()?;
    let found = answer["lyricsList"]["structuredLyrics"].as_array()?;
    let best = found
        .iter()
        .find(|lyrics| lyrics["synced"] == true)
        .or_else(|| found.first())?;
    let offset = best["offset"].as_i64().unwrap_or(0);
    let lines: Vec<LyricLine> = super::parse::list(&best["line"], |line| LyricLine {
        start: line["start"].as_i64().unwrap_or(0) - offset,
        text: text(line, "value"),
    });
    (!lines.is_empty()).then(|| Lyrics {
        lines,
        synced: best["synced"] == true,
    })
}

/// Asks LRCLIB something; None if it can't be reached or has nothing.
fn lrclib(client: &Client, path: &str, params: &[(&str, String)]) -> Option<Value> {
    let mut response = client
        .agent()
        .get(format!("{LRCLIB}/{path}?{}", query(params)))
        .config()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .call()
        .ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    response.body_mut().read_json().ok()
}

/// Reads the lyrics of an LRCLIB answer, preferring the synced ones.
fn lyrics_of(item: &Value) -> Option<Lyrics> {
    ["syncedLyrics", "plainLyrics"]
        .iter()
        .map(|key| text(item, key))
        .find(|lyrics| !lyrics.trim().is_empty())
        .map(|lyrics| Lyrics::parse(&lyrics))
}

/// Finds the lyrics of a song: the server's, the exact song in LRCLIB or the most alike one.
pub fn find_lyrics(client: &Client, song: &Song) -> Option<Lyrics> {
    if let Some(lyrics) = from_server(client, &song.id) {
        return Some(lyrics);
    }
    let exact = lrclib(
        client,
        "get",
        &[
            ("track_name", song.name.clone()),
            ("artist_name", song.artist.clone()),
            ("album_name", song.album.clone()),
            ("duration", (song.duration / 1000).to_string()),
        ],
    );
    exact.as_ref().and_then(lyrics_of).or_else(|| {
        let found = search_lyrics(client, &song.name, &song.artist);
        found.into_iter().next().map(|found| found.lyrics)
    })
}

/// Searches LRCLIB; the synced lyrics come first and then the most alike ones.
pub fn search_lyrics(client: &Client, name: &str, artist: &str) -> Vec<LyricMatch> {
    if name.trim().is_empty() && artist.trim().is_empty() {
        return Vec::new();
    }
    let wanted = format!("{name} {artist}");
    let Some(answer) = lrclib(client, "search", &[("q", wanted.trim().to_owned())]) else {
        return Vec::new();
    };
    let mut found: Vec<(f64, LyricMatch)> = answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let result = LyricMatch {
                name: text(item, "name"),
                artist: text(item, "artistName"),
                lyrics: lyrics_of(item)?,
            };
            let score = |asked: &str, got: &str| {
                if asked.trim().is_empty() { 1.0 } else { likeness(asked, got) }
            };
            let score = score(name, &result.name).min(score(artist, &result.artist));
            (score >= MIN_LIKENESS).then_some((score, result))
        })
        .collect();
    found.sort_by(|(score_a, a), (score_b, b)| {
        let synced = b.lyrics.synced.cmp(&a.lyrics.synced);
        synced.then(score_b.total_cmp(score_a))
    });
    found.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_synced_lines_in_order() {
        let lyrics = Lyrics::parse("[ar:Mecano]\n[00:12.50]Dos\n[00:02.5][01:00.00] Uno \n");
        assert!(lyrics.synced);
        let lines: Vec<(i64, &str)> =
            lyrics.lines.iter().map(|line| (line.start, line.text.as_str())).collect();
        assert_eq!(lines, [(2500, "Uno"), (12_500, "Dos"), (60_000, "Uno")]);
    }

    #[test]
    fn reads_plain_text() {
        let lyrics = Lyrics::parse("Uno\n\nDos\n");
        assert!(!lyrics.synced);
        assert_eq!(lyrics.lines.len(), 3);
    }

    #[test]
    fn writes_what_it_reads() {
        let source = "[00:02.50]Uno\n[01:00.00]Dos\n";
        assert_eq!(Lyrics::parse(source).to_file(0), source);
        assert_eq!(Lyrics::parse("[00:02.50]Uno").to_file(500), "[00:02.00]Uno\n");
    }

    #[test]
    fn compares_names_without_accents() {
        assert_eq!(likeness("Canción", "CANCION"), 1.0);
        assert!(likeness("Hijo de la luna", "Hijo de la luna (live)") > MIN_LIKENESS);
        assert!(likeness("Uno", "Otra cosa") < MIN_LIKENESS);
    }
}
