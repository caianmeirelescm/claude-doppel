//! `doppel doctor`: checks of every instance and of the environment, without changing anything.
//!
//! Per instance: the app exists, its main executable is the Doppel launcher (and answers
//! `--doppel-launcher-version`), the signature verifies, `Claude-bin` satisfies the designated requirement of
//! the bundle (which keeps the privacy permissions), and the instance is up to date. Globally: the official
//! app, the signing identity the settings ask for, and which app the Chrome "Claude in Chrome" native
//! messaging host points to (read-only scan of the browsers' `NativeMessagingHosts` folders).
//!
//! The launcher is only ever *run* after its file passed a size and content check, and never any other
//! executable: starting the official Claude binary would open the user's work data.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use doppel_core::paths::same_app;
use doppel_core::{Instance, InstanceHealth, LocalSigningStatus, Platform, SigningChoice, Version};
use serde::Serialize;

use crate::backend::{self, DOPPEL_LOCAL_IDENTITY, RequirementCheck};
use crate::context::Context;
use crate::error::{CliError, Result};
use crate::inspect::{self, MAIN_BINARY, OFFICIAL_BUNDLE_ID, REAL_BINARY};

/// The launcher is a small program; anything bigger is not it (and is never executed).
const MAX_LAUNCHER_BYTES: u64 = 16 * 1024 * 1024;
/// A string that only the launcher contains.
const LAUNCHER_MARKER: &[u8] = b"--doppel-launcher-version";
/// How long the launcher gets to print its version.
const LAUNCHER_TIMEOUT: Duration = Duration::from_secs(5);

/// The outcome of one check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    /// All good.
    Pass,
    /// Worth knowing, but not a failure (an outdated instance, an ad-hoc signature).
    Warn,
    /// Something is broken.
    Fail,
}

/// One line of the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// `global`, or the name of the instance.
    pub scope: String,
    /// What was checked.
    pub name: String,
    /// The outcome.
    pub status: CheckStatus,
    /// Details or advice.
    pub detail: String,
}

/// Which app a native messaging host points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HostKind {
    /// One of the Doppel instances.
    Instance,
    /// The official Claude app.
    Official,
    /// Another Claude app (a copy Doppel does not manage) or one that no longer exists.
    Other,
}

/// A Chrome-family native messaging host manifest that points into a Claude app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NativeHost {
    /// The browser whose folder holds the manifest.
    pub browser: String,
    /// The manifest file.
    pub manifest: PathBuf,
    /// The `name` field of the manifest.
    pub host_name: Option<String>,
    /// The `path` field: the executable the browser starts.
    pub binary_path: PathBuf,
    /// The app bundle that executable is inside.
    pub app_path: PathBuf,
    /// Whether the app is the official one, an instance, or something else.
    pub kind: HostKind,
    /// The name of the instance when `kind` is `instance`.
    pub instance: Option<String>,
    /// Whether the app still exists.
    pub app_exists: bool,
}

/// The result of [`doctor`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DoctorReport {
    /// Every check, global ones first.
    pub checks: Vec<Check>,
    /// The native messaging hosts found.
    pub native_hosts: Vec<NativeHost>,
}

impl DoctorReport {
    /// Number of failed checks.
    #[must_use]
    pub fn failed(&self) -> usize {
        self.count(CheckStatus::Fail)
    }

    /// Number of warnings.
    #[must_use]
    pub fn warnings(&self) -> usize {
        self.count(CheckStatus::Warn)
    }

    /// Whether no check failed.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.failed() == 0
    }

    fn count(&self, status: CheckStatus) -> usize {
        self.checks.iter().filter(|c| c.status == status).count()
    }

    /// `Ok(())` when nothing failed, otherwise [`CliError::DoctorFailed`].
    pub fn into_result(self) -> Result<Self> {
        if self.ok() {
            Ok(self)
        } else {
            Err(CliError::DoctorFailed {
                failed: self.failed(),
            })
        }
    }
}

fn check(scope: &str, name: &str, status: CheckStatus, detail: impl Into<String>) -> Check {
    Check {
        scope: scope.to_owned(),
        name: name.to_owned(),
        status,
        detail: detail.into(),
    }
}

