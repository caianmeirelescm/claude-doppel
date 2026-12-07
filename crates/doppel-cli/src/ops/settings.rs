//! `doppel settings get|set`: the application-wide settings of the store.

use std::path::PathBuf;

use doppel_core::{BaseApp, Settings, SigningChoice};
use serde::Serialize;

use crate::context::Context;
use crate::error::{CliError, Result};

use super::expand_path;

/// The keys `settings set` understands.
pub const KEYS: [&str; 5] = [
    "base-app-path",
    "signing",
    "max-instances",
    "default-update-check",
    "check-app-updates",
];

/// The settings as the command line shows them. The JSON form of this struct is the stable output of
/// `doppel settings get --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SettingsView {
    /// Path of the official Claude app; `null` means autodetect.
    pub base_app_path: Option<PathBuf>,
    /// `doppel-local`, `adhoc` or `identity:<name-or-sha1>`.
    pub signing: String,
    /// Maximum number of instances.
    pub max_instances: usize,
    /// Initial value of "check for updates on open" for new instances.
    pub default_update_check: bool,
    /// Whether the Doppel app looks for a newer release of itself when it opens.
    pub check_app_updates: bool,
}

/// How a signing choice is written on the command line.
#[must_use]
pub fn format_signing(choice: &SigningChoice) -> String {
    match choice {
        SigningChoice::DoppelLocal => "doppel-local".to_owned(),
        SigningChoice::AdHoc => "adhoc".to_owned(),
        SigningChoice::Identity(identity) => format!("identity:{identity}"),
    }
}

/// Parses `doppel-local`, `adhoc` or `identity:<name-or-sha1>`.
pub fn parse_signing(value: &str) -> Result<SigningChoice> {
    match value.trim() {
        "doppel-local" => Ok(SigningChoice::DoppelLocal),
        "adhoc" => Ok(SigningChoice::AdHoc),
        other => match other.strip_prefix("identity:") {
            Some(identity) if !identity.trim().is_empty() => {
                Ok(SigningChoice::Identity(identity.trim().to_owned()))
            }
            _ => Err(CliError::invalid(format!(
                "invalid signing choice {value:?}: use doppel-local, adhoc or identity:<name-or-sha1>"
            ))),
        },
    }
}

fn parse_bool(value: &str) -> Result<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" | "1" => Ok(true),
        "false" | "off" | "no" | "0" => Ok(false),
        _ => Err(CliError::invalid(format!(
            "invalid value {value:?}: use on or off"
        ))),
    }
}

/// The view of a [`Settings`] value.
#[must_use]
pub fn view(settings: &Settings) -> SettingsView {
    SettingsView {
        base_app_path: settings.base_app_path.clone(),
        signing: format_signing(&settings.signing),
        max_instances: settings.max_instances,
        default_update_check: settings.default_update_check,
        check_app_updates: settings.check_app_updates,
    }
}

/// Reads the settings.
pub fn get(ctx: &Context) -> Result<SettingsView> {
    Ok(view(&ctx.settings()?))
}

/// Saves `base` as the official app to use. A packaged app moves with every update, so its family is what is kept,
/// never its path.
pub fn use_base(ctx: &Context, base: &BaseApp) -> Result<Settings> {
    Ok(ctx.store.update_settings(|s| {
        s.base_app_path = match base.package_family {
            Some(_) => None,
            None => Some(base.path.clone()),
        };
        s.base_package_family = base.package_family.clone();
    })?)
}

/// Changes one setting and returns the settings afterwards.
///
/// * `base-app-path`: a path, or `auto` to autodetect;
/// * `signing`: `doppel-local`, `adhoc` or `identity:<name-or-sha1>`;
/// * `max-instances`: `1` to `10`;
/// * `default-update-check`: `on` or `off`;
/// * `check-app-updates`: `on` or `off`.
pub fn set(ctx: &Context, key: &str, value: &str) -> Result<SettingsView> {
    let updated = match key {
        "base-app-path" => match value.trim() {
            "" | "auto" | "none" => ctx.store.update_settings(|s| {
                s.base_app_path = None;
                s.base_package_family = None;
            })?,
            text => {
                let path = expand_path(std::path::Path::new(text))?;
                if ctx.platform().strategy().needs_rebuild_on_update() {
                    ctx.store
                        .update_settings(|s| s.base_app_path = Some(path))?
                } else {
                    use_base(ctx, &ctx.platform().validate_base(&path)?)?
                }
            }
        },
        "signing" => {
            let choice = parse_signing(value)?;
            ctx.store.update_settings(|s| s.signing = choice)?
        }
        "max-instances" => {
            let max: usize = value.trim().parse().map_err(|_| {
                CliError::invalid(format!("invalid value {value:?}: expected a number"))
            })?;
            ctx.store.update_settings(|s| s.max_instances = max)?
        }
        "default-update-check" => {
            let on = parse_bool(value)?;
            ctx.store.update_settings(|s| s.default_update_check = on)?
        }
        "check-app-updates" => {
            let on = parse_bool(value)?;
            ctx.store.update_settings(|s| s.check_app_updates = on)?
        }
        other => {
            return Err(CliError::invalid(format!(
                "unknown setting {other:?}; available settings: {}",
                KEYS.join(", ")
            )));
        }
    };
    Ok(view(&updated))
}

