//! Plays songs one after another without gaps, in its own thread.

use super::decode::{self, Chunk};
use super::equalizer::{BANDS, Equalizer};
use super::source::{HttpFile, SoundFile};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI8, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

/// Sound kept ready for the sound card.
const BUFFER_SECONDS: f64 = 0.6;

/// Sound that the system asks for each time; it keeps two of these. Its own choice can be of two
/// seconds, which is what the buttons would take to be heard.
const PERIOD_SECONDS: f64 = 0.025;

/// Length of the fade when the music stops or continues: just enough not to click.
const FADE_SECONDS: f32 = 0.04;

/// Largest correction of the clock of the sound card that is done little by little.
const CLOCK_JUMP: i64 = 30_000;

/// How often the engine moves sound to the sound card: when little is left, and when there is enough.
const TICK: Duration = Duration::from_millis(15);
const LONG_TICK: Duration = Duration::from_millis(100);

/// Time without music after which the sound card is released.
const IDLE_TIME: Duration = Duration::from_secs(3);

/// How often a missing sound card is looked for.
const DEVICE_RETRY: Duration = Duration::from_secs(2);

/// Frames of the last sound kept for the visualizer.
const TAP_FRAMES: usize = 1 << 16;

/// Where a song is.
#[derive(Clone)]
pub enum Place {
    Url(String),
    File(PathBuf),
}

/// Song that the engine can play.
#[derive(Clone)]
pub struct Track {
    /// Identifies the entry of the queue, not the song.
    pub key: u64,
    pub place: Place,
    pub extension: String,
}

/// What the engine tells to the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The next song has started on its own.
    Advanced(u64),
    /// The last song has ended.
    Ended(u64),
    /// A song can't be played.
    Failed(u64, String),
}

/// Orders for the engine.
enum Command {
    Load { track: Track, start_ms: u64 },
    SetNext(Option<Track>),
    SetPlaying(bool),
    Seek(u64),
    SetDevice(Option<String>),
    Stop,
}

/// Sound already sent to the sound card that belongs to one song.
struct Segment {
    key: u64,
    /// Frame, counted since the engine started, in which it begins.
    first_frame: u64,
    /// Position of the song at that frame.
    start_ms: u64,
}

/// Values shared with the sound card's own thread and with the interface.
struct Shared {
    /// Frames given to the sound card since the start.
    played: AtomicU64,
    /// Frames before this one are thrown away, because of a jump or a change of song.
    skip_to: AtomicU64,
    playing: AtomicBool,
    /// Loudness from 0 to 1, as the bits of an f32.
    gain: AtomicU32,
    /// Change of each band of the equalizer, in dB.
    equalizer: [AtomicI8; BANDS],
    /// Position of the current song in milliseconds.
    position: AtomicU64,
    rate: AtomicU32,
    is_waiting: AtomicBool,
    device_lost: AtomicBool,
    tap: Tap,
}

/// Exactly what was given to the sound card, silences too, and when it's heard.
struct Tap {
    /// Last frames before the volume, each one as the bits of its two channels.
    frames: Vec<AtomicU64>,
    /// Frames given since the start.
    given: AtomicU64,
    /// Origin of the times.
    epoch: Instant,
    /// Microseconds from the origin to the moment in which the frame 0 would have been heard.
    zero: AtomicI64,
}

impl Tap {
    /// Creates it without sound.
    fn new() -> Self {
        Self {
            frames: (0..TAP_FRAMES).map(|_| AtomicU64::new(0)).collect(),
            given: AtomicU64::new(0),
            epoch: Instant::now(),
            zero: AtomicI64::new(0),
        }
    }

    /// Keeps a frame, the left channel and the right one.
    fn keep(&self, number: u64, [left, right]: [f32; 2]) {
        let bits = u64::from(left.to_bits()) << 32 | u64::from(right.to_bits());
        self.frames[number as usize % TAP_FRAMES].store(bits, Ordering::Relaxed);
    }

