//! The data model persisted by the [`Store`](crate::Store): instances, icons and settings.

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::version::Version;

/// Default (and highest allowed) number of instances.
pub const DEFAULT_MAX_INSTANCES: usize = 10;

/// Hard ceiling for [`Settings::max_instances`].
pub const MAX_INSTANCES_CEILING: usize = 10;

// ---------------------------------------------------------------------------------------------
// Colors and icons
// ---------------------------------------------------------------------------------------------

/// An sRGB color. Serialized as a `"#RRGGBB"` string.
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
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Builds a color from a `0xRRGGBB` value.
    #[must_use]
    pub const fn from_u32(rgb: u32) -> Self {
        Self::new((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    }

    /// Parses `#RRGGBB` (the leading `#` is optional, case-insensitive).
    pub fn from_hex(text: &str) -> Result<Self> {
        let digits = text.strip_prefix('#').unwrap_or(text);
        let valid = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
        if !valid {
            return Err(Error::InvalidSetting {
                field: "color",
                reason: format!("{text:?} is not a #RRGGBB color"),
            });
        }
        let value = u32::from_str_radix(digits, 16).expect("validated hex digits");
        Ok(Self::from_u32(value))
    }

    /// Formats the color as `#RRGGBB` (uppercase).
    #[must_use]
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for Rgb {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        Self::from_hex(s)
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_hex(&text).map_err(serde::de::Error::custom)
    }
}

/// Background and star colors of a preset icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColorPair {
    /// Background color of the icon.
    pub bg: Rgb,
    /// Color the Claude star is recolored to.
    pub star: Rgb,
}

/// Built-in icon color presets. The first one matches the existing hand-made "Claude Personal".
///
/// This list mirrors `doppel_icons::PRESETS` (same ids, labels and colors, in the same order); that crate is the
/// source of truth and a test in `doppel-cli` keeps the two in sync.
pub mod palette {
    use super::{ColorPair, Rgb};

    /// A named color pair.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Entry {
        /// Stable identifier (for example `blue-white`).
        pub id: &'static str,
        /// Human-readable name.
        pub label: &'static str,
        /// The colors.
        pub colors: ColorPair,
    }

    /// Off-white background, orange star (the icon of the existing "Claude Personal").
    pub const WHITE_ORANGE: ColorPair = ColorPair {
        bg: Rgb::from_u32(0xFAF9F5),
        star: Rgb::from_u32(0xD97757),
    };
    /// Dark background, orange star.
    pub const DARK_ORANGE: ColorPair = ColorPair {
        bg: Rgb::from_u32(0x1F1E1D),
        star: Rgb::from_u32(0xD97757),
    };
    /// Blue background, white star.
    pub const BLUE_WHITE: ColorPair = ColorPair {
        bg: Rgb::from_u32(0x3B6FD8),
        star: Rgb::from_u32(0xFFFFFF),
    };
    /// Green background, white star.
    pub const GREEN_WHITE: ColorPair = ColorPair {
        bg: Rgb::from_u32(0x2E8B57),
        star: Rgb::from_u32(0xFFFFFF),
    };
    /// Purple background, white star.
    pub const PURPLE_WHITE: ColorPair = ColorPair {
        bg: Rgb::from_u32(0x7B5CD6),
        star: Rgb::from_u32(0xFFFFFF),
    };
    /// Red background, white star.
    pub const RED_WHITE: ColorPair = ColorPair {
        bg: Rgb::from_u32(0xC8433C),
        star: Rgb::from_u32(0xFFFFFF),
    };
    /// Teal background, white star.
    pub const TEAL_WHITE: ColorPair = ColorPair {
        bg: Rgb::from_u32(0x1F8A8A),
        star: Rgb::from_u32(0xFFFFFF),
    };
    /// Amber background, dark star.
    pub const AMBER_DARK: ColorPair = ColorPair {
        bg: Rgb::from_u32(0xF2B134),
        star: Rgb::from_u32(0x1F1E1D),
    };

    /// All presets, in the order the UI shows them.
    pub const ALL: &[Entry] = &[
        Entry {
            id: "white-orange",
            label: "White and orange",
            colors: WHITE_ORANGE,
        },
        Entry {
            id: "dark-orange",
            label: "Dark and orange",
            colors: DARK_ORANGE,
        },
        Entry {
            id: "blue-white",
            label: "Blue",
            colors: BLUE_WHITE,
        },
        Entry {
            id: "green-white",
            label: "Green",
            colors: GREEN_WHITE,
        },
        Entry {
            id: "purple-white",
            label: "Purple",
            colors: PURPLE_WHITE,
        },
        Entry {
            id: "red-white",
            label: "Red",
            colors: RED_WHITE,
        },
        Entry {
            id: "teal-white",
            label: "Teal",
            colors: TEAL_WHITE,
        },
        Entry {
            id: "amber-dark",
            label: "Amber",
            colors: AMBER_DARK,
        },
    ];
}

