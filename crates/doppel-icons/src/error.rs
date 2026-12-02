//! Error type shared by all icon operations.

use std::io;

/// Everything that can go wrong while loading, rendering or exporting an icon.
#[derive(Debug, thiserror::Error)]
pub enum IconError {
    /// A file could not be read.
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    /// An image could not be decoded or encoded.
    #[error("image error: {0}")]
    Image(#[from] image::ImageError),
    /// An `.icns` file was malformed or could not be written.
    #[error("icns error: {0}")]
    Icns(String),
    /// The `.icns` file contains no usable raster representation.
    #[error("the .icns file has no readable image")]
    EmptyIcns,
    /// A color string was not of the form `#RRGGBB`.
    #[error("invalid color {0:?}: expected #RRGGBB")]
    InvalidColor(String),
    /// A badge text was empty, too long, or contains a character the embedded font cannot draw.
    #[error("invalid badge: {0}")]
    InvalidBadge(String),
    /// An icon operation needs a square image.
    #[error("expected a square image, got {width}x{height}")]
    NotSquare {
        /// Width of the offending image, in pixels.
        width: u32,
        /// Height of the offending image, in pixels.
        height: u32,
    },
    /// An image dimension was zero.
    #[error("the image has no pixels")]
    EmptyImage,
}
