//! Icon rendering for Doppel instances.
//!
//! An instance icon is one of:
//! - a **preset**: the base app icon (an orange rounded square with a white starburst and a soft
//!   drop shadow) recolored with a background and a star color, see [`Preset`] and [`PRESETS`];
//! - a **custom image**: a user PNG or JPEG center-cropped, clipped to a macOS-style squircle on
//!   the standard 824 px body of a 1024 px canvas, with a soft drop shadow.
//!
//! Either can carry an optional [`badge`]: one or two letters or digits in a circle at the
//! bottom-right (emoji are not supported).
//!
//! [`render`] produces a 1024x1024 straight-alpha [`RgbaImage`]; the `export` functions turn it
//! into `.icns` ([`to_icns`]), `.ico` ([`to_ico`]) or PNG ([`to_png`], [`to_png_base64`]).
//! Everything is pure Rust and works on macOS, Windows and Linux.
//!
//! ```no_run
//! use std::path::Path;
//! use doppel_icons::{IconSpec, IconStyle, PRESETS, load_base_icon, render, to_icns};
//!
//! let base = load_base_icon(Path::new("/path/to/base-app.icns"))?;
//! let spec = IconSpec {
//!     style: IconStyle::Preset { bg: PRESETS[2].bg, star: PRESETS[2].star },
//!     badge: Some("W".into()),
//! };
//! let icns_bytes = to_icns(&render(&spec, &base)?)?;
//! # Ok::<(), doppel_icons::IconError>(())
//! ```

pub mod badge;
mod blend;
mod color;
pub mod custom;
mod error;
pub mod export;
pub mod preset;
mod resize;
pub mod source;

#[cfg(test)]
mod fixture;

use std::path::PathBuf;

pub use image::RgbaImage;

pub use crate::badge::{draw_badge, validate_badge};
pub use crate::color::Rgb;
pub use crate::custom::{CANVAS, render_custom, render_custom_image};
pub use crate::error::IconError;
pub use crate::export::{ICO_SIZES, ICON_SIZES, to_icns, to_ico, to_png, to_png_base64};
pub use crate::preset::{PRESETS, Preset, preset_by_id, recolor};
pub use crate::source::{load_base_icon, load_icns};

/// How the body of an icon is produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconStyle {
    /// Recolor the base app icon: `bg` replaces the orange square, `star` the white starburst.
    Preset {
        /// Color of the rounded square.
        bg: Rgb,
        /// Color of the starburst.
        star: Rgb,
    },
    /// Use a user image (PNG or JPEG) instead of the base app icon.
    Custom {
        /// Path of the image file.
        path: PathBuf,
    },
}

/// A complete icon description: a style plus an optional badge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconSpec {
    /// How the body is produced.
    pub style: IconStyle,
    /// Optional badge text: 1 or 2 letters or digits, drawn in a circle at the bottom-right.
    pub badge: Option<String>,
}

impl IconSpec {
    /// A spec using one of the built-in [`PRESETS`] and no badge.
    pub fn from_preset(preset: &Preset) -> Self {
        Self {
            style: IconStyle::Preset {
                bg: preset.bg,
                star: preset.star,
            },
            badge: None,
        }
    }
}