    /// Gives one of the last frames.
    fn frame(&self, number: u64) -> [f32; 2] {
        let bits = self.frames[number as usize % TAP_FRAMES].load(Ordering::Relaxed);
        [f32::from_bits((bits >> 32) as u32), f32::from_bits(bits as u32)]
    }

    /// Notes when the frame that will be given next is going to be heard.
    ///
    /// * `latency` - Time from now until then, according to the sound card.
    fn set_clock(&self, latency: Duration, rate: u32) {
        let given = self.given.load(Ordering::Relaxed);
        let length = (given as f64 * 1e6 / f64::from(rate)) as i64;
        let zero = (self.epoch.elapsed() + latency).as_micros() as i64 - length;
        let old = self.zero.load(Ordering::Relaxed);
        // The system measures its latency with some noise.
        let step = if (zero - old).abs() > CLOCK_JUMP { zero - old } else { (zero - old) / 8 };
        self.zero.store(old + step, Ordering::Relaxed);
    }

    /// Number of the frame being heard now.
    fn heard(&self, rate: u32) -> u64 {
        let elapsed = self.epoch.elapsed().as_micros() as i64 - self.zero.load(Ordering::Relaxed);
        let frame = (elapsed.max(0) as f64 * f64::from(rate) / 1e6) as u64;
        frame.min(self.given.load(Ordering::Acquire))
    }
}

/// Handle of the engine for the rest of the app.
pub struct Engine {
    commands: Sender<Command>,
    shared: Arc<Shared>,
}