fn from_result(scope: &str, name: &str, result: std::result::Result<String, String>) -> Check {
    match result {
        Ok(detail) => check(scope, name, CheckStatus::Pass, detail),
        Err(detail) => check(scope, name, CheckStatus::Fail, detail),
    }
}

// ---------------------------------------------------------------------------------------------
// Launcher
// ---------------------------------------------------------------------------------------------

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Checks that `Contents/MacOS/Claude` of `app` is the Doppel launcher and that it works, and that `Claude-bin`
/// is there. Returns the launcher's version line.
pub fn check_launcher(app: &Path) -> std::result::Result<String, String> {
    let main = inspect::macos_binary(app, MAIN_BINARY);
    let meta =
        fs::metadata(&main).map_err(|_| format!("Contents/MacOS/{MAIN_BINARY} is missing"))?;
    if !meta.is_file() {
        return Err(format!("Contents/MacOS/{MAIN_BINARY} is not a file"));
    }
    if !inspect::is_mach_o(&main) {
        let script = fs::read(&main).is_ok_and(|bytes| bytes.starts_with(b"#!"));
        return Err(if script {
            format!(
                "Contents/MacOS/{MAIN_BINARY} is a shell script (a hand-made wrapper), not the Doppel launcher; run `doppel rebuild` or `doppel adopt`"
            )
        } else {
            format!("Contents/MacOS/{MAIN_BINARY} is not an executable")
        });
    }
    let not_launcher = || {
        format!(
            "Contents/MacOS/{MAIN_BINARY} is not the Doppel launcher (a rebuild restores it); it was not run"
        )
    };
    if meta.len() > MAX_LAUNCHER_BYTES {
        return Err(not_launcher());
    }
    let bytes = fs::read(&main).map_err(|e| format!("cannot read the launcher: {e}"))?;
    if !contains(&bytes, LAUNCHER_MARKER) {
        return Err(not_launcher());
    }
    if !inspect::macos_binary(app, REAL_BINARY).is_file() {
        return Err(format!("Contents/MacOS/{REAL_BINARY} is missing"));
    }
    run_launcher_version(&main)
}

fn run_launcher_version(main: &Path) -> std::result::Result<String, String> {
    let mut child = Command::new(main)
        .arg("--doppel-launcher-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start the launcher: {e}"))?;
    let deadline = Instant::now() + LAUNCHER_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the launcher did not answer --doppel-launcher-version in time".into());
            }
            Err(e) => return Err(format!("cannot wait for the launcher: {e}")),
        }
    };
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    let line = out.lines().next().unwrap_or("").trim().to_owned();
    if status.success() && line.starts_with("doppel-launcher") {
        Ok(line)
    } else {
        Err(format!(
            "the launcher did not answer --doppel-launcher-version correctly (exit {status}, output {line:?})"
        ))
    }
}

// ---------------------------------------------------------------------------------------------
// Native messaging hosts
// ---------------------------------------------------------------------------------------------

/// The Chrome-family browsers whose native messaging hosts are scanned, with their folder below the user data
/// root (`~/Library/Application Support`).
pub const BROWSERS: [(&str, &str); 4] = [
    ("Google Chrome", "Google/Chrome"),
    ("Chromium", "Chromium"),
    ("Brave", "BraveSoftware/Brave-Browser"),
    ("Microsoft Edge", "Microsoft Edge"),
];

/// The apps a native messaging host can point to.
#[derive(Debug, Clone, Default)]
pub struct KnownApps {
    /// Doppel instances: name and app path.
    pub instances: Vec<(String, PathBuf)>,
    /// The official Claude app, if installed.
    pub official: Option<PathBuf>,
}

/// The `.app` folder (the outermost one) that `binary` is inside.
#[must_use]
pub fn app_of(binary: &Path) -> Option<PathBuf> {
    let mut prefix = PathBuf::new();
    for component in binary.components() {
        prefix.push(component);
        if component
            .as_os_str()
            .to_str()
            .is_some_and(|name| name.ends_with(".app"))
        {
            return Some(prefix);
        }
    }
    None
}

