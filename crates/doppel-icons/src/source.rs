//! Loading the base app icon that presets recolor.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use icns::{IconFamily, PixelFormat};
use image::RgbaImage;

use crate::error::IconError;

/// Loads the largest raster representation of an `.icns` file (ideally 1024 px).
///
/// Representations that fail to decode are skipped in favor of the next largest one.
pub fn load_icns(path: &Path) -> Result<RgbaImage, IconError> {
    let family = IconFamily::read(BufReader::new(File::open(path)?))
        .map_err(|error| IconError::Icns(error.to_string()))?;
    let mut types = family.available_icons();
    types.sort_by_key(|icon_type| std::cmp::Reverse(icon_type.pixel_width()));
    for icon_type in types {
        let Ok(decoded) = family.get_icon_with_type(icon_type) else {
            continue;
        };
        let rgba = decoded.convert_to(PixelFormat::RGBA);
        if let Some(image) =
            RgbaImage::from_raw(rgba.width(), rgba.height(), rgba.into_data().into_vec())
        {
            return Ok(image);
        }
    }
    Err(IconError::EmptyIcns)
}

/// Loads a base icon from `path`: an `.icns` file (by extension) or any PNG/JPEG image.
pub fn load_base_icon(path: &Path) -> Result<RgbaImage, IconError> {
    let is_icns = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("icns"));
    if is_icns {
        load_icns(path)
    } else {
        Ok(image::open(path)?.to_rgba8())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{export, fixture};

    #[test]
    fn icns_round_trip_returns_the_largest_representation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("base.icns");
        let base = fixture::synthetic_base();
        std::fs::write(&path, export::to_icns(&base).unwrap()).unwrap();

        let loaded = load_base_icon(&path).unwrap();
        assert_eq!(loaded.dimensions(), (1024, 1024));
        assert_eq!(loaded.get_pixel(512, 512), base.get_pixel(512, 512));
    }

    #[test]
    fn png_is_loaded_as_rgba() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("base.png");
        fixture::gradient(32, 16).save(&path).unwrap();
        assert_eq!(load_base_icon(&path).unwrap().dimensions(), (32, 16));
    }

    #[test]
    fn garbage_icns_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.icns");
        std::fs::write(&path, b"not an icns file").unwrap();
        assert!(load_icns(&path).is_err());
    }
}