/// Where the pixels of an instance icon come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IconKind {
    /// The Claude star recolored with the given colors.
    Preset {
        /// Background color.
        bg: Rgb,
        /// Star color.
        star: Rgb,
    },
    /// A user-supplied PNG, cropped to a squircle with a shadow.
    Custom {
        /// Path of the PNG file.
        png_path: PathBuf,
    },
}

/// The icon of an instance: its source plus an optional badge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconSpec {
    /// Where the image comes from.
    #[serde(flatten)]
    pub kind: IconKind,
    /// Letter or emoji drawn in a corner of the icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
}

impl IconSpec {
    /// A preset icon without a badge.
    #[must_use]
    pub fn preset(colors: ColorPair) -> Self {
        Self {
            kind: IconKind::Preset {
                bg: colors.bg,
                star: colors.star,
            },
            badge: None,
        }
    }

    /// A custom PNG icon without a badge.
    #[must_use]
    pub fn custom(png_path: impl Into<PathBuf>) -> Self {
        Self {
            kind: IconKind::Custom {
                png_path: png_path.into(),
            },
            badge: None,
        }
    }

    /// The same icon with a badge.
    #[must_use]
    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }
}

impl Default for IconSpec {
    fn default() -> Self {
        Self::preset(palette::WHITE_ORANGE)
    }
}

// ---------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------

/// Which identity signs the instances.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "identity", rename_all = "snake_case")]
pub enum SigningChoice {
    /// The local self-signed certificate "Doppel Local Signing" created by Doppel (default).
    #[default]
    DoppelLocal,
    /// A specific identity, by name or SHA-1 (for example an Apple Development certificate).
    Identity(String),
    /// Ad-hoc signature. Last resort: privacy permissions do not persist.
    AdHoc,
}

/// Application-wide settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Path of the official Claude app that the user chose explicitly; `None` means autodetect.
    pub base_app_path: Option<PathBuf>,
    /// Where the official app was found by the last successful build (autodetected). The launcher reads it to
    /// look for updates without searching; it is bookkeeping, not a user setting, and never overrides
    /// [`Settings::base_app_path`].
    pub resolved_base_app_path: Option<PathBuf>,
    /// Package family of the official app used by the last successful build, when it is a packaged app (MSIX on
    /// Windows). Its install folder changes with every update, so this is what is remembered instead of
    /// [`Settings::resolved_base_app_path`]. Bookkeeping too, not a user setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_package_family: Option<String>,
    /// Identity used to sign instances.
    pub signing: SigningChoice,
    /// Maximum number of instances, `1..=`[`MAX_INSTANCES_CEILING`].
    pub max_instances: usize,
    /// Initial value of "check for updates on open" for new instances.
    pub default_update_check: bool,
    /// Whether Doppel for Claude looks for a newer release of itself when it opens. Instances are not involved:
    /// this is about the Doppel app only.
    pub check_app_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_app_path: None,
            resolved_base_app_path: None,
            base_package_family: None,
            signing: SigningChoice::default(),
            max_instances: DEFAULT_MAX_INSTANCES,
            default_update_check: true,
            check_app_updates: true,
        }
    }
}

impl Settings {
    /// Checks that every value is inside its allowed range.
    pub fn validate(&self) -> Result<()> {
        if !(1..=MAX_INSTANCES_CEILING).contains(&self.max_instances) {
            return Err(Error::InvalidSetting {
                field: "max_instances",
                reason: format!(
                    "must be between 1 and {MAX_INSTANCES_CEILING}, got {}",
                    self.max_instances
                ),
            });
        }
        if let SigningChoice::Identity(identity) = &self.signing {
            if identity.trim().is_empty() {
                return Err(Error::InvalidSetting {
                    field: "signing",
                    reason: "the identity name must not be empty".to_owned(),
                });
            }
        }
        Ok(())
    }