/// Reads `*.json` manifests in each `(browser, folder)` and returns those whose `path` points into a Claude app.
///
/// A manifest counts as a Claude one when its app is a known instance or the official app, when the app's
/// bundle id is below the official one, or when the host name or path mention `claude` or `anthropic`. Unreadable
/// or unrelated files are skipped. Nothing is written.
#[must_use]
pub fn scan_native_hosts(folders: &[(String, PathBuf)], known: &KnownApps) -> Vec<NativeHost> {
    let mut found = Vec::new();
    for (browser, folder) in folders {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        files.sort();
        for manifest in files {
            if let Some(host) = read_manifest(browser, &manifest, known) {
                found.push(host);
            }
        }
    }
    found
}

fn read_manifest(browser: &str, manifest: &Path, known: &KnownApps) -> Option<NativeHost> {
    let value: serde_json::Value = serde_json::from_slice(&fs::read(manifest).ok()?).ok()?;
    let binary = PathBuf::from(value.get("path")?.as_str()?);
    let app = app_of(&binary)?;
    let host_name = value
        .get("name")
        .and_then(|n| n.as_str())
        .map(str::to_owned);

    let instance = known
        .instances
        .iter()
        .find(|(_, path)| same_app(path, &app))
        .map(|(name, _)| name.clone());
    let official = known.official.as_deref().is_some_and(|p| same_app(p, &app));
    let bundle_id = inspect::read_plist(&app)
        .ok()
        .and_then(|d| inspect::plist_string(&d, "CFBundleIdentifier"));
    let mentions_claude = |text: &str| {
        let text = text.to_ascii_lowercase();
        text.contains("claude") || text.contains("anthropic")
    };
    let is_claude = instance.is_some()
        || official
        || bundle_id.as_deref().is_some_and(|id| {
            id == OFFICIAL_BUNDLE_ID || id.starts_with(&format!("{OFFICIAL_BUNDLE_ID}."))
        })
        || host_name.as_deref().is_some_and(mentions_claude)
        || mentions_claude(&binary.to_string_lossy());
    if !is_claude {
        return None;
    }
    let kind = if instance.is_some() {
        HostKind::Instance
    } else if official || bundle_id.as_deref() == Some(OFFICIAL_BUNDLE_ID) {
        HostKind::Official
    } else {
        HostKind::Other
    };
    Some(NativeHost {
        browser: browser.to_owned(),
        manifest: manifest.to_path_buf(),
        host_name,
        binary_path: binary,
        app_exists: app.is_dir(),
        app_path: app,
        kind,
        instance,
    })
}

fn native_host_check(host: &NativeHost) -> Check {
    let target = match host.kind {
        HostKind::Instance => format!(
            "instance {:?}",
            host.instance.as_deref().unwrap_or_default()
        ),
        HostKind::Official => "the official Claude app".to_owned(),
        HostKind::Other => format!("{}", host.app_path.display()),
    };
    let name = format!("native messaging host ({})", host.browser);
    let host_label = host.host_name.as_deref().unwrap_or("unnamed host");
    if host.app_exists {
        check(
            "global",
            &name,
            CheckStatus::Pass,
            format!(
                "{host_label} points to {target}. The last Claude app opened rewrites it, so Claude in Chrome talks to that one."
            ),
        )
    } else {
        check(
            "global",
            &name,
            CheckStatus::Warn,
            format!(
                "{host_label} points to {target}, which no longer exists. Open the Claude app you want to use with Claude in Chrome to repair it."
            ),
        )
    }
}

// ---------------------------------------------------------------------------------------------
// The report
// ---------------------------------------------------------------------------------------------

fn base_check(ctx: &Context) -> (Check, Option<Version>, Option<PathBuf>) {
    match ctx.require_base() {
        Ok(base) => (
            check(
                "global",
                "official Claude app",
                CheckStatus::Pass,
                format!("{} (version {})", base.path.display(), base.version),
            ),
            Some(base.version),
            Some(base.path),
        ),
        Err(e) => (
            check(
                "global",
                "official Claude app",
                CheckStatus::Fail,
                e.to_string(),
            ),
            None,
            None,
        ),
    }
}

