//! The background worker: quality checks asked for, and, while volume levelling is on, the
//! loudness of songs that do not state it themselves. One file at a time.

mod analyze;
pub use analyze::METHOD;
pub mod gain;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use omamusic_protocol::{QualityStatus, QualityTag, Spectrogram};

use crate::library::Library;

/// How often an idle worker looks for new songs to measure.
const IDLE: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Queue {
    checks: VecDeque<u64>,
    measures: VecDeque<String>,
    status: QualityStatus,
}

#[derive(Clone)]
pub struct Analyzer {
    library: Library,
    queue: Arc<(Mutex<Queue>, Condvar)>,
    /// Raised to abandon the checks under way.
    round: Arc<AtomicU64>,
}

enum Job {
    /// A song, and the round it was asked in.
    Check(u64, u64),
    Measure(String),
}

impl Analyzer {
    pub fn start(library: Library) -> Self {
        let analyzer = Analyzer { library, queue: Arc::default(), round: Arc::default() };
        let worker = analyzer.clone();
        std::thread::Builder::new().name("analyzer".into()).spawn(move || worker.run()).expect("spawn analyzer");
        analyzer
    }

    /// The check in progress, or how far the last one got.
    pub fn status(&self) -> Option<QualityStatus> {
        let status = self.queue.0.lock().unwrap().status.clone();
        (status.running || status.revision > 0).then_some(status)
    }

    /// Queues the lossless songs among `ids`, or all in the library when there are none. Songs
    /// already checked and unchanged are passed over unless `again`. Returns how many are left
    /// to do.
    pub fn check(&self, ids: &[u64], again: bool) -> Result<usize> {
        let tracks = if ids.is_empty() { self.library.snapshot()?.tracks } else { self.library.tracks_by_id(ids)? };
        let done: std::collections::HashSet<u64> = if again {
            Default::default()
        } else {
            self.library.quality_results()?.into_iter().map(|checked| checked.track_id).collect()
        };
        let wanted: Vec<u64> = tracks
            .iter()
            .filter(|t| t.quality_tag == QualityTag::Lossless && !done.contains(&t.id))
            .map(|t| t.id)
            .collect();
        if tracks.iter().all(|t| t.quality_tag != QualityTag::Lossless) {
            bail!("only lossless files can be checked");
        }
        let (queue, wake) = &*self.queue;
        let mut queue = queue.lock().unwrap();
        if !queue.status.running {
            (queue.status.done, queue.status.total) = (0, 0);
        }
        let left = wanted.len();
        for id in wanted {
            if !queue.checks.contains(&id) {
                queue.checks.push_back(id);
                queue.status.total += 1;
            }
        }
        queue.status.running = !queue.checks.is_empty();
        wake.notify_all();
        Ok(left)
    }

    pub fn cancel(&self) {
        let mut queue = self.queue.0.lock().unwrap();
        queue.checks.clear();
        queue.status.running = false;
        self.round.fetch_add(1, Relaxed);
    }

    /// Analyses a song again for its picture, which is too large to keep.
    pub fn spectrogram(&self, id: u64) -> Result<Spectrogram> {
        let tracks = self.library.tracks_by_id(&[id])?;
        let track = tracks.first().context("no such track")?;
        Ok(analyze::analyze(Path::new(&track.path), &|| false)?.spectrogram)
    }

    fn run(&self) {
        // The library revision whose songs have been queued for measuring.
        let mut queued = 0;
        loop {
            if !self.library.levelling() {
                queued = 0;
                self.queue.0.lock().unwrap().measures.clear();
                while self.library.take_wanted().is_some() {}
            } else if !self.library.scanning() && queued != self.library.revision() {
                queued = self.library.revision();
                match self.library.unmeasured() {
                    Ok(paths) => self.queue.0.lock().unwrap().measures = paths.into(),
                    Err(e) => eprintln!("cannot list songs to measure: {e:#}"),
                }
            }
            // What is about to play comes first, then what was asked for.
            let wanted = self.library.take_wanted();
            let (queue, wake) = &*self.queue;
            let job = {
                let mut queue = queue.lock().unwrap();
                let next = wanted
                    .map(Job::Measure)
                    .or_else(|| {
                        let round = self.round.load(Relaxed);
                        queue.checks.pop_front().map(|id| Job::Check(id, round))
                    })
                    .or_else(|| queue.measures.pop_front().map(Job::Measure));
                match next {
                    Some(job) => job,
                    None => {
                        let _ = wake.wait_timeout(queue, IDLE);
                        continue;
                    }
                }
            };
            match job {
                Job::Check(id, round) => {
                    if let Err(e) = self.check_one(id, round) {
                        eprintln!("quality check: {e:#}");
                    }
                    let mut queue = self.queue.0.lock().unwrap();
                    if queue.status.running && self.round.load(Relaxed) == round {
                        queue.status.done += 1;
                        queue.status.running = !queue.checks.is_empty();
                    }
                    queue.status.revision += 1;
                }
                Job::Measure(path) => self.measure(&path),
            }
        }
    }

    fn check_one(&self, id: u64, round: u64) -> Result<()> {
        let tracks = self.library.tracks_by_id(&[id])?;
        let Some(track) = tracks.first() else { return Ok(()) };
        let path = Path::new(&track.path);
        // A drive that is away is not a damaged file.
        if !path.is_file() {
            return Ok(());
        }
        let abandoned = || self.round.load(Relaxed) != round;
        let analysis = match analyze::analyze(path, &abandoned) {
            Ok(analysis) => analysis,
            Err(_) if abandoned() => return Ok(()),
            Err(e) => {
                let report = omamusic_protocol::QualityReport {
                    score: Some(1),
                    findings: vec![format!("Damaged: it cannot be decoded ({e:#}).")],
                    method: METHOD,
                    ..Default::default()
                };
                return self.library.save_quality(&track.path, &report);
            }
        };
        if let Some(loudness) = analysis.loudness {
            self.library.save_loudness(&track.path, Some(loudness));
        }
        self.library.save_quality(&track.path, &analysis.report)
    }

    fn measure(&self, path: &str) {
        let file = Path::new(path);
        if !file.is_file() || self.library.measured(path) {
            return;
        }
        // A file that states its own gain needs no measuring; noted, so it is not asked again.
        let loudness = if gain::tagged(file).is_some() {
            None
        } else {
            match analyze::analyze(file, &|| false) {
                Ok(analysis) => analysis.loudness,
                Err(e) => {
                    eprintln!("cannot measure {path}: {e:#}");
                    None
                }
            }
        };
        self.library.save_loudness(path, loudness);
    }
}
