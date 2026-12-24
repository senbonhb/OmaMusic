//! `rtrb` ring feeding a `cpal` stream at the track's native rate.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SizedSample};
use omamusic_protocol::OutputDevice;
use rtrb::{Consumer, Producer, RingBuffer};

/// There is nothing to play through, so no other song would fare better.
#[derive(Debug)]
pub struct NoDevice(&'static str);

impl std::fmt::Display for NoDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for NoDevice {}

/// State shared with the audio callback. Lock-free only.
#[derive(Default)]
pub struct Shared {
    frames_played: AtomicU64,
    paused: AtomicBool,
    bit_perfect: AtomicBool,
    volume: AtomicU32,
    failed: AtomicBool,
    closed: AtomicBool,
}

struct Renderer {
    consumer: Consumer<i32>,
    shared: Arc<Shared>,
    channels: usize,
}

impl Renderer {
    fn render<T: SizedSample + FromSample<i32>>(&mut self, out: &mut [T]) {
        let mut filled = 0;
        if !self.shared.paused.load(Relaxed) {
            let ready = self.consumer.slots().min(out.len());
            let ready = ready - ready % self.channels;
            if let Ok(chunk) = self.consumer.read_chunk(ready) {
                // Cubic taper, so the slider feels even to the ear.
                let volume = f32::from_bits(self.shared.volume.load(Relaxed));
                let gain = (!self.shared.bit_perfect.load(Relaxed) && volume < 1.0).then(|| f64::from(volume.powi(3)));
                let (a, b) = chunk.as_slices();
                for (slot, &sample) in out.iter_mut().zip(a.iter().chain(b)) {
                    let sample = match gain {
                        Some(g) => (f64::from(sample) * g) as i32,
                        None => sample,
                    };
                    *slot = T::from_sample(sample);
                }
                chunk.commit_all();
                filled = ready;
                self.shared.frames_played.fetch_add((ready / self.channels) as u64, Relaxed);
            }
        }
        out[filled..].fill(T::EQUILIBRIUM);
    }
}

pub struct Output {
    /// `None` for the silent sink used in tests (`OMAMUSIC_OUTPUT=null`).
    stream: Option<cpal::Stream>,
    producer: Producer<i32>,
    shared: Arc<Shared>,
    pub rate: u32,
    pub channels: u16,
    frames_written: u64,
    /// The chosen device was missing and the default one is used.
    pub fell_back: bool,
}

impl Output {
    /// Builds a stopped stream; fill it, then call `set_paused(false)`. `device`
    /// is an [`OutputDevice::id`]; if it is missing, `fallback` allows the default.
    pub fn open(rate: u32, channels: u16, device: Option<&str>, fallback: bool) -> Result<Self> {
        // One second of headroom between decoder and callback.
        let (producer, consumer) = RingBuffer::new(rate as usize * usize::from(channels));
        let shared = Arc::new(Shared::default());
        shared.paused.store(true, Relaxed);
        let renderer = Renderer { consumer, shared: shared.clone(), channels: channels.into() };

        let mut fell_back = false;
        let stream = if std::env::var_os("OMAMUSIC_OUTPUT").is_some_and(|v| v == "null") {
            spawn_null_sink(renderer, rate);
            None
        } else {
            let host = host();
            let chosen = device
                .and_then(|id| host.output_devices().ok()?.find(|d| d.id().is_ok_and(|found| found.to_string() == id)));
            if device.is_some() && chosen.is_none() {
                if !fallback {
                    return Err(NoDevice("the chosen output device is not connected; pick another in Settings").into());
                }
                fell_back = true;
            }
            let device = match chosen {
                Some(device) => device,
                None => host.default_output_device().ok_or(NoDevice("no audio output device"))?,
            };
            Some(build_stream(&device, renderer, rate, channels)?)
        };
        Ok(Output { stream, producer, shared, rate, channels, frames_written: 0, fell_back })
    }

    /// Queues as many whole frames as fit and returns the number of samples taken.
    pub fn push(&mut self, samples: &[i32]) -> usize {
        let channels = usize::from(self.channels);
        let n = self.producer.slots().min(samples.len());
        let n = n - n % channels;
        if let Ok(chunk) = self.producer.write_chunk_uninit(n) {
            chunk.fill_from_iter(samples[..n].iter().copied());
            self.frames_written += (n / channels) as u64;
        }
        n
    }

    pub fn frames_written(&self) -> u64 {
        self.frames_written
    }

    pub fn frames_played(&self) -> u64 {
        self.shared.frames_played.load(Relaxed)
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Relaxed)
    }

    pub fn set_gain(&self, volume: f32, bit_perfect: bool) {
        self.shared.volume.store(volume.to_bits(), Relaxed);
        self.shared.bit_perfect.store(bit_perfect, Relaxed);
    }

    pub fn set_paused(&self, paused: bool) -> Result<()> {
        self.shared.paused.store(paused, Relaxed);
        if let Some(stream) = &self.stream {
            if paused {
                // Not every backend can pause; the flag already silences output.
                let _ = stream.pause();
            } else {
                stream.play().context("could not start the audio stream")?;
            }
        }
        Ok(())
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.shared.closed.store(true, Relaxed);
    }
}