/// Renders `spec` as a 1024x1024 straight-alpha RGBA image.
///
/// `base_icon` is the base app's icon (see [`load_base_icon`]); it must be square and is scaled to
/// 1024 px if needed. It is only used by [`IconStyle::Preset`] and ignored for custom images.
///
/// Fails if the badge text is invalid, the base icon is not square, or the custom image cannot be
/// read.
pub fn render(spec: &IconSpec, base_icon: &RgbaImage) -> Result<RgbaImage, IconError> {
    if let Some(text) = &spec.badge {
        validate_badge(text)?;
    }
    let mut icon = match &spec.style {
        IconStyle::Preset { bg, star } => {
            if base_icon.width() == 0 || base_icon.height() == 0 {
                return Err(IconError::EmptyImage);
            }
            if base_icon.width() != base_icon.height() {
                return Err(IconError::NotSquare {
                    width: base_icon.width(),
                    height: base_icon.height(),
                });
            }
            recolor(&resize::resize_rgba(base_icon, CANVAS), *bg, *star)
        }
        IconStyle::Custom { path } => render_custom(path)?,
    };
    if let Some(text) = &spec.badge {
        draw_badge(&mut icon, text)?;
    }
    Ok(icon)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Instant;

    use image::DynamicImage;

    use super::*;

    #[test]
    fn icon_sizes_are_sorted_ascending() {
        assert!(ICON_SIZES.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(ICON_SIZES.last(), Some(&1024));
    }

    #[test]
    fn preset_render_is_canvas_sized_and_recolored() {
        let base = fixture::synthetic_base();
        let spec = IconSpec::from_preset(&PRESETS[2]);
        let out = render(&spec, &base).unwrap();
        assert_eq!(out.dimensions(), (CANVAS, CANVAS));
        let probe = out.get_pixel(fixture::BG_PROBE.0, fixture::BG_PROBE.1);
        assert_eq!(probe.0[..3], [0x3B, 0x6F, 0xD8]);
    }

    #[test]
    fn smaller_base_icons_are_scaled_up() {
        let small = crate::resize::resize_rgba(&fixture::synthetic_base(), 256);
        let out = render(&IconSpec::from_preset(&PRESETS[0]), &small).unwrap();
        assert_eq!(out.dimensions(), (CANVAS, CANVAS));
        // The star center takes the preset's star color (#D97757).
        let center = out.get_pixel(512, 512);
        assert_eq!(center.0[..3], [0xD9, 0x77, 0x57]);
    }

    #[test]
    fn custom_style_ignores_the_base_icon_and_accepts_a_badge() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pic.png");
        DynamicImage::ImageRgba8(fixture::gradient(200, 100))
            .save(&path)
            .unwrap();
        let spec = IconSpec {
            style: IconStyle::Custom { path },
            badge: Some("QA".into()),
        };
        let out = render(&spec, &RgbaImage::new(1, 1)).unwrap();
        assert_eq!(out.dimensions(), (CANVAS, CANVAS));
        assert_eq!(out.get_pixel(0, 0)[3], 0);
    }

    #[test]
    fn invalid_input_is_reported() {
        let base = fixture::synthetic_base();
        let mut spec = IconSpec::from_preset(&PRESETS[0]);
        spec.badge = Some("😀".into());
        assert!(matches!(
            render(&spec, &base),
            Err(IconError::InvalidBadge(_))
        ));
        spec.badge = None;
        assert!(matches!(
            render(&spec, &RgbaImage::new(10, 20)),
            Err(IconError::NotSquare { .. })
        ));
        let missing = IconSpec {
            style: IconStyle::Custom {
                path: "/nonexistent/picture.png".into(),
            },
            badge: None,
        };
        assert!(render(&missing, &base).is_err());
    }

    /// Renders every preset from the real Claude.app icon into the temp dir for a visual check.
    /// Reads the app read-only. Run with `cargo test -p doppel-icons -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs /Applications/Claude.app and writes into the temp dir"]
    fn renders_all_presets_from_the_real_icon() {
        let source = Path::new("/Applications/Claude.app/Contents/Resources/electron.icns");
        let base = load_base_icon(source).expect("read the Claude.app icon");
        println!("base icon: {}x{}", base.width(), base.height());

        let out_dir = std::env::temp_dir().join("doppel-icons-preview");
        std::fs::create_dir_all(&out_dir).unwrap();

        for preset in &PRESETS {
            let started = Instant::now();
            let icon = render(&IconSpec::from_preset(preset), &base).unwrap();
            println!("{:<14} rendered in {:?}", preset.id, started.elapsed());
            let path = out_dir.join(format!("{}.png", preset.id));
            icon.save(&path).unwrap();
            println!("  {}", path.display());
        }

        let mut badged = IconSpec::from_preset(&PRESETS[2]);
        badged.badge = Some("W".into());
        let icon = render(&badged, &base).unwrap();
        let path = out_dir.join("blue-white-badge-W.png");
        icon.save(&path).unwrap();
        println!("  {}", path.display());
        let path = out_dir.join("blue-white-badge-W.icns");
        std::fs::write(&path, to_icns(&icon).unwrap()).unwrap();
        println!("  {}", path.display());

        let picture = out_dir.join("custom-source.png");
        DynamicImage::ImageRgba8(fixture::gradient(640, 480))
            .save(&picture)
            .unwrap();
        let custom = IconSpec {
            style: IconStyle::Custom { path: picture },
            badge: Some("12".into()),
        };
        let started = Instant::now();
        let icon = render(&custom, &base).unwrap();
        println!("custom rendered in {:?}", started.elapsed());
        let path = out_dir.join("custom-badge-12.png");
        icon.save(&path).unwrap();
        println!("  {}", path.display());
    }
}
