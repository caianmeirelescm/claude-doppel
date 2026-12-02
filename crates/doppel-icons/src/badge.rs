//! A small circular badge with one or two characters, drawn at the bottom-right of an icon.
//!
//! Text is rendered with an embedded copy of the Bitstream Vera Sans Bold font (see
//! `assets/fonts/LICENSE-Bitstream-Vera.txt`), so no system fonts are needed. Only characters the
//! font covers are supported, which in practice means Latin letters and digits. Emoji are not
//! supported and are rejected with [`IconError::InvalidBadge`].

use ab_glyph::{Font, FontRef, OutlinedGlyph, PxScale, ScaleFont, point};
use image::{Rgba, RgbaImage};

use crate::blend::over_straight;
use crate::error::IconError;

const FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/VeraBd.ttf");

/// Maximum number of characters in a badge.
pub const MAX_BADGE_CHARS: usize = 2;

// Geometry, in pixels of a 1024 px canvas (scaled for other sizes). The circle lies entirely in
// the bottom-right quadrant.
const CENTER: f32 = 770.0;
const OUTER_RADIUS: f32 = 190.0;
const RING_WIDTH: f32 = 16.0;
const FILL: Rgba<u8> = Rgba([0x1F, 0x1E, 0x1D, 255]);
const RING: Rgba<u8> = Rgba([255, 255, 255, 255]);
const TEXT: Rgba<u8> = Rgba([255, 255, 255, 255]);

fn font() -> FontRef<'static> {
    FontRef::try_from_slice(FONT_BYTES).expect("the embedded font is valid")
}

/// Validates badge text: 1 to 2 characters, all letters or digits the embedded font can draw.
/// Returns the trimmed text.
pub fn validate_badge(text: &str) -> Result<&str, IconError> {
    let text = text.trim();
    let count = text.chars().count();
    if count == 0 || count > MAX_BADGE_CHARS {
        return Err(IconError::InvalidBadge(format!(
            "expected 1 to {MAX_BADGE_CHARS} characters, got {count}"
        )));
    }
    let font = font();
    for ch in text.chars() {
        if !ch.is_alphanumeric() || font.glyph_id(ch).0 == 0 {
            return Err(IconError::InvalidBadge(format!(
                "{ch:?} is not supported: badges support letters and digits only (no emoji)"
            )));
        }
    }
    Ok(text)
}

/// Draws the badge for `text` onto `image` at the bottom-right.
pub fn draw_badge(image: &mut RgbaImage, text: &str) -> Result<(), IconError> {
    let text = validate_badge(text)?;
    let scale = image.width().min(image.height()) as f32 / 1024.0;
    let (cx, cy) = (CENTER * scale, CENTER * scale);
    let outer = OUTER_RADIUS * scale;
    let inner = outer - RING_WIDTH * scale;

    draw_disc(image, cx, cy, outer, RING);
    draw_disc(image, cx, cy, inner, FILL);

    let font = font();
    let max_width = inner * 2.0 * 0.76;
    let max_height = inner * 2.0 * 0.56;
    let mut em = inner
        * 2.0
        * if text.chars().count() == 1 {
            0.75
        } else {
            0.55
        };
    let mut glyphs = layout(&font, text, em);
    let (min, max) = ink_bounds(&glyphs);
    let fit = (max_width / (max.0 - min.0))
        .min(max_height / (max.1 - min.1))
        .min(1.0);
    if fit < 1.0 {
        em *= fit;
        glyphs = layout(&font, text, em);
    }
    let (min, max) = ink_bounds(&glyphs);
    let dx = (cx - (min.0 + max.0) / 2.0).round();
    let dy = (cy - (min.1 + max.1) / 2.0).round();

    for glyph in &glyphs {
        let bounds = glyph.px_bounds();
        glyph.draw(|gx, gy, coverage| {
            let x = (bounds.min.x + gx as f32 + dx) as i64;
            let y = (bounds.min.y + gy as f32 + dy) as i64;
            if x < 0 || y < 0 || x >= i64::from(image.width()) || y >= i64::from(image.height()) {
                return;
            }
            let (x, y) = (x as u32, y as u32);
            let ink = Rgba([
                TEXT[0],
                TEXT[1],
                TEXT[2],
                (coverage.clamp(0.0, 1.0) * 255.0).round() as u8,
            ]);
            let below = *image.get_pixel(x, y);
            image.put_pixel(x, y, over_straight(ink, below));
        });
    }
    Ok(())
}