    /// The maximum number of instances actually enforced (never above the ceiling).
    #[must_use]
    pub fn effective_max_instances(&self) -> usize {
        self.max_instances.clamp(1, MAX_INSTANCES_CEILING)
    }
}

// ---------------------------------------------------------------------------------------------
// Instances
// ---------------------------------------------------------------------------------------------

/// One managed copy of the Claude app.
///
/// `id`, `slug`, `bundle_id`, `data_dir` and `created_at` never change after creation (renaming an
/// instance changes `name` and the `.app` file name only), so that login and privacy permissions
/// survive renames and rebuilds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
    /// Stable unique id (UUID v4).
    pub id: Uuid,
    /// Immutable identifier: lowercase ASCII letters, digits and `-`.
    pub slug: String,
    /// Display name (also the `.app` file name). Editable.
    pub name: String,
    /// Bundle identifier of the instance app.
    pub bundle_id: String,
    /// Where the instance app lives.
    pub app_path: PathBuf,
    /// The `--user-data-dir` of the instance.
    pub data_dir: PathBuf,
    /// Icon of the instance.
    pub icon: IconSpec,
    /// Whether the launcher offers to rebuild when the official app is newer.
    pub update_check: bool,
    /// Official-app version the user chose to skip, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_version: Option<Version>,
    /// Version of the official app this instance was last built from (`None` until the first build).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built_from_version: Option<Version>,
    /// When set, the launcher exports it as `CLAUDE_CONFIG_DIR` to isolate Claude Code / Cowork.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_config_dir: Option<PathBuf>,
    /// Creation time (RFC 3339 in the store).
    pub created_at: DateTime<Utc>,
}

impl Instance {
    /// Whether the official app at `base_version` is newer than what this instance was built from,
    /// and the user has not chosen to skip exactly that version.
    ///
    /// An instance that was never built (`built_from_version` is `None`) is not reported as
    /// outdated: there is nothing to compare with. This ignores the `update_check` toggle; see
    /// [`Instance::should_prompt_update`].
    #[must_use]
    pub fn is_outdated(&self, base_version: &Version) -> bool {
        let Some(built) = &self.built_from_version else {
            return false;
        };
        if base_version <= built {
            return false;
        }
        self.skipped_version.as_ref() != Some(base_version)
    }

    /// Whether the launcher should ask the user to rebuild: `update_check` is on and the instance
    /// is outdated.
    #[must_use]
    pub fn should_prompt_update(&self, base_version: &Version) -> bool {
        self.update_check && self.is_outdated(base_version)
    }
}

/// What the store remembers about an instance that was deleted while its login and data were kept.
///
/// The record holds everything needed to register the instance again with the same slug, bundle id and data
/// directory (the same bundle id keeps the macOS privacy permissions, the same data directory keeps the login).
/// It never points at the deleted app: that went to the Trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptProfile {
    /// Id the instance had.
    pub id: Uuid,
    /// Display name the instance had.
    pub name: String,
    /// Slug the instance had.
    pub slug: String,
    /// Bundle identifier the instance had.
    pub bundle_id: String,
    /// The data directory that was kept.
    pub data_dir: PathBuf,
    /// Icon the instance had.
    pub icon: IconSpec,
    /// `CLAUDE_CONFIG_DIR` the instance had, if isolated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_config_dir: Option<PathBuf>,
    /// Whether the instance checked for updates on open.
    pub update_check: bool,
    /// When the instance was deleted (RFC 3339 in the store).
    pub deleted_at: DateTime<Utc>,
}

impl KeptProfile {
    /// The record of `instance`, deleted at `deleted_at`.
    #[must_use]
    pub fn of(instance: &Instance, deleted_at: DateTime<Utc>) -> Self {
        Self {
            id: instance.id,
            name: instance.name.clone(),
            slug: instance.slug.clone(),
            bundle_id: instance.bundle_id.clone(),
            data_dir: instance.data_dir.clone(),
            icon: instance.icon.clone(),
            claude_config_dir: instance.claude_config_dir.clone(),
            update_check: instance.update_check,
            deleted_at,
        }
    }
}

/// How the data directories of new instances are named: `<root>/<prefix><slug>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataLayout {
    /// Folder that holds them (`~/Library/Application Support` on macOS).
    pub root: PathBuf,
    /// What their names start with.
    pub prefix: String,
}