impl Engine {
    /// Starts the engine.
    ///
    /// * `agent` - Downloads the songs.
    /// * `device` - Id of the sound card, or None for the system's one.
    /// * `on_event` - Called from the engine's thread.
    pub fn new(
        agent: ureq::Agent,
        device: Option<String>,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Self {
        let shared = Arc::new(Shared {
            played: AtomicU64::new(0),
            skip_to: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            gain: AtomicU32::new(1.0_f32.to_bits()),
            equalizer: Default::default(),
            position: AtomicU64::new(0),
            rate: AtomicU32::new(48_000),
            is_waiting: AtomicBool::new(false),
            device_lost: AtomicBool::new(false),
            tap: Tap::new(),
        });
        let (commands, receiver) = mpsc::channel();
        let worker_shared = Arc::clone(&shared);
        thread::Builder::new()
            .name("audio-engine".into())
            .spawn(move || {
                Worker::new(agent, device, worker_shared, Box::new(on_event)).run(&receiver);
            })
            .expect("can't create a thread");
        Self { commands, shared }
    }

    /// Sends an order; the engine only ends with the app.
    fn send(&self, command: Command) {
        _ = self.commands.send(command);
    }

    /// Plays a song now, from a position in milliseconds.
    pub fn load(&self, track: Track, start_ms: u64) {
        self.shared.position.store(start_ms, Ordering::Relaxed);
        self.send(Command::Load { track, start_ms });
    }

    /// Prepares the song that follows the current one.
    pub fn set_next(&self, track: Option<Track>) {
        self.send(Command::SetNext(track));
    }

    /// Continues or pauses the music.
    pub fn set_playing(&self, playing: bool) {
        self.send(Command::SetPlaying(playing));
    }

    /// Jumps to a position of the current song, in milliseconds.
    pub fn seek(&self, position: u64) {
        self.shared.position.store(position, Ordering::Relaxed);
        self.send(Command::Seek(position));
    }

    /// Stops the music and forgets the songs.
    pub fn stop(&self) {
        self.send(Command::Stop);
    }

    /// Uses another sound card; None for the system's one.
    pub fn set_device(&self, device: Option<String>) {
        self.send(Command::SetDevice(device));
    }

    /// Changes the volume, from 0 to 100. The curve is the usual one: the square.
    pub fn set_volume(&self, volume: u32) {
        let linear = volume.min(100) as f32 / 100.0;
        self.shared.gain.store((linear * linear).to_bits(), Ordering::Relaxed);
    }

    /// Changes the bands of the equalizer, in dB.
    pub fn set_equalizer(&self, gains: [i8; BANDS]) {
        for (band, gain) in self.shared.equalizer.iter().zip(gains) {
            band.store(gain, Ordering::Relaxed);
        }
    }

    /// Position of the current song in milliseconds.
    pub fn position(&self) -> u64 {
        self.shared.position.load(Ordering::Relaxed)
    }

    /// True while the song should sound but hasn't arrived yet.
    pub fn is_waiting(&self) -> bool {
        self.shared.is_waiting.load(Ordering::Relaxed)
    }

    /// Frames per second of the sound card.
    pub fn rate(&self) -> u32 {
        self.shared.rate.load(Ordering::Relaxed)
    }

    /// Copies the two channels around the moment being heard, which stays in the middle, before the
    /// volume is applied.
    ///
    /// * `ahead` - Time until the copy is shown, to match what will be heard then.
    pub fn copy_sound(&self, output: &mut [[f32; 2]], ahead: Duration) {
        let tap = &self.shared.tap;
        let rate = self.rate();
        let given = tap.given.load(Ordering::Acquire);
        let now = tap.heard(rate) + (ahead.as_secs_f64() * f64::from(rate)) as u64;
        let first = now as i64 - output.len() as i64 / 2;
        let oldest = given.saturating_sub(TAP_FRAMES as u64);
        for (number, frame) in (first..).zip(output) {
            // What hasn't been given yet is still unknown.
            let is_known = number >= oldest as i64 && number < given as i64;
            *frame = if is_known { tap.frame(number as u64) } else { [0.0; 2] };
        }
    }
}

/// Sound cards that can be chosen: id and name.
pub fn list_devices() -> Vec<(String, String)> {
    let Ok(devices) = host().output_devices() else {
        return Vec::new();
    };
    devices
        .filter_map(|device| {
            let id = device.id().ok()?.to_string();
            let name = device.description().ok()?.name().to_owned();
            Some((id, name))
        })
        .collect()
}

/// Sound system of the computer: PulseAudio or PipeWire on Linux if they run.
fn host() -> cpal::Host {
    #[cfg(target_os = "linux")]
    if let Ok(host) = cpal::host_from_id(cpal::HostId::PulseAudio)
        && host.default_output_device().is_some()
    {
        return host;
    }
    cpal::default_host()
}

/// Song being decoded.
struct Decoding {
    track: Track,
    file: SoundFile,
    chunks: Receiver<Chunk>,
    start_ms: u64,
    /// Whether part of it has already been sent to the sound card.
    started: bool,
    finished: bool,
}

/// State of the engine's thread.
struct Worker {
    agent: ureq::Agent,
    device: Option<String>,
    shared: Arc<Shared>,
    on_event: Box<dyn Fn(Event) + Send>,
    /// The sound card and the way to send sound to it.
    output: Option<(cpal::Stream, rtrb::Producer<f32>)>,
    stream_running: bool,
    last_try: Option<Instant>,
    current: Option<Decoding>,
    next: Option<Decoding>,
    /// Song still being heard while `current` is already the next one.
    previous: Option<Decoding>,
    /// Songs with sound in the way, the one being heard first.
    segments: VecDeque<Segment>,
    /// Decoded sound that didn't fit in the buffer.
    pending: VecDeque<f32>,
    /// Frames sent to the sound card since the start.
    pushed: u64,
    playing: bool,
    idle_since: Instant,
}

impl Worker {
    /// Creates the engine with nothing to play.
    fn new(
        agent: ureq::Agent,
        device: Option<String>,
        shared: Arc<Shared>,
        on_event: Box<dyn Fn(Event) + Send>,
    ) -> Self {
        Self {
            agent,
            device,
            shared,
            on_event,
            output: None,
            stream_running: false,
            last_try: None,
            current: None,
            next: None,
            previous: None,
            segments: VecDeque::new(),
            pending: VecDeque::new(),
            pushed: 0,
            playing: false,
            idle_since: Instant::now(),
        }
    }

