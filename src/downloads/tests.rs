//! Tests of the whole module, with a tiny server and its own folders.

use super::*;
use crate::api::Session;
use std::net::TcpListener;
use std::sync::atomic::{AtomicU32, Ordering};

/// Folder that disappears at the end of a test.
struct Folder(PathBuf);

impl Folder {
    /// Creates an empty folder.
    fn new() -> Self {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let number = LAST.fetch_add(1, Ordering::Relaxed);
        let name = format!("fl-music-test-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// Opens the downloads that are inside, connected to a server.
    fn open(&self, url: &str) -> Downloads {
        let downloads = Downloads::new(self.0.join("config"), self.0.join("music"), || {});
        let session = Session { url: url.into(), ..Session::default() };
        downloads.set_client(Some(Arc::new(Client::new(session, String::new))));
        downloads
    }

    /// Path of a file of the downloads folder.
    fn music(&self, path: &str) -> PathBuf {
        self.0.join("music").join(path)
    }
}

impl Drop for Folder {
    /// Deletes the folder.
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

/// Sound of a tone with 16 bits, 2 channels and 44100 Hz, as a WAV file.
fn tone(seconds: u32) -> Vec<u8> {
    let frames = seconds * 44_100;
    let size = frames * 4;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    file.extend(44_100_u32.to_le_bytes());
    file.extend(176_400_u32.to_le_bytes());
    file.extend(b"\x04\0\x10\0data");
    file.extend(size.to_le_bytes());
    for frame in 0..frames {
        let angle = f64::from(frame) / 44_100.0 * 440.0 * std::f64::consts::TAU;
        let sample = ((angle.sin() * 16_000.0) as i16).to_le_bytes();
        file.extend([sample, sample].concat());
    }
    file
}

/// Starts a server that sends the same file for every song, except the one called "missing".
fn serve(data: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 4096];
            let size = stream.read(&mut request).unwrap_or(0);
            let is_missing = String::from_utf8_lossy(&request[..size]).contains("id=missing");
            let error: &[u8] = br#"{"subsonic-response":{"error":{"code":70,"message":"gone"}}}"#;
            let (kind, body) =
                if is_missing { ("application/json", error) } else { ("audio/wav", &data[..]) };
            let length = body.len();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n\
                 Connection: close\r\n\r\n"
            );
            _ = stream.write_all(head.as_bytes());
            _ = stream.write_all(body);
        }
    });
    url
}

/// Song of the album "Disco".
fn song(id: &str) -> Song {
    Song {
        id: id.into(),
        name: format!("Canción {id}"),
        artist: "Ella".into(),
        album: "Disco".into(),
        album_id: "album".into(),
        container: "wav".into(),
        duration: 3_000,
        track: 4,
        ..Song::default()
    }
}

/// Adds the songs with some ids to the queue.
fn add(downloads: &Downloads, ids: &[&str]) {
    let songs = ids.iter().map(|id| song(id));
    downloads.add(songs.map(|song| (song.clone(), album_path(&song))).collect());
}

