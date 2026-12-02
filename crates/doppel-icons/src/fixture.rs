//! Synthetic test icons. They imitate the layout of the real base icon (an orange rounded square
//! with a white star-like shape and a gray drop shadow) without shipping any third-party artwork.

use image::{Rgba, RgbaImage};

/// A pixel inside the body, outside the star.
pub(crate) const BG_PROBE: (u32, u32) = (200, 200);
/// A pixel in the drop shadow, outside the body.
pub(crate) const SHADOW_PROBE: (u32, u32) = (512, 934);

const SIZE: u32 = 1024;
const BODY_HALF: f32 = 412.0;
const BODY_RADIUS: f32 = 185.0;
const SHADOW_REACH: f32 = 40.0;

fn rounded_rect_sdf(x: f32, y: f32) -> f32 {
    let qx = (x - 512.0).abs() - (BODY_HALF - BODY_RADIUS);
    let qy = (y - 512.0).abs() - (BODY_HALF - BODY_RADIUS);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - BODY_RADIUS
}

fn star_radius(angle: f32) -> f32 {
    let spike = (angle * 6.0).cos().abs();
    300.0 * (0.35 + 0.65 * spike * spike)
}

fn over(top: [f32; 4], bottom: [f32; 4]) -> [f32; 4] {
    let alpha = top[3] + bottom[3] * (1.0 - top[3]);
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    let mix = |i: usize| (top[i] * top[3] + bottom[i] * bottom[3] * (1.0 - top[3])) / alpha;
    [mix(0), mix(1), mix(2), alpha]
}

/// Builds a 1024 px stand-in for the base app icon.
pub(crate) fn synthetic_base() -> RgbaImage {
    RgbaImage::from_fn(SIZE, SIZE, |px, py| {
        let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
        let sdf = rounded_rect_sdf(x, y);

        let shadow_alpha = if sdf > 0.0 && sdf < SHADOW_REACH {
            140.0 / 255.0 * (1.0 - sdf / SHADOW_REACH)
        } else {
            0.0
        };
        let shadow = [30.0, 30.0, 30.0, shadow_alpha];

        let body_coverage = (0.5 - sdf).clamp(0.0, 1.0);
        let (dx, dy) = (x - 512.0, y - 512.0);
        let star_coverage = (star_radius(dy.atan2(dx)) - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
        let orange = [217.0, 119.0, 87.0];
        let body_rgb: Vec<f32> = (0..3)
            .map(|i| orange[i] + (255.0 - orange[i]) * star_coverage)
            .collect();
        let body = [body_rgb[0], body_rgb[1], body_rgb[2], body_coverage];

        let out = over(body, shadow);
        Rgba([
            out[0].round() as u8,
            out[1].round() as u8,
            out[2].round() as u8,
            (out[3] * 255.0).round() as u8,
        ])
    })
}

/// A gradient photo-like image of the given size, for custom-image tests.
pub(crate) fn gradient(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        Rgba([(x * 255 / width) as u8, (y * 255 / height) as u8, 160, 255])
    })
}
