//! Playback control thread: sole owner of the decoder, the output and the queue.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use anyhow::Result;
use omamusic_protocol::{PlaybackState, PlayerState, Track};

use crate::audio::decode::Source;
use crate::audio::output::Output;
use crate::library::Library;
use crate::server::media::MediaServer;

/// Requests carry already-probed tracks so probing never stalls playback.
pub enum Request {
    /// Replace the queue and play from the given entry.
    Load(Vec<Track>, usize),
    Jump(usize),
    Remove(usize),
    Enqueue(Vec<Track>),
    Resume,
    Pause,
    Toggle,
    Stop,
    Seek(u64),
    Next,
    Prev,
    Volume(f32),
    BitPerfect(bool),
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
            Engine { media, volume, bit_perfect, library: Some(library), ..Engine::default() }.run(rx)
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

struct Decoding {
    source: Source,
    index: usize,
    /// Samples decoded but not yet accepted by the ring.
    pending: Vec<i32>,
    sent: usize,
}

impl Decoding {
    fn new(source: Source, index: usize) -> Self {
        Decoding { source, index, pending: Vec::new(), sent: 0 }
    }
}

struct Engine {
    queue: Vec<Track>,
    /// The audible (or last audible) entry.
    index: usize,
    state: PlaybackState,
    volume: f32,
    bit_perfect: bool,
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
            index: 0,
            state: PlaybackState::Stopped,
            volume: 1.0,
            bit_perfect: false,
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
                    self.pump();
                    self.prune();
                    self.handle(request);
                    self.pump();
                    let _ = reply.send(self.snapshot());
                }
                Err(RecvTimeoutError::Timeout) => self.pump(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn handle(&mut self, request: Request) {
        use PlaybackState::*;
        match request {
            Request::Load(tracks, first) => {
                self.stop();
                self.queue.clear();
                self.append(tracks);
                self.error = None;
                self.index = first.min(self.queue.len().saturating_sub(1));
                self.start(self.index, 0, false);
            }
            Request::Jump(index) => {
                if index < self.queue.len() {
                    self.start(index, 0, false);
                }
            }
            Request::Remove(index) => self.remove(index),
            Request::Enqueue(tracks) => self.append(tracks),
            Request::Resume => self.resume(),
            Request::Pause => self.pause(),
            Request::Toggle => match self.state {
                Playing => self.pause(),
                Paused | Stopped => self.resume(),
            },
            Request::Stop => self.stop(),
            Request::Seek(ms) => {
                if self.state != Stopped && !self.queue.is_empty() {
                    let end = self.queue[self.index].duration_ms.unwrap_or(u64::MAX);
                    self.start(self.index, ms.min(end), self.state == Paused);
                }
            }
            Request::Next => {
                if self.index + 1 < self.queue.len() {
                    self.skip_to(self.index + 1);
                } else {
                    self.stop();
                }
            }
            Request::Prev => {
                let restart = self.position_ms() > 3000 || self.index == 0;
                self.skip_to(if restart { self.index } else { self.index - 1 });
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
            }
            Request::Status => {}
        }
    }

    fn append(&mut self, tracks: Vec<Track>) {
        self.queue.extend(tracks);
        self.queue_rev += 1;
    }

    fn remove(&mut self, index: usize) {
        if index >= self.queue.len() {
            return;
        }
        let in_stream =
            self.segments.iter().any(|s| s.index == index) || self.decoding.as_ref().is_some_and(|d| d.index == index);
        if !in_stream {
            // Nothing audible changes; only the numbering after it does.
            self.queue.remove(index);
            self.queue_rev += 1;
            let shift = |i: &mut usize| *i -= usize::from(*i > index);
            self.segments.iter_mut().for_each(|s| shift(&mut s.index));
            if let Some(decoding) = &mut self.decoding {
                shift(&mut decoding.index);
            }
            self.next = self.next.take().filter(|(i, _)| *i != index).map(|(mut i, source)| {
                shift(&mut i);
                (i, source)
            });
            shift(&mut self.index);
            self.index = self.index.min(self.queue.len().saturating_sub(1));
            return;
        }
        let state = self.state;
        let position = self.position_ms();
        let current = self.index;
        // Its audio is already in the ring, so rebuild the stream without it.
        self.stop();
        self.queue.remove(index);
        self.queue_rev += 1;
        // Removing what is playing, with nothing after it, ends the queue like `Next` does.
        if index == current && current == self.queue.len() {
            self.index = 0;
            return;
        }
        self.index = if index < current { current - 1 } else { current };
        self.index = self.index.min(self.queue.len().saturating_sub(1));
        if state != PlaybackState::Stopped && !self.queue.is_empty() {
            let resume_at = if index == current { 0 } else { position };
            self.start(self.index, resume_at, state == PlaybackState::Paused);
        }
    }

    /// After a rescan, drops queued files that no longer exist (moved or deleted).
    /// The one being heard stays until it finishes.
    fn prune(&mut self) {
        let Some(library) = &self.library else { return };
        let revision = library.revision();
        if library.scanning() || revision == self.pruned_rev {
            return;
        }
        self.pruned_rev = revision;
        for index in (0..self.queue.len()).rev() {
            let audible = self.state != PlaybackState::Stopped && index == self.index;
            if !audible && !Path::new(&self.queue[index].path).exists() {
                self.remove(index);
            }
        }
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

        let mut prepared = prepared.filter(|(i, _)| *i == index && position_ms == 0);
        let first = index;
        for index in index..self.queue.len() {
            let source = match prepared.take() {
                Some((_, source)) => source,
                None => self.open(index),
            };
            // The position belongs to the requested entry only.
            let position_ms = if index == first { position_ms } else { 0 };
            match source.and_then(|s| self.begin(s, index, position_ms, paused).map_err(|e| format!("{e:#}"))) {
                Ok(()) => return,
                Err(e) => {
                    self.report(index, &e);
                    self.output = None;
                    self.decoding = None;
                    self.segments.clear();
                }
            }
        }
        self.state = PlaybackState::Stopped;
    }

    fn open(&self, index: usize) -> Result<Source, String> {
        Source::open(Path::new(&self.queue[index].path)).map_err(|e| format!("{e:#}"))
    }

    fn begin(&mut self, mut source: Source, index: usize, position_ms: u64, paused: bool) -> Result<()> {
        if position_ms > 0 {
            source.seek(position_ms)?;
        }
        self.confirm(index, &source);
        let output = Output::open(source.sample_rate(), source.channels())?;
        output.set_gain(self.volume, self.bit_perfect);
        self.output = Some(output);
        self.index = index;
        self.segments.push_back(Segment { index, start_frame: 0, offset_ms: position_ms });
        self.decoding = Some(Decoding::new(source, index));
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
        let entry = &mut self.queue[index];
        entry.codec = fresh.codec.clone();
        entry.quality_tag = fresh.quality_tag;
        entry.sample_rate = fresh.sample_rate;
        entry.bit_depth = fresh.bit_depth;
        entry.has_video = fresh.has_video;
        entry.duration_ms = fresh.duration_ms.or(entry.duration_ms);
    }

    fn report(&mut self, index: usize, message: &str) {
        let message = format!("{}: {message}", self.queue[index].path);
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
        self.state = PlaybackState::Stopped;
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
            self.stop();
            self.error = Some("audio output failed; press play to reopen it".into());
            return;
        }
        let played = output.frames_played();
        while self.segments.len() > 1 && played >= self.segments[1].start_frame {
            self.segments.pop_front();
            self.index = self.segments[0].index;
        }
        self.feed();
        self.prepare_next();

        let drained =
            self.decoding.is_none() && self.output.as_ref().is_some_and(|o| o.frames_played() >= o.frames_written());
        if drained && self.state == PlaybackState::Playing {
            let following = self.segments.back().map_or(self.queue.len(), |s| s.index + 1);
            if following < self.queue.len() {
                // Different format: a new stream at the new native rate.
                self.start(following, 0, false);
            } else {
                self.stop();
                self.index = 0;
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
                    decoding.pending.extend_from_slice(chunk);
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
        let Some(following) = self.decoding.as_ref().map(|d| d.index + 1) else { return };
        if following < self.queue.len() && self.next.as_ref().is_none_or(|(i, _)| *i != following) {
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
        self.decoding = Some(Decoding::new(source, index));
        true
    }

    fn position_ms(&self) -> u64 {
        match (&self.output, self.segments.front()) {
            (Some(output), Some(segment)) => {
                let frames = output.frames_played().saturating_sub(segment.start_frame);
                segment.offset_ms + frames * 1000 / u64::from(output.rate)
            }
            _ => 0,
        }
    }

    fn snapshot(&self) -> PlayerState {
        let mut track = self.queue.get(self.index).cloned();
        if let (Some(media), Some(track)) = (&self.media, &mut track) {
            track.video_url = media.publish(track.has_video.then_some(Path::new(track.path.as_str())));
        }
        let end = track.as_ref().and_then(|t| t.duration_ms).unwrap_or(u64::MAX);
        PlayerState {
            state: self.state,
            position_ms: self.position_ms().min(end),
            volume: self.volume,
            bit_perfect: self.bit_perfect,
            queue_index: track.is_some().then_some(self.index),
            track,
            queue: self.queue.clone(),
            queue_rev: self.queue_rev,
            library_rev: self.library.as_ref().map_or(0, Library::revision),
            scanning: self.library.as_ref().is_some_and(Library::scanning),
            error: self.error.clone(),
            // Added by the server, which owns the importer and Soulseek.
            import: None,
            discover: None,
        }
    }
}
