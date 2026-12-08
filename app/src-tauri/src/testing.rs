//! A fake backend and a temporary environment for the tests of the command layer (no window, no real apps).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use doppel_cli::{Context, PlatformFactory};
use doppel_core::{
    BaseApp, BuildOptions, BuildOutcome, BuildStep, Error, Instance, InstanceStrategy,
    LocalSigningAction, LocalSigningOutcome, LocalSigningSetup, LocalSigningStatus, Platform,
    ProgressFn, QuitMode, Result as CoreResult, SigningIdentity, Store, Version,
};

use crate::events::{Event, EventSink};
use crate::state::AppState;
use crate::updater::{self, Fetch};

/// What the fake backend did and how it behaves.
#[derive(Debug, Default)]
pub struct Log {
    pub events: Vec<String>,
    pub running: Vec<PathBuf>,
    pub fail_builds: bool,
    pub identities: Vec<SigningIdentity>,
    /// State of the local certificate; `None` means "missing".
    pub local_signing: Option<LocalSigningStatus>,
    /// Make the setup fail with this message (the user cancelled the dialog, ...).
    pub setup_error: Option<String>,
}

/// A [`Platform`] that builds empty folders.
#[derive(Debug, Clone)]
pub struct Fake {
    pub dest: PathBuf,
    pub base: Option<BaseApp>,
    pub log: Arc<Mutex<Log>>,
}

impl Platform for Fake {
    fn strategy(&self) -> InstanceStrategy {
        InstanceStrategy::BundleCopy
    }
    fn discover_base(&self) -> CoreResult<BaseApp> {
        self.base.clone().ok_or(Error::BaseAppNotFound)
    }
    fn base_version(&self) -> CoreResult<Version> {
        Ok(self.discover_base()?.version)
    }
    fn build(
        &self,
        instance: &Instance,
        options: &BuildOptions,
        progress: ProgressFn<'_>,
    ) -> CoreResult<BuildOutcome> {
        let mut log = self.log.lock().unwrap();
        log.events.push(format!("build {}", instance.name));
        if log.fail_builds {
            return Err(Error::Platform("build failed on purpose".into()));
        }
        drop(log);
        progress(BuildStep::Validate);
        progress(BuildStep::Copy);
        let base = options.base.clone().unwrap();
        let app_path = self.dest.join(format!("{}.app", instance.name));
        fs::create_dir_all(app_path.join("Contents")).unwrap();
        progress(BuildStep::Done);
        Ok(BuildOutcome {
            app_path,
            built_from_version: Some(base.version),
            warnings: vec!["fake warning".to_owned()],
        })
    }
    fn delete(&self, instance: &Instance, keep_data: bool) -> CoreResult<Vec<String>> {
        self.log
            .lock()
            .unwrap()
            .events
            .push(format!("delete {} keep_data={keep_data}", instance.name));
        let _ = fs::remove_dir_all(&instance.app_path);
        Ok(Vec::new())
    }
    fn is_running(&self, instance: &Instance) -> CoreResult<bool> {
        Ok(self
            .log
            .lock()
            .unwrap()
            .running
            .contains(&instance.app_path))
    }
    fn quit(&self, instance: &Instance, _mode: QuitMode) -> CoreResult<()> {
        self.log
            .lock()
            .unwrap()
            .events
            .push(format!("quit {}", instance.name));
        Ok(())
    }
    fn launch(&self, instance: &Instance) -> CoreResult<()> {
        self.log
            .lock()
            .unwrap()
            .events
            .push(format!("launch {}", instance.name));
        Ok(())
    }
    fn quit_official(&self, base: &BaseApp) -> CoreResult<()> {
        self.log
            .lock()
            .unwrap()
            .events
            .push(format!("quit every official {}", base.path.display()));
        Ok(())
    }
    fn quit_base(&self, base: &BaseApp) -> CoreResult<()> {
        self.log
            .lock()
            .unwrap()
            .events
            .push(format!("quit official {}", base.path.display()));
        Ok(())
    }
    fn launch_official(&self, base: &BaseApp) -> CoreResult<()> {
        self.log
            .lock()
            .unwrap()
            .events
            .push(format!("launch official {}", base.path.display()));
        Ok(())
    }
    fn signing_identities(&self) -> CoreResult<Vec<SigningIdentity>> {
        Ok(self.log.lock().unwrap().identities.clone())
    }
    fn local_signing_status(&self) -> CoreResult<LocalSigningStatus> {
        Ok(self
            .log
            .lock()
            .unwrap()
            .local_signing
            .clone()
            .unwrap_or(LocalSigningStatus::Missing))
    }
    fn setup_local_signing(&self, options: &LocalSigningSetup) -> CoreResult<LocalSigningOutcome> {
        let mut log = self.log.lock().unwrap();
        log.events
            .push(format!("setup signing renew={}", options.renew));
        if let Some(message) = &log.setup_error {
            return Err(Error::Platform(message.clone()));
        }
        let current = log
            .local_signing
            .clone()
            .unwrap_or(LocalSigningStatus::Missing);
        let ready = |sha1: &str| LocalSigningStatus::Present {
            sha1: sha1.to_owned(),
            expires: Some("2046-12-02".to_owned()),
        };
        let (action, status) = match current {
            LocalSigningStatus::Missing => (LocalSigningAction::Created, ready(&"AB".repeat(20))),
            LocalSigningStatus::Untrusted { sha1 } => {
                (LocalSigningAction::TrustRepaired, ready(&sha1))
            }
            LocalSigningStatus::Expiring { .. } if options.renew => {
                (LocalSigningAction::Renewed, ready(&"CD".repeat(20)))
            }
            other => (LocalSigningAction::AlreadyReady, other),
        };
        log.local_signing = Some(status.clone());
        // The identity becomes visible to `find-identity -v` once it is trusted.
        if status.is_usable() {
            let sha1 = status.sha1().unwrap_or_default().to_owned();
            log.identities.retain(|i| i.name != "Doppel Local Signing");
            log.identities.push(SigningIdentity {
                name: "Doppel Local Signing".to_owned(),
                sha1,
            });
        }
        Ok(LocalSigningOutcome { action, status })
    }
}

