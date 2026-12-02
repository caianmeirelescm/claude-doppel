//! Choosing and storing instance icons: presets, custom colors, custom images and badges.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use doppel_core::{ColorPair, Error, IconKind, IconSpec, Rgb};

use crate::error::{CliError, Result};

/// Name of the folder (inside the Doppel home) that keeps the copies of custom icons.
pub const ICONS_DIR: &str = "icons";

/// Where the body of an icon comes from, as chosen by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconChoice {
    /// A color pair (a named preset or custom `--bg`/`--star` colors).
    Colors(ColorPair),
    /// An image file (PNG or JPEG).
    Image(PathBuf),
}

/// The ids of the built-in presets, in display order.
#[must_use]
pub fn preset_ids() -> Vec<&'static str> {
    doppel_icons::PRESETS.iter().map(|p| p.id).collect()
}

/// Looks up a built-in preset by id (for example `blue-white`).
pub fn preset_colors(id: &str) -> Result<ColorPair> {
    doppel_icons::preset_by_id(id)
        .map(|preset| ColorPair {
            bg: Rgb::new(preset.bg.r, preset.bg.g, preset.bg.b),
            star: Rgb::new(preset.star.r, preset.star.g, preset.star.b),
        })
        .ok_or_else(|| {
            CliError::invalid(format!(
                "unknown preset {id:?}; available presets: {}",
                preset_ids().join(", ")
            ))
        })
}

/// Parses a `--bg`/`--star` pair of `#RRGGBB` colors.
pub fn colors_from_hex(bg: &str, star: &str) -> Result<ColorPair> {
    Ok(ColorPair {
        bg: Rgb::from_hex(bg).map_err(CliError::from)?,
        star: Rgb::from_hex(star).map_err(CliError::from)?,
    })
}

/// Checks a badge (one or two letters or digits) and returns it trimmed.
pub fn validate_badge(text: &str) -> Result<String> {
    doppel_icons::validate_badge(text)
        .map(str::to_owned)
        .map_err(|e| CliError::invalid(format!("invalid badge: {e}")))
}

/// Builds an [`IconSpec`] from a choice and an optional badge.
#[must_use]
pub fn spec_from(choice: &IconChoice, badge: Option<String>) -> IconSpec {
    let mut spec = match choice {
        IconChoice::Colors(colors) => IconSpec::preset(*colors),
        IconChoice::Image(path) => IconSpec::custom(path.clone()),
    };
    spec.badge = badge;
    spec
}

/// Copies a user image into `<home>/icons/` and returns the copy, so that rebuilds keep working when the
/// original is moved or deleted. The file name is `<slug>-<millis>.<png|jpg>`, so a failed edit can still fall
/// back to the previous icon.
pub fn persist_custom(home: &Path, slug: &str, source: &Path) -> Result<PathBuf> {
    let metadata = fs::metadata(source).map_err(|_| {
        CliError::invalid(format!(
            "the icon image {} does not exist",
            source.display()
        ))
    })?;
    if !metadata.is_file() {
        return Err(CliError::invalid(format!(
            "{} is not a file",
            source.display()
        )));
    }
    let extension = match source
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "png",
        Some("jpg" | "jpeg") => "jpg",
        _ => {
            return Err(CliError::invalid(
                "the icon image must be a PNG or JPEG file".to_owned(),
            ));
        }
    };
    let dir = home.join(ICONS_DIR);
    fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let target = dir.join(format!("{slug}-{millis}.{extension}"));
    fs::copy(source, &target).map_err(|e| Error::io(&target, e))?;
    Ok(target)
}

/// Deletes an icon copy made by [`persist_custom`]; anything outside `<home>/icons/` is left alone.
pub fn discard_managed(home: &Path, icon: &IconSpec) {
    if let IconKind::Custom { png_path } = &icon.kind {
        if png_path.parent() == Some(home.join(ICONS_DIR).as_path()) {
            let _ = fs::remove_file(png_path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_palette_mirrors_the_icon_presets() {
        // doppel-icons is the source of truth; doppel-core keeps a copy of the list.
        assert_eq!(doppel_core::palette::ALL.len(), doppel_icons::PRESETS.len());
        for (core, preset) in doppel_core::palette::ALL.iter().zip(doppel_icons::PRESETS) {
            assert_eq!(core.id, preset.id);
            assert_eq!(core.label, preset.name);
            assert_eq!(core.colors.bg.to_hex(), preset.bg.to_hex(), "{}", core.id);
            assert_eq!(
                core.colors.star.to_hex(),
                preset.star.to_hex(),
                "{}",
                core.id
            );
            assert_eq!(preset_colors(core.id).unwrap(), core.colors);
        }
    }

    #[test]
    fn presets_are_found_by_id() {
        let colors = preset_colors("white-orange").unwrap();
        assert_eq!(colors.bg.to_hex(), "#FAF9F5");
        assert_eq!(colors.star.to_hex(), "#D97757");
        let err = preset_colors("nope").unwrap_err().to_string();
        assert!(
            err.contains("white-orange") && err.contains("blue-white"),
            "{err}"
        );
    }

    #[test]
    fn hex_colors_are_validated() {
        let pair = colors_from_hex("#112233", "abcdef").unwrap();
        assert_eq!(pair.bg.to_hex(), "#112233");
        assert_eq!(pair.star.to_hex(), "#ABCDEF");
        assert!(colors_from_hex("#12", "#000000").is_err());
        assert!(colors_from_hex("#000000", "red").is_err());
    }

    #[test]
    fn badges_are_one_or_two_letters_or_digits() {
        assert_eq!(validate_badge(" W ").unwrap(), "W");
        assert_eq!(validate_badge("W2").unwrap(), "W2");
        assert!(validate_badge("").is_err());
        assert!(validate_badge("abc").is_err());
        assert!(validate_badge("🙂").is_err());
    }

    #[test]
    fn specs_combine_the_choice_and_the_badge() {
        let colors = preset_colors("teal-white").unwrap();
        let spec = spec_from(&IconChoice::Colors(colors), Some("T".into()));
        assert_eq!(spec.badge.as_deref(), Some("T"));
        assert!(matches!(spec.kind, IconKind::Preset { .. }));
        let image = spec_from(&IconChoice::Image("/x.png".into()), None);
        assert!(matches!(image.kind, IconKind::Custom { .. }));
        assert_eq!(image.badge, None);
    }

    #[test]
    fn custom_images_are_copied_into_the_home_and_discarded_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let source = dir.path().join("pic.PNG");
        fs::write(&source, b"png").unwrap();
        let copy = persist_custom(&home, "work", &source).unwrap();
        assert_eq!(copy.parent().unwrap(), home.join("icons"));
        assert!(
            copy.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("work-")
        );
        assert!(copy.extension().is_some_and(|e| e == "png"));
        assert_eq!(fs::read(&copy).unwrap(), b"png");

        // A copy made by Doppel is deleted; the user's original never is.
        discard_managed(&home, &IconSpec::custom(&source));
        assert!(source.exists());
        discard_managed(&home, &IconSpec::custom(&copy));
        assert!(!copy.exists());

        assert!(persist_custom(&home, "work", &dir.path().join("missing.png")).is_err());
        let text = dir.path().join("pic.txt");
        fs::write(&text, "x").unwrap();
        assert!(persist_custom(&home, "work", &text).is_err());
    }
}