fn spawn_null_sink(mut renderer: Renderer, rate: u32) {
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut done = 0u64;
        let mut buffer = Vec::<i32>::new();
        while !renderer.shared.closed.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(5));
            let due = (start.elapsed().as_secs_f64() * f64::from(rate)) as u64;
            buffer.resize((due - done) as usize * renderer.channels, 0);
            done = due;
            renderer.render(&mut buffer);
        }
    });
}

fn host() -> cpal::Host {
    #[cfg(target_os = "linux")]
    return cpal::host_from_id(cpal::HostId::PipeWire).unwrap_or_else(|e| {
        eprintln!("PipeWire host unavailable ({e}); using the default host");
        cpal::default_host()
    });
    #[cfg(not(target_os = "linux"))]
    cpal::default_host()
}

/// Where sound can be sent, not counting "whatever the default is".
pub fn devices() -> Vec<OutputDevice> {
    let host = host();
    #[cfg(target_os = "linux")]
    let pipewire = host.id() == cpal::HostId::PipeWire;
    #[cfg(not(target_os = "linux"))]
    let pipewire = false;
    #[cfg(target_os = "linux")]
    let alsa = host.id() == cpal::HostId::Alsa;
    #[cfg(not(target_os = "linux"))]
    let alsa = false;
    let found = match host.output_devices() {
        Ok(found) => found,
        Err(e) => {
            eprintln!("cannot list audio devices: {e}");
            return Vec::new();
        }
    };
    found
        .filter_map(|device| {
            let id = device.id().ok()?.to_string();
            let description = device.description().ok()?;
            // ALSA also lists its plugins; only a card's own entries are places to send sound.
            let direct = id.starts_with("alsa:hw:");
            if alsa && !direct && !id.starts_with("alsa:plughw:") {
                return None;
            }
            // PipeWire also lists other programs' streams as outputs, and stand-ins for the default.
            if pipewire && (description.direction() != cpal::DeviceDirection::Duplex || id.ends_with(":sink_default")) {
                return None;
            }
            // The card's two entries share a name; `hw:` is the one without conversions.
            let name = description.name().lines().next().unwrap_or_default();
            let name = if direct { format!("{name} (direct)") } else { name.to_string() };
            Some(OutputDevice { id, name })
        })
        .collect()
}

fn build_stream(device: &cpal::Device, renderer: Renderer, rate: u32, channels: u16) -> Result<cpal::Stream> {
    let config = cpal::StreamConfig { channels, sample_rate: rate, buffer_size: cpal::BufferSize::Default };

    // 32-bit integer carries 16/24/32-bit sources exactly; float is the fallback.
    let supports_i32 = device
        .supported_output_configs()
        .is_ok_and(|mut configs| configs.any(|c| c.sample_format() == cpal::SampleFormat::I32));
    if supports_i32 { build::<i32>(device, config, renderer) } else { build::<f32>(device, config, renderer) }
}

fn build<T: SizedSample + FromSample<i32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut renderer: Renderer,
) -> Result<cpal::Stream> {
    let shared = renderer.shared.clone();
    device
        .build_output_stream::<T, _, _>(
            config,
            move |out, _| renderer.render(out),
            move |error| {
                eprintln!("audio stream: {error}");
                if matches!(
                    error.kind(),
                    ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated | ErrorKind::UnsupportedConfig
                ) {
                    shared.failed.store(true, Relaxed);
                }
            },
            None,
        )
        .with_context(|| format!("cannot open {} Hz / {} ch output", config.sample_rate, config.channels))
}
