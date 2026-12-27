//! Audio file downloaded in the background while it plays, readable and seekable from the start.
//!
//! Songs kept on this computer are read from their file.
//!
//! Of the downloaded ones only the part around the reader is kept: high resolution songs take hundreds
//! of megabytes.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::thread;
use std::time::Duration;
use symphonia::core::io::MediaSource;

/// Where the sound of a song comes from.
#[derive(Clone)]
pub enum SoundFile {
    Http(HttpFile),
    /// File of this computer. It's kept open: it goes on being readable if it's deleted.
    Local(Arc<File>),
}

impl SoundFile {
    /// Creates a reader placed at the start of the file.
    pub fn reader(&self) -> io::Result<Box<dyn MediaSource>> {
        Ok(match self {
            Self::Http(file) => Box::new(file.reader()?),
            Self::Local(file) => {
                let len = file.metadata()?.len();
                Box::new(LocalReader { file: Arc::clone(file), position: 0, len })
            }
        })
    }
}

/// Reads a file of this computer without disturbing its other readers.
struct LocalReader {
    file: Arc<File>,
    position: u64,
    len: u64,
}

impl Read for LocalReader {
    /// Reads from its own position.
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        #[cfg(unix)]
        let count = std::os::unix::fs::FileExt::read_at(&*self.file, buffer, self.position)?;
        #[cfg(windows)]
        let count = std::os::windows::fs::FileExt::seek_read(&*self.file, buffer, self.position)?;
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for LocalReader {
    /// Moves to another place.
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.position = moved(self.position, Some(self.len), to)?;
        Ok(self.position)
    }
}

impl MediaSource for LocalReader {
    /// Tells the decoder that it can jump.
    fn is_seekable(&self) -> bool {
        true
    }

