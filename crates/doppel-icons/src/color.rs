//! A minimal sRGB color type.

use std::fmt;
use std::str::FromStr;

use crate::error::IconError;

/// An opaque 8-bit sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
}

impl Rgb {
    /// Builds a color from its channels.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Builds a color from a `0xRRGGBB` value.
    pub const fn from_hex(hex: u32) -> Self {
        Self::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }

    /// Parses `#RRGGBB` (the leading `#` is optional, digits are case-insensitive).
    ///
    /// ```
    /// use doppel_icons::Rgb;
    /// assert_eq!(Rgb::parse("#D97757").unwrap(), Rgb::new(0xD9, 0x77, 0x57));
    /// assert!(Rgb::parse("orange").is_err());
    /// ```
    pub fn parse(text: &str) -> Result<Self, IconError> {
        let invalid = || IconError::InvalidColor(text.to_owned());
        let digits = text.strip_prefix('#').unwrap_or(text);
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        let value = u32::from_str_radix(digits, 16).map_err(|_| invalid())?;
        Ok(Self::from_hex(value))
    }

    /// Formats the color as `#RRGGBB` (uppercase).
    pub fn to_hex(self) -> String {
        self.to_string()
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl FromStr for Rgb {
    type Err = IconError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_with_and_without_hash() {
        assert_eq!(Rgb::parse("#D97757").unwrap(), Rgb::new(217, 119, 87));
        assert_eq!(Rgb::parse("d97757").unwrap(), Rgb::new(217, 119, 87));
        assert_eq!("#000000".parse::<Rgb>().unwrap(), Rgb::new(0, 0, 0));
        assert_eq!(Rgb::parse("#ffffff").unwrap(), Rgb::new(255, 255, 255));
    }

    #[test]
    fn rejects_malformed_input() {
        for bad in [
            "", "#", "#FFF", "#FFFFFFF", "#GGGGGG", "##FFFFF", "#+12345", "#ÅÅÅ",
        ] {
            assert!(Rgb::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn formats_round_trip() {
        let color = Rgb::new(0x1F, 0x1E, 0x1D);
        assert_eq!(color.to_hex(), "#1F1E1D");
        assert_eq!(Rgb::parse(&color.to_hex()).unwrap(), color);
    }
}
