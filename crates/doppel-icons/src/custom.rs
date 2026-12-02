//! Custom images: a user picture clipped to a macOS-style squircle with a soft drop shadow.

use std::path::Path;

use image::imageops;
use image::{DynamicImage, GrayImage, Luma, Rgba, RgbaImage};

use crate::blend::over_straight;
use crate::error::IconError;

/// Side of the square canvas every icon is rendered on, in pixels.
pub const CANVAS: u32 = 1024;
/// Side of the icon body on the macOS icon grid, in pixels.
pub const BODY: u32 = 824;
/// Offset of the body inside the canvas, in pixels.
const MARGIN: u32 = (CANVAS - BODY) / 2;
/// Exponent of the superellipse `|x|^n + |y|^n = 1` approximating the macOS squircle.
const SQUIRCLE_EXPONENT: f32 = 5.0;
/// Vertical offset of the drop shadow, in pixels.
const SHADOW_OFFSET_Y: i64 = 12;
/// Gaussian sigma of the drop shadow, in pixels.
const SHADOW_SIGMA: f32 = 11.0;
/// Peak opacity of the drop shadow, `0..=255`.
const SHADOW_OPACITY: f32 = 90.0;

/// Loads a PNG or JPEG file and renders it as an icon. See [`render_custom_image`].
pub fn render_custom(path: &Path) -> Result<RgbaImage, IconError> {
    let picture = image::open(path)?;
    render_custom_image(&picture)
}

/// Renders a picture as a 1024x1024 icon: center-crops it to a square, scales it to the 824 px
/// body of the macOS icon grid, clips it to a squircle and adds a soft drop shadow.
///
/// The corners of the result are transparent and the center is opaque (for an opaque picture).
pub fn render_custom_image(picture: &DynamicImage) -> Result<RgbaImage, IconError> {
    let (width, height) = (picture.width(), picture.height());
    if width == 0 || height == 0 {
        return Err(IconError::EmptyImage);
    }
    let side = width.min(height);
    let cropped = picture.crop_imm((width - side) / 2, (height - side) / 2, side, side);
    let body = crate::resize::resize_rgba(&cropped.to_rgba8(), BODY);

    let coverage = squircle_coverage(BODY);
    let mut canvas = shadow_layer(&coverage);
    for (x, y, pixel) in body.enumerate_pixels() {
        let Luma([cover]) = *coverage.get_pixel(x, y);
        let Rgba([r, g, b, a]) = *pixel;
        let alpha = (u32::from(a) * u32::from(cover) + 127) / 255;
        if alpha == 0 {
            continue;
        }
        let below = canvas.get_pixel_mut(x + MARGIN, y + MARGIN);
        *below = over_straight(Rgba([r, g, b, alpha as u8]), *below);
    }
    Ok(canvas)
}

/// Anti-aliased squircle mask of `side` x `side` pixels (`255` inside, `0` outside).
fn squircle_coverage(side: u32) -> GrayImage {
    let half = side as f32 / 2.0;
    let n = SQUIRCLE_EXPONENT;
    GrayImage::from_fn(side, side, |px, py| {
        let nx = ((px as f32 + 0.5) - half).abs() / half;
        let ny = ((py as f32 + 0.5) - half).abs() / half;
        let f = nx.powf(n) + ny.powf(n);
        let cover = if f < 0.9 {
            1.0
        } else if f > 1.1 {
            0.0
        } else {
            // Signed distance to the curve in pixels, from the first-order estimate (f - 1) / |grad f|.
            let grad = n / half * (nx.powf(2.0 * n - 2.0) + ny.powf(2.0 * n - 2.0)).sqrt();
            0.5 - (f - 1.0) / grad
        };
        Luma([(cover.clamp(0.0, 1.0) * 255.0).round() as u8])
    })
}

/// A transparent canvas holding only the blurred, offset shadow of the squircle.
fn shadow_layer(coverage: &GrayImage) -> RgbaImage {
    let mut mask = GrayImage::new(CANVAS, CANVAS);
    imageops::replace(
        &mut mask,
        coverage,
        i64::from(MARGIN),
        i64::from(MARGIN) + SHADOW_OFFSET_Y,
    );
    let blurred = imageops::blur(&mask, SHADOW_SIGMA);
    RgbaImage::from_fn(CANVAS, CANVAS, |x, y| {
        let level = f32::from(blurred.get_pixel(x, y)[0]) / 255.0;
        Rgba([0, 0, 0, (level * SHADOW_OPACITY).round() as u8])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    #[test]
    fn output_is_canvas_sized_with_transparent_corners_and_opaque_center() {
        let out =
            render_custom_image(&DynamicImage::ImageRgba8(fixture::gradient(300, 300))).unwrap();
        assert_eq!(out.dimensions(), (CANVAS, CANVAS));
        for (x, y) in [
            (0, 0),
            (CANVAS - 1, 0),
            (0, CANVAS - 1),
            (CANVAS - 1, CANVAS - 1),
        ] {
            assert_eq!(
                out.get_pixel(x, y)[3],
                0,
                "corner ({x}, {y}) must be transparent"
            );
        }
        assert_eq!(out.get_pixel(512, 512)[3], 255);
        // The body's squircle corner is clipped: its bounding-box corner is not opaque.
        assert!(out.get_pixel(MARGIN + 2, MARGIN + 2)[3] < 255);
        // The shadow peeks out below the body.
        assert!(out.get_pixel(512, MARGIN + BODY + 4)[3] > 0);
    }

    #[test]
    fn non_square_pictures_are_center_cropped() {
        let mut wide = RgbaImage::from_pixel(600, 200, Rgba([0, 0, 255, 255]));
        for y in 0..200 {
            for x in 0..200 {
                wide.put_pixel(x, y, Rgba([255, 0, 0, 255]));
                wide.put_pixel(599 - x, y, Rgba([255, 0, 0, 255]));
            }
        }
        // The central 200x200 square is blue; the red edges are cropped away.
        let out = render_custom_image(&DynamicImage::ImageRgba8(wide)).unwrap();
        assert_eq!(out.get_pixel(MARGIN + 20, 512), &Rgba([0, 0, 255, 255]));
    }

    #[test]
    fn loads_png_and_jpeg_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        let picture = DynamicImage::ImageRgba8(fixture::gradient(120, 80));
        let png = dir.path().join("pic.png");
        let jpg = dir.path().join("pic.jpg");
        picture.save(&png).unwrap();
        picture.to_rgb8().save(&jpg).unwrap();
        for path in [png, jpg] {
            let out = render_custom(&path).unwrap();
            assert_eq!(out.dimensions(), (CANVAS, CANVAS));
        }
        assert!(render_custom(&dir.path().join("missing.png")).is_err());
    }
}
