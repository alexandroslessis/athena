//! The badge's picture: a red disc with the number in white, drawn for the exact number of pixels
//! the taskbar shows (16 at 100 %, 24 at 150 %, 32 at 200 %), never scaled.
//!
//! The figures are the outlines of the bundled Inter Bold (`theme::fonts`), filled by `tiny-skia`:
//! no GDI or DirectWrite text, whose antialiasing depends on the machine and leaves no alpha. The
//! colours are fixed: the taskbar does not wear the app's theme.

use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};
use ttf_parser::{Face, OutlineBuilder};

/// An overlay icon's side at 100 % (Windows' small icon).
const SIDE: u32 = 16;
/// The disc's red (Tailwind's red-600; white on it has a contrast of 4.8).
const RED: [u8; 3] = [0xdc, 0x26, 0x26];
/// How much of the disc's side the figures may take, across and down.
const WIDEST: f32 = 0.78;
const TALLEST: f32 = 0.62;

/// A drawn badge: `size` x `size` pixels, RGBA, alpha not multiplied in, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Badge {
    pub size: u32,
    pub rgba: Vec<u8>,
}

/// The side of the badge on a taskbar of `dpi` (96 is 100 %).
pub fn size_for(dpi: u32) -> u32 {
    let dpi = if dpi == 0 { 96 } else { dpi };
    ((SIDE * dpi + 48) / 96).clamp(SIDE, SIDE * 5)
}

/// Draws `label` on a disc of `size` pixels.
pub fn draw(label: &str, size: u32) -> Option<Badge> {
    let side = size as f32;
    let mut pixels = Pixmap::new(size, size)?;
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color_rgba8(RED[0], RED[1], RED[2], 0xff);
    let disc = PathBuilder::from_oval(Rect::from_xywh(0., 0., side, side)?)?;
    pixels.fill_path(&disc, &paint, FillRule::Winding, Transform::identity(), None);

    let figures = outline(label)?;
    let bounds = figures.bounds();
    // As tall as fits, in whole pixels, so that the top and the foot of a figure are sharp.
    let fit = (side * TALLEST / bounds.height()).min(side * WIDEST / bounds.width());
    let height = (bounds.height() * fit).round().max(1.);
    let scale = height / bounds.height();
    let left = (side - bounds.width() * scale) / 2. - bounds.left() * scale;
    let top = ((side - height) / 2.).round() - bounds.top() * scale;
    paint.set_color_rgba8(0xff, 0xff, 0xff, 0xff);
    pixels.fill_path(
        &figures,
        &paint,
        FillRule::Winding,
        Transform::from_row(scale, 0., 0., scale, left, top),
        None,
    );
    let rgba = pixels
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let c = pixel.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some(Badge { size, rgba })
}

/// The outline of `label` in font units, the y axis pointing down.
fn outline(label: &str) -> Option<tiny_skia::Path> {
    struct Pen {
        path: PathBuilder,
        x: f32,
    }
    impl OutlineBuilder for Pen {
        fn move_to(&mut self, x: f32, y: f32) {
            self.path.move_to(self.x + x, -y);
        }
        fn line_to(&mut self, x: f32, y: f32) {
            self.path.line_to(self.x + x, -y);
        }
        fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
            self.path.quad_to(self.x + x1, -y1, self.x + x, -y);
        }
        fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
            self.path
                .cubic_to(self.x + x1, -y1, self.x + x2, -y2, self.x + x, -y);
        }
        fn close(&mut self) {
            self.path.close();
        }
    }
    let face = Face::parse(crate::theme::fonts::INTER_BOLD, 0).ok()?;
    let mut pen = Pen {
        path: PathBuilder::new(),
        x: 0.,
    };
    for figure in label.chars() {
        let glyph = face.glyph_index(figure)?;
        face.outline_glyph(glyph, &mut pen)?;
        pen.x += f32::from(face.glyph_hor_advance(glyph)?);
    }
    pen.path.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_badge_has_the_taskbars_pixels() {
        assert_eq!([96, 120, 144, 192].map(size_for), [16, 20, 24, 32]);
        assert_eq!(size_for(0), 16, "a scale that could not be read is 100 %");
        assert_eq!(size_for(9600), 80);
    }

    #[test]
    fn every_label_is_white_figures_inside_a_red_disc() {
        for size in [16, 20, 24, 28, 32, 40] {
            for count in 1..=10 {
                let label = crate::taskbar::label(count).unwrap();
                let badge = draw(label, size).unwrap();
                assert_eq!(badge.rgba.len(), (size * size * 4) as usize);
                let at = |x: u32, y: u32| {
                    let i = ((y * size + x) * 4) as usize;
                    [0, 1, 2, 3].map(|c| badge.rgba[i + c])
                };
                assert_eq!(at(0, 0)[3], 0, "{label} at {size}: the corner is clear");
                assert_eq!(at(size / 2, 1), [RED[0], RED[1], RED[2], 0xff]);
                // The figures: some clearly white pixels, none in the outer ring.
                let mut white = 0;
                for y in 0..size {
                    for x in 0..size {
                        let [_, green, _, alpha] = at(x, y);
                        if alpha == 0xff && green > 0xc0 {
                            white += 1;
                            let edge = x.min(y).min(size - 1 - x).min(size - 1 - y);
                            assert!(edge >= 1, "{label} at {size}: {x},{y}");
                        }
                    }
                }
                assert!(white * 20 > size * size, "{label} at {size}: {white}");
            }
        }
    }
}
