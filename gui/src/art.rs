//! Cover art, decoded at the size it is shown at and kept within a limit. gpui's own loader keeps
//! every full-size picture for as long as the program runs.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::*;
use image::{Frame, ImageReader, imageops};

/// Decoded pixels kept, in bytes. A screen of large cards is about a quarter of this.
const BUDGET: usize = 96 << 20;
/// The sizes pictures are kept at, in screen pixels.
const SIZES: [u32; 4] = [96, 256, 512, 1024];

type Key = (String, u32);

enum Entry {
    Loading,
    Failed,
    Ready {
        image: Arc<RenderImage>,
        bytes: usize,
        /// When it was last drawn, counted in draws.
        used: u64,
    },
}

#[derive(Default)]
struct Art {
    entries: HashMap<Key, Entry>,
    bytes: usize,
    draws: u64,
}

impl Global for Art {}

/// The picture at `path`, its shorter side no larger than `size`.
fn decode(path: &str, size: u32) -> Option<RenderImage> {
    let art = ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let short = art.width().min(art.height());
    let art = if short > size {
        let scale = f64::from(size) / f64::from(short);
        let scaled = |side: u32| (f64::from(side) * scale).round() as u32;
        art.resize(scaled(art.width()), scaled(art.height()), imageops::FilterType::Triangle)
    } else {
        art
    };
    let mut pixels = art.into_rgba8();
    // gpui wants blue first.
    pixels.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
    Some(RenderImage::new(vec![Frame::new(pixels)]))
}

/// Keeps a decoded picture, letting go of those drawn longest ago.
fn keep(key: Key, image: Option<RenderImage>, cx: &mut App) {
    let art = cx.default_global::<Art>();
    let entry = match image {
        Some(image) => {
            let size = image.size(0);
            let bytes = (i32::from(size.width) * i32::from(size.height) * 4) as usize;
            art.bytes += bytes;
            art.draws += 1;
            Entry::Ready { image: Arc::new(image), bytes, used: art.draws }
        }
        None => Entry::Failed,
    };
    art.entries.insert(key, entry);

    let mut dropped = Vec::new();
    while art.bytes > BUDGET {
        let oldest = art
            .entries
            .iter()
            .filter_map(|(key, entry)| match entry {
                Entry::Ready { used, .. } => Some((*used, key)),
                _ => None,
            })
            .min_by_key(|(used, _)| *used)
            .map(|(_, key)| key.clone());
        let Some(oldest) = oldest else { break };
        if let Some(Entry::Ready { image, bytes, .. }) = art.entries.remove(&oldest) {
            art.bytes -= bytes;
            dropped.push(image);
        }
    }
    for image in dropped {
        cx.drop_image(image, None);
    }
}

/// What `img` draws for the picture at `path`, shown `side` wide.
pub fn thumbnail(path: String, side: Pixels) -> ImageSource {
    ImageSource::Custom(Arc::new(move |window: &mut Window, cx: &mut App| {
        let wanted = f32::from(side) * window.scale_factor();
        let size = SIZES.into_iter().find(|size| *size as f32 >= wanted).unwrap_or(SIZES[SIZES.len() - 1]);
        let key = (path.clone(), size);
        let art = cx.default_global::<Art>();
        art.draws += 1;
        let now = art.draws;
        match art.entries.get_mut(&key) {
            Some(Entry::Ready { image, used, .. }) => {
                *used = now;
                return Some(Ok(image.clone()));
            }
            Some(Entry::Failed) => {
                return Some(Err(ImageCacheError::Other(Arc::new(anyhow::anyhow!("unreadable picture")))));
            }
            Some(Entry::Loading) => return None,
            None => art.entries.insert(key.clone(), Entry::Loading),
        };
        cx.spawn(async move |cx| {
            let (path, size) = key.clone();
            let image = cx.background_spawn(async move { decode(&path, size) }).await;
            cx.update(|cx| {
                keep(key, image, cx);
                cx.refresh_windows();
            });
        })
        .detach();
        None
    }))
}
