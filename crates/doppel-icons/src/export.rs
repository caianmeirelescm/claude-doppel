//! Encoding a rendered icon as `.icns`, `.ico` and PNG.

use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use icns::{IconFamily, IconType, Image, PixelFormat};
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder, RgbaImage};

use crate::error::IconError;
use crate::resize::resize_rgba;

/// Pixel sizes of the representations written into an `.icns` file.
pub const ICON_SIZES: [u32; 7] = [16, 32, 64, 128, 256, 512, 1024];

/// Pixel sizes of the frames written into an `.ico` file (Windows allows at most 256).
pub const ICO_SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];

/// Every `.icns` element Doppel writes: its type and the pixel size of its image.
const ICNS_ELEMENTS: [(IconType, u32); 11] = [
    (IconType::RGBA32_16x16, 16),
    (IconType::RGBA32_16x16_2x, 32),
    (IconType::RGBA32_32x32, 32),
    (IconType::RGBA32_32x32_2x, 64),
    (IconType::RGBA32_64x64, 64),
    (IconType::RGBA32_128x128, 128),
    (IconType::RGBA32_128x128_2x, 256),
    (IconType::RGBA32_256x256, 256),
    (IconType::RGBA32_256x256_2x, 512),
    (IconType::RGBA32_512x512, 512),
    (IconType::RGBA32_512x512_2x, 1024),
];

fn ensure_square(image: &RgbaImage) -> Result<(), IconError> {
    if image.width() == 0 || image.height() == 0 {
        return Err(IconError::EmptyImage);
    }
    if image.width() != image.height() {
        return Err(IconError::NotSquare {
            width: image.width(),
            height: image.height(),
        });
    }
    Ok(())
}

/// Encodes `image` (square, ideally 1024 px) as a macOS `.icns` file holding every standard size:
/// 16, 32, 64, 128, 256, 512 and 1024 px, including the `@2x` retina variants.
pub fn to_icns(image: &RgbaImage) -> Result<Vec<u8>, IconError> {
    ensure_square(image)?;
    let mut family = IconFamily::new();
    for size in ICON_SIZES {
        let scaled = resize_rgba(image, size);
        let icon = Image::from_data(PixelFormat::RGBA, size, size, scaled.into_raw())
            .map_err(|error| IconError::Icns(error.to_string()))?;
        for (icon_type, _) in ICNS_ELEMENTS.iter().filter(|(_, pixels)| *pixels == size) {
            family
                .add_icon_with_type(&icon, *icon_type)
                .map_err(|error| IconError::Icns(error.to_string()))?;
        }
    }
    let mut bytes = Vec::new();
    family
        .write(&mut bytes)
        .map_err(|error| IconError::Icns(error.to_string()))?;
    Ok(bytes)
}

/// Encodes `image` (square) as a Windows `.ico` with PNG frames of 16 to 256 px.
pub fn to_ico(image: &RgbaImage) -> Result<Vec<u8>, IconError> {
    ensure_square(image)?;
    let frames = ICO_SIZES
        .iter()
        .map(|&size| {
            let scaled = resize_rgba(image, size);
            IcoFrame::as_png(scaled.as_raw(), size, size, ExtendedColorType::Rgba8)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut bytes = Vec::new();
    IcoEncoder::new(Cursor::new(&mut bytes)).encode_images(&frames)?;
    Ok(bytes)
}

/// Encodes `image` as a PNG, scaled to `size` x `size` pixels (the image is square).
pub fn to_png(image: &RgbaImage, size: u32) -> Result<Vec<u8>, IconError> {
    ensure_square(image)?;
    let scaled = resize_rgba(image, size);
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes).write_image(
        scaled.as_raw(),
        size,
        size,
        ExtendedColorType::Rgba8,
    )?;
    Ok(bytes)
}

/// Encodes `image` as a PNG of `size` x `size` pixels and returns it base64-encoded (standard
/// alphabet, no `data:` prefix), ready for a GUI preview.
pub fn to_png_base64(image: &RgbaImage, size: u32) -> Result<String, IconError> {
    Ok(STANDARD.encode(to_png(image, size)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    #[test]
    fn icns_contains_every_standard_size() {
        let bytes = to_icns(&fixture::synthetic_base()).unwrap();
        let family = IconFamily::read(Cursor::new(&bytes)).unwrap();
        let mut found = family.available_icons();
        found.sort_by_key(|t| (t.pixel_width(), t.pixel_density()));
        assert_eq!(found.len(), ICNS_ELEMENTS.len());
        for (icon_type, pixels) in ICNS_ELEMENTS {
            assert!(
                family.has_icon_with_type(icon_type),
                "{icon_type:?} missing"
            );
            let decoded = family.get_icon_with_type(icon_type).unwrap();
            assert_eq!(
                (decoded.width(), decoded.height()),
                (pixels, pixels),
                "{icon_type:?}"
            );
        }
        for size in ICON_SIZES {
            assert!(
                found.iter().any(|t| t.pixel_width() == size),
                "no representation with {size} px"
            );
        }
    }

    #[test]
    fn icns_preserves_the_largest_image() {
        let base = fixture::synthetic_base();
        let family = IconFamily::read(Cursor::new(to_icns(&base).unwrap())).unwrap();
        let top = family
            .get_icon_with_type(IconType::RGBA32_512x512_2x)
            .unwrap();
        assert_eq!(top.data(), base.as_raw().as_slice());
    }

    #[test]
    fn ico_parses_back_with_all_frames() {
        let bytes = to_ico(&fixture::synthetic_base()).unwrap();
        assert_eq!(&bytes[..4], &[0, 0, 1, 0], "ICO header");
        assert_eq!(
            u16::from_le_bytes([bytes[4], bytes[5]]) as usize,
            ICO_SIZES.len()
        );
        // Directory entries are 16 bytes each, starting at offset 6; a width of 0 means 256.
        let widths: Vec<u32> = (0..ICO_SIZES.len())
            .map(|i| match bytes[6 + i * 16] {
                0 => 256,
                w => u32::from(w),
            })
            .collect();
        assert_eq!(widths, ICO_SIZES);
        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Ico).unwrap();
        assert_eq!(decoded.width(), decoded.height());
    }

    #[test]
    fn base64_png_decodes_to_the_requested_size() {
        let encoded = to_png_base64(&fixture::synthetic_base(), 256).unwrap();
        let bytes = STANDARD.decode(encoded).unwrap();
        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (256, 256));
    }

    #[test]
    fn non_square_input_is_rejected() {
        let wide = RgbaImage::new(20, 10);
        assert!(to_icns(&wide).is_err());
        assert!(to_ico(&wide).is_err());
        assert!(to_png_base64(&wide, 16).is_err());
    }
}
