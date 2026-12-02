//! The instance icon: `doppel-icons` renders it, this module installs it as the app's `.icns`.

use std::fs;
use std::path::Path;

use doppel_core::{Error, IconKind, Result};
use doppel_icons::IconStyle;

use super::bundle;

/// Converts the stored icon description into the renderer's.
pub fn to_render_spec(spec: &doppel_core::IconSpec) -> doppel_icons::IconSpec {
    let style = match &spec.kind {
        IconKind::Preset { bg, star } => IconStyle::Preset {
            bg: doppel_icons::Rgb::new(bg.r, bg.g, bg.b),
            star: doppel_icons::Rgb::new(star.r, star.g, star.b),
        },
        IconKind::Custom { png_path } => IconStyle::Custom {
            path: png_path.clone(),
        },
    };
    doppel_icons::IconSpec {
        style,
        badge: spec.badge.clone(),
    }
}

/// Renders `spec` from the base app's icon and writes it over the icon file of the copy at `app`.
pub fn install(base: &Path, app: &Path, spec: &doppel_core::IconSpec) -> Result<()> {
    let base_dict = bundle::read_info(base)?;
    let file_name = bundle::icon_file_name(&base_dict);
    let resources = |root: &Path| root.join("Contents").join("Resources").join(&file_name);

    let base_icon = doppel_icons::load_base_icon(&resources(base))
        .map_err(|e| Error::Platform(format!("cannot read the base app icon: {e}")))?;
    let rendered = doppel_icons::render(&to_render_spec(spec), &base_icon)
        .map_err(|e| Error::Platform(format!("cannot render the icon: {e}")))?;
    let bytes = doppel_icons::to_icns(&rendered)
        .map_err(|e| Error::Platform(format!("cannot encode the icon: {e}")))?;

    let target = resources(app);
    // Write next to the target and rename, so a half-written icon never sits in the bundle.
    let partial = target.with_extension("icns.partial");
    fs::write(&partial, bytes).map_err(|e| Error::io(&partial, e))?;
    fs::rename(&partial, &target).map_err(|e| Error::io(&target, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use doppel_core::{IconSpec, palette};

    #[test]
    fn presets_map_colors_and_badge() {
        let spec = IconSpec::preset(palette::WHITE_ORANGE).with_badge("W");
        let rendered = to_render_spec(&spec);
        assert_eq!(rendered.badge.as_deref(), Some("W"));
        match rendered.style {
            IconStyle::Preset { bg, star } => {
                assert_eq!(bg, doppel_icons::Rgb::new(0xFA, 0xF9, 0xF5));
                assert_eq!(star, doppel_icons::Rgb::new(0xD9, 0x77, 0x57));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn custom_images_map_the_path() {
        let spec = IconSpec::custom("/img/icon.png");
        match to_render_spec(&spec).style {
            IconStyle::Custom { path } => assert_eq!(path, Path::new("/img/icon.png")),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(to_render_spec(&spec).badge, None);
    }
}