fn signing_check(ctx: &Context) -> Check {
    let name = "signing identity";
    let settings = match ctx.settings() {
        Ok(settings) => settings,
        Err(e) => return check("global", name, CheckStatus::Fail, e.to_string()),
    };
    if settings.signing == SigningChoice::AdHoc {
        return check(
            "global",
            name,
            CheckStatus::Warn,
            "ad-hoc signing: macOS will not keep the privacy permissions of instances between launches. Run `doppel signing setup` and then `doppel signing use doppel-local` instead.",
        );
    }
    let identities = match ctx.platform().signing_identities() {
        Ok(list) => list,
        Err(e) => return check("global", name, CheckStatus::Fail, e.to_string()),
    };
    match &settings.signing {
        SigningChoice::DoppelLocal => match ctx.platform().local_signing_status() {
            Ok(LocalSigningStatus::Present { expires, .. }) => check(
                "global",
                name,
                CheckStatus::Pass,
                format!(
                    "{DOPPEL_LOCAL_IDENTITY} is available{}",
                    expires
                        .map(|date| format!(" (valid until {date})"))
                        .unwrap_or_default()
                ),
            ),
            Ok(LocalSigningStatus::Expiring {
                expires, days_left, ..
            }) if days_left > 0 => check(
                "global",
                name,
                CheckStatus::Warn,
                format!(
                    "{DOPPEL_LOCAL_IDENTITY} expires on {}. Run `doppel signing setup --renew` before then; privacy permissions will have to be granted again.",
                    expires.as_deref().unwrap_or("soon")
                ),
            ),
            Ok(LocalSigningStatus::Expiring { .. }) => check(
                "global",
                name,
                CheckStatus::Fail,
                format!(
                    "{DOPPEL_LOCAL_IDENTITY} has expired. Run `doppel signing setup --renew` to create a new one; privacy permissions will have to be granted again."
                ),
            ),
            Ok(LocalSigningStatus::Untrusted { .. }) => check(
                "global",
                name,
                CheckStatus::Fail,
                format!(
                    "{DOPPEL_LOCAL_IDENTITY} exists but macOS does not trust it for code signing. Run `doppel signing setup` to fix it."
                ),
            ),
            Ok(LocalSigningStatus::Missing) => check(
                "global",
                name,
                CheckStatus::Fail,
                format!(
                    "{DOPPEL_LOCAL_IDENTITY} does not exist yet. Run `doppel signing setup` (or press \"Set up signing\" in the app); until then instances cannot be built with this setting. You can also pick another identity with `doppel signing use identity:<name-or-sha1>`."
                ),
            ),
            Err(e) => check("global", name, CheckStatus::Fail, e.to_string()),
        },
        SigningChoice::Identity(wanted) => {
            match identities
                .iter()
                .find(|i| i.name == *wanted || i.sha1.eq_ignore_ascii_case(wanted))
            {
                Some(found) => check(
                    "global",
                    name,
                    CheckStatus::Pass,
                    format!("{} is available", found.name),
                ),
                None => check(
                    "global",
                    name,
                    CheckStatus::Fail,
                    format!("the identity {wanted:?} was not found in the keychain"),
                ),
            }
        }
        SigningChoice::AdHoc => unreachable!("handled above"),
    }
}

/// The checks of an instance that starts the installed Claude (a shortcut): what it owns on disk, and its data.
fn shortcut_checks(platform: &dyn Platform, instance: &Instance) -> Vec<Check> {
    let scope = instance.name.as_str();
    let app = instance.app_path.display();
    let fix = format!("run `doppel rebuild {}`", instance.slug);
    let mut checks = vec![match platform.health(instance) {
        Ok(InstanceHealth::Healthy) => check(scope, "app", CheckStatus::Pass, app.to_string()),
        Ok(InstanceHealth::MissingApp) => check(
            scope,
            "app",
            CheckStatus::Fail,
            format!("{app} does not exist; {fix}"),
        ),
        Ok(InstanceHealth::Broken(why)) => {
            check(scope, "app", CheckStatus::Fail, format!("{why}; {fix}"))
        }
        Err(e) => check(scope, "app", CheckStatus::Fail, e.to_string()),
    }];
    let data = platform.data_locations(instance);
    if data.is_redirected() {
        checks.push(check(
            scope,
            "data location",
            CheckStatus::Warn,
            format!(
                "the files of {} are really in {}, which goes away if Claude is uninstalled",
                data.logical.display(),
                data.physical.display()
            ),
        ));
    }
    checks.push(data_dir_check(instance, &data.physical));
    checks
}