/// Waits until something happens.
fn wait(downloads: &Downloads, until: impl Fn(&Snapshot) -> bool) -> Snapshot {
    for _ in 0..1000 {
        let now = downloads.snapshot();
        if until(&now) {
            return now;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("it takes too long");
}

/// Set with some ids.
fn ids(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn downloads_and_remembers_them() {
    let (folder, data) = (Folder::new(), tone(1));
    let downloads = folder.open(&serve(data.clone()));
    add(&downloads, &["a", "missing", "b", "a"]);
    let now = wait(&downloads, |now| now.queue.is_empty());
    assert_eq!(now.progress(["a", "b"]), Some(Progress::Done));
    assert_eq!(now.progress(["a", "missing"]), None);
    assert!(now.library.has_album("album", 2) && !now.library.has_album("album", 3));
    assert_eq!(downloads.take_notice().unwrap(), "No se ha podido descargar «Canción missing».");
    let file = folder.music("Disco/Canción a - Ella.wav");
    assert_eq!(downloads.file("a"), Some(file.clone()));
    assert_eq!(fs::read(&file).unwrap(), data);
    assert_eq!(fs::read_dir(folder.music("Disco")).unwrap().count(), 2);

    // The next session has the same songs, except the ones deleted by hand.
    downloads.save();
    fs::remove_file(file).unwrap();
    let again = folder.open("");
    assert_eq!((again.file("a"), again.file("b").is_some()), (None, true));

    // Without songs, the folder of the album goes away, but not the one of the downloads.
    again.delete(&ids(&["b"]));
    wait(&again, |_| !folder.music("Disco").exists());
    assert!(folder.music("").exists());
}

#[test]
fn never_replaces_a_file_of_the_user() {
    let folder = Folder::new();
    fs::create_dir_all(folder.music("Disco")).unwrap();
    let own = folder.music("Disco/Canción a - Ella.wav");
    fs::write(&own, "mine").unwrap();
    let downloads = folder.open(&serve(tone(1)));
    add(&downloads, &["a"]);
    wait(&downloads, |now| now.queue.is_empty());
    let file = downloads.file("a").unwrap();
    assert_eq!(file, folder.music("Disco/Canción a - Ella (2).wav"));
    downloads.delete(&ids(&["a"]));
    wait(&downloads, |_| !file.exists());
    assert_eq!(fs::read(own).unwrap(), b"mine");
}

#[test]
fn a_paused_queue_waits_and_survives() {
    let folder = Folder::new();
    let url = serve(tone(1));
    let downloads = folder.open(&url);
    downloads.set_client(None);
    add(&downloads, &["a", "b", "c"]);
    downloads.set_paused(true);
    downloads.cancel(&ids(&["b"]));
    downloads.save();
    let again = folder.open(&url);
    let now = again.snapshot();
    let queued: Vec<_> = now.queue.iter().map(|waiting| waiting.song.id.as_str()).collect();
    assert_eq!((now.paused, queued), (true, vec!["a", "c"]));
    assert_eq!(now.progress(["a"]), Some(Progress::Waiting));
    again.set_paused(false);
    wait(&again, |now| now.progress(["a", "c"]) == Some(Progress::Done));
}

#[test]
fn a_pause_ends_when_its_songs_are_cancelled() {
    let folder = Folder::new();
    let url = serve(tone(1));
    let downloads = folder.open(&url);
    downloads.set_client(None);
    add(&downloads, &["a"]);
    downloads.set_paused(true);
    downloads.cancel_all();
    let session = Session { url, ..Session::default() };
    downloads.set_client(Some(Arc::new(Client::new(session, String::new))));
    add(&downloads, &["b"]);
    wait(&downloads, |now| now.progress(["b"]) == Some(Progress::Done));
}

#[test]
fn waits_for_a_server_that_does_not_answer() {
    let folder = Folder::new();
    let downloads = folder.open("http://127.0.0.1:1");
    add(&downloads, &["a"]);
    thread::sleep(Duration::from_millis(300));
    assert_eq!(downloads.snapshot().queue.len(), 1);
    // A new client is tried at once.
    let session = Session { url: serve(tone(1)), ..Session::default() };
    downloads.set_client(Some(Arc::new(Client::new(session, String::new))));
    wait(&downloads, |now| now.queue.is_empty());
    assert!(downloads.file("a").is_some());
}

#[test]
fn compresses_and_restores() {
    let folder = Folder::new();
    let downloads = folder.open(&serve(tone(3)));
    add(&downloads, &["a"]);
    wait(&downloads, |now| now.queue.is_empty());
    let original = downloads.file("a").unwrap();

    downloads.compress(["a", "unknown"]);
    let now = wait(&downloads, |now| now.compressions.is_empty());
    let compressed = Arc::clone(now.library.get("a").unwrap());
    assert_eq!(compressed.file, original.with_extension("mp3"));
    assert_eq!((compressed.format.as_str(), compressed.compressed), ("MP3", true));
    assert_eq!(compressed.size, fs::metadata(&compressed.file).unwrap().len());
    assert!(compressed.size.abs_diff(compressed.compressed_size()) < 8_000);
    assert!(!compressed.can_compress());
    wait(&downloads, |_| !original.exists());

    // The sound is the same, with the same length and the names of the server.
    let bytes = fs::read(&compressed.file).unwrap();
    let title: Vec<u8> = "Canción a".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert!(bytes.windows(title.len()).any(|part| part == title));
    let file = decode_all(&compressed.file, "mp3");
    assert_eq!(file.len(), 3 * 44_100 * 2);
    for frame in 2_000..100_000 {
        let angle = frame as f64 / 44_100.0 * 440.0 * std::f64::consts::TAU;
        let expected = (angle.sin() * 16_000.0 / 32_768.0) as f32;
        assert!((file[frame * 2] - expected).abs() < 0.02, "frame {frame}");
    }

    downloads.restore(["a"]);
    wait(&downloads, |now| now.queue.is_empty());
    assert_eq!(downloads.file("a"), Some(original));
    wait(&downloads, |_| !compressed.file.exists());
    assert!(!downloads.snapshot().library.get("a").unwrap().compressed);
}

/// Decodes a whole file like the player does.
fn decode_all(path: &Path, extension: &str) -> Vec<f32> {
    let file = crate::player::source::SoundFile::Local(Arc::new(File::open(path).unwrap()));
    let chunks = decode::start(file, extension.into(), 0, 44_100);
    chunks.into_iter().flat_map(|chunk| chunk.unwrap()).collect()
}
