//! One opened audio file, decoded to interleaved full-scale `i32`.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use omamusic_protocol::{QualityTag, Track};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase, Timestamp};
use symphonia_adapter_libopus::OpusDecoder;

use crate::audio::probe::{ALLOWED_EXTENSIONS, is_allowed, quality_for};

/// Symphonia's own decoders, plus libopus for the one format it lacks.
static CODECS: LazyLock<CodecRegistry> = LazyLock::new(|| {
    let mut codecs = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut codecs);
    codecs.register_audio_decoder::<OpusDecoder>();
    codecs
});

const SETTLE_MS: u64 = 250;

/// `Track::codec` of a video that has no audio track.
const NO_AUDIO: &str = "no audio";
/// Format of the silence that keeps such a video's clock running.
const SILENT_RATE: u32 = 48_000;
const SILENT_CHANNELS: u16 = 2;

pub struct Source {
    reader: Box<dyn FormatReader>,
    /// `None` for a video without sound, which plays as silence.
    decoder: Option<Box<dyn AudioDecoder>>,
    /// Frames of that silence still to hand out.
    silent_frames: u64,
    track_id: u32,
    time_base: Option<TimeBase>,
    path: PathBuf,
    track: Track,
    channels: u16,
    /// Decoded but not yet handed out.
    chunk: Vec<i32>,
    chunk_ready: bool,
    /// Frames still to discard after a seek.
    skip_frames: u64,
    /// Frame a seek asked for, until the first decoded packet says where it landed.
    seek_to: Option<i64>,
    /// Frames the Opus decoder drops at the very start, which timestamps still count.
    pre_skip: u64,
    /// The container's length is a guess, so it must not be used to cut audio.
    length_is_guess: bool,
    /// Packets that would not decode, and were skipped.
    damaged_packets: u32,
}

impl Source {
    pub fn open(path: &Path) -> Result<Self> {
        Source::open_as(path, false)
    }

    /// Also compares the audio with the file's own checksum, where the format has one; see
    /// `checksum`.
    pub fn open_verifying(path: &Path) -> Result<Self> {
        Source::open_as(path, true)
    }

    fn open_as(path: &Path, verify: bool) -> Result<Self> {
        if !is_allowed(path) {
            bail!("unsupported file type (only .{})", ALLOWED_EXTENSIONS.join(", ."));
        }
        // A FIFO or device node would block the reader forever.
        if !std::fs::metadata(path)?.is_file() {
            bail!("not a regular file");
        }

        let reader = probe_reader(path)?;

        let has_video = reader.tracks().iter().any(|t| matches!(t.codec_params, Some(CodecParameters::Video(_))));

        if reader.tracks().iter().all(|t| matches!(t.codec_params, Some(CodecParameters::Video(_)))) {
            return Source::silent(path, reader);
        }

        let (audio, params, decoder) = reader
            .tracks()
            .iter()
            .find_map(|t| {
                let Some(CodecParameters::Audio(params)) = &t.codec_params else { return None };
                let mut options = AudioDecoderOptions::default();
                options.verify = verify;
                let decoder = CODECS.make_audio_decoder(params, &options).ok()?;
                Some((t, params.clone(), decoder))
            })
            .context("no playable audio stream")?;

        let codec = decoder.codec_info().short_name.to_string();
        let quality_tag = quality_for(&codec);
        let track_id = audio.id;
        let time_base = audio.time_base;
        let num_frames = audio.num_frames;
        let duration = audio.duration;

        let mut source = Source {
            reader,
            decoder: Some(decoder),
            silent_frames: 0,
            track_id,
            time_base,
            path: path.to_path_buf(),
            track: blank_track(path, codec, has_video),
            channels: 0,
            chunk: Vec::new(),
            chunk_ready: false,
            skip_frames: 0,
            seek_to: None,
            pre_skip: 0,
            length_is_guess: false,
            damaged_packets: 0,
        };
        if source.track.codec == "opus" {
            // Bytes 10 and 11 of the `OpusHead` header.
            source.pre_skip = params
                .extra_data
                .as_ref()
                .and_then(|head| Some(u64::from(u16::from_le_bytes(head.get(10..12)?.try_into().ok()?))))
                .unwrap_or(0);
        }
        // Without a Xing/VBRI header symphonia estimates an MP3's length from its
        // first frames, then trims whatever lies past the estimate.
        source.length_is_guess = source.track.codec == "mp3" && !has_length_header(path)?;

        // The first decoded buffer is authoritative for rate and channel count.
        if !source.decode_packet()? {
            bail!("audio stream contains no samples");
        }
        source.chunk_ready = true;

        let rate = source.track.sample_rate;
        let num_frames = if source.length_is_guess { Some(count_frames(path)?) } else { num_frames };
        source.track.duration_ms = num_frames.map(|frames| frames * 1000 / u64::from(rate)).or_else(|| {
            let end = Timestamp::new(i64::try_from(duration?.get()).ok()?);
            u64::try_from(time_base?.calc_time(end)?.as_millis()).ok()
        });
        if quality_tag == QualityTag::Lossless {
            // ALAC in MP4 only states its depth in the codec's own header (byte 5).
            source.track.bit_depth = params.bits_per_sample.or_else(|| {
                (source.track.codec == "alac")
                    .then(|| params.extra_data.as_ref()?.get(5).map(|&b| u32::from(b)))
                    .flatten()
            });
        }
        Ok(source)
    }

