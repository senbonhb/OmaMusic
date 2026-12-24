//! One pass through a file: whether it is what it says it is, and how loud it is.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, bail};
use ebur128::{EbuR128, Mode};
use omamusic_protocol::{QualityReport, Spectrogram};
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::audio::decode::Source;

/// Raise this when the thresholds change, so that songs are checked afresh.
pub const METHOD: u32 = 1;
/// Samples in one slice of the spectrum.
const SLICE: usize = 8192;
/// Slices quieter than this (mean square, -60 dB) say nothing about the frequencies.
const QUIET: f32 = 1e-6;
/// With fewer slices that do, the file cannot be judged.
const ENOUGH_SLICES: usize = 4;
/// Rows of the spectrogram, and at most this many columns.
const ROWS: usize = 200;
const COLUMNS: usize = 400;
/// The quietest level the spectrogram and the edge search tell apart, in dB.
const FLOOR: f32 = -140.0;

pub struct Analysis {
    pub report: QualityReport,
    /// Integrated loudness in LUFS and the highest sample, where the file is loud enough to say.
    pub loudness: Option<(f64, f64)>,
    pub spectrogram: Spectrogram,
}

/// The spectrum, slice by slice.
struct Slices {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// Mono samples not yet a full slice.
    pending: Vec<f32>,
    /// Summed power of the slices that are not silence.
    power: Vec<f64>,
    heard: usize,
    columns: Vec<[u8; ROWS]>,
}

impl Slices {
    fn new() -> Self {
        let window =
            (0..SLICE).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SLICE as f32).cos()).collect::<Vec<_>>();
        Slices {
            fft: FftPlanner::new().plan_fft_forward(SLICE),
            window,
            pending: Vec::with_capacity(SLICE),
            power: vec![0.0; SLICE / 2],
            heard: 0,
            columns: Vec::new(),
        }
    }

    fn push(&mut self, sample: f32) {
        self.pending.push(sample);
        if self.pending.len() < SLICE {
            return;
        }
        let mean_square = self.pending.iter().map(|s| s * s).sum::<f32>() / SLICE as f32;
        let mut spectrum: Vec<Complex<f32>> =
            self.pending.iter().zip(&self.window).map(|(s, w)| Complex::new(s * w, 0.0)).collect();
        self.pending.clear();
        self.fft.process(&mut spectrum);
        // A full-scale tone comes out as 1: the Hann window sums to half the slice.
        let scale = 4.0 / SLICE as f32;
        let powers: Vec<f32> = spectrum[..SLICE / 2].iter().map(|c| c.norm_sqr() * scale * scale).collect();
        if mean_square > QUIET {
            self.heard += 1;
            for (sum, &power) in self.power.iter_mut().zip(&powers) {
                *sum += f64::from(power);
            }
        }
        let mut column = [0; ROWS];
        for (row, value) in column.iter_mut().enumerate() {
            let from = row * powers.len() / ROWS;
            let to = (row + 1) * powers.len() / ROWS;
            let loudest = powers[from..to].iter().copied().fold(0.0, f32::max);
            *value = ((decibels(loudest) - FLOOR) / -FLOOR * 255.0).clamp(0.0, 255.0) as u8;
        }
        self.columns.push(column);
    }

    fn spectrogram(&self, sample_rate: u32) -> Spectrogram {
        let columns = self.columns.len().min(COLUMNS);
        let mut values = Vec::with_capacity(columns * ROWS);
        for at in 0..columns {
            values.extend_from_slice(&self.columns[at * self.columns.len() / columns]);
        }
        Spectrogram { columns: columns as u32, rows: ROWS as u32, max_hz: sample_rate / 2, values }
    }
}

fn decibels(power: f32) -> f32 {
    (10.0 * power.max(1e-20).log10()).max(FLOOR)
}