impl DataLayout {
    /// The prefix used unless a backend needs another one.
    pub const DEFAULT_PREFIX: &'static str = "Claude-";

    /// The default layout in `root`: `<root>/Claude-<slug>`.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            prefix: Self::DEFAULT_PREFIX.to_owned(),
        }
    }

    /// The same layout with another prefix.
    #[must_use]
    pub fn with_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = prefix.into();
        self
    }

    /// The data directory of the instance with this slug.
    #[must_use]
    pub fn data_dir(&self, slug: &str) -> PathBuf {
        self.root.join(format!("{}{slug}", self.prefix))
    }
}

/// Where a new instance lives on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placement {
    /// A brand-new instance: the bundle id and data dir are derived from the generated slug
    /// (`com.anthropic.claudefordesktop.doppel.<slug>` and [`DataLayout::data_dir`]).
    Derived {
        /// Where the app will be created (its file name follows the instance name).
        app_path: PathBuf,
        /// Where the data directory goes.
        data: DataLayout,
    },
    /// An existing hand-made instance adopted as it is: it keeps its own slug, bundle id and data
    /// dir (for example `personal` / `com.anthropic.claudefordesktop.personal` / `Claude-Personal`).
    Adopted {
        /// The slug to keep.
        slug: String,
        /// The bundle id to keep.
        bundle_id: String,
        /// Where the existing app lives.
        app_path: PathBuf,
        /// The existing data dir.
        data_dir: PathBuf,
    },
}