    fn silent(path: &Path, reader: Box<dyn FormatReader>) -> Result<Self> {
        let video = reader.tracks().first().context("no playable stream")?;
        let (track_id, time_base) = (video.id, video.time_base);
        let duration_ms = video
            .duration
            .and_then(|d| {
                let end = Timestamp::new(i64::try_from(d.get()).ok()?);
                u64::try_from(time_base?.calc_time(end)?.as_millis()).ok()
            })
            .filter(|&ms| ms > 0)
            .context("video has no known length")?;
        let mut track = blank_track(path, NO_AUDIO.into(), true);
        track.sample_rate = SILENT_RATE;
        track.duration_ms = Some(duration_ms);
        Ok(Source {
            reader,
            decoder: None,
            silent_frames: duration_ms.saturating_mul(u64::from(SILENT_RATE)) / 1000,
            track_id,
            time_base,
            path: path.to_path_buf(),
            track,
            channels: SILENT_CHANNELS,
            chunk: Vec::new(),
            chunk_ready: false,
            skip_frames: 0,
            seek_to: None,
            pre_skip: 0,
            length_is_guess: false,
            damaged_packets: 0,
        })
    }

    pub fn track(&self) -> &Track {
        &self.track
    }

    pub fn damaged_packets(&self) -> u32 {
        self.damaged_packets
    }

    /// Whether what was decoded matches the stored checksum. Call once, after the last chunk
    /// of a source from `open_verifying`; `None` where there is nothing to compare with.
    pub fn checksum(&mut self) -> Option<bool> {
        self.decoder.as_mut()?.finalize().verify_ok
    }

