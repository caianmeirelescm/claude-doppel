//! Alpha-aware image resizing.

use image::imageops::{self, FilterType};
use image::{ImageBuffer, Rgba, RgbaImage};

type RgbaF32 = ImageBuffer<Rgba<f32>, Vec<f32>>;

/// Resizes `image` to `side` x `side` pixels with Lanczos filtering.
///
/// The filter runs on premultiplied alpha so that transparent pixels (whose color is arbitrary)
/// do not bleed dark or colored fringes into the edges. Float samples are kept in `0.0..=1.0`,
/// the range the `image` crate clamps float pixels to.
pub(crate) fn resize_rgba(image: &RgbaImage, side: u32) -> RgbaImage {
    if image.dimensions() == (side, side) {
        return image.clone();
    }
    let premultiplied = RgbaF32::from_fn(image.width(), image.height(), |x, y| {
        let Rgba([r, g, b, a]) = *image.get_pixel(x, y);
        let alpha = f32::from(a) / 255.0;
        Rgba([
            f32::from(r) / 255.0 * alpha,
            f32::from(g) / 255.0 * alpha,
            f32::from(b) / 255.0 * alpha,
            alpha,
        ])
    });
    let resized = imageops::resize(&premultiplied, side, side, FilterType::Lanczos3);
    RgbaImage::from_fn(side, side, |x, y| {
        let Rgba([r, g, b, a]) = *resized.get_pixel(x, y);
        let alpha = a.clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return Rgba([0, 0, 0, 0]);
        }
        let unpremultiply = |c: f32| (c / alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgba([
            unpremultiply(r),
            unpremultiply(g),
            unpremultiply(b),
            (alpha * 255.0).round() as u8,
        ])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_pixels_do_not_darken_edges() {
        // Left half opaque white, right half transparent black: the result must stay white where visible.
        let source = RgbaImage::from_fn(64, 64, |x, _| {
            if x < 32 {
                Rgba([255, 255, 255, 255])
            } else {
                Rgba([0, 0, 0, 0])
            }
        });
        let out = resize_rgba(&source, 16);
        for pixel in out.pixels().filter(|p| p[3] > 0) {
            assert!(pixel[0] >= 253, "visible pixel {pixel:?} is darkened");
        }
    }

    #[test]
    fn mid_tones_and_alpha_survive_resizing() {
        let source = RgbaImage::from_pixel(40, 40, Rgba([123, 45, 200, 128]));
        for side in [10, 100] {
            let out = resize_rgba(&source, side);
            for pixel in out.pixels() {
                for (got, want) in pixel.0.iter().zip([123u8, 45, 200, 128]) {
                    assert!(got.abs_diff(want) <= 1, "{pixel:?}");
                }
            }
        }
    }

    #[test]
    fn same_size_is_a_no_op() {
        let source = RgbaImage::from_pixel(8, 8, Rgba([1, 2, 3, 4]));
        assert_eq!(resize_rgba(&source, 8), source);
    }
}