/// The frequency above which there is suddenly nothing, as a lossy encoder or a resampler
/// leaves it. A recording that merely gets quieter towards the top has no such edge.
/// `spectrum` is the mean level in dB of each bin, `bin_hz` wide.
fn edge(spectrum: &[f32], bin_hz: f32) -> Option<u32> {
    let bin = |hz: f32| ((hz / bin_hz) as usize).min(spectrum.len());
    // Smoothed over about 200 Hz, so that one empty or busy bin does not decide.
    let reach = bin(100.0).max(1);
    let smooth: Vec<f32> = (0..spectrum.len())
        .map(|at| {
            let near = &spectrum[at.saturating_sub(reach)..(at + reach).min(spectrum.len())];
            near.iter().sum::<f32>() / near.len() as f32
        })
        .collect();
    let mean = |from: usize, to: usize| smooth[from..to].iter().sum::<f32>() / (to - from).max(1) as f32;

    // The loudest level from each bin upwards.
    let top = smooth.len() - bin(100.0).max(1);
    let mut above = vec![FLOOR; top + 1];
    for at in (0..top).rev() {
        above[at] = above[at + 1].max(smooth[at]);
    }

    let step = bin(100.0).max(1);
    let mut best: Option<(f32, usize)> = None;
    let mut at = bin(10_000.0);
    while at + bin(1_000.0) < top {
        let below = mean(at - bin(1_500.0), at - bin(300.0));
        let after = mean(at + bin(300.0), (at + bin(1_500.0)).min(top));
        let drop = below - after;
        // Real sound below, and nothing anywhere higher that comes near it.
        let sudden = below > -115.0 && drop > 22.0 && above[at + bin(400.0)] < below - 18.0;
        if sudden && best.is_none_or(|(most, _)| drop > most) {
            best = Some((drop, at));
        }
        at += step;
    }
    best.map(|(_, at)| (at as f32 * bin_hz) as u32)
}

/// What was found in a file, before it is put into words.
struct Facts {
    sample_rate: u32,
    bit_depth: Option<u32>,
    used_bits: u32,
    /// `None` where the file is too quiet or short to say.
    edge: Option<Option<u32>>,
    checksum: Option<bool>,
    damaged_packets: u32,
    ends_early: bool,
}

fn khz(hz: u32) -> String {
    format!("{:.1} kHz", hz as f32 / 1000.0)
}

/// A score out of 10 with the reasons. It is a likelihood, never proof.
fn judge(facts: &Facts) -> QualityReport {
    let mut score: u8 = 10;
    let mut findings = Vec::new();
    let mut limit = |to: u8, why: String| {
        score = score.min(to);
        findings.push(why);
    };

    if facts.damaged_packets > 0 || facts.checksum == Some(false) || facts.ends_early {
        if facts.ends_early {
            limit(2, "Damaged: the audio ends before the file says it should.".into());
        } else {
            limit(2, "Damaged: the audio does not decode to what was stored.".into());
        }
    }
    let hi_res = facts.sample_rate > 48_000;
    match facts.edge {
        Some(Some(hz)) if hz < 17_000 => {
            limit(2, format!("Nothing above {}: likely made from a low-bitrate lossy file, about 128 kbps.", khz(hz)))
        }
        Some(Some(hz)) if hz < 19_500 => {
            limit(4, format!("Nothing above {}: likely made from a lossy file, about 192 kbps.", khz(hz)));
        }
        Some(Some(hz)) if hz < 20_600 => limit(
            7,
            format!("Cut off at {}: a 320 kbps lossy source would do this, and so would a filtered master.", khz(hz)),
        ),
        Some(Some(hz)) if hi_res && hz < 28_000 => {
            limit(4, format!("Nothing above {}: likely upsampled from 44.1 or 48 kHz.", khz(hz)))
        }
        _ => {}
    }
    if let Some(depth) = facts.bit_depth
        && depth >= 24
        && facts.used_bits <= 16
    {
        limit(
            6,
            format!("Stored as {depth}-bit, but only {} bits are used: 16-bit audio padded out.", facts.used_bits),
        );
    }

    let judged = facts.edge.is_some() || score < 10;
    if facts.edge.is_none() {
        findings.push("Too quiet or short to judge its frequencies.".into());
    } else if score == 10 {
        findings.push("No sign of a lossy source, upsampling or padding.".into());
    }
    if facts.checksum == Some(true) {
        findings.push("The stored checksum matches the audio.".into());
    }
    QualityReport {
        score: judged.then_some(score),
        findings,
        sample_rate: facts.sample_rate,
        bit_depth: facts.bit_depth,
        used_bits: facts.used_bits,
        edge_hz: facts.edge.flatten(),
        checksum: facts.checksum,
        method: METHOD,
    }
}

