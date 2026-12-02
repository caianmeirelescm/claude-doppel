//! Icon rendering for Doppel instances: presets, custom images, squircle masks and `.icns` generation.

/// Sizes (in pixels) of the square icon variants Doppel renders, from smallest to largest.
pub const ICON_SIZES: [u32; 6] = [16, 32, 64, 128, 256, 1024];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_sorted_ascending() {
        assert!(ICON_SIZES.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
