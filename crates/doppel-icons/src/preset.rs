//! Color presets: recoloring the base app icon (an orange rounded square with a white starburst).

use image::{Rgba, RgbaImage};

use crate::color::Rgb;

/// Green level at (or below) which a pixel is treated as pure background.
const GREEN_LOW: f32 = 145.0;
/// Green level at (or above) which a pixel is treated as pure star.
const GREEN_HIGH: f32 = 235.0;
/// Pixels with `red - blue` below this and green below [`GREEN_LOW`] are the drop shadow.
const SHADOW_RED_BLUE_MAX: i32 = 40;

/// A named background and star color pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    /// Stable identifier, suitable for configuration files.
    pub id: &'static str,
    /// Human-readable name.
    pub name: &'static str,
    /// Color of the rounded square.
    pub bg: Rgb,
    /// Color of the starburst.
    pub star: Rgb,
}

/// The built-in palette. The first entry is the default.
pub const PRESETS: [Preset; 8] = [
    Preset {
        id: "white-orange",
        name: "White and orange",
        bg: Rgb::from_hex(0xFAF9F5),
        star: Rgb::from_hex(0xD97757),
    },
    Preset {
        id: "dark-orange",
        name: "Dark and orange",
        bg: Rgb::from_hex(0x1F1E1D),
        star: Rgb::from_hex(0xD97757),
    },
    Preset {
        id: "blue-white",
        name: "Blue",
        bg: Rgb::from_hex(0x3B6FD8),
        star: Rgb::from_hex(0xFFFFFF),
    },
    Preset {
        id: "green-white",
        name: "Green",
        bg: Rgb::from_hex(0x2E8B57),
        star: Rgb::from_hex(0xFFFFFF),
    },
    Preset {
        id: "purple-white",
        name: "Purple",
        bg: Rgb::from_hex(0x7B5CD6),
        star: Rgb::from_hex(0xFFFFFF),
    },
    Preset {
        id: "red-white",
        name: "Red",
        bg: Rgb::from_hex(0xC8433C),
        star: Rgb::from_hex(0xFFFFFF),
    },
    Preset {
        id: "teal-white",
        name: "Teal",
        bg: Rgb::from_hex(0x1F8A8A),
        star: Rgb::from_hex(0xFFFFFF),
    },
    Preset {
        id: "amber-dark",
        name: "Amber",
        bg: Rgb::from_hex(0xF2B134),
        star: Rgb::from_hex(0x1F1E1D),
    },
];

/// Looks a preset up by its [`Preset::id`].
pub fn preset_by_id(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|preset| preset.id == id)
}

impl Preset {
    /// Recolors `base` with this preset. See [`recolor`].
    pub fn apply(&self, base: &RgbaImage) -> RgbaImage {
        recolor(base, self.bg, self.star)
    }
}

/// Recolors the base app icon.
///
/// Per pixel (straight, non-premultiplied alpha):
/// - fully transparent pixels stay transparent;
/// - drop-shadow pixels (`red - blue < 40` and `green < 145`) are kept unchanged;
/// - every other pixel gets `bg + (star - bg) * t` with `t = clamp((green - 145) / 90, 0, 1)`,
///   keeping its alpha. The orange background has a low green level and so becomes `bg`, the
///   white star has a high green level and so becomes `star`, and anti-aliased edges blend.
pub fn recolor(base: &RgbaImage, bg: Rgb, star: Rgb) -> RgbaImage {
    let mut out = base.clone();
    for pixel in out.pixels_mut() {
        *pixel = recolor_pixel(*pixel, bg, star);
    }
    out
}

fn recolor_pixel(pixel: Rgba<u8>, bg: Rgb, star: Rgb) -> Rgba<u8> {
    let Rgba([r, g, b, a]) = pixel;
    if a == 0 {
        return pixel;
    }
    let red_blue = i32::from(r) - i32::from(b);
    if red_blue < SHADOW_RED_BLUE_MAX && f32::from(g) < GREEN_LOW {
        return pixel;
    }
    let t = ((f32::from(g) - GREEN_LOW) / (GREEN_HIGH - GREEN_LOW)).clamp(0.0, 1.0);
    let mix = |from: u8, to: u8| -> u8 {
        let (from, to) = (f32::from(from), f32::from(to));
        (from + (to - from) * t).round().clamp(0.0, 255.0) as u8
    };
    Rgba([mix(bg.r, star.r), mix(bg.g, star.g), mix(bg.b, star.b), a])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    fn close(actual: Rgba<u8>, expected: Rgb) {
        for (a, e) in [
            (actual[0], expected.r),
            (actual[1], expected.g),
            (actual[2], expected.b),
        ] {
            assert!(
                a.abs_diff(e) <= 1,
                "{actual:?} is not within 1 of {expected}"
            );
        }
    }

    #[test]
    fn palette_ids_are_unique_and_resolvable() {
        for (i, preset) in PRESETS.iter().enumerate() {
            assert_eq!(preset_by_id(preset.id), Some(preset));
            assert!(PRESETS[i + 1..].iter().all(|other| other.id != preset.id));
        }
        assert!(preset_by_id("nope").is_none());
        assert_eq!(PRESETS[0].bg, Rgb::parse("#FAF9F5").unwrap());
        assert_eq!(PRESETS[0].star, Rgb::parse("#D97757").unwrap());
    }

    #[test]
    fn recolors_background_star_shadow_and_transparency() {
        let base = fixture::synthetic_base();
        let bg = Rgb::parse("#3B6FD8").unwrap();
        let star = Rgb::parse("#FFEEDD").unwrap();
        let out = recolor(&base, bg, star);

        close(*out.get_pixel(fixture::BG_PROBE.0, fixture::BG_PROBE.1), bg);
        close(*out.get_pixel(512, 512), star);

        let (sx, sy) = fixture::SHADOW_PROBE;
        assert_eq!(out.get_pixel(sx, sy), base.get_pixel(sx, sy));
        assert_ne!(
            base.get_pixel(sx, sy)[3],
            0,
            "the shadow probe must be visible"
        );

        assert_eq!(out.get_pixel(0, 0)[3], 0);
        assert_eq!(out.get_pixel(0, 0), base.get_pixel(0, 0));
    }

    #[test]
    fn alpha_is_preserved_on_edges() {
        let base = fixture::synthetic_base();
        let out = recolor(&base, Rgb::new(10, 20, 30), Rgb::new(200, 210, 220));
        for (a, b) in base.pixels().zip(out.pixels()) {
            assert_eq!(a[3], b[3]);
        }
    }

    #[test]
    fn partial_green_blends() {
        let bg = Rgb::new(0, 0, 0);
        let star = Rgb::new(200, 100, 50);
        // g = 190 is halfway between 145 and 235, so t = 0.5.
        let out = recolor_pixel(Rgba([217, 190, 87, 255]), bg, star);
        assert_eq!(out, Rgba([100, 50, 25, 255]));
    }
}
