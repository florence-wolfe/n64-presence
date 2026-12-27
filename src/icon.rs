//! The menu bar's or the tray's icon: "N64" in bubble letters, drawn here rather than from an image. Each letter
//! is a skeleton of lines and a ring; whatever is within a stroke's half thickness of it is the letter (thick
//! strokes with round ends and joins), its edges anti-aliased by how far each pixel's center is from that.

use tray_icon::Icon;

/// The strokes' half thickness, in units of the letters' height.
const RADIUS: f32 = 0.15;
/// Where the skeletons reach (x from the N's left, y down from the letters' tops, in the letters' height), as
/// (left, top, right, bottom).
const SKELETON: (f32, f32, f32, f32) = (0.0, 0.0, 2.66, 1.0);
/// macOS's system green: a game is being played.
const GREEN: [u8; 3] = [0x34, 0xC7, 0x59];

enum Stroke {
    Line([f32; 2], [f32; 2]),
    /// A circle's outline: its center and radius.
    Ring([f32; 2], f32),
}

impl Stroke {
    fn distance(&self, p: [f32; 2]) -> f32 {
        match *self {
            Stroke::Line(a, b) => {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
            }
            Stroke::Ring(center, radius) => ((p[0] - center[0]).hypot(p[1] - center[1]) - radius).abs(),
        }
    }
}

/// N, 6 and 4's skeletons, side by side.
fn strokes() -> Vec<Stroke> {
    use Stroke::{Line, Ring};
    let mut strokes = vec![
        // N
        Line([0.0, 1.0], [0.0, 0.0]),
        Line([0.0, 0.0], [0.6, 1.0]),
        Line([0.6, 1.0], [0.6, 0.0]),
        // 6's loop (its hook is below)
        Ring([1.32, 0.66], 0.34),
        // 4, open at the top (a closed one's little triangle fills in at these thicknesses): its left arm, its
        // bar, its stem
        Line([2.14, 0.0], [2.04, 0.62]),
        Line([2.04, 0.62], [2.66, 0.62]),
        Line([2.5, 0.0], [2.5, 1.0]),
    ];
    // 6's hook, from its top down to its loop's left: a quadratic curve, in short lines
    let hook = |t: f32| {
        let (from, control, to) = ([1.44, 0.0], [0.98, 0.0], [0.98, 0.66]);
        let u = 1.0 - t;
        [0, 1].map(|i| u * u * from[i] + 2.0 * u * t * control[i] + t * t * to[i])
    };
    for i in 0..12 {
        strokes.push(Line(hook(i as f32 / 12.0), hook((i + 1) as f32 / 12.0)));
    }
    strokes
}

struct Style {
    fill: [u8; 3],
    /// The outline's color and thickness (in pixels), if it has one.
    outline: Option<([u8; 3], f32)>,
}

/// Where the letters go in `width` by `height` pixels, as big as fits a pixel (and an `outline`) in from the
/// edges, centered: the pixels a unit of the letters' height, and the pixel where the skeletons' (0, 0) is.
fn layout(width: u32, height: u32, outline: f32) -> (f32, [f32; 2]) {
    let (left, top, right, bottom) = (SKELETON.0 - RADIUS, SKELETON.1 - RADIUS, SKELETON.2 + RADIUS, SKELETON.3 + RADIUS);
    let room = |pixels: u32| pixels as f32 - 2.0 - 2.0 * outline;
    let scale = (room(width) / (right - left)).min(room(height) / (bottom - top));
    let origin = [(width as f32 - (right - left) * scale) / 2.0 - left * scale, (height as f32 - (bottom - top) * scale) / 2.0 - top * scale];
    (scale, origin)
}

/// The letters as RGBA pixels, `width` by `height` (layout's).
fn draw(width: u32, height: u32, style: &Style) -> Vec<u8> {
    let strokes = strokes();
    let (scale, origin) = layout(width, height, style.outline.map_or(0.0, |(_, thickness)| thickness));
    let radius = RADIUS * scale;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let p = [(x as f32 + 0.5 - origin[0]) / scale, (y as f32 + 0.5 - origin[1]) / scale];
            let distance = strokes.iter().map(|s| s.distance(p)).fold(f32::MAX, f32::min) * scale;
            let fill = (radius - distance + 0.5).clamp(0.0, 1.0);
            let (color, alpha) = match style.outline {
                None => (style.fill, fill),
                Some((color, thickness)) => {
                    let all = (radius + thickness - distance + 0.5).clamp(0.0, 1.0);
                    // the fill over its outline
                    let share = if all > 0.0 { fill / all } else { 0.0 };
                    ([0, 1, 2].map(|i| (color[i] as f32 + (style.fill[i] as f32 - color[i] as f32) * share).round() as u8), all)
                }
            };
            rgba.extend(color);
            rgba.push((alpha * 255.0).round() as u8);
        }
    }
    rgba
}

/// The pixels and size of the icon: a Mac's 18 points tall at 2x, its letters black (a template, which the
/// menu bar makes white or black) or green; Windows' tray's square, white or green with a black outline, which
/// shows on a light taskbar or a dark one.
fn pixels(playing: bool) -> (Vec<u8>, u32, u32) {
    let (width, height, style) = if cfg!(target_os = "macos") {
        (76, 36, Style { fill: if playing { GREEN } else { [0, 0, 0] }, outline: None })
    } else {
        (32, 32, Style { fill: if playing { GREEN } else { [0xFF; 3] }, outline: Some(([0; 3], 1.5)) })
    };
    (draw(width, height, &style), width, height)
}