    /// Gives the size of the file.
    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

/// Finds the new position of a reader.
///
/// * `len` - Size of the file, if it's known.
fn moved(position: u64, len: Option<u64>, to: SeekFrom) -> io::Result<u64> {
    let position = match to {
        SeekFrom::Start(position) => Some(position),
        SeekFrom::Current(delta) => position.checked_add_signed(delta),
        SeekFrom::End(delta) => len.and_then(|len| len.checked_add_signed(delta)),
    };
    position.ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

/// Size of the pieces the file is stored in.
const BLOCK: usize = 128 * 1024;

/// Pieces kept after the reader (32 MB) and before it (4 MB). Most songs fit whole.
const AHEAD: usize = 256;
const BEHIND: usize = 32;

/// Pieces that a download may be behind the reader before starting another one from its position.
const MAX_WAIT_BLOCKS: usize = 4;

/// Times that a failed download is tried again.
const MAX_RETRIES: u32 = 4;

/// What there is of the file.
#[derive(Default)]
struct State {
    blocks: BTreeMap<usize, Arc<[u8]>>,
    /// Size of the file; None until the server tells it or the download ends.
    len: Option<u64>,
    /// Block that the reader needs next.
    wanted: usize,
    /// Whether the server can send the file from any point.
    ranges: bool,
    /// Whether there is a thread downloading.
    downloading: bool,
    /// Readers created; only the last one works.
    readers: u32,
    error: Option<String>,
}

impl State {
    /// First block to download, looking at some blocks from the reader on.
    fn next_missing(&self, ahead: usize) -> Option<usize> {
        let count = self.len.map_or(usize::MAX, |len| (len as usize).div_ceil(BLOCK));
        if self.ranges {
            let end = count.min(self.wanted.saturating_add(ahead));
            (self.wanted..end).find(|index| !self.blocks.contains_key(index))
        } else {
            // It only comes in order, and what is thrown away can't be asked for again.
            Some(self.blocks.len()).filter(|index| *index < count)
        }
    }

    /// Stores a downloaded block, throwing away the ones far from the reader if there are many.
    fn store(&mut self, index: usize, data: &[u8]) {
        self.blocks.insert(index, Arc::from(data));
        while self.ranges && self.blocks.len() > AHEAD + BEHIND {
            let is_behind = self.blocks.keys().next().is_some_and(|first| first + BEHIND < self.wanted);
            _ = if is_behind { self.blocks.pop_first() } else { self.blocks.pop_last() };
        }
    }
}

/// State shared by the download thread and the reader.
struct Shared {
    agent: ureq::Agent,
    url: String,
    state: Mutex<State>,
    changed: Condvar,
}

/// A file being downloaded. The download stops when every copy of it is dropped.
#[derive(Clone)]
pub struct HttpFile {
    shared: Arc<Shared>,
}

impl HttpFile {
    /// Starts downloading a file; returns at once.
    pub fn new(agent: ureq::Agent, url: String) -> Self {
        let state = Mutex::new(State { downloading: true, ..State::default() });
        let file = Self {
            shared: Arc::new(Shared { agent, url, state, changed: Condvar::new() }),
        };
        file.download();
        file
    }

    /// Starts the thread that downloads, which ends when there is enough.
    fn download(&self) {
        let weak = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("audio-download".into())
            .spawn(move || download(&weak))
            .expect("can't create a thread");
    }

    /// Creates a reader placed at the start of the file, once the server has answered.
    ///
    /// The previous reader stops working. Fails if the server can't send the file.
    pub fn reader(&self) -> io::Result<HttpReader> {
        let mut state = self.shared.state.lock().unwrap();
        state.wanted = 0;
        state.readers += 1;
        let number = state.readers;
        self.shared.changed.notify_all();
        while state.blocks.is_empty() {
            if let Some(error) = &state.error {
                return Err(io::Error::other(error.clone()));
            }
            if state.len == Some(0) {
                return Err(io::Error::other("empty file"));
            }
            state = self.shared.changed.wait(state).unwrap();
        }
        drop(state);
        Ok(HttpReader { file: self.clone(), position: 0, number })
    }
}

/// Downloads what the reader is going to need, and ends.
fn download(weak: &Weak<Shared>) {
    let mut failures = 0;
    loop {
        let Some(shared) = weak.upgrade() else { return };
        let start = {
            let mut state = shared.state.lock().unwrap();
            let Some(start) = state.next_missing(AHEAD) else {
                state.downloading = false;
                return;
            };
            start
        };
        let (agent, url) = (shared.agent.clone(), shared.url.clone());
        drop(shared);
        match download_from(&agent, &url, weak, start) {
            Ok(()) => failures = 0,
            Err(error) => {
                failures += 1;
                if failures > MAX_RETRIES {
                    if let Some(shared) = weak.upgrade() {
                        let mut state = shared.state.lock().unwrap();
                        state.error = Some(error);
                        state.downloading = false;
                        shared.changed.notify_all();
                    }
                    return;
                }
                thread::sleep(Duration::from_millis(400 * u64::from(failures)));
            }
        }
    }
}

/// Downloads from a block on, until the end or until it's better to continue from another point.
fn download_from(
    agent: &ureq::Agent,
    url: &str,
    weak: &Weak<Shared>,
    start: usize,
) -> Result<(), String> {
    let mut request = agent.get(url);
    if start > 0 {
        request = request.header("range", format!("bytes={}-", start * BLOCK));
    }
    let response = request.call().map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    if status != 200 && status != 206 {
        return Err(format!("HTTP {status}"));
    }
    let header = |name: &str| {
        let value = response.headers().get(name)?;
        value.to_str().ok().map(str::to_owned)
    };
    if header("content-type").is_some_and(|kind| kind.contains("json") || kind.contains("xml")) {
        return Err("the server sent an error instead of the song".into());
    }
    let length: Option<u64> = header("content-length").and_then(|value| value.parse().ok());
    let accepts_ranges = header("accept-ranges").is_some_and(|value| value == "bytes");
    // A server without ranges starts over: skip to what is needed.
    let mut index = if status == 206 { start } else { 0 };
    {
        let Some(shared) = weak.upgrade() else {
            return Ok(());
        };
        let mut state = shared.state.lock().unwrap();
        if let Some(length) = length {
            state.len = Some(length + (index * BLOCK) as u64);
        }
        state.ranges = status == 206 || (accepts_ranges && length.is_some());
    }

    let mut body = response.into_body().into_reader();
    let mut buffer = vec![0_u8; BLOCK];
    loop {
        let mut filled = 0;
        while filled < BLOCK {
            let read = body.read(&mut buffer[filled..]).map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            filled += read;
        }

        let Some(shared) = weak.upgrade() else {
            return Ok(());
        };
        let mut state = shared.state.lock().unwrap();
        let end = (index * BLOCK + filled) as u64;
        if filled < BLOCK && state.len.is_some_and(|len| end < len) {
            return Err("the connection was cut".into());
        }
        if filled > 0 {
            state.store(index, &buffer[..filled]);
        }
        if filled < BLOCK {
            state.len = Some(end);
        }
        let next = state.next_missing(AHEAD);
        drop(state);
        shared.changed.notify_all();
        index += 1;
        match next {
            None => return Ok(()),
            Some(next) if next < index || next > index + MAX_WAIT_BLOCKS => return Ok(()),
            Some(_) => {}
        }
    }
}

/// Reads an `HttpFile`, waiting for the parts that haven't arrived yet.
pub struct HttpReader {
    file: HttpFile,
    position: u64,
    /// Number of this reader among the ones of the file.
    number: u32,
}

impl Read for HttpReader {
    /// Reads what has arrived, waiting for the first bytes if there are none.
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let index = self.position as usize / BLOCK;
        let offset = self.position as usize % BLOCK;
        let shared = &self.file.shared;
        let mut state = shared.state.lock().unwrap();
        let block = loop {
            if state.readers != self.number {
                return Err(io::Error::other("there is a newer reader"));
            }
            state.wanted = index;
            if state.len.is_some_and(|len| self.position >= len) {
                return Ok(0);
            }
            let block = state.blocks.get(&index).cloned();
            if block.is_none()
                && let Some(error) = &state.error
            {
                return Err(io::Error::other(error.clone()));
            }
            // More is asked for when half of it has been used, so that there are few requests.
            if !state.downloading && state.next_missing(AHEAD / 2).is_some() {
                state.downloading = true;
                state.error = None;
                self.file.download();
            }
            if let Some(block) = block {
                break block;
            }
            state = shared.changed.wait(state).unwrap();
        };
        drop(state);
        let available = &block[offset.min(block.len())..];
        let count = available.len().min(buffer.len());
        buffer[..count].copy_from_slice(&available[..count]);
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for HttpReader {
    /// Moves to another place; what is missing is asked for when it is read.
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.position = moved(self.position, self.byte_len(), to)?;
        Ok(self.position)
    }
}

impl MediaSource for HttpReader {
    /// Tells the decoder that it can jump.
    fn is_seekable(&self) -> bool {
        true
    }

    /// Gives the size of the file, if it is known.
    fn byte_len(&self) -> Option<u64> {
        self.file.shared.state.lock().unwrap().len
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    /// Starts a tiny web server with a file; `ranges` tells whether it can send parts of it.
    fn serve(data: Vec<u8>, ranges: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = [0_u8; 2048];
                let size = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..size]).to_lowercase();
                let start: usize = request
                    .split_once("bytes=")
                    .filter(|_| ranges)
                    .and_then(|(_, rest)| rest.split('-').next()?.parse().ok())
                    .unwrap_or(0);
                let head = if ranges {
                    let status = if start > 0 { "206 Partial" } else { "200 OK" };
                    let length = data.len() - start;
                    format!("{status}\r\nAccept-Ranges: bytes\r\nContent-Length: {length}")
                } else {
                    "200 OK".to_owned()
                };
                let head = format!("HTTP/1.1 {head}\r\nConnection: close\r\n\r\n");
                // The client closes early when it wants another part.
                _ = stream.write_all(head.as_bytes());
                _ = stream.write_all(&data[start..]);
            }
        });
        url
    }

    /// Bytes that are different in every block.
    fn sample(size: usize) -> Vec<u8> {
        (0..size).map(|i| (i / 7 + i / BLOCK) as u8).collect()
    }

    #[test]
    fn reads_the_whole_file_with_and_without_ranges() {
        for ranges in [true, false] {
            let data = sample(BLOCK * 3 + 100);
            let file = HttpFile::new(ureq::Agent::new_with_defaults(), serve(data.clone(), ranges));
            let mut read = Vec::new();
            file.reader().unwrap().read_to_end(&mut read).unwrap();
            assert!(read == data, "ranges: {ranges}");
        }
    }

    #[test]
    fn jumps_to_the_end_and_back() {
        let data = sample(BLOCK * 40 + 5);
        let file = HttpFile::new(ureq::Agent::new_with_defaults(), serve(data.clone(), true));
        let mut reader = file.reader().unwrap();
        assert_eq!(reader.byte_len(), Some(data.len() as u64));
        let mut tail = Vec::new();
        reader.seek(SeekFrom::End(-10)).unwrap();
        reader.read_to_end(&mut tail).unwrap();
        assert_eq!(tail, data[data.len() - 10..]);
        reader.seek(SeekFrom::Start(3)).unwrap();
        let mut start = [0; 5];
        reader.read_exact(&mut start).unwrap();
        assert_eq!(start, data[3..8]);
    }

    #[test]
    fn keeps_only_a_part_of_big_files() {
        let data = sample(BLOCK * (AHEAD + BEHIND) * 2 + 9);
        let file = HttpFile::new(ureq::Agent::new_with_defaults(), serve(data.clone(), true));
        let mut reader = file.reader().unwrap();
        let mut piece = vec![0; BLOCK * 10];
        for part in data.chunks(piece.len()) {
            reader.read_exact(&mut piece[..part.len()]).unwrap();
            assert!(piece[..part.len()] == *part);
            assert!(file.shared.state.lock().unwrap().blocks.len() <= AHEAD + BEHIND);
        }
        // The beginning has to be downloaded again.
        reader.seek(SeekFrom::Start(0)).unwrap();
        reader.read_exact(&mut piece).unwrap();
        assert!(piece == data[..piece.len()]);
    }

    #[test]
    fn a_new_reader_stops_the_old_one() {
        let data = sample(BLOCK * 3);
        let file = HttpFile::new(ureq::Agent::new_with_defaults(), serve(data, true));
        let mut old = file.reader().unwrap();
        let mut new = file.reader().unwrap();
        assert!(old.read(&mut [0; 4]).is_err());
        assert_eq!(new.read(&mut [0; 4]).unwrap(), 4);
    }

    #[test]
    fn a_local_file_is_readable_after_deleting_it() {
        let path = std::env::temp_dir().join(format!("fl-music-source-{}", std::process::id()));
        std::fs::write(&path, sample(1000)).unwrap();
        let file = SoundFile::Local(Arc::new(File::open(&path).unwrap()));
        std::fs::remove_file(path).unwrap();
        let (mut one, mut other) = (file.reader().unwrap(), file.reader().unwrap());
        one.seek(SeekFrom::End(-10)).unwrap();
        let mut read = Vec::new();
        other.read_to_end(&mut read).unwrap();
        assert_eq!(read, sample(1000));
        read.clear();
        one.read_to_end(&mut read).unwrap();
        assert_eq!(read, sample(1000)[990..]);
    }

    #[test]
    fn tells_when_the_server_fails() {
        let file = HttpFile::new(ureq::Agent::new_with_defaults(), "http://127.0.0.1:1/".into());
        assert!(file.reader().is_err());
    }
}