/// Everything needed to register a new instance with [`Store::add`](crate::Store::add).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewInstance {
    /// Display name; validated with [`validate_name`](crate::validate_name).
    pub name: String,
    /// Icon of the instance.
    pub icon: IconSpec,
    /// `None` uses [`Settings::default_update_check`].
    pub update_check: Option<bool>,
    /// Optional `CLAUDE_CONFIG_DIR`.
    pub claude_config_dir: Option<PathBuf>,
    /// Where it lives.
    pub placement: Placement,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn instance() -> Instance {
        Instance {
            id: Uuid::new_v4(),
            slug: "work".into(),
            name: "Work".into(),
            bundle_id: "com.anthropic.claudefordesktop.doppel.work".into(),
            app_path: "/apps/Work.app".into(),
            data_dir: "/data/Claude-work".into(),
            icon: IconSpec::default(),
            update_check: true,
            skipped_version: None,
            built_from_version: Some(v("7.37095.0")),
            claude_config_dir: None,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn rgb_hex_round_trip() {
        let color = Rgb::from_hex("#d97757").unwrap();
        assert_eq!(color, Rgb::new(0xD9, 0x77, 0x57));
        assert_eq!(color.to_hex(), "#D97757");
        assert_eq!(Rgb::from_hex("FAF9F5").unwrap(), palette::WHITE_ORANGE.bg);
        for bad in ["", "#FFF", "#GGGGGG", "#1234567", "#12345é"] {
            assert!(Rgb::from_hex(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn white_orange_matches_the_existing_personal_icon() {
        assert_eq!(palette::WHITE_ORANGE.bg.to_hex(), "#FAF9F5");
        assert_eq!(palette::WHITE_ORANGE.star.to_hex(), "#D97757");
        assert_eq!(palette::ALL[0].id, "white-orange");
        assert_eq!(palette::ALL[0].colors, palette::WHITE_ORANGE);
    }

    #[test]
    fn palette_ids_are_unique_and_kebab_case() {
        for (i, entry) in palette::ALL.iter().enumerate() {
            assert!(crate::is_valid_slug(entry.id), "{}", entry.id);
            assert!(!entry.label.is_empty());
            assert!(
                palette::ALL[i + 1..]
                    .iter()
                    .all(|other| other.id != entry.id)
            );
        }
    }

    #[test]
    fn icon_spec_json_shape() {
        let preset = IconSpec::preset(palette::WHITE_ORANGE).with_badge("W");
        let json = serde_json::to_value(&preset).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"type": "preset", "bg": "#FAF9F5", "star": "#D97757", "badge": "W"})
        );
        assert_eq!(serde_json::from_value::<IconSpec>(json).unwrap(), preset);

        let custom = IconSpec::custom("/img/icon.png");
        let json = serde_json::to_value(&custom).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"type": "custom", "png_path": "/img/icon.png"})
        );
        assert_eq!(serde_json::from_value::<IconSpec>(json).unwrap(), custom);
    }

    #[test]
    fn signing_choice_json_shape() {
        assert_eq!(SigningChoice::default(), SigningChoice::DoppelLocal);
        let cases = [
            (
                SigningChoice::DoppelLocal,
                serde_json::json!({"kind": "doppel_local"}),
            ),
            (
                SigningChoice::Identity("<identity>".into()),
                serde_json::json!({"kind": "identity", "identity": "<identity>"}),
            ),
            (SigningChoice::AdHoc, serde_json::json!({"kind": "ad_hoc"})),
        ];
        for (choice, json) in cases {
            assert_eq!(serde_json::to_value(&choice).unwrap(), json);
            assert_eq!(
                serde_json::from_value::<SigningChoice>(json).unwrap(),
                choice
            );
        }
    }

    #[test]
    fn settings_defaults_and_validation() {
        let settings = Settings::default();
        assert_eq!(settings.max_instances, 10);
        assert!(settings.default_update_check);
        assert_eq!(settings.signing, SigningChoice::DoppelLocal);
        assert!(settings.validate().is_ok());

        for bad in [0, 11, 100] {
            let settings = Settings {
                max_instances: bad,
                ..Settings::default()
            };
            assert!(matches!(
                settings.validate(),
                Err(Error::InvalidSetting {
                    field: "max_instances",
                    ..
                })
            ));
        }
        for ok in [1, 5, 10] {
            let settings = Settings {
                max_instances: ok,
                ..Settings::default()
            };
            assert!(settings.validate().is_ok());
        }
        let blank = Settings {
            signing: SigningChoice::Identity("  ".into()),
            ..Settings::default()
        };
        assert!(blank.validate().is_err());
    }

    #[test]
    fn data_layout_joins_the_prefix_and_the_slug() {
        let root = std::env::temp_dir();
        assert_eq!(
            DataLayout::new(&root).data_dir("work"),
            root.join("Claude-work")
        );
        assert_eq!(
            DataLayout::new(&root).with_prefix("Doppel-").data_dir("3p"),
            root.join("Doppel-3p")
        );
    }

    #[test]
    fn the_package_family_is_only_written_when_known() {
        let json = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!json.contains("base_package_family"), "{json}");
        let settings = Settings {
            base_package_family: Some("Claude_x".into()),
            ..Settings::default()
        };
        let json = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), settings);
    }

    #[test]
    fn settings_missing_fields_use_defaults() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn is_outdated_compares_with_the_built_version() {
        let instance = instance();
        assert!(!instance.is_outdated(&v("7.37095.0")));
        assert!(!instance.is_outdated(&v("7.37094.9")));
        assert!(!instance.is_outdated(&v("7.37095")), "equal after padding");
        assert!(instance.is_outdated(&v("7.37100.0")));
    }

    #[test]
    fn is_outdated_respects_skipped_version() {
        let mut instance = instance();
        instance.skipped_version = Some(v("7.37100.0"));
        assert!(!instance.is_outdated(&v("7.37100.0")), "skipped");
        assert!(!instance.is_outdated(&v("7.37100")), "skipped, padded");
        assert!(
            instance.is_outdated(&v("7.37200.0")),
            "a newer release is offered again"
        );
    }

    #[test]
    fn never_built_instances_are_not_outdated() {
        let mut instance = instance();
        instance.built_from_version = None;
        assert!(!instance.is_outdated(&v("99.0.0")));
    }

    #[test]
    fn should_prompt_update_honors_the_toggle() {
        let mut instance = instance();
        assert!(instance.should_prompt_update(&v("8.0.0")));
        instance.update_check = false;
        assert!(!instance.should_prompt_update(&v("8.0.0")));
        assert!(instance.is_outdated(&v("8.0.0")));
    }

    #[test]
    fn instance_json_round_trip() {
        let mut original = instance();
        original.claude_config_dir = Some("~/.claude-work".into());
        original.skipped_version = Some(v("7.37100.0"));
        let json = serde_json::to_string(&original).unwrap();
        let back: Instance = serde_json::from_str(&json).unwrap();
        assert_eq!(back, original);
        assert!(json.contains("\"created_at\":\""));
    }
}
