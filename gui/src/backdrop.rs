//! The current cover, blurred and darkened, behind Now Playing. gpui has no blur filter, so a
//! small copy is blurred once, off the UI thread, and stretched.

use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use image::{Frame, ImageReader, imageops};

use crate::motion;

/// Side of the copy. Stretched to the window it blurs further.
const SIDE: u32 = 96;
const BLUR: f32 = 7.;
/// Keeps white text readable on a white cover.
const DIM: f32 = 0.38;

fn soften(path: &str) -> Option<RenderImage> {
    let art = ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let small = art.resize_to_fill(SIDE, SIDE, imageops::FilterType::Triangle).to_rgba8();
    let mut soft = imageops::blur(&small, BLUR);
    for pixel in soft.pixels_mut() {
        let [red, green, blue, _] = pixel.0.map(|channel| (f32::from(channel) * DIM) as u8);
        // gpui wants blue first.
        pixel.0 = [blue, green, red, 255];
    }
    Some(RenderImage::new(vec![Frame::new(soft)]))
}

#[derive(Default)]
pub struct Backdrop {
    /// The cover `image` was made from, or is being made from.
    path: Option<String>,
    image: Option<Arc<RenderImage>>,
    /// The picture being faded over.
    previous: Option<Arc<RenderImage>>,
    turn: usize,
}

impl Backdrop {
    /// Follows the cover of the song being shown.
    pub fn show(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        if self.path == path {
            return;
        }
        self.path = path.clone();
        cx.spawn(async move |this, cx| {
            let wanted = path.clone();
            let soft = cx.background_spawn(async move { wanted.and_then(|path| soften(&path)) }).await;
            let _ = this.update(cx, |this, cx| {
                // Another song may have started meanwhile.
                if this.path != path {
                    return;
                }
                let gone = std::mem::replace(&mut this.previous, this.image.take());
                this.image = soft.map(Arc::new);
                this.turn += 1;
                if let Some(gone) = gone {
                    cx.drop_image(gone, None);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Backdrop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // A little past every edge, to be clipped: stretched this far, a picture's own edge
        // takes in colours from whatever lies beside it in the graphics memory.
        let layer = |image: Arc<RenderImage>| {
            img(ImageSource::Render(image))
                .absolute()
                .top(relative(-0.02))
                .left(relative(-0.02))
                .w(relative(1.04))
                .h(relative(1.04))
                .object_fit(ObjectFit::Cover)
        };
        let fade = Animation::new(motion::CROSSFADE).with_easing(ease_in_out);
        // With no new cover the old one fades away.
        let leaving = self.previous.clone().map(|image| {
            let replaced = self.image.is_some();
            layer(image).with_animation(("backdrop-out", self.turn), fade.clone(), move |this, t| {
                this.opacity(if replaced { 1. } else { 1. - t })
            })
        });
        let arriving = self
            .image
            .clone()
            .map(|image| layer(image).with_animation(("backdrop-in", self.turn), fade, |this, t| this.opacity(t)));
        div().size_full().overflow_hidden().relative().when_some(leaving, |this, it| this.child(it)).children(arriving)
    }
}