/// Decodes the whole file. `stopped` abandons it part way.
pub fn analyze(path: &Path, stopped: &dyn Fn() -> bool) -> Result<Analysis> {
    let mut source = Source::open_verifying(path)?;
    let (rate, channels) = (source.sample_rate(), usize::from(source.channels()));
    let track = source.track();
    // A video's length is its picture's, which may run longer than the sound.
    let (bit_depth, declared_ms) = (track.bit_depth, track.duration_ms.filter(|_| !track.has_video));
    let mut meter = EbuR128::new(source.channels().into(), rate, Mode::I | Mode::SAMPLE_PEAK)?;
    let mut slices = Slices::new();
    let mut bits = 0u32;
    let mut frames = 0u64;
    while let Some(chunk) = source.next_chunk()? {
        if stopped() {
            bail!("stopped");
        }
        meter.add_frames_i32(chunk)?;
        for frame in chunk.chunks_exact(channels) {
            bits |= frame.iter().fold(0, |all, &s| all | s as u32);
            let mono = frame.iter().map(|&s| s as f32).sum::<f32>() / channels as f32;
            slices.push(mono / 2_147_483_648.0);
        }
        frames += (chunk.len() / channels) as u64;
    }

    let found = (slices.heard >= ENOUGH_SLICES).then(|| {
        let mean: Vec<f32> = slices.power.iter().map(|&sum| decibels((sum / slices.heard as f64) as f32)).collect();
        edge(&mean, rate as f32 / SLICE as f32)
    });
    let ends_early = declared_ms.is_some_and(|declared| frames * 1000 / u64::from(rate) + 500 < declared);
    let facts = Facts {
        sample_rate: rate,
        bit_depth,
        used_bits: if bits == 0 { 0 } else { 32 - bits.trailing_zeros() },
        edge: found,
        // A file cut short fails its checksum for that reason, which is said already.
        checksum: source.checksum(),
        damaged_packets: source.damaged_packets(),
        ends_early,
    };
    let lufs = meter.loudness_global()?;
    let peak = (0..source.channels().into()).map(|c| meter.sample_peak(c).unwrap_or(0.0)).fold(0.0, f64::max);
    Ok(Analysis {
        report: judge(&facts),
        loudness: lufs.is_finite().then_some((lufs, peak)),
        spectrogram: slices.spectrogram(rate),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIN: f32 = 44_100.0 / SLICE as f32;

    fn spectrum(level: impl Fn(f32) -> f32) -> Vec<f32> {
        (0..SLICE / 2).map(|bin| level(bin as f32 * BIN)).collect()
    }

    #[test]
    fn an_edge_is_found_and_a_gentle_fade_is_not() {
        let cut = spectrum(|hz| if hz < 16_000.0 { -80.0 } else { -135.0 });
        let found = edge(&cut, BIN).unwrap();
        assert!(found.abs_diff(16_000) < 500, "{found}");
        assert_eq!(edge(&spectrum(|hz| -60.0 - hz / 400.0), BIN), None);
        assert_eq!(edge(&spectrum(|_| -80.0), BIN), None);
        // Silence throughout is not an edge.
        assert_eq!(edge(&spectrum(|_| FLOOR), BIN), None);
    }

    #[test]
    fn the_worst_finding_sets_the_score() {
        let clean = Facts {
            sample_rate: 44_100,
            bit_depth: Some(16),
            used_bits: 16,
            edge: Some(None),
            checksum: Some(true),
            damaged_packets: 0,
            ends_early: false,
        };
        assert_eq!(judge(&clean).score, Some(10));
        assert_eq!(judge(&Facts { edge: Some(Some(16_000)), bit_depth: Some(24), ..clean }).score, Some(2));
        assert_eq!(judge(&Facts { bit_depth: Some(24), ..clean }).score, Some(6));
        assert_eq!(judge(&Facts { sample_rate: 96_000, edge: Some(Some(22_000)), ..clean }).score, Some(4));
        assert_eq!(judge(&Facts { edge: None, ..clean }).score, None);
        assert_eq!(judge(&Facts { edge: None, checksum: Some(false), ..clean }).score, Some(2));
    }
}