/// The icon (a Mac's not playing is to be shown as a template: `set_icon_templated`).
pub fn icon(playing: bool) -> Icon {
    let (rgba, width, height) = pixels(playing);
    // 2x: a Mac draws it at half its pixels, in points (Windows' tray scales it)
    Icon::from_rgba_with_scale(rgba, width, height, 2.0).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pixel at (x, y) of a `width`-wide RGBA image.
    fn at(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        rgba[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn the_letters_are_filled_and_their_holes_empty() {
        let (width, height) = (100, 41);
        let rgba = draw(width, height, &Style { fill: [1, 2, 3], outline: None });
        // the pixel at (u, v) on the skeletons
        let (scale, origin) = layout(width, height, 0.0);
        let pixel = |u: f32, v: f32| at(&rgba, width, (origin[0] + u * scale) as u32, (origin[1] + v * scale) as u32);
        assert_eq!(pixel(0.0, 0.5), [1, 2, 3, 255], "N's left stroke");
        assert_eq!(pixel(1.32, 0.66)[3], 0, "6's loop's hole");
        assert_eq!(pixel(1.32, 1.0), [1, 2, 3, 255], "6's loop's bottom");
        assert_eq!(pixel(2.32, 0.2)[3], 0, "4's open top");
        assert_eq!(pixel(2.5, 0.9), [1, 2, 3, 255], "4's stem");
        assert_eq!(at(&rgba, width, 0, 0)[3], 0, "the corner");
    }

    #[test]
    fn an_outline_goes_round_the_fill() {
        let (width, height) = (64, 32);
        let rgba = draw(width, height, &Style { fill: [255, 255, 255], outline: Some(([0, 0, 0], 2.0)) });
        // across the N's left stroke, at mid height: clear, outline, fill, outline
        let row: Vec<[u8; 4]> = (0..width).map(|x| at(&rgba, width, x, height / 2)).collect();
        let first = row.iter().position(|p| p[3] == 255).unwrap();
        assert_eq!(row[first][..3], [0, 0, 0], "the outline first");
        let white = row.iter().position(|p| p == &[255, 255, 255, 255]).unwrap();
        assert!(white > first && white <= first + 3, "then the fill");
    }

    #[test]
    fn playing_is_green() {
        let (rgba, _, _) = pixels(true);
        assert!(rgba.chunks(4).any(|p| p == [GREEN[0], GREEN[1], GREEN[2], 255]));
        let (rgba, _, _) = pixels(false);
        assert!(!rgba.chunks(4).any(|p| p[3] == 255 && p[..3] == GREEN));
    }

    /// Writes what the icons look like, on a dark bar and a light one, as BMP: a Mac's (its template as the bar
    /// colors it), then Windows', each not playing and playing, 6 times as big.
    /// `ICON_PREVIEW=preview.bmp cargo test -- --ignored preview`
    #[test]
    #[ignore]
    fn preview() {
        const BIG: u32 = 6;
        let mac = |playing| (draw(76, 36, &Style { fill: if playing { GREEN } else { [0; 3] }, outline: None }), 76, !playing);
        let windows = |playing| (draw(32, 32, &Style { fill: if playing { GREEN } else { [0xFF; 3] }, outline: Some(([0; 3], 1.5)) }), 32, false);
        let icons = [mac(false), mac(true), windows(false), windows(true)];
        let bars = [[0x1E, 0x1E, 0x1E], [0xEC, 0xEC, 0xEC]];
        let (cell_w, cell_h) = (80, 40);
        let (width, height) = (cell_w * icons.len() as u32 * BIG, cell_h * bars.len() as u32 * BIG);
        let mut image = vec![[0u8; 3]; (width * height) as usize];
        for (row, bar) in bars.iter().enumerate() {
            for (column, (rgba, icon_w, template)) in icons.iter().enumerate() {
                let icon_h = rgba.len() as u32 / 4 / icon_w;
                // a template is the bar's text color: white on a dark bar, black on a light one
                let ink = if row == 0 { [0xFF; 3] } else { [0; 3] };
                for y in 0..cell_h * BIG {
                    for x in 0..cell_w * BIG {
                        let (ix, iy) = (x / BIG, y / BIG);
                        let mut color = *bar;
                        if ix < *icon_w && iy < icon_h {
                            let p = at(rgba, *icon_w, ix, iy);
                            let top = if *template { ink } else { [p[0], p[1], p[2]] };
                            let a = p[3] as f32 / 255.0;
                            color = [0, 1, 2].map(|i| (bar[i] as f32 * (1.0 - a) + top[i] as f32 * a).round() as u8);
                        }
                        let (px, py) = (column as u32 * cell_w * BIG + x, row as u32 * cell_h * BIG + y);
                        image[(py * width + px) as usize] = color;
                    }
                }
            }
        }
        std::fs::write(std::env::var("ICON_PREVIEW").unwrap(), bmp(width, height, &image)).unwrap();
    }

    /// A 24-bit BMP.
    fn bmp(width: u32, height: u32, pixels: &[[u8; 3]]) -> Vec<u8> {
        let row = (width * 3).next_multiple_of(4);
        let mut file = b"BM".to_vec();
        for word in [54 + row * height, 0, 54, 40, width, height] {
            file.extend(word.to_le_bytes());
        }
        file.extend(1u16.to_le_bytes());
        file.extend(24u16.to_le_bytes());
        file.extend([0u8; 24]);
        for y in (0..height).rev() {
            for x in 0..width {
                let [r, g, b] = pixels[(y * width + x) as usize];
                file.extend([b, g, r]);
            }
            file.resize(file.len() + (row - width * 3) as usize, 0);
        }
        file
    }
}
