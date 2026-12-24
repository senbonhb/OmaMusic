//! The opening, as in the old window: a black wall of blocks breaks open and the logo comes
//! out. Any key or click skips it.

use std::time::Duration;

use gpui_kit::*;

/// One character per pixel.
const LOGO: &str = include_str!("../../assets/logo.txt");
/// Screen pixels per logo pixel, and per wall block and its texture squares.
const CELL: f32 = 6.;
const BLOCK: f32 = 48.;
const GRAIN: f32 = BLOCK / 8.;
/// How far from the centre the wall gives way, in blocks.
const HOLE: f32 = 3.6;
/// Milliseconds: the first block breaks, the logo starts forward, and arrives.
const BREAK: f32 = 420.;
const RISE: f32 = 850.;
const ARRIVE: f32 = 1450.;
pub const END: Duration = Duration::from_millis(1850);
pub const LEAVE: Duration = Duration::from_millis(250);

/// Repeatable noise: the wall always breaks the same way.
fn noise(n: f32) -> f32 {
    ((n * 12.9898).sin() * 43758.547).abs().fract()
}

fn colour(key: char) -> Option<Rgba> {
    let hex = match key {
        'k' => 0x1c1c1f,
        'w' => 0xf2f2f2,
        'o' => 0xff4d00,
        'p' => 0xff2e88,
        'c' => 0x19d3da,
        'y' => 0xffd400,
        _ => return None,
    };
    Some(rgb(hex))
}

struct Block {
    x: f32,
    y: f32,
    seed: f32,
    distance: f32,
    /// When it gives way, if it does.
    breaks: Option<f32>,
}

fn wall(width: f32, height: f32) -> Vec<Block> {
    let columns = (width / 2. / BLOCK).ceil() as i32 + 1;
    let rows = (height / 2. / BLOCK).ceil() as i32 + 1;
    let mut blocks = Vec::new();
    for row in -rows..rows {
        for column in -columns..columns {
            let seed = ((row + 50) * 101 + column + 50) as f32;
            // Ragged, so the hole is not a circle.
            let distance = (column as f32 + 0.5).hypot(row as f32 + 0.5) + (noise(seed) - 0.5) * 1.4;
            let breaks = (distance < HOLE).then_some(BREAK + distance / HOLE * 620.);
            blocks.push(Block { x: column as f32 * BLOCK, y: row as f32 * BLOCK, seed, distance, breaks });
        }
    }
    blocks
}

/// Draws the wall as it is `time` into the opening.
pub fn paint(area: Bounds<Pixels>, time: Duration, window: &mut Window) {
    let time = time.as_secs_f32() * 1000.;
    let (width, height) = (f32::from(area.size.width), f32::from(area.size.height));
    let centre = area.center();
    let square = |window: &mut Window, x: f32, y: f32, side: f32, colour: Hsla| {
        let origin = point(centre.x + px(x.round()), centre.y + px(y.round()));
        window.paint_quad(fill(Bounds::new(origin, size(px(side), px(side))), colour));
    };

    // Behind the wall: the app's background, warmed by a light that grows as it opens.
    window.paint_quad(fill(area, rgb(0x0d0d0e)));
    let light = ((time - BREAK) / 700.).clamp(0., 1.);
    let orange: Hsla = rgb(0xff4d00).into();
    for ring in 1..=20 {
        let radius = HOLE * BLOCK * ring as f32 / 20.;
        let origin = point(centre.x - px(radius), centre.y - px(radius));
        let disc = Bounds::new(origin, size(px(radius * 2.), px(radius * 2.)));
        window.paint_quad(fill(disc, orange.opacity(0.021 * light)).corner_radii(px(radius)));
    }

    let blocks = wall(width, height);
    for block in &blocks {
        if block.breaks.is_some_and(|at| time >= at) {
            continue;
        }
        square(window, block.x, block.y, BLOCK, black());
        for i in 0..9 {
            let at = (noise(block.seed + i as f32) * 64.) as u32;
            let shade = rgb(if i < 6 { 0x0b0b0d } else { 0x141417 });
            let (x, y) = (block.x + (at % 8) as f32 * GRAIN, block.y + (at / 8) as f32 * GRAIN);
            square(window, x, y, GRAIN, shade.into());
        }
        // Cracks wander out from the middle of the blocks near the centre until they give way.
        if block.distance < HOLE + 1. {
            let due = block.breaks.unwrap_or(BREAK + 900.);
            let most = if block.breaks.is_some() { 9. } else { 4. };
            let steps = (((time - due + 420.) / 420.).clamp(0., 1.) * most) as u32;
            for arm in 0..3 {
                let (mut x, mut y) = (3i32, 4i32);
                for step in 0..steps {
                    let (left, top) = (block.x + x as f32 * GRAIN, block.y + y as f32 * GRAIN);
                    square(window, left, top, GRAIN, rgb(0x35353c).into());
                    let turn = noise(block.seed + (arm * 31 + step) as f32);
                    if turn < 0.5 {
                        x += if arm == 0 { -1 } else { 1 };
                    }
                    if turn > 0.3 {
                        y += if arm == 2 { -1 } else { 1 };
                    }
                    if !(0..8).contains(&x) || !(0..8).contains(&y) {
                        break;
                    }
                }
            }
        }
    }

    // The logo comes forward out of the gap.
    if time > RISE {
        let t = ((time - RISE) / (ARRIVE - RISE)).clamp(0., 1.);
        // Overshoots a little, then settles.
        let scale = 0.2 + 0.8 * (1. + 2.7 * (t - 1.).powi(3) + 1.7 * (t - 1.).powi(2));
        let alpha = (t * 4.).clamp(0., 1.);
        let rows: Vec<&str> = LOGO.lines().collect();
        let cell = CELL * scale;
        let corner = -(rows.len() as f32) * cell / 2.;
        for (row, line) in rows.iter().enumerate() {
            for (column, key) in line.chars().enumerate() {
                if let Some(colour) = colour(key) {
                    let (x, y) = (corner + column as f32 * cell, corner + row as f32 * cell);
                    // A hair over, so no seams open between scaled pixels.
                    square(window, x, y, cell + 0.6, Hsla::from(colour).opacity(alpha));
                }
            }
        }
    }

    // Chips from broken blocks fly out and fall, in front of everything.
    for block in &blocks {
        let Some(broke) = block.breaks else { continue };
        let age = (time - broke) / 1000.;
        if !(0. ..=0.6).contains(&age) {
            continue;
        }
        let gone = 1. - (1. - age / 0.6).powi(3);
        for i in 0..7 {
            let (a, b) = (noise(block.seed + (i * 7) as f32), noise(block.seed + (i * 13) as f32));
            let x = block.x + a * BLOCK + (block.x + BLOCK / 2.) * a * age * 2.;
            let y = block.y + b * BLOCK + (b * 260. - 220.) * age + 900. * age * age;
            let shade: Hsla = rgb([0x000000, 0x1b1b1f, 0x2c2c32][i % 3]).into();
            square(window, x, y, if i < 3 { GRAIN * 2. } else { GRAIN }, shade.opacity(1. - gone.powi(4)));
        }
    }
}