    /// Obeys orders and keeps the sound card fed until the app closes.
    fn run(mut self, commands: &Receiver<Command>) {
        loop {
            // With nothing to do, the engine sleeps until the next order.
            let is_idle = !self.stream_running && (self.current.is_none() || !self.playing);
            let received = if is_idle {
                commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                commands.recv_timeout(if self.has_enough() { LONG_TICK } else { TICK })
            };
            match received {
                Ok(command) => self.obey(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.keep_device();
            self.feed();
            self.follow();
            self.release_when_idle();
        }
    }

    /// Whether more than half of the sound that fits is ready for the sound card.
    fn has_enough(&self) -> bool {
        self.output
            .as_ref()
            .is_some_and(|(_, producer)| producer.slots() < producer.buffer().capacity() / 2)
    }

    /// Carries out an order.
    fn obey(&mut self, command: Command) {
        match command {
            Command::Load { track, start_ms } => {
                self.flush();
                self.previous = None;
                // The song prepared as the next one is already downloading.
                let file = match self.next.take() {
                    Some(next) if next.track.key == track.key => Some(next.file),
                    _ => None,
                };
                self.current = Some(self.decode(track, file, start_ms));
                self.shared.position.store(start_ms, Ordering::Relaxed);
            }
            Command::SetNext(track) => self.set_next(track),
            Command::SetPlaying(playing) => {
                self.playing = playing;
                self.shared.playing.store(playing, Ordering::Relaxed);
                self.idle_since = Instant::now();
            }
            Command::Seek(position) => self.restart(position),
            Command::SetDevice(device) => {
                self.device = device;
                self.output = None;
                self.stream_running = false;
                self.last_try = None;
                self.restart(self.shared.position.load(Ordering::Relaxed));
            }
            Command::Stop => {
                self.flush();
                self.current = None;
                self.next = None;
                self.previous = None;
                self.shared.position.store(0, Ordering::Relaxed);
            }
        }
    }

    /// Changes the song that will follow.
    fn set_next(&mut self, track: Option<Track>) {
        let key = track.as_ref().map(|track| track.key);
        if self.next.as_ref().map(|next| next.track.key) == key {
            return;
        }
        if self.previous.is_some() {
            // The next song is already on its way to the sound card.
            if self.current.as_ref().map(|current| current.track.key) == key {
                return;
            }
            self.restart(self.shared.position.load(Ordering::Relaxed));
        }
        self.next = track.map(|track| self.decode(track, None, 0));
    }

    /// Starts decoding a song, opening it if `file` isn't given.
    fn decode(&self, track: Track, file: Option<SoundFile>, start_ms: u64) -> Decoding {
        let file = file.unwrap_or_else(|| self.open(&track.place));
        let rate = self.shared.rate.load(Ordering::Relaxed);
        Decoding {
            chunks: decode::start(file.clone(), track.extension.clone(), start_ms, rate),
            track,
            file,
            start_ms,
            started: false,
            finished: false,
        }
    }

    /// Opens a song, or starts downloading it.
    fn open(&self, place: &Place) -> SoundFile {
        let url = match place {
            Place::Url(url) => url.clone(),
            Place::File(path) => match File::open(path) {
                Ok(file) => return SoundFile::Local(Arc::new(file)),
                Err(error) => {
                    eprintln!("Can't open {}: {error}", path.display());
                    // It fails like a download would.
                    String::new()
                }
            },
        };
        SoundFile::Http(HttpFile::new(self.agent.clone(), url))
    }

    /// Starts the song being heard again from a position.
    fn restart(&mut self, position: u64) {
        if let Some(heard) = self.previous.take() {
            self.next = self.current.replace(heard);
        }
        let Some(current) = self.current.take() else {
            return;
        };
        self.flush();
        self.current = Some(self.decode(current.track, Some(current.file), position));
        // It was decoded for the rate of the previous sound card, or partly used.
        if let Some(next) = self.next.take() {
            self.next = Some(self.decode(next.track, Some(next.file), 0));
        }
        self.shared.position.store(position, Ordering::Relaxed);
    }

    /// Throws away the sound that hasn't been heard yet.
    fn flush(&mut self) {
        self.pending.clear();
        self.segments.clear();
        self.shared.skip_to.store(self.pushed, Ordering::Release);
        if self.output.is_none() {
            self.shared.played.store(self.pushed, Ordering::Relaxed);
        }
    }

    /// Opens the sound card when it's needed, and again if it's unplugged.
    fn keep_device(&mut self) {
        if self.shared.device_lost.swap(false, Ordering::Relaxed) {
            self.output = None;
            self.stream_running = false;
        }
        if !self.playing || self.current.is_none() {
            return;
        }
        if self.output.is_none() {
            if self.last_try.is_some_and(|at| at.elapsed() < DEVICE_RETRY) {
                return;
            }
            self.last_try = Some(Instant::now());
            let old_rate = self.shared.rate.load(Ordering::Relaxed);
            match open_device(self.device.as_deref(), &self.shared) {
                Ok(output) => {
                    self.output = Some(output);
                    self.stream_running = true;
                    // What was in the old sound card is lost, and the rate may be another one.
                    let is_new = self.pushed == 0 || self.segments.is_empty();
                    if !is_new || old_rate != self.shared.rate.load(Ordering::Relaxed) {
                        let start = self.shared.position.load(Ordering::Relaxed);
                        self.restart(start);
                    }
                    self.shared.played.store(self.pushed, Ordering::Relaxed);
                    self.shared.skip_to.store(self.pushed, Ordering::Relaxed);
                }
                Err(error) => eprintln!("Sound card: {error}"),
            }
        } else if !self.stream_running
            && let Some((stream, _)) = &self.output
        {
            if let Err(error) = stream.play() {
                eprintln!("Sound card: {error}");
                self.output = None;
            } else {
                self.stream_running = true;
            }
        }
    }

    /// Moves decoded sound to the sound card, going on with the next song at the end of one.
    fn feed(&mut self) {
        let Some((_, producer)) = &mut self.output else {
            return;
        };
        loop {
            // First what was left from the last time.
            let count = producer.slots().min(self.pending.len()) & !1;
            if count > 0 {
                for sample in self.pending.drain(..count) {
                    // There is room: the slots were counted before.
                    _ = producer.push(sample);
                }
                self.pushed += (count / 2) as u64;
            }
            if !self.pending.is_empty() {
                return;
            }

            let Some(current) = &mut self.current else {
                return;
            };
            if current.finished {
                let Some(next) = self.next.take() else {
                    return;
                };
                self.previous = self.current.replace(next);
                continue;
            }
            match current.chunks.try_recv() {
                Ok(Ok(sound)) => {
                    if !current.started {
                        current.started = true;
                        self.segments.push_back(Segment {
                            key: current.track.key,
                            first_frame: self.pushed,
                            start_ms: current.start_ms,
                        });
                    }
                    self.pending.extend(sound);
                }
                Ok(Err(error)) => {
                    current.finished = true;
                    (self.on_event)(Event::Failed(current.track.key, error));
                    return;
                }
                Err(TryRecvError::Disconnected) => current.finished = true,
                Err(TryRecvError::Empty) => return,
            }
        }
    }

    /// Updates the position with what has really been heard and tells the changes of song.
    fn follow(&mut self) {
        let played = self.shared.played.load(Ordering::Relaxed);
        let rate = self.shared.rate.load(Ordering::Relaxed);
        // What the sound card has is still to be heard.
        let tap = &self.shared.tap;
        let heard_frame = tap.heard(rate);
        let kept = tap.given.load(Ordering::Relaxed).saturating_sub(heard_frame);
        let heard_frame = played.saturating_sub(kept);
        while self.segments.get(1).is_some_and(|next| heard_frame >= next.first_frame) {
            self.segments.pop_front();
            self.previous = None;
            (self.on_event)(Event::Advanced(self.segments[0].key));
        }
        if let Some(heard) = self.segments.front() {
            let elapsed = heard_frame.saturating_sub(heard.first_frame) * 1000 / u64::from(rate);
            self.shared.position.store(heard.start_ms + elapsed, Ordering::Relaxed);
        }
        let is_dry = self.output.is_some() && played >= self.pushed && self.pending.is_empty();
        let has_ended = self.current.as_ref().is_some_and(|current| current.finished);
        if is_dry && has_ended && self.next.is_none() {
            let key = self.current.take().map(|current| (current.track.key, current.started));
            self.segments.clear();
            if let Some((key, true)) = key {
                (self.on_event)(Event::Ended(key));
            }
        }
        let is_waiting = self.playing && is_dry && self.current.is_some();
        self.shared.is_waiting.store(is_waiting, Ordering::Relaxed);
    }

    /// Lets the sound card rest a while after the music stops.
    fn release_when_idle(&mut self) {
        if self.playing && self.current.is_some() {
            self.idle_since = Instant::now();
        } else if self.stream_running && self.idle_since.elapsed() > IDLE_TIME {
            if let Some((stream, _)) = &self.output
                && stream.pause().is_err()
            {
                self.output = None;
            }
            self.stream_running = false;
        }
    }
}

/// Opens a sound card, or the system's one if it isn't there.
///
/// Returns the stream, already running, and the way to send sound to it.
fn open_device(
    id: Option<&str>,
    shared: &Arc<Shared>,
) -> Result<(cpal::Stream, rtrb::Producer<f32>), String> {
    let host = host();
    let chosen = id.and_then(|id| {
        let mut devices = host.output_devices().ok()?;
        devices.find(|device| device.id().is_ok_and(|found| found.to_string() == id))
    });
    let device = chosen.or_else(|| host.default_output_device()).ok_or("no sound card")?;
    let config = device.default_output_config().map_err(|error| error.to_string())?;
    let rate = config.sample_rate();
    let capacity = (f64::from(rate) * BUFFER_SECONDS) as usize * 2;
    let (producer, consumer) = rtrb::RingBuffer::new(capacity);
    shared.rate.store(rate, Ordering::Relaxed);

    let format = config.sample_format();
    let mut stream_config = config.config();
    let period = (f64::from(rate) * PERIOD_SECONDS) as u32;
    stream_config.buffer_size = match config.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max } => {
            cpal::BufferSize::Fixed(period.clamp(*min, *max))
        }
        cpal::SupportedBufferSize::Unknown => cpal::BufferSize::Default,
    };
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, stream_config, consumer, shared),
        cpal::SampleFormat::I16 => build::<i16>(&device, stream_config, consumer, shared),
        cpal::SampleFormat::I24 => build::<cpal::I24>(&device, stream_config, consumer, shared),
        cpal::SampleFormat::I32 => build::<i32>(&device, stream_config, consumer, shared),
        cpal::SampleFormat::U8 => build::<u8>(&device, stream_config, consumer, shared),
        cpal::SampleFormat::U16 => build::<u16>(&device, stream_config, consumer, shared),
        other => return Err(format!("unknown sample format {other}")),
    }?;
    stream.play().map_err(|error| error.to_string())?;
    Ok((stream, producer))
}

