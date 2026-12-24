//! Playback control thread: sole owner of the decoder, the output and the queue.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use anyhow::Result;
use omamusic_protocol::{PlaybackState, PlayerState, Repeat, Track};
use serde::{Deserialize, Serialize};

use crate::audio::decode::Source;
use crate::audio::output::{NoDevice, Output};
use crate::library::Library;
use crate::quality::gain;
use crate::server::media::MediaServer;

/// Requests carry already-probed tracks so probing never stalls playback.
pub enum Request {
    /// Replace the queue and play from the given entry.
    Load(Vec<Track>, usize),
    Jump(usize),
    Remove(usize),
    Enqueue(Vec<Track>),
    PlayNext(Vec<Track>),
    Move(usize, usize),
    Repeat(Repeat),
    Shuffle(bool),
    Device(Option<String>),
    /// Note where playback is, then stop; the daemon is about to exit.
    Shutdown,
    Resume,
    Pause,
    Toggle,
    Stop,
    Seek(u64),
    Next,
    Prev,
    Volume(f32),
    BitPerfect(bool),
    Levelling(bool),
    Status,
}

#[derive(Clone)]
pub struct Handle(Sender<(Request, Sender<PlayerState>)>);

impl Handle {
    pub fn call(&self, request: Request) -> Result<PlayerState> {
        let (reply, response) = channel();
        self.0.send((request, reply)).map_err(|_| anyhow::anyhow!("audio engine stopped"))?;
        Ok(response.recv()?)
    }
}

pub fn spawn(media: Option<MediaServer>, library: Library) -> Handle {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("engine".into())
        .spawn(move || {
            let (volume, bit_perfect) = library.settings();
            let device = library.setting("output_device").filter(|id| !id.is_empty());
            let levelling = library.levelling();
            let mut engine =
                Engine { media, volume, bit_perfect, levelling, device, library: Some(library), ..Engine::default() };
            engine.restore();
            engine.run(rx)
        })
        .expect("spawn engine thread");
    Handle(tx)
}

/// A stretch of the output timeline belonging to one queue entry.
struct Segment {
    index: usize,
    start_frame: u64,
    offset_ms: u64,
}

/// How much of the current song has been listened to.
#[derive(Default)]
struct Heard {
    key: u64,
    /// The position last seen.
    at_ms: u64,
    ms: u64,
    counted: bool,
}

/// A song counts as played once half of it, or this much, has been heard.
const PLAYED_MS: u64 = 240_000;

struct Decoding {
    source: Source,
    index: usize,
    /// Samples decoded but not yet accepted by the ring.
    pending: Vec<i32>,
    sent: usize,
    /// What the samples are multiplied by; 1 leaves them untouched.
    gain: f32,
}

impl Decoding {
    fn new(source: Source, index: usize, gain: f32) -> Self {
        Decoding { source, index, pending: Vec::new(), sent: 0, gain }
    }
}

/// One place in the queue. The key tells apart two entries of the same file.
struct Entry {
    key: u64,
    track: Track,
}

/// The queue as kept between runs.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    paths: Vec<String>,
    /// While shuffled: the unshuffled order, as positions in `paths`.
    natural: Option<Vec<usize>>,
}

/// What has been written to disk, to write only what changed.
#[derive(Default)]
struct Written {
    queue_rev: u64,
    spot: (usize, bool),
    resume: String,
    at: Option<Instant>,
}

struct Engine {
    queue: Vec<Entry>,
    next_key: u64,
    /// `Some` while shuffled: the keys in the order they had before.
    natural: Option<Vec<u64>>,
    repeat: Repeat,
    /// Chosen output device; `None` follows the system default.
    device: Option<String>,
    /// Position to show and to continue from while there is no audio stream.
    held_ms: u64,
    written: Written,
    heard: Heard,
    quitting: bool,
    /// The audible (or last audible) entry.
    index: usize,
    state: PlaybackState,
    volume: f32,
    bit_perfect: bool,
    levelling: bool,
    error: Option<String>,
    output: Option<Output>,
    /// Front is audible; later ones are gaplessly queued behind it.
    segments: VecDeque<Segment>,
    decoding: Option<Decoding>,
    /// The following entry, opened ahead of time.
    next: Option<(usize, Result<Source, String>)>,
    queue_rev: u64,
    pruned_rev: u64,
    media: Option<MediaServer>,
    library: Option<Library>,
}

