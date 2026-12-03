//! The `.ico` file of an instance.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use doppel_core::{Error, IconKind, Instance, Result};
use doppel_icons::{IconStyle, Rgb, RgbaImage};

fn failed(e: impl std::fmt::Display) -> Error {
    Error::Platform(format!("cannot make the icon: {e}"))
}

/// Renders the icon of `instance` into `dir`. Its content is part of the file name: Explorer caches icons by path.
pub(super) fn write(instance: &Instance, base_icon: &Path, dir: &Path) -> Result<PathBuf> {
    let (style, base) = match &instance.icon.kind {
        IconKind::Preset { bg, star } => (
            IconStyle::Preset {
                bg: Rgb::new(bg.r, bg.g, bg.b),
                star: Rgb::new(star.r, star.g, star.b),
            },
            doppel_icons::load_base_icon(base_icon).map_err(failed)?,
        ),
        IconKind::Custom { png_path } => (
            IconStyle::Custom {
                path: png_path.clone(),
            },
            RgbaImage::new(1, 1),
        ),
    };
    let spec = doppel_icons::IconSpec {
        style,
        badge: instance.icon.badge.clone(),
    };
    let image = doppel_icons::render(&spec, &base).map_err(failed)?;
    let bytes = doppel_icons::to_ico(&image).map_err(failed)?;
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    let name = format!("{}-{:016x}.ico", instance.id.simple(), hasher.finish());
    let path = dir.join(name);
    fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
    fs::write(&path, bytes).map_err(|e| Error::io(&path, e))?;
    Ok(path)
}

/// Removes the icons of `instance` in `dir`, except `keep`. Best effort: a leftover icon harms nobody.
pub(super) fn clean(instance: &Instance, dir: &Path, keep: Option<&Path>) {
    let prefix = format!("{}-", instance.id.simple());
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&prefix) && name.ends_with(".ico") && Some(&*entry.path()) != keep {
            let _ = fs::remove_file(entry.path());
        }
    }
}