/// Creates the stream that takes the sound from the buffer, for a type of sample.
fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut consumer: rtrb::Consumer<f32>,
    shared: &Arc<Shared>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let channels = usize::from(config.channels);
    let rate = config.sample_rate;
    let fade_step = 1.0 / (FADE_SECONDS * rate as f32);
    let shared_data = Arc::clone(shared);
    let shared_error = Arc::clone(shared);
    let mut fade = 0.0_f32;
    let mut gain = f32::from_bits(shared.gain.load(Ordering::Relaxed));
    let mut equalizer = Equalizer::new(rate);

    let fill = move |output: &mut [T], info: &cpal::OutputCallbackInfo| {
        let shared = &shared_data;
        let tap = &shared.tap;
        let times = info.timestamp();
        tap.set_clock(times.playback.duration_since(times.callback), rate);
        let mut given = tap.given.load(Ordering::Relaxed);
        let mut played = shared.played.load(Ordering::Relaxed);
        let skip_to = shared.skip_to.load(Ordering::Acquire);
        if skip_to > played {
            let frames = ((skip_to - played) as usize).min(consumer.slots() / 2);
            if let Ok(chunk) = consumer.read_chunk(frames * 2) {
                chunk.commit_all();
                played += frames as u64;
            }
        }
        let is_playing = shared.playing.load(Ordering::Relaxed);
        let target_gain = f32::from_bits(shared.gain.load(Ordering::Relaxed));
        equalizer.set(shared.equalizer.each_ref().map(|band| band.load(Ordering::Relaxed)));
        for frame in output.chunks_mut(channels) {
            let target = if is_playing { 1.0 } else { 0.0 };
            fade = if fade < target {
                (fade + fade_step).min(target)
            } else {
                (fade - fade_step).max(target)
            };
            // The volume moves a little each time, so that it doesn't click.
            gain += (target_gain - gain) * 0.002;
            let mut stereo = [0.0; 2];
            if fade > 0.0
                && consumer.slots() >= 2
                && let (Ok(left), Ok(right)) = (consumer.pop(), consumer.pop())
            {
                stereo = [left * fade, right * fade];
                played += 1;
            }
            stereo = equalizer.apply(stereo);
            tap.keep(given, stereo);
            given += 1;
            stereo = equalizer.limit(stereo.map(|sample| sample * gain));
            if let [only] = frame {
                *only = T::from_sample(f32::midpoint(stereo[0], stereo[1]));
                continue;
            }
            for (index, sample) in frame.iter_mut().enumerate() {
                *sample = T::from_sample(stereo.get(index).copied().unwrap_or(0.0));
            }
        }
        shared.played.store(played, Ordering::Relaxed);
        tap.given.store(given, Ordering::Release);
    };
    let on_error = move |error: cpal::Error| {
        use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
        if !matches!(error.kind(), DeviceChanged | RealtimeDenied | Xrun) {
            eprintln!("Sound card: {error}");
            shared_error.device_lost.store(true, Ordering::Relaxed);
        }
    };
    device
        .build_output_stream(config, fill, on_error, None)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::process::{Command, Stdio};

    /// Moments, in seconds, in which a series of (time, loudness) starts to sound.
    fn starts(series: &[(f64, f32)]) -> Vec<f64> {
        let loud = |level: f32| level > 0.1;
        let pairs = series.windows(2);
        pairs.filter(|pair| !loud(pair[0].1) && loud(pair[1].1)).map(|pair| pair[1].0).collect()
    }

    /// Loudness of a piece of sound.
    fn loudness(sound: &[f32]) -> f32 {
        (sound.iter().map(|sample| sample * sample).sum::<f32>() / sound.len() as f32).sqrt()
    }

    #[test]
    fn keeps_the_two_channels_of_the_last_frames() {
        let tap = Tap::new();
        for number in 0..TAP_FRAMES as u64 + 2 {
            tap.keep(number, [number as f32, -0.5]);
        }
        assert_eq!(tap.frame(2), [2.0, -0.5]);
        assert_eq!(tap.frame(TAP_FRAMES as u64 + 1), [TAP_FRAMES as f32 + 1.0, -0.5]);
    }

    /// Compares what comes out of the sound card with what the engine says, and measures how long
    /// the orders take. It records the default output, so it needs a PipeWire of its own:
    /// `cargo test measures_the_delays -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a silent sound card"]
    fn measures_the_delays() {
        const RATE: u32 = 48_000;
        let path = std::env::temp_dir().join("flmusic-beeps.wav");
        let mut wav: Vec<u8> = Vec::new();
        let data = RATE * 30 * 2;
        wav.extend(b"RIFF");
        wav.extend((data + 36).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(RATE.to_le_bytes());
        wav.extend((RATE * 2).to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend(data.to_le_bytes());
        for frame in 0..RATE * 30 {
            // A beep of 100 ms each 370 ms, over a quiet tone.
            let is_on = frame % (RATE * 37 / 100) < RATE / 10;
            let tone = (frame as f32 / RATE as f32 * 1000.0 * std::f32::consts::TAU).sin();
            wav.extend(((tone * if is_on { 16_000.0 } else { 1_600.0 }) as i16).to_le_bytes());
        }
        std::fs::write(&path, wav).unwrap();

        let start = Instant::now();
        let now = move || start.elapsed().as_secs_f64();
        let mut recorder = Command::new("pw-record")
            .args(["-P", "{ stream.capture.sink = true }", "--latency", "256", "--raw"])
            .args(["--format", "f32", "--channels", "1", "--rate", "48000", "-"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut pipe = recorder.stdout.take().unwrap();
        let recording = thread::spawn(move || {
            let mut series = Vec::new();
            let mut bytes = [0; 256 * 4];
            while pipe.read_exact(&mut bytes).is_ok() {
                let sound: Vec<f32> = bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|sample| f32::from_le_bytes(*sample))
                    .collect();
                series.push((now(), loudness(&sound)));
            }
            series
        });
        thread::sleep(Duration::from_secs(1));

        let engine = Engine::new(ureq::Agent::new_with_defaults(), None, |event| {
            eprintln!("{event:?}");
        });
        let track = Track { key: 1, place: Place::File(path.clone()), extension: "wav".into() };
        let mut shown = Vec::new();
        let mut watch = |seconds: f64| {
            let end = now() + seconds;
            while now() < end {
                let mut sound = [[0.0; 2]; 256];
                engine.copy_sound(&mut sound, Duration::ZERO);
                shown.push((now(), loudness(&sound.map(|[left, _]| left))));
                thread::sleep(Duration::from_millis(2));
            }
        };
        let mut orders = vec![("load", now())];
        engine.load(track, 0);
        engine.set_playing(true);
        watch(5.0);
        for (name, seconds) in [("pause", 1.0), ("play", 3.0), ("long pause", 5.0), ("play", 3.0)] {
            orders.push((name, now()));
            engine.set_playing(name == "play");
            watch(seconds);
        }
        _ = recorder.kill();
        _ = recorder.wait();
        let heard = recording.join().unwrap();
        _ = std::fs::remove_file(path);

        let (heard_starts, shown_starts) = (starts(&heard), starts(&shown));
        let mut errors: Vec<f64> = Vec::new();
        for at in &heard_starts {
            let near = shown_starts.iter().map(|shown| shown - at);
            errors.extend(near.min_by(|a, b| a.abs().total_cmp(&b.abs())));
        }
        println!("Beeps heard: {}, shown: {}", heard_starts.len(), shown_starts.len());
        println!("Shown minus heard, ms: {:.0?}", errors.iter().map(|e| e * 1e3).collect::<Vec<_>>());
        for (name, at) in &orders {
            let is_stop = name.contains("pause");
            let after = heard.iter().filter(|(time, _)| time >= at);
            let delay = if is_stop {
                after.take_while(|(time, _)| *time < at + 0.9).filter(|(_, l)| *l > 0.02).last()
            } else {
                after.clone().find(|(_, level)| *level > 0.02)
            };
            println!("{name}: {:?} ms", delay.map(|(time, _)| ((time - at) * 1e3).round()));
        }
        let (first, last) = (orders[0].1 + 0.3, orders[1].1);
        let steady = heard.iter().filter(|(time, _)| (first..last).contains(time));
        let gaps = steady.filter(|(_, level)| *level < 0.02).count();
        println!("Pieces without sound: {gaps}");
        assert_eq!(gaps, 0);
        assert!(!errors.is_empty() && errors.iter().all(|error| error.abs() < 0.04));
    }
}