/// Lays `text` out on one baseline at `em` pixels per em, starting at the origin.
fn layout(font: &FontRef<'static>, text: &str, em: f32) -> Vec<OutlinedGlyph> {
    let px = PxScale::from(em);
    let scaled = font.as_scaled(px);
    let mut glyphs = Vec::new();
    let mut pen = 0.0;
    let mut previous = None;
    for ch in text.chars() {
        let id = font.glyph_id(ch);
        if let Some(prev) = previous {
            pen += scaled.kern(prev, id);
        }
        if let Some(outlined) = font.outline_glyph(id.with_scale_and_position(px, point(pen, 0.0)))
        {
            glyphs.push(outlined);
        }
        pen += scaled.h_advance(id);
        previous = Some(id);
    }
    glyphs
}

/// The union of the glyphs' pixel bounds as `((min_x, min_y), (max_x, max_y))`.
fn ink_bounds(glyphs: &[OutlinedGlyph]) -> ((f32, f32), (f32, f32)) {
    let mut min = (f32::MAX, f32::MAX);
    let mut max = (f32::MIN, f32::MIN);
    for glyph in glyphs {
        let b = glyph.px_bounds();
        min = (min.0.min(b.min.x), min.1.min(b.min.y));
        max = (max.0.max(b.max.x), max.1.max(b.max.y));
    }
    (min, max)
}

/// Fills an anti-aliased disc with `color`.
fn draw_disc(image: &mut RgbaImage, cx: f32, cy: f32, radius: f32, color: Rgba<u8>) {
    let x0 = ((cx - radius).floor() as i64 - 1).max(0) as u32;
    let y0 = ((cy - radius).floor() as i64 - 1).max(0) as u32;
    let x1 = (((cx + radius).ceil() as i64) + 1).min(i64::from(image.width())) as u32;
    let y1 = (((cy + radius).ceil() as i64) + 1).min(i64::from(image.height())) as u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let distance = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            let coverage = (radius - distance + 0.5).clamp(0.0, 1.0);
            if coverage > 0.0 {
                let top = Rgba([
                    color[0],
                    color[1],
                    color[2],
                    (coverage * 255.0).round() as u8,
                ]);
                let below = *image.get_pixel(x, y);
                image.put_pixel(x, y, over_straight(top, below));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    #[test]
    fn validates_text() {
        assert_eq!(validate_badge(" A ").unwrap(), "A");
        assert_eq!(validate_badge("W2").unwrap(), "W2");
        assert_eq!(validate_badge("é").unwrap(), "é");
        for bad in ["", "  ", "ABC", "😀", "A😀", "-", "漢"] {
            assert!(validate_badge(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn changes_only_the_bottom_right_quadrant() {
        for text in ["A", "W2", "99"] {
            let before = fixture::synthetic_base();
            let mut after = before.clone();
            draw_badge(&mut after, text).unwrap();
            let mut changed = 0;
            for (x, y, pixel) in after.enumerate_pixels() {
                if pixel != before.get_pixel(x, y) {
                    changed += 1;
                    assert!(
                        x >= 512 && y >= 512,
                        "{text}: pixel ({x}, {y}) changed outside the quadrant"
                    );
                }
            }
            assert!(changed > 50_000, "{text}: only {changed} pixels changed");
        }
    }

    #[test]
    fn badge_has_light_text_on_a_dark_disc() {
        let mut image = fixture::synthetic_base();
        draw_badge(&mut image, "M").unwrap();
        // The disc interior away from the text is the dark fill; the ring is white.
        assert_eq!(image.get_pixel(770 - 150, 770), &FILL);
        assert_eq!(image.get_pixel(770 + 182, 770), &RING);
        // Somewhere in the middle there is white ink.
        let ink = (700..840)
            .flat_map(|y| (700..840).map(move |x| (x, y)))
            .filter(|&(x, y)| image.get_pixel(x, y)[0] > 240)
            .count();
        assert!(ink > 500, "text ink not found ({ink})");
    }

    #[test]
    fn scales_with_the_image() {
        let mut small = RgbaImage::from_pixel(128, 128, Rgba([200, 100, 50, 255]));
        draw_badge(&mut small, "A").unwrap();
        assert_ne!(small.get_pixel(96, 96), &Rgba([200, 100, 50, 255]));
        assert_eq!(small.get_pixel(10, 10), &Rgba([200, 100, 50, 255]));
    }
}