#[cfg(test)]
mod tests {
    use super::super::testing::Env;
    use super::*;

    #[test]
    fn signing_choices_round_trip_through_text() {
        for text in [
            "doppel-local",
            "adhoc",
            "identity:ABCDEF0123",
            "identity:My Cert (X)",
        ] {
            assert_eq!(format_signing(&parse_signing(text).unwrap()), text);
        }
        assert!(parse_signing("identity:").is_err());
        assert!(parse_signing("other").is_err());
    }

    #[test]
    fn a_packaged_app_is_remembered_by_its_family_and_found_after_an_update() {
        let env = Env::new();
        env.log.lock().unwrap().package_family = Some("Claude_x".to_owned());
        let version_a = env.dir.path().join("Claude_1.0.0.0");
        std::fs::create_dir_all(&version_a).unwrap();
        set(&env.ctx, "base-app-path", version_a.to_str().unwrap()).unwrap();
        let settings = env.ctx.settings().unwrap();
        assert_eq!(settings.base_app_path, None);
        assert_eq!(settings.base_package_family.as_deref(), Some("Claude_x"));
        std::fs::remove_dir_all(&version_a).unwrap();
        assert!(env.ctx.require_base().is_ok());

        // A path pinned before this rule does not hide the installed app either.
        env.ctx
            .store
            .update_settings(|s| s.base_app_path = Some(version_a.clone()))
            .unwrap();
        assert!(env.ctx.require_base().is_ok());
        set(&env.ctx, "base-app-path", "auto").unwrap();
        assert_eq!(env.ctx.settings().unwrap().base_package_family, None);
    }

    #[test]
    fn every_setting_round_trips_through_the_store() {
        let env = Env::new();
        let defaults = get(&env.ctx).unwrap();
        assert_eq!(defaults.signing, "doppel-local");
        assert_eq!(defaults.max_instances, 10);
        assert!(defaults.default_update_check);
        assert!(defaults.check_app_updates);
        assert_eq!(defaults.base_app_path, None);

        let claude = env.dir.path().join("Claude.app");
        set(&env.ctx, "base-app-path", claude.to_str().unwrap()).unwrap();
        set(&env.ctx, "signing", "identity:ABCDEF").unwrap();
        set(&env.ctx, "max-instances", "3").unwrap();
        set(&env.ctx, "default-update-check", "off").unwrap();
        set(&env.ctx, "check-app-updates", "off").unwrap();
        let view = get(&env.ctx).unwrap();
        assert_eq!(view.base_app_path.as_deref(), Some(claude.as_path()));
        assert_eq!(view.signing, "identity:ABCDEF");
        assert_eq!(view.max_instances, 3);
        assert!(!view.default_update_check);
        assert!(!view.check_app_updates);
        // The store really holds it (a fresh read sees the same).
        let stored = env.ctx.store.settings().unwrap();
        assert_eq!(stored.signing, SigningChoice::Identity("ABCDEF".into()));
        assert_eq!(stored.max_instances, 3);

        set(&env.ctx, "base-app-path", "auto").unwrap();
        assert_eq!(get(&env.ctx).unwrap().base_app_path, None);
        set(&env.ctx, "default-update-check", "on").unwrap();
        assert!(get(&env.ctx).unwrap().default_update_check);
    }

    #[test]
    fn bad_keys_and_values_are_rejected_without_changes() {
        let env = Env::new();
        for (key, value) in [
            ("nope", "1"),
            ("max-instances", "0"),
            ("max-instances", "11"),
            ("max-instances", "many"),
            ("signing", "bogus"),
            ("default-update-check", "maybe"),
            ("check-app-updates", "sometimes"),
        ] {
            assert!(set(&env.ctx, key, value).is_err(), "{key}={value}");
        }
        assert_eq!(get(&env.ctx).unwrap(), view(&Settings::default()));
    }

    #[test]
    fn a_store_written_before_the_resolved_base_path_still_loads() {
        let env = Env::new();
        let old = r#"{
            "schema_version": 1,
            "settings": {
                "base_app_path": null,
                "signing": {"kind": "doppel_local"},
                "max_instances": 4,
                "default_update_check": true
            },
            "instances": []
        }"#;
        std::fs::create_dir_all(env.ctx.store.path().parent().unwrap()).unwrap();
        std::fs::write(env.ctx.store.path(), old).unwrap();
        let settings = env.ctx.store.settings().unwrap();
        assert_eq!(settings.resolved_base_app_path, None);
        assert_eq!(settings.max_instances, 4);
        // Saving writes the new key and reads back.
        env.ctx
            .store
            .update_settings(|s| s.resolved_base_app_path = Some("/x/Claude.app".into()))
            .unwrap();
        let text = std::fs::read_to_string(env.ctx.store.path()).unwrap();
        assert!(text.contains("resolved_base_app_path"), "{text}");
        assert_eq!(
            env.ctx
                .store
                .settings()
                .unwrap()
                .resolved_base_app_path
                .as_deref(),
            Some(std::path::Path::new("/x/Claude.app"))
        );
    }

    #[test]
    fn the_json_form_is_stable() {
        let json = serde_json::to_value(view(&Settings::default())).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "base_app_path": null,
                "signing": "doppel-local",
                "max_instances": 10,
                "default_update_check": true,
                "check_app_updates": true
            })
        );
    }
}