impl Default for Engine {
    fn default() -> Self {
        Engine {
            queue: Vec::new(),
            next_key: 0,
            natural: None,
            repeat: Repeat::Off,
            device: None,
            held_ms: 0,
            written: Written::default(),
            heard: Heard::default(),
            quitting: false,
            index: 0,
            state: PlaybackState::Stopped,
            volume: 1.0,
            bit_perfect: false,
            levelling: false,
            error: None,
            output: None,
            segments: VecDeque::new(),
            decoding: None,
            next: None,
            queue_rev: 0,
            pruned_rev: 0,
            media: None,
            library: None,
        }
    }
}

impl Engine {
    fn run(mut self, requests: Receiver<(Request, Sender<PlayerState>)>) {
        loop {
            let received = if self.state == PlaybackState::Playing {
                requests.recv_timeout(Duration::from_millis(10))
            } else {
                requests.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match received {
                Ok((request, reply)) => {
                    let passive = matches!(request, Request::Status);
                    self.pump();
                    self.prune();
                    self.handle(request);
                    self.pump();
                    self.remember(!passive);
                    let _ = reply.send(self.snapshot());
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.pump();
                    self.remember(false);
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn handle(&mut self, request: Request) {
        use PlaybackState::*;
        match request {
            Request::Load(tracks, first) => self.load(tracks, first),
            Request::Jump(index) => {
                if index < self.queue.len() {
                    self.start(index, 0, false);
                }
            }
            Request::Remove(index) => self.remove(index),
            Request::Enqueue(tracks) => {
                let added = self.entries(tracks);
                if let Some(natural) = &mut self.natural {
                    natural.extend(added.iter().map(|e| e.key));
                }
                self.edit(|queue| queue.extend(added));
            }
            Request::PlayNext(tracks) => self.play_next(tracks),
            Request::Move(from, to) => {
                if from < self.queue.len() && to < self.queue.len() && from != to {
                    self.edit(|queue| {
                        let entry = queue.remove(from);
                        queue.insert(to, entry);
                    });
                }
            }
            Request::Repeat(repeat) => {
                self.repeat = repeat;
                // What is already queued behind the audible song may no longer follow it.
                self.edit(|_| {});
                if let Some(library) = &self.library {
                    library.save_setting("repeat", &serde_json::to_string(&repeat).unwrap_or_default());
                }
            }
            Request::Shuffle(enabled) => self.shuffle(enabled),
            Request::Device(device) => {
                self.device = device;
                if let Some(library) = &self.library {
                    library.save_setting("output_device", self.device.as_deref().unwrap_or(""));
                }
                self.error = None;
                if self.output.is_some() {
                    self.start(self.index, self.position_ms(), self.state == Paused);
                }
            }
            Request::Shutdown => {
                self.remember(true);
                self.quitting = true;
                self.stop();
            }
            Request::Resume => self.resume(),
            Request::Pause => self.pause(),
            Request::Toggle => match self.state {
                Playing => self.pause(),
                Paused | Stopped => self.resume(),
            },
            Request::Stop => self.stop(),
            Request::Seek(ms) => {
                if self.state != Stopped && !self.queue.is_empty() {
                    let end = self.queue[self.index].track.duration_ms.unwrap_or(u64::MAX);
                    self.start(self.index, ms.min(end), self.state == Paused);
                }
            }
            Request::Next => {
                if self.index + 1 < self.queue.len() {
                    self.skip_to(self.index + 1);
                } else if self.repeat == Repeat::All && !self.queue.is_empty() {
                    self.skip_to(0);
                } else {
                    self.stop();
                }
            }
            Request::Prev => {
                let wraps = self.repeat == Repeat::All;
                let restart = self.position_ms() > 3000 || (self.index == 0 && !wraps);
                let target = if restart {
                    self.index
                } else {
                    self.index.checked_sub(1).unwrap_or(self.queue.len().saturating_sub(1))
                };
                self.skip_to(target);
            }
            Request::Volume(volume) => {
                if volume.is_finite() {
                    self.volume = volume.clamp(0.0, 1.0);
                    self.apply_gain();
                    self.save_settings();
                }
            }
            Request::BitPerfect(enabled) => {
                self.bit_perfect = enabled;
                self.apply_gain();
                self.save_settings();
                if self.levelling {
                    self.refresh_levels();
                }
            }
            Request::Levelling(enabled) => {
                self.levelling = enabled;
                if let Some(library) = &self.library {
                    library.save_setting("levelling", &enabled.to_string());
                }
                if !self.bit_perfect {
                    self.refresh_levels();
                }
            }
            Request::Status => {}
        }
    }

    fn entries(&mut self, tracks: Vec<Track>) -> Vec<Entry> {
        tracks
            .into_iter()
            .map(|track| {
                self.next_key += 1;
                Entry { key: self.next_key, track }
            })
            .collect()
    }

    /// A new queue, playing from `first`.
    fn load(&mut self, tracks: Vec<Track>, first: usize) {
        self.stop();
        self.error = None;
        self.queue = self.entries(tracks);
        self.queue_rev += 1;
        self.index = first.min(self.queue.len().saturating_sub(1));
        if self.natural.is_some() {
            self.natural = Some(self.queue.iter().map(|e| e.key).collect());
            // The chosen song plays first and the others follow in random order.
            if !self.queue.is_empty() {
                let chosen = self.queue.remove(self.index);
                shuffle_entries(&mut self.queue);
                self.queue.insert(0, chosen);
                self.index = 0;
            }
        }
        self.start(self.index, 0, false);
    }

    fn play_next(&mut self, tracks: Vec<Track>) {
        let current = self.queue.get(self.index).map(|e| e.key);
        let at = if current.is_some() { self.index + 1 } else { 0 };
        let added = self.entries(tracks);
        if let Some(natural) = &mut self.natural {
            let after = current.and_then(|key| natural.iter().position(|&k| k == key)).map_or(0, |i| i + 1);
            natural.splice(after..after, added.iter().map(|e| e.key));
        }
        self.edit(|queue| {
            queue.splice(at..at, added);
        });
    }

    /// Mixes what is still to come, or puts the whole queue back in its own order.
    fn shuffle(&mut self, enabled: bool) {
        if enabled == self.natural.is_some() {
            return;
        }
        if enabled {
            self.natural = Some(self.queue.iter().map(|e| e.key).collect());
            let upcoming = (self.index + 1).min(self.queue.len());
            self.edit(|queue| shuffle_entries(&mut queue[upcoming..]));
        } else if let Some(natural) = self.natural.take() {
            let place: HashMap<u64, usize> = natural.into_iter().zip(0..).collect();
            self.edit(|queue| queue.sort_by_key(|e| place.get(&e.key).copied().unwrap_or(usize::MAX)));
        }
    }

    fn remove(&mut self, index: usize) {
        let Some(key) = self.queue.get(index).map(|e| e.key) else { return };
        if let Some(natural) = &mut self.natural {
            natural.retain(|&k| k != key);
        }
        self.edit(|queue| {
            queue.remove(index);
        });
    }

    /// Changes the queue. The audio stream is kept when what it already holds is
    /// still what should be heard, and rebuilt at the same position when not.
    fn edit(&mut self, change: impl FnOnce(&mut Vec<Entry>)) {
        let current = self.queue.get(self.index).map(|e| e.key);
        let streamed: Vec<u64> = self.segments.iter().map(|s| self.queue[s.index].key).collect();
        let decoding = self.decoding.as_ref().map(|d| self.queue[d.index].key);
        let position = self.position_ms();
        change(&mut self.queue);
        self.queue_rev += 1;
        // Opened by number, which may now name another song.
        self.next = None;

        let queue = &self.queue;
        let find = |key: u64| queue.iter().position(|e| e.key == key);
        let now = current.and_then(find);
        let numbers: Option<Vec<usize>> = streamed.iter().map(|&k| find(k)).collect();
        let decoding = decoding.and_then(find);
        let kept =
            now.is_some() && numbers.as_ref().is_some_and(|n| n.windows(2).all(|p| self.following(p[0]) == Some(p[1])));
        if self.output.is_some() && kept {
            for (segment, index) in self.segments.iter_mut().zip(numbers.unwrap_or_default()) {
                segment.index = index;
            }
            if let (Some(entry), Some(index)) = (&mut self.decoding, decoding) {
                entry.index = index;
            }
            self.index = now.unwrap_or_default();
            return;
        }

        let len = self.queue.len();
        if self.output.is_none() {
            // Nothing is buffered; only the numbering changes.
            self.index = now.unwrap_or(self.index.min(len.saturating_sub(1)));
            if now.is_none() {
                self.held_ms = 0;
            }
            if len == 0 {
                self.state = PlaybackState::Stopped;
            }
            return;
        }
        let paused = self.state == PlaybackState::Paused;
        let old = self.index;
        self.stop();
        match now {
            Some(index) => self.start(index, position, paused),
            // What was playing is gone; the entry that took its place plays.
            None if old < len => self.start(old, 0, paused),
            None if self.repeat == Repeat::All && len > 0 => self.start(0, 0, paused),
            // Nothing after it, so the queue ends as with `Next`.
            None => self.index = 0,
        }
    }

    /// The entry that plays when the one at `index` ends.
    fn following(&self, index: usize) -> Option<usize> {
        let len = self.queue.len();
        match self.repeat {
            Repeat::One => (index < len).then_some(index),
            Repeat::All => (len > 0).then(|| (index + 1) % len),
            Repeat::Off => (index + 1 < len).then_some(index + 1),
        }
    }

    /// After a rescan, drops queued files that no longer exist (moved or deleted). Songs the
    /// library still lists stay: their drive may only be away. So does the one being heard.
    fn prune(&mut self) {
        let Some(library) = self.library.clone() else { return };
        let revision = library.revision();
        if library.scanning() || revision == self.pruned_rev {
            return;
        }
        self.pruned_rev = revision;
        for index in (0..self.queue.len()).rev() {
            let audible = self.output.is_some() && index == self.index;
            let path = Path::new(&self.queue[index].track.path);
            if !audible && !path.exists() && matches!(library.indexed(path), Ok(None)) {
                self.remove(index);
            }
        }
    }

    /// Writes the queue and the position, so both come back after a restart.
    /// The position alone is written at most every few seconds unless `now`.
    fn remember(&mut self, now: bool) {
        let Some(library) = &self.library else { return };
        if self.quitting {
            return;
        }
        if self.written.queue_rev != self.queue_rev {
            self.written.queue_rev = self.queue_rev;
            let place: HashMap<u64, usize> = self.queue.iter().map(|e| e.key).zip(0..).collect();
            let saved = Saved {
                paths: self.queue.iter().map(|e| e.track.path.clone()).collect(),
                natural: self.natural.as_ref().map(|keys| keys.iter().filter_map(|k| place.get(k).copied()).collect()),
            };
            match serde_json::to_string(&saved) {
                Ok(text) => library.save_setting("queue", &text),
                Err(e) => eprintln!("cannot save the queue: {e}"),
            }
        }
        let spot = (self.index, self.state == PlaybackState::Stopped);
        let due = self.written.at.is_none_or(|at| at.elapsed() >= Duration::from_secs(5));
        if now || due || spot != self.written.spot {
            let position = if self.state == PlaybackState::Stopped { 0 } else { self.position_ms() };
            let resume = format!("{}:{position}", self.index);
            if resume != self.written.resume {
                library.save_setting("resume", &resume);
                self.written.resume = resume;
            }
            self.written.spot = spot;
            self.written.at = Some(Instant::now());
        }
    }

    /// Brings back the last run's queue, paused where it was. Files that are gone and
    /// not in the library are left out. The audio device is not opened until play is pressed.
    fn restore(&mut self) {
        let Some(library) = self.library.clone() else { return };
        self.repeat = library.setting("repeat").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        let saved: Saved = library.setting("queue").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        let resume = library.setting("resume").unwrap_or_default();
        let (index, position) = resume.split_once(':').unwrap_or(("0", "0"));
        let (index, position): (usize, u64) = (index.parse().unwrap_or(0), position.parse().unwrap_or(0));

        let mut keys = Vec::with_capacity(saved.paths.len());
        let mut current = None;
        for (at, path) in saved.paths.iter().enumerate() {
            let path = Path::new(path);
            let known = library.indexed(path).ok().flatten();
            let Some(track) = known.or_else(|| library.track_for(path).ok()) else {
                keys.push(None);
                continue;
            };
            // If the current song is gone, the next one there is takes its place.
            if at >= index && current.is_none() {
                current = Some(self.queue.len());
                if at == index {
                    self.held_ms = position;
                }
            }
            let entry = self.entries(vec![track]);
            keys.push(Some(entry[0].key));
            self.queue.extend(entry);
        }
        self.natural =
            saved.natural.map(|order| order.iter().filter_map(|&at| keys.get(at).copied().flatten()).collect());
        self.index = current.unwrap_or(self.queue.len().saturating_sub(1));
        if self.held_ms > 0 {
            self.state = PlaybackState::Paused;
        }
        self.queue_rev = 1;
    }

    fn save_settings(&self) {
        if let Some(library) = &self.library {
            library.save_settings(self.volume, self.bit_perfect);
        }
    }

    /// Changes track, staying paused if paused.
    fn skip_to(&mut self, index: usize) {
        let paused = self.state == PlaybackState::Paused;
        if self.state == PlaybackState::Stopped {
            self.index = index.min(self.queue.len().saturating_sub(1));
        } else {
            self.start(index, 0, paused);
        }
    }

    /// (Re)builds the output at `index`, skipping entries that fail to open.
    fn start(&mut self, index: usize, position_ms: u64, paused: bool) {
        let prepared = self.next.take();
        self.output = None;
        self.decoding = None;
        self.segments.clear();
        self.held_ms = 0;

        let mut prepared = prepared.filter(|(i, _)| *i == index && position_ms == 0);
        let (first, len) = (index, self.queue.len());
        // With the queue repeating, the search for a playable entry goes all the way round.
        let tries = if self.repeat == Repeat::All { len } else { len.saturating_sub(index) };
        for step in 0..tries {
            let index = (first + step) % len;
            let source = match prepared.take() {
                Some((_, source)) => source,
                None => self.open(index),
            };
            // The position belongs to the requested entry only.
            let position_ms = if index == first { position_ms } else { 0 };
            let begun = match source {
                Ok(source) => self.begin(source, index, position_ms, paused),
                Err(e) => Err(anyhow::anyhow!(e)),
            };
            let Err(e) = begun else { return };
            self.output = None;
            self.decoding = None;
            self.segments.clear();
            // Trying other songs cannot help; wait here for play to be pressed again.
            if e.is::<NoDevice>() {
                // Not the song's fault, so its name stays out of the message.
                eprintln!("{e}");
                self.error = Some(e.to_string());
                self.index = index;
                self.held_ms = position_ms;
                self.state = PlaybackState::Paused;
                return;
            }
            self.report(index, &format!("{e:#}"));
        }
        self.state = PlaybackState::Stopped;
    }

    fn open(&self, index: usize) -> Result<Source, String> {
        Source::open(Path::new(&self.queue[index].track.path)).map_err(|e| format!("{e:#}"))
    }

    fn begin(&mut self, mut source: Source, index: usize, position_ms: u64, paused: bool) -> Result<()> {
        if position_ms > 0 {
            source.seek(position_ms)?;
        }
        self.confirm(index, &source);
        // Falling back to other speakers is safe only while the volume still applies to them.
        let output = Output::open(source.sample_rate(), source.channels(), self.device.as_deref(), !self.bit_perfect)?;
        if output.fell_back {
            self.error = Some("the chosen output device is not connected; using the system default".into());
        }
        output.set_gain(self.volume, self.bit_perfect);
        self.output = Some(output);
        self.index = index;
        self.segments.push_back(Segment { index, start_frame: 0, offset_ms: position_ms });
        self.decoding = Some(Decoding::new(source, index, self.gain_for(index)));
        // Fill the ring before the callback starts pulling.
        self.feed();
        self.state = if paused { PlaybackState::Paused } else { PlaybackState::Playing };
        if let Some(output) = &self.output {
            output.set_paused(paused)?;
        }
        Ok(())
    }

    /// Refreshes the queue entry from what the decoder actually opened.
    fn confirm(&mut self, index: usize, source: &Source) {
        // Tags and art stay; stream facts come from the decoder.
        let fresh = source.track();
        let entry = &mut self.queue[index].track;
        entry.codec = fresh.codec.clone();
        entry.quality_tag = fresh.quality_tag;
        entry.sample_rate = fresh.sample_rate;
        entry.bit_depth = fresh.bit_depth;
        entry.has_video = fresh.has_video;
        entry.duration_ms = fresh.duration_ms.or(entry.duration_ms);
    }

    fn report(&mut self, index: usize, message: &str) {
        let message = format!("{}: {message}", self.queue[index].track.path);
        eprintln!("{message}");
        self.error = Some(message);
    }

    fn resume(&mut self) {
        match self.state {
            PlaybackState::Playing => {}
            PlaybackState::Paused => {
                let result = self.output.as_ref().map(|o| o.set_paused(false));
                match result {
                    Some(Ok(())) => self.state = PlaybackState::Playing,
                    _ => self.start(self.index, self.position_ms(), false),
                }
            }
            PlaybackState::Stopped => {
                if !self.queue.is_empty() {
                    self.start(self.index, 0, false);
                }
            }
        }
    }

    fn pause(&mut self) {
        if self.state == PlaybackState::Playing {
            if let Some(output) = &self.output {
                let _ = output.set_paused(true);
            }
            self.state = PlaybackState::Paused;
        }
    }

    fn stop(&mut self) {
        self.output = None;
        self.decoding = None;
        self.next = None;
        self.segments.clear();
        self.held_ms = 0;
        self.state = PlaybackState::Stopped;
    }

    /// The levelling factor for a queue entry. Songs of one album queued together share it.
    fn gain_for(&self, index: usize) -> f32 {
        let (true, false, Some(library)) = (self.levelling, self.bit_perfect, &self.library) else { return 1.0 };
        let Some(track) = self.queue.get(index).map(|e| &e.track) else { return 1.0 };
        // This song and the next few are measured ahead of the rest of the library.
        for entry in self.queue.iter().skip(index).take(3) {
            library.want_loudness(&entry.track.path);
        }
        let filed = |t: &Track| (t.album.clone(), t.album_artist.clone().or_else(|| t.artist.clone()));
        let neighbour =
            |at: Option<usize>| at.and_then(|at| self.queue.get(at)).is_some_and(|e| filed(&e.track) == filed(track));
        let as_album = self.natural.is_none()
            && track.album.is_some()
            && (neighbour(index.checked_sub(1)) || neighbour(Some(index + 1)));
        gain::for_track(library, track, as_album)
    }

    /// Decodes the current song again from where it is, so a change of levelling is heard at once.
    fn refresh_levels(&mut self) {
        if self.output.is_some() {
            self.start(self.index, self.position_ms(), self.state == PlaybackState::Paused);
        }
    }

    fn apply_gain(&self) {
        if let Some(output) = &self.output {
            output.set_gain(self.volume, self.bit_perfect);
        }
    }

    /// Moves decoded audio into the ring and advances across track boundaries.
    fn pump(&mut self) {
        let Some(output) = &self.output else { return };
        if output.failed() {
            let position = self.position_ms();
            self.stop();
            self.held_ms = position;
            self.state = PlaybackState::Paused;
            self.error = Some("audio output failed; press play to reopen it".into());
            return;
        }
        let played = output.frames_played();
        while self.segments.len() > 1 && played >= self.segments[1].start_frame {
            self.segments.pop_front();
            self.index = self.segments[0].index;
        }
        self.listen();
        self.feed();
        self.prepare_next();

        let drained =
            self.decoding.is_none() && self.output.as_ref().is_some_and(|o| o.frames_played() >= o.frames_written());
        if drained && self.state == PlaybackState::Playing {
            if let Some(following) = self.segments.back().and_then(|s| self.following(s.index)) {
                // Different format: a new stream at the new native rate.
                self.start(following, 0, false);
            } else {
                self.stop();
                self.index = 0;
            }
        }
    }

    /// Adds up what has been heard, and records the song once that is enough. A jump by
    /// seeking adds nothing, and starting it again is another play.
    fn listen(&mut self) {
        if self.state != PlaybackState::Playing {
            return;
        }
        let position = self.position_ms();
        let Some(entry) = self.queue.get(self.index) else { return };
        if entry.key != self.heard.key || (position < 1000 && position < self.heard.at_ms) {
            self.heard = Heard { key: entry.key, at_ms: position, ..Heard::default() };
        }
        let step = position.saturating_sub(self.heard.at_ms);
        self.heard.at_ms = position;
        if step <= 1000 {
            self.heard.ms += step;
        }
        let enough = entry.track.duration_ms.map_or(PLAYED_MS, |duration| (duration / 2).min(PLAYED_MS));
        if !self.heard.counted && self.heard.ms >= enough.max(1) {
            self.heard.counted = true;
            if let Some(library) = &self.library {
                library.record_play(&entry.track);
            }
        }
    }

    fn feed(&mut self) {
        while let (Some(output), Some(decoding)) = (&mut self.output, &mut self.decoding) {
            if decoding.sent < decoding.pending.len() {
                let n = output.push(&decoding.pending[decoding.sent..]);
                decoding.sent += n;
                if n == 0 {
                    return;
                }
                continue;
            }
            match decoding.source.next_chunk() {
                Ok(Some(chunk)) => {
                    decoding.pending.clear();
                    let gain = decoding.gain;
                    if gain == 1.0 {
                        decoding.pending.extend_from_slice(chunk);
                    } else {
                        // `as` holds at the ends of the range rather than wrapping.
                        let louder = |&s: &i32| (f64::from(s) * f64::from(gain)).round() as i32;
                        decoding.pending.extend(chunk.iter().map(louder));
                    }
                    decoding.sent = 0;
                }
                Ok(None) => {
                    if !self.chain() {
                        return;
                    }
                }
                Err(e) => {
                    let index = decoding.index;
                    self.report(index, &format!("{e:#}"));
                    if !self.chain() {
                        return;
                    }
                }
            }
        }
    }

    fn prepare_next(&mut self) {
        let Some(following) = self.decoding.as_ref().and_then(|d| self.following(d.index)) else { return };
        if self.next.as_ref().is_none_or(|(i, _)| *i != following) {
            let source = self.open(following);
            self.next = Some((following, source));
        }
    }

    /// The current entry is fully decoded. Continues into the next one without a
    /// gap if it shares the stream format; otherwise lets the ring drain.
    fn chain(&mut self) -> bool {
        self.prepare_next();
        self.decoding = None;
        let Some(output) = &self.output else { return false };
        let fits = matches!(&self.next, Some((_, Ok(s)))
            if s.sample_rate() == output.rate && s.channels() == output.channels);
        if !fits {
            return false;
        }
        let start_frame = output.frames_written();
        let Some((index, Ok(source))) = self.next.take() else { return false };
        self.confirm(index, &source);
        self.segments.push_back(Segment { index, start_frame, offset_ms: 0 });
        self.decoding = Some(Decoding::new(source, index, self.gain_for(index)));
        true
    }

    fn position_ms(&self) -> u64 {
        match (&self.output, self.segments.front()) {
            (Some(output), Some(segment)) => {
                let frames = output.frames_played().saturating_sub(segment.start_frame);
                segment.offset_ms + frames * 1000 / u64::from(output.rate)
            }
            _ => self.held_ms,
        }
    }

    fn snapshot(&self) -> PlayerState {
        let mut track = self.queue.get(self.index).map(|e| e.track.clone());
        if let (Some(media), Some(track)) = (&self.media, &mut track) {
            track.video_url = media.publish(track.has_video.then_some(Path::new(track.path.as_str())));
        }
        let end = track.as_ref().and_then(|t| t.duration_ms).unwrap_or(u64::MAX);
        PlayerState {
            state: self.state,
            position_ms: self.position_ms().min(end),
            volume: self.volume,
            bit_perfect: self.bit_perfect,
            levelling: self.levelling,
            quality: None,
            queue_index: track.is_some().then_some(self.index),
            track,
            queue: self.queue.iter().map(|e| e.track.clone()).collect(),
            queue_rev: self.queue_rev,
            repeat: self.repeat,
            shuffle: self.natural.is_some(),
            device: self.device.clone(),
            library_rev: self.library.as_ref().map_or(0, Library::revision),
            scanning: self.library.as_ref().is_some_and(Library::scanning),
            error: self.error.clone(),
            // Added by the server, which owns the importer and Soulseek.
            import: None,
            discover: None,
        }
    }
}

/// Fisher-Yates, seeded by the system.
fn shuffle_entries(entries: &mut [Entry]) {
    let mut seed = [0u8; 8];
    if let Err(e) = getrandom::fill(&mut seed) {
        eprintln!("no randomness: {e}");
    }
    // xorshift needs a seed that is not zero.
    let mut state = u64::from_le_bytes(seed) | 1;
    for last in (1..entries.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        entries.swap(last, (state % (last as u64 + 1)) as usize);
    }
}