/// A sink that records the events.
#[derive(Default)]
pub struct Recorder(pub Mutex<Vec<Event>>);

/// A [`Fetch`] that serves fixed texts and files instead of GitHub, and records the URLs it was asked for.
#[derive(Default)]
pub struct FakeFetch {
    pub texts: HashMap<String, String>,
    pub files: HashMap<String, Vec<u8>>,
    pub asked: Mutex<Vec<String>>,
}

impl FakeFetch {
    /// Serves `sums` as the `SHA256SUMS.txt` of the latest release.
    pub fn with_latest(sums: &str) -> Self {
        let mut fetch = Self::default();
        fetch
            .texts
            .insert(updater::latest_sums_url(), sums.to_owned());
        fetch
    }
}

impl Fetch for FakeFetch {
    fn text(&self, url: &str) -> Result<String, String> {
        self.asked.lock().unwrap().push(url.to_owned());
        self.texts.get(url).cloned().ok_or_else(|| "404".to_owned())
    }
    fn file(&self, url: &str, dest: &Path) -> Result<(), String> {
        self.asked.lock().unwrap().push(url.to_owned());
        let bytes = self.files.get(url).ok_or_else(|| "404".to_owned())?;
        fs::write(dest, bytes).map_err(|e| e.to_string())
    }
}

impl EventSink for Recorder {
    fn emit(&self, event: Event) {
        self.0.lock().unwrap().push(event);
    }
}

impl Recorder {
    pub fn names(&self) -> Vec<&'static str> {
        self.0.lock().unwrap().iter().map(Event::name).collect()
    }
}

/// Writes `Info.plist` (XML) with string entries into `<app>/Contents/`.
pub fn write_plist(app: &Path, entries: &[(&str, &str)]) {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n",
    );
    for (key, value) in entries {
        xml.push_str(&format!("<key>{key}</key><string>{value}</string>\n"));
    }
    xml.push_str("</dict></plist>\n");
    fs::create_dir_all(app.join("Contents")).unwrap();
    fs::write(app.join("Contents/Info.plist"), xml).unwrap();
}

/// A folder that looks like the official Claude app (an Info.plist, a main binary and an icon).
pub fn fake_claude_app(dir: &Path, version: &str) -> PathBuf {
    let app = dir.join("Claude.app");
    write_plist(
        &app,
        &[
            ("CFBundleIdentifier", "com.anthropic.claudefordesktop"),
            ("CFBundleShortVersionString", version),
            ("CFBundleIconFile", "electron"),
        ],
    );
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::write(app.join("Contents/MacOS/Claude"), "x").unwrap();
    fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    fs::write(
        app.join("Contents/Resources/electron.icns"),
        doppel_icons::to_icns(&synthetic_base_icon()).unwrap(),
    )
    .unwrap();
    app
}

/// A small stand-in for the Claude icon: an orange square with a white star-like cross.
pub fn synthetic_base_icon() -> doppel_icons::RgbaImage {
    doppel_icons::RgbaImage::from_fn(128, 128, |x, y| {
        let cross = x.abs_diff(64) < 8 || y.abs_diff(64) < 8;
        if cross {
            image::Rgba([255, 255, 255, 255])
        } else {
            image::Rgba([217, 119, 87, 255])
        }
    })
}

/// A temporary world: store, apps folder, data folder, a fake official app and the fake backend.
pub struct Env {
    pub dir: tempfile::TempDir,
    pub state: AppState,
    pub log: Arc<Mutex<Log>>,
    pub claude: PathBuf,
}

impl Env {
    pub fn new() -> Self {
        Self::with_base(Some("2.0.0"))
    }

    pub fn with_base(version: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let apps = root.join("apps");
        fs::create_dir_all(&apps).unwrap();
        let claude = fake_claude_app(&root, version.unwrap_or("2.0.0"));
        let base = version.map(|v| BaseApp {
            path: claude.clone(),
            version: Version::parse(v).unwrap(),
            package_family: None,
        });
        let log = Arc::new(Mutex::new(Log::default()));
        let home = root.join("home");
        let data = root.join("data");
        let make: crate::state::ContextFactory = {
            let (log, apps, home, data) = (log.clone(), apps.clone(), home, data);
            Arc::new(move || {
                let factory: PlatformFactory = {
                    let (log, base) = (log.clone(), base.clone());
                    Arc::new(move |dest: &Path| {
                        Ok(Box::new(Fake {
                            dest: dest.to_path_buf(),
                            base: base.clone(),
                            log: log.clone(),
                        }) as Box<dyn Platform>)
                    })
                };
                // Quiet: `cfg!(test)` does not reach `doppel-cli`, so without this a test that rebuilds or
                // deletes an instance would put a real notification on the screen.
                Context::new(Store::in_dir(&home), apps.clone(), data.clone(), factory)
                    .map(Context::quiet)
                    .map_err(Into::into)
            })
        };
        Self {
            dir,
            state: AppState::new(make),
            log,
            claude,
        }
    }

    pub fn ctx(&self) -> Context {
        self.state.context().unwrap()
    }

    pub fn events(&self) -> Vec<String> {
        self.log.lock().unwrap().events.clone()
    }
}
