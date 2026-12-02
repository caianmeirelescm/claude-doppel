//! Pixel compositing.

use image::Rgba;

/// Composites `top` over `bottom`, both straight (non-premultiplied) RGBA.
pub(crate) fn over_straight(top: Rgba<u8>, bottom: Rgba<u8>) -> Rgba<u8> {
    let ta = f32::from(top[3]) / 255.0;
    let ba = f32::from(bottom[3]) / 255.0;
    let alpha = ta + ba * (1.0 - ta);
    if alpha <= 0.0 {
        return Rgba([0, 0, 0, 0]);
    }
    let mix = |t: u8, b: u8| {
        ((f32::from(t) * ta + f32::from(b) * ba * (1.0 - ta)) / alpha)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgba([
        mix(top[0], bottom[0]),
        mix(top[1], bottom[1]),
        mix(top[2], bottom[2]),
        (alpha * 255.0).round() as u8,
    ])
}
