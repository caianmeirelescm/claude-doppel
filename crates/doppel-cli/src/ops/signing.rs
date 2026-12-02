//! `doppel signing status|setup|use`: the signing identity of instances.
//!
//! The default identity is "Doppel Local Signing", a self-signed certificate that the user creates once on this
//! Mac. Creating it is always explicit (`signing setup`, or the button in the app): nothing builds it in the
//! background.

use doppel_core::{
    LocalSigningAction, LocalSigningOutcome, LocalSigningSetup, LocalSigningStatus, SigningChoice,
    SigningIdentity,
};
use serde::Serialize;

use crate::backend::DOPPEL_LOCAL_IDENTITY;
use crate::context::Context;
use crate::error::Result;

use super::settings::{self, SettingsView, format_signing};

/// Everything `doppel signing status` reports. The JSON form is stable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SigningView {
    /// The signing choice in the settings: `doppel-local`, `adhoc` or `identity:<name-or-sha1>`.
    pub setting: String,
    /// State of the "Doppel Local Signing" certificate.
    pub local: LocalSigningStatus,
    /// The other valid identities of the keychain, for example Apple Development certificates.
    pub identities: Vec<SigningIdentity>,
    /// Whether a build with the chosen setting can sign right now.
    pub ready: bool,
    /// What to do or know about the chosen setting; `None` when everything is fine.
    pub note: Option<String>,
}

/// Reads the signing state. Read-only.
pub fn status(ctx: &Context) -> Result<SigningView> {
    let settings = ctx.settings()?;
    let local = ctx.platform().local_signing_status()?;
    let identities: Vec<SigningIdentity> = ctx
        .platform()
        .signing_identities()?
        .into_iter()
        .filter(|identity| identity.name != DOPPEL_LOCAL_IDENTITY)
        .collect();
    let (ready, note) = assess(&settings.signing, &local, &identities);
    Ok(SigningView {
        setting: format_signing(&settings.signing),
        local,
        identities,
        ready,
        note,
    })
}

/// Whether `choice` can sign right now, and a note when it cannot or should not.
#[must_use]
pub fn assess(
    choice: &SigningChoice,
    local: &LocalSigningStatus,
    identities: &[SigningIdentity],
) -> (bool, Option<String>) {
    match choice {
        SigningChoice::AdHoc => (
            true,
            Some(
                "ad-hoc signing is a last resort: macOS will not keep the privacy permissions of instances between launches. Run `doppel signing setup` and `doppel signing use doppel-local` instead."
                    .to_owned(),
            ),
        ),
        SigningChoice::Identity(wanted) => {
            let found = identities
                .iter()
                .any(|i| i.name == *wanted || i.sha1.eq_ignore_ascii_case(wanted));
            (
                found,
                (!found).then(|| format!("the identity {wanted:?} was not found in the keychain")),
            )
        }
        SigningChoice::DoppelLocal => match local {
            LocalSigningStatus::Present { .. } => (true, None),
            LocalSigningStatus::Expiring { days_left, expires, .. } if *days_left > 0 => (
                true,
                Some(format!(
                    "the {DOPPEL_LOCAL_IDENTITY} certificate expires on {}; run `doppel signing setup --renew` before then (privacy permissions will have to be granted again)",
                    expires.as_deref().unwrap_or("soon")
                )),
            ),
            LocalSigningStatus::Expiring { .. } => (
                false,
                Some(format!(
                    "the {DOPPEL_LOCAL_IDENTITY} certificate has expired; run `doppel signing setup --renew` (privacy permissions will have to be granted again)"
                )),
            ),
            LocalSigningStatus::Untrusted { .. } => (
                false,
                Some(format!(
                    "{DOPPEL_LOCAL_IDENTITY} exists but macOS does not trust it for code signing; run `doppel signing setup` to fix it"
                )),
            ),
            LocalSigningStatus::Missing => (
                false,
                Some(format!(
                    "{DOPPEL_LOCAL_IDENTITY} has not been set up; run `doppel signing setup`"
                )),
            ),
        },
    }
}

/// Whether `setup` has anything to do, given the current state.
#[must_use]
pub fn setup_needed(local: &LocalSigningStatus, renew: bool) -> bool {
    match local {
        LocalSigningStatus::Missing | LocalSigningStatus::Untrusted { .. } => true,
        LocalSigningStatus::Expiring { days_left, .. } => renew || *days_left <= 0,
        LocalSigningStatus::Present { .. } => false,
    }
}

/// Creates the certificate, or repairs its trust (see [`doppel_core::Platform::setup_local_signing`]).
///
/// In dry-run mode nothing is created: the current state is returned as "already ready".
pub fn setup(ctx: &Context, renew: bool) -> Result<LocalSigningOutcome> {
    if ctx.dry_run {
        return Ok(LocalSigningOutcome {
            action: LocalSigningAction::AlreadyReady,
            status: ctx.platform().local_signing_status()?,
        });
    }
    Ok(ctx
        .platform()
        .setup_local_signing(&LocalSigningSetup { renew })?)
}