/// `data_dir` is where the files really are.
fn data_dir_check(instance: &Instance, data_dir: &Path) -> Check {
    let scope = instance.name.as_str();
    if data_dir.is_dir() {
        check(
            scope,
            "data directory",
            CheckStatus::Pass,
            data_dir.display().to_string(),
        )
    } else {
        check(
            scope,
            "data directory",
            CheckStatus::Warn,
            format!(
                "{} does not exist yet (created on the first launch)",
                data_dir.display()
            ),
        )
    }
}

fn instance_checks(instance: &Instance, base: Option<&Version>) -> Vec<Check> {
    let scope = instance.name.as_str();
    let app = &instance.app_path;
    let mut checks = Vec::new();
    if !app.is_dir() {
        checks.push(check(
            scope,
            "app",
            CheckStatus::Fail,
            format!(
                "{} does not exist; run `doppel rebuild {}`",
                app.display(),
                instance.slug
            ),
        ));
        return checks;
    }
    checks.push(check(
        scope,
        "app",
        CheckStatus::Pass,
        app.display().to_string(),
    ));

    let launcher = check_launcher(app);
    let launcher_ok = launcher.is_ok();
    checks.push(from_result(scope, "launcher", launcher));
    if launcher_ok {
        checks.push(from_result(
            scope,
            "signature",
            backend::verify_signature(app)
                .map(|()| "codesign --verify --deep --strict passed".to_owned()),
        ));
        checks.push(match backend::verify_real_binary(app) {
            RequirementCheck::Satisfied => check(
                scope,
                "claude-bin requirement",
                CheckStatus::Pass,
                "Claude-bin satisfies the designated requirement of the bundle",
            ),
            RequirementCheck::AdHoc => check(
                scope,
                "claude-bin requirement",
                CheckStatus::Warn,
                "the bundle is signed ad-hoc, so privacy permissions will not persist",
            ),
            RequirementCheck::Failed(why) => check(
                scope,
                "claude-bin requirement",
                CheckStatus::Fail,
                format!("{why}; run `doppel rebuild {}`", instance.slug),
            ),
        });
    }

    checks.push(match (&instance.built_from_version, base) {
        (None, _) => check(scope, "version", CheckStatus::Warn, "never built"),
        (Some(built), Some(base)) if instance.is_outdated(base) => check(
            scope,
            "version",
            CheckStatus::Warn,
            format!(
                "built from Claude {built}, the installed one is {base}; run `doppel rebuild {}`",
                instance.slug
            ),
        ),
        (Some(built), Some(base)) => check(
            scope,
            "version",
            CheckStatus::Pass,
            format!("built from Claude {built} (installed: {base})"),
        ),
        (Some(built), None) => check(
            scope,
            "version",
            CheckStatus::Pass,
            format!("built from Claude {built} (installed version unknown)"),
        ),
    });

    checks.push(data_dir_check(instance, &instance.data_dir));
    checks
}

