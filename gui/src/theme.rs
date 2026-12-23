//! gpui-kit's dark theme with OmaMusic's orange and the Inter typeface.

use std::borrow::Cow;
use std::sync::Arc;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

/// For titles: Inter drawn for large sizes.
pub const DISPLAY: &str = "Inter Display";

/// Digits of one width, so times and counts do not shift as they change.
pub fn figures() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

fn load_fonts(cx: &mut App) {
    macro_rules! fonts {
        ($($name:literal),*) => {
            vec![$(Cow::Borrowed(&include_bytes!(concat!("../assets/fonts/", $name, ".ttf"))[..])),*]
        };
    }
    let fonts = fonts!("Inter-Regular", "Inter-Medium", "Inter-SemiBold", "Inter-Bold", "InterDisplay-Bold");
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        eprintln!("cannot load the fonts: {e:#}");
    }
}

pub fn apply(cx: &mut App) {
    load_fonts(cx);
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        let (accent, hover, active): (Hsla, Hsla, Hsla) =
            (rgb(0xff4d00).into(), rgb(0xff6a2b).into(), rgb(0xe04400).into());
        let on_accent: Hsla = rgb(0x0a0a0a).into();
        theme.font_family = "Inter".into();
        theme.primary = accent;
        theme.primary_hover = hover;
        theme.primary_active = active;
        theme.primary_foreground = on_accent;
        // Filled buttons have colours of their own.
        theme.button_primary = accent;
        theme.button_primary_hover = hover;
        theme.button_primary_active = active;
        theme.button_primary_foreground = on_accent;
        theme.ring = accent;
        theme.link = accent;
        theme.caret = accent;
        theme.slider_bar = accent;
        theme.progress_bar = accent;
        theme.table_active = accent.opacity(0.12);
        theme.table_active_border = accent.opacity(0.6);
    });
}