/// `signing use <choice>`: the same as `settings set signing <choice>`.
pub fn use_choice(ctx: &Context, value: &str) -> Result<SettingsView> {
    settings::set(ctx, "signing", value)
}

#[cfg(test)]
mod tests {
    use super::super::testing::Env;
    use super::*;

    fn present() -> LocalSigningStatus {
        LocalSigningStatus::Present {
            sha1: "AB".repeat(20),
            expires: Some("2046-12-02".into()),
        }
    }

    #[test]
    fn a_fresh_machine_asks_for_the_setup() {
        let env = Env::new();
        let view = status(&env.ctx).unwrap();
        assert_eq!(view.setting, "doppel-local");
        assert_eq!(view.local, LocalSigningStatus::Missing);
        assert!(!view.ready);
        assert!(view.note.unwrap().contains("doppel signing setup"));
    }

    #[test]
    fn setup_creates_the_identity_once_and_status_follows() {
        let env = Env::new();
        let outcome = setup(&env.ctx, false).unwrap();
        assert_eq!(outcome.action, LocalSigningAction::Created);
        assert!(outcome.status.is_usable());
        let view = status(&env.ctx).unwrap();
        assert!(view.ready);
        assert_eq!(view.note, None);
        // Running it again does nothing and never creates a second certificate.
        let again = setup(&env.ctx, false).unwrap();
        assert_eq!(again.action, LocalSigningAction::AlreadyReady);
        assert_eq!(again.status, outcome.status);
        assert_eq!(
            env.events()
                .iter()
                .filter(|e| *e == "create signing")
                .count(),
            1
        );
    }

    #[test]
    fn use_changes_the_setting_and_adhoc_warns() {
        let env = Env::new();
        let view = use_choice(&env.ctx, "adhoc").unwrap();
        assert_eq!(view.signing, "adhoc");
        let view = status(&env.ctx).unwrap();
        assert_eq!(view.setting, "adhoc");
        assert!(view.ready);
        assert!(view.note.unwrap().contains("last resort"));
        assert!(use_choice(&env.ctx, "bogus").is_err());
        assert_eq!(status(&env.ctx).unwrap().setting, "adhoc");
        use_choice(&env.ctx, "doppel-local").unwrap();
    }

    #[test]
    fn assessment_covers_every_state() {
        let local = |s| assess(&SigningChoice::DoppelLocal, &s, &[]);
        assert_eq!(local(present()), (true, None));
        let (ready, note) = local(LocalSigningStatus::Untrusted { sha1: "A".into() });
        assert!(!ready && note.unwrap().contains("doppel signing setup"));
        let (ready, note) = local(LocalSigningStatus::Expiring {
            sha1: "A".into(),
            expires: Some("2027-01-15".into()),
            days_left: 30,
        });
        assert!(ready && note.unwrap().contains("2027-01-15"));
        let (ready, note) = local(LocalSigningStatus::Expiring {
            sha1: "A".into(),
            expires: None,
            days_left: -3,
        });
        assert!(!ready && note.unwrap().contains("expired"));
        let identities = [SigningIdentity {
            name: "Apple Development: <name>".into(),
            sha1: "CD".repeat(20),
        }];
        let by_name = SigningChoice::Identity("Apple Development: <name>".into());
        assert!(assess(&by_name, &LocalSigningStatus::Missing, &identities).0);
        let by_hash = SigningChoice::Identity("cd".repeat(20));
        assert!(assess(&by_hash, &LocalSigningStatus::Missing, &identities).0);
        let missing = SigningChoice::Identity("nope".into());
        assert!(!assess(&missing, &LocalSigningStatus::Missing, &identities).0);
    }

    #[test]
    fn setup_is_only_needed_when_something_is_wrong() {
        assert!(setup_needed(&LocalSigningStatus::Missing, false));
        assert!(setup_needed(
            &LocalSigningStatus::Untrusted { sha1: "A".into() },
            false
        ));
        assert!(!setup_needed(&present(), false));
        let soon = LocalSigningStatus::Expiring {
            sha1: "A".into(),
            expires: None,
            days_left: 20,
        };
        assert!(
            !setup_needed(&soon, false),
            "never replaced without --renew"
        );
        assert!(setup_needed(&soon, true));
    }

    #[test]
    fn the_json_form_is_stable() {
        let env = Env::new();
        let json = serde_json::to_value(status(&env.ctx).unwrap()).unwrap();
        assert_eq!(json["setting"], "doppel-local");
        assert_eq!(json["local"], serde_json::json!({"state": "missing"}));
        assert_eq!(json["identities"], serde_json::json!([]));
        assert_eq!(json["ready"], false);
    }
}