/// Runs every check. Nothing is changed and no Claude app is started.
pub fn doctor(ctx: &Context) -> Result<DoctorReport> {
    let instances = ctx.store.list()?;
    let (base, base_version, base_path) = base_check(ctx);
    let strategy = ctx.platform().strategy();
    let mut checks = vec![base];
    if strategy.signs_instances() {
        checks.push(signing_check(ctx));
    }
    if !strategy.needs_rebuild_on_update() {
        for instance in &instances {
            checks.extend(shortcut_checks(ctx.platform(), instance));
        }
        // The browsers register their native messaging hosts elsewhere (the registry) where instances are shortcuts.
        return Ok(DoctorReport {
            checks,
            native_hosts: Vec::new(),
        });
    }

    let known = KnownApps {
        instances: instances
            .iter()
            .map(|i| (i.name.clone(), i.app_path.clone()))
            .collect(),
        official: base_path,
    };
    let folders: Vec<(String, PathBuf)> = BROWSERS
        .iter()
        .map(|(browser, dir)| {
            (
                (*browser).to_owned(),
                ctx.data_root.join(dir).join("NativeMessagingHosts"),
            )
        })
        .collect();
    let native_hosts = scan_native_hosts(&folders, &known);
    if native_hosts.is_empty() {
        checks.push(check(
            "global",
            "native messaging host",
            CheckStatus::Pass,
            "no Claude in Chrome host found in the Chrome-family browsers",
        ));
    } else {
        checks.extend(native_hosts.iter().map(native_host_check));
    }

    for instance in &instances {
        checks.extend(instance_checks(instance, base_version.as_ref()));
    }
    Ok(DoctorReport {
        checks,
        native_hosts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn manifest(name: &str, binary: &str) -> String {
        format!(
            "{{\"name\": \"{name}\", \"description\": \"x\", \"path\": \"{binary}\", \"type\": \"stdio\"}}"
        )
    }

    #[test]
    fn redirected_data_is_looked_for_where_it_really_is() {
        let env = crate::ops::testing::Env::new();
        let instance = env
            .ctx
            .store
            .add(doppel_core::NewInstance {
                name: "Work".to_owned(),
                icon: doppel_core::IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                placement: doppel_core::Placement::Derived {
                    app_path: env.ctx.app_path_for("Work"),
                    data: env.ctx.data_layout(),
                },
            })
            .unwrap();
        let physical = env.dir.path().join("package").join("work");
        {
            let mut log = env.log.lock().unwrap();
            log.package_family = Some("Claude_x".to_owned());
            log.physical_data = Some(physical.clone());
        }
        let status = || {
            let checks = shortcut_checks(env.ctx.platform(), &instance);
            assert!(checks.iter().any(|c| c.name == "data location"));
            let found = checks.iter().find(|c| c.name == "data directory").unwrap();
            found.status
        };
        fs::create_dir_all(&instance.data_dir).unwrap();
        assert_eq!(
            status(),
            CheckStatus::Warn,
            "only the logical folder exists"
        );
        fs::remove_dir_all(&instance.data_dir).unwrap();
        fs::create_dir_all(&physical).unwrap();
        assert_eq!(status(), CheckStatus::Pass);
    }

    #[test]
    fn app_of_returns_the_outermost_app_folder() {
        assert_eq!(
            app_of(Path::new("/Applications/Work.app/Contents/Helpers/host")),
            Some(PathBuf::from("/Applications/Work.app"))
        );
        assert_eq!(
            app_of(Path::new(
                "/A/Claude.app/Contents/Frameworks/H.app/Contents/MacOS/h"
            )),
            Some(PathBuf::from("/A/Claude.app"))
        );
        assert_eq!(app_of(Path::new("/usr/local/bin/host")), None);
    }

    #[test]
    fn the_scan_reports_which_app_each_claude_host_points_to() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let work_app = root.join("Apps/Work.app");
        let official = root.join("Apps/Claude.app");
        fs::create_dir_all(&work_app).unwrap();
        fs::create_dir_all(&official).unwrap();
        let chrome = root.join("chrome/NativeMessagingHosts");
        let brave = root.join("brave/NativeMessagingHosts");
        write(
            &chrome.join("com.anthropic.claude_browser_extension.json"),
            &manifest(
                "com.anthropic.claude_browser_extension",
                &format!("{}/Contents/Helpers/chrome-native-host", work_app.display()),
            ),
        );
        write(
            &chrome.join("unrelated.json"),
            &manifest(
                "com.example.password_manager",
                "/Applications/PassMan.app/Contents/host",
            ),
        );
        write(&chrome.join("broken.json"), "{ not json");
        write(&chrome.join("notes.txt"), "ignored");
        write(
            &chrome.join("no-app.json"),
            &manifest("com.anthropic.other", "/usr/local/bin/claude-host"),
        );
        write(
            &brave.join("com.anthropic.claude_browser_extension.json"),
            &manifest(
                "com.anthropic.claude_browser_extension",
                &format!("{}/Contents/Helpers/chrome-native-host", official.display()),
            ),
        );
        write(
            &brave.join("stale.json"),
            &manifest(
                "com.anthropic.claude_browser_extension",
                &format!(
                    "{}/Gone.app/Contents/Helpers/chrome-native-host",
                    root.display()
                ),
            ),
        );
        let known = KnownApps {
            instances: vec![("Work".into(), work_app.clone())],
            official: Some(official.clone()),
        };
        let hosts = scan_native_hosts(
            &[
                ("Google Chrome".into(), chrome),
                ("Brave".into(), brave),
                ("Chromium".into(), root.join("missing-folder")),
            ],
            &known,
        );
        let summary: Vec<_> = hosts
            .iter()
            .map(|h| {
                (
                    h.browser.as_str(),
                    h.kind,
                    h.instance.as_deref(),
                    h.app_exists,
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("Google Chrome", HostKind::Instance, Some("Work"), true),
                // `no-app.json` has no .app in its path, so it is skipped; Brave comes next, sorted by file name.
                ("Brave", HostKind::Official, None, true),
                ("Brave", HostKind::Other, None, false),
            ]
        );
        assert_eq!(hosts[0].app_path, work_app);
        assert_eq!(
            hosts[0].host_name.as_deref(),
            Some("com.anthropic.claude_browser_extension")
        );
        // The stale one produces a warning, the others pass.
        assert_eq!(native_host_check(&hosts[0]).status, CheckStatus::Pass);
        assert!(native_host_check(&hosts[0]).detail.contains("\"Work\""));
        let stale = native_host_check(&hosts[2]);
        assert_eq!(stale.status, CheckStatus::Warn);
        assert!(stale.detail.contains("no longer exists"));
    }

    #[test]
    fn the_scan_never_modifies_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("NativeMessagingHosts");
        write(
            &folder.join("a.json"),
            &manifest("com.anthropic.x", "/Z/Claude.app/Contents/h"),
        );
        let before = fs::read(folder.join("a.json")).unwrap();
        let _ = scan_native_hosts(&[("Chrome".into(), folder.clone())], &KnownApps::default());
        assert_eq!(fs::read(folder.join("a.json")).unwrap(), before);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    }

    #[test]
    fn the_launcher_check_never_runs_a_script_or_a_foreign_binary() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("X.app");
        let main = app.join("Contents/MacOS/Claude");
        fs::create_dir_all(main.parent().unwrap()).unwrap();

        assert!(check_launcher(&app).unwrap_err().contains("missing"));

        // A legacy wrapper script: reported, and certainly not executed.
        let marker = dir.path().join("executed");
        fs::write(&main, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
        let err = check_launcher(&app).unwrap_err();
        assert!(err.contains("shell script"), "{err}");
        assert!(!marker.exists());

        // A Mach-O file without the launcher marker is not run either.
        fs::write(&main, [0xCF, 0xFA, 0xED, 0xFE, 1, 2, 3]).unwrap();
        let err = check_launcher(&app).unwrap_err();
        assert!(err.contains("not the Doppel launcher"), "{err}");

        // Claude-bin must exist even when the launcher is fine.
        let mut with_marker = vec![0xCF, 0xFA, 0xED, 0xFE];
        with_marker.extend_from_slice(LAUNCHER_MARKER);
        fs::write(&main, with_marker).unwrap();
        let err = check_launcher(&app).unwrap_err();
        assert!(err.contains("Claude-bin"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn a_launcher_that_cannot_start_is_reported() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("X.app");
        let main = app.join("Contents/MacOS/Claude");
        fs::create_dir_all(main.parent().unwrap()).unwrap();
        fs::write(app.join("Contents/MacOS/Claude-bin"), "x").unwrap();
        // A file with the Mach-O magic and the marker passes the content check but cannot run. The real
        // launcher is covered by the integration tests.
        let mut bytes = vec![0xCF, 0xFA, 0xED, 0xFE];
        bytes.extend_from_slice(LAUNCHER_MARKER);
        fs::write(&main, bytes).unwrap();
        fs::set_permissions(&main, fs::Permissions::from_mode(0o755)).unwrap();
        let err = check_launcher(&app).unwrap_err();
        assert!(
            err.contains("cannot start the launcher") || err.contains("did not answer"),
            "{err}"
        );
    }

    #[test]
    fn instance_checks_stop_at_a_missing_app() {
        let instance = fixture_instance("/nonexistent/Work.app");
        let checks = instance_checks(&instance, None);
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].status, CheckStatus::Fail);
        assert!(checks[0].detail.contains("doppel rebuild work"));
    }

    fn fixture_instance(app: &str) -> Instance {
        Instance {
            id: uuid::Uuid::new_v4(),
            slug: "work".into(),
            name: "Work".into(),
            bundle_id: "com.anthropic.claudefordesktop.doppel.work".into(),
            app_path: app.into(),
            data_dir: "/nonexistent/data".into(),
            icon: doppel_core::IconSpec::default(),
            update_check: true,
            skipped_version: None,
            built_from_version: Some(Version::parse("1.0.0").unwrap()),
            claude_config_dir: None,
            created_at: chrono::Utc::now(),
        }
    }

    #[test]
    fn the_report_counts_failures_and_converts_to_a_result() {
        let report = DoctorReport {
            checks: vec![
                check("global", "a", CheckStatus::Pass, ""),
                check("global", "b", CheckStatus::Warn, ""),
            ],
            native_hosts: vec![],
        };
        assert!(report.ok());
        assert_eq!(report.warnings(), 1);
        assert!(report.clone().into_result().is_ok());
        let mut failing = report;
        failing
            .checks
            .push(check("global", "c", CheckStatus::Fail, ""));
        assert_eq!(failing.failed(), 1);
        assert!(matches!(
            failing.into_result(),
            Err(CliError::DoctorFailed { failed: 1 })
        ));
    }

    #[test]
    fn a_missing_base_app_is_a_failed_global_check() {
        let env = super::super::testing::Env::with_base(None);
        let report = doctor(&env.ctx).unwrap();
        let base = &report.checks[0];
        assert_eq!(base.name, "official Claude app");
        assert_eq!(base.status, CheckStatus::Fail);
        assert!(base.detail.contains("https://claude.ai/download"));
        assert!(!report.ok());
    }

    fn signing_detail(status: Option<LocalSigningStatus>) -> Check {
        let env = super::super::testing::Env::new();
        env.log.lock().unwrap().local_signing = status;
        signing_check(&env.ctx)
    }

    #[test]
    fn the_local_certificate_states_are_reported_with_the_fix() {
        let missing = signing_detail(None);
        assert_eq!(missing.status, CheckStatus::Fail);
        assert!(
            missing.detail.contains("doppel signing setup"),
            "{}",
            missing.detail
        );

        let untrusted = signing_detail(Some(LocalSigningStatus::Untrusted { sha1: "A".into() }));
        assert_eq!(untrusted.status, CheckStatus::Fail);
        assert!(untrusted.detail.contains("doppel signing setup"));

        let ready = signing_detail(Some(LocalSigningStatus::Present {
            sha1: "A".into(),
            expires: Some("2046-12-02".into()),
        }));
        assert_eq!(ready.status, CheckStatus::Pass);
        assert!(ready.detail.contains("2046-12-02"));

        let soon = signing_detail(Some(LocalSigningStatus::Expiring {
            sha1: "A".into(),
            expires: Some("2027-01-15".into()),
            days_left: 30,
        }));
        assert_eq!(soon.status, CheckStatus::Warn);
        assert!(soon.detail.contains("--renew"));

        let expired = signing_detail(Some(LocalSigningStatus::Expiring {
            sha1: "A".into(),
            expires: None,
            days_left: -1,
        }));
        assert_eq!(expired.status, CheckStatus::Fail);
    }

    #[test]
    fn ad_hoc_signing_is_a_warning_that_points_to_the_setup() {
        let env = super::super::testing::Env::new();
        env.ctx
            .store
            .update_settings(|s| s.signing = SigningChoice::AdHoc)
            .unwrap();
        let check = signing_check(&env.ctx);
        assert_eq!(check.status, CheckStatus::Warn);
        assert!(check.detail.contains("doppel signing setup"));
    }
}