    pub fn sample_rate(&self) -> u32 {
        self.track.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Next block of interleaved samples; `None` at end of stream.
    pub fn next_chunk(&mut self) -> Result<Option<&[i32]>> {
        loop {
            if !std::mem::take(&mut self.chunk_ready) && !self.decode_packet()? {
                return Ok(None);
            }
            if self.skip_frames > 0 {
                let channels = usize::from(self.channels);
                let frames = (self.chunk.len() / channels) as u64;
                let skip = self.skip_frames.min(frames);
                self.skip_frames -= skip;
                self.chunk.drain(..skip as usize * channels);
            }
            if !self.chunk.is_empty() {
                return Ok(Some(&self.chunk));
            }
        }
    }

    /// Sample-accurate seek. Past the end, the stream simply ends.
    pub fn seek(&mut self, position_ms: u64) -> Result<()> {
        // Always from a fresh reader: symphonia's MP4 reader cannot seek after EOF.
        *self = Source::open(&self.path)?;
        let rate = u64::from(self.sample_rate());
        if self.decoder.is_none() {
            self.skip_frames = position_ms.saturating_mul(rate) / 1000;
            return Ok(());
        }
        // Vorbis and Opus give nothing for the first packet after a reset and need a
        // moment to settle, so land early and trim by the packets' own timestamps.
        let settles = matches!(self.track.codec.as_str(), "vorbis" | "opus");
        let land_at = if settles { position_ms.saturating_sub(SETTLE_MS) } else { position_ms };
        let time = Time::from_millis(i64::try_from(land_at).unwrap_or(i64::MAX));
        let to = SeekTo::Time { time, track_id: Some(self.track_id) };
        let landed = self.reader.seek(SeekMode::Accurate, to).ok().and_then(|seeked| {
            let actual = self.time_base?.calc_time(seeked.actual_ts)?.as_millis();
            u64::try_from(actual).ok()
        });
        match landed {
            Some(actual_ms) => {
                if let Some(decoder) = &mut self.decoder {
                    decoder.reset();
                }
                self.chunk.clear();
                self.chunk_ready = false;
                if settles {
                    let target = position_ms.saturating_mul(rate) / 1000 + self.pre_skip;
                    self.seek_to = i64::try_from(target).ok();
                } else {
                    self.skip_frames = position_ms.saturating_sub(actual_ms).saturating_mul(rate) / 1000;
                }
            }
            // Cannot seek there: reopen and discard up to the target.
            None => {
                *self = Source::open(&self.path)?;
                self.skip_frames = position_ms.saturating_mul(rate) / 1000;
            }
        }
        Ok(())
    }

    /// Decodes the next packet of the audio track into `chunk`.
    fn decode_packet(&mut self) -> Result<bool> {
        let Some(decoder) = &mut self.decoder else {
            let frames = self.silent_frames.min(u64::from(SILENT_RATE) / 10);
            self.silent_frames -= frames;
            self.chunk.clear();
            self.chunk.resize(frames as usize * usize::from(SILENT_CHANNELS), 0);
            return Ok(frames > 0);
        };
        loop {
            let mut packet = match self.reader.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) | Err(Error::ResetRequired) => return Ok(false),
                // Truncated files end here.
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(false);
                }
                Err(e) => return Err(e.into()),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            if self.length_is_guess {
                // `dur` is already the full frame; only the bogus trim has to go.
                packet.trim_end = Default::default();
            }
            let decoded = match decoder.decode(&packet) {
                Ok(decoded) => decoded,
                // A damaged packet is skipped rather than ending the track.
                Err(Error::DecodeError(_)) => {
                    self.damaged_packets += 1;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            if decoded.frames() == 0 {
                continue;
            }
            let rate = decoded.spec().rate();
            let channels = u16::try_from(decoded.spec().channels().count())?;
            if self.channels == 0 {
                if rate == 0 || channels == 0 {
                    bail!("invalid audio format");
                }
                self.track.sample_rate = rate;
                self.channels = channels;
            } else if rate != self.track.sample_rate || channels != self.channels {
                bail!("audio format changes mid-stream");
            }
            if let Some(target) = self.seek_to.take() {
                // Both codecs count time in frames.
                let start = packet.pts.get().saturating_add(i64::try_from(packet.trim_start.get()).unwrap_or(0));
                self.skip_frames = u64::try_from(target.saturating_sub(start)).unwrap_or(0);
            }
            decoded.copy_to_vec_interleaved(&mut self.chunk);
            return Ok(true);
        }
    }
}

/// An entry with only what the file name tells; tags are added by the library.
fn blank_track(path: &Path, codec: String, has_video: bool) -> Track {
    Track {
        id: 0,
        path: path.to_string_lossy().into_owned(),
        title: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        artist: None,
        album: None,
        album_artist: None,
        track_no: None,
        disc_no: None,
        year: None,
        duration_ms: None,
        sample_rate: 0,
        bit_depth: None,
        quality_tag: quality_for(&codec),
        codec,
        has_video,
        art_path: None,
        video_url: None,
        genre: None,
        rating: None,
    }
}

fn probe_reader(path: &Path) -> Result<Box<dyn FormatReader>> {
    let mss = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(&ext.to_ascii_lowercase());
    }
    symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .context("unrecognised or corrupt file")
}

/// The true length of an MP3 without a header, from walking its frames.
fn count_frames(path: &Path) -> Result<u64> {
    let mut reader = probe_reader(path)?;
    let mut frames = 0u64;
    while let Ok(Some(packet)) = reader.next_packet() {
        frames += packet.dur.get();
    }
    Ok(frames)
}

/// Whether the first MPEG frame carries a Xing, Info or VBRI tag.
fn has_length_header(path: &Path) -> Result<bool> {
    let mut file = File::open(path)?;
    let mut id3 = [0u8; 10];
    let mut start = 0;
    if file.read_exact(&mut id3).is_ok() && &id3[..3] == b"ID3" {
        // The size is four 7-bit groups and excludes this header.
        start = 10 + id3[6..].iter().fold(0u64, |n, &b| (n << 7) | u64::from(b & 0x7f));
    }
    file.seek(SeekFrom::Start(start))?;
    let mut head = Vec::new();
    file.take(2048).read_to_end(&mut head)?;
    Ok(head.windows(4).any(|w| matches!(w, b"Xing" | b"Info" | b"VBRI")))
}
