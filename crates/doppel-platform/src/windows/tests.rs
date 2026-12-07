use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use doppel_core::{IconSpec, NewInstance, Placement, Store};

use super::*;

struct Env {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    platform: WindowsPlatform,
    store: Store,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let root = resolve(tmp.path());
    let assets = root.join(r"WindowsApps\Claude_1.2.3.0_x64__pzs8sxrjxfjjc\assets");
    fs::create_dir_all(&assets).unwrap();
    let mut icon = doppel_icons::RgbaImage::new(64, 64);
    for pixel in icon.pixels_mut() {
        pixel.0 = [217, 119, 87, 255];
    }
    fs::write(
        assets.join("Square44x44Logo.targetsize-256.png"),
        doppel_icons::to_png(&icon, 256).unwrap(),
    )
    .unwrap();
    let launcher = root.join("source.exe");
    fs::write(&launcher, "launcher 1").unwrap();
    Env {
        platform: WindowsPlatform::for_tests(&root).launcher_path(launcher),
        store: Store::in_dir(root.join("store")),
        root,
        _tmp: tmp,
    }
}

impl Env {
    fn add(&self, name: &str) -> Instance {
        self.store
            .add(NewInstance {
                name: name.to_owned(),
                icon: IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                placement: Placement::Derived {
                    app_path: self.platform.app_path_for(&self.platform.dest_dir, name),
                    data: self.platform.data_layout(Path::new("ignored")),
                },
            })
            .unwrap()
    }

    fn build(&self, instance: &Instance) -> Result<BuildOutcome> {
        let mut steps = Vec::new();
        let options = BuildOptions::default();
        let outcome = self
            .platform
            .build(instance, &options, &mut |s| steps.push(s))?;
        assert_eq!(steps, InstanceStrategy::Shortcut.steps());
        Ok(outcome)
    }

    fn made(&self, name: &str) -> Instance {
        let mut instance = self.add(name);
        instance.app_path = self.build(&instance).unwrap().app_path;
        instance
    }

    fn use_launcher(&mut self, text: &str) {
        let path = self.root.join("newer.exe");
        fs::write(&path, text).unwrap();
        self.platform = self.platform.clone().launcher_path(path);
    }

    /// Where the writes of a package to the data folder of "Work" are redirected.
    fn cache(&self, family: &str) -> PathBuf {
        let packages = self.root.join(r"Local\Packages").join(family);
        packages.join(r"LocalCache\Local\Claude-Data\Doppel-work")
    }

    fn icons(&self) -> usize {
        fs::read_dir(self.platform.icons_dir()).map_or(0, Iterator::count)
    }

    fn is_broken(&self, instance: &Instance) -> bool {
        matches!(
            self.platform.health(instance).unwrap(),
            InstanceHealth::Broken(_)
        )
    }
}

#[test]
fn a_build_makes_a_healthy_shortcut_and_nothing_of_claude() {
    let env = env();
    let work = env.made("Work");
    assert!(work.app_path.ends_with("Work.lnk"));
    assert_eq!(
        work.data_dir,
        env.root.join(r"Local\Claude-Data\Doppel-work")
    );
    assert_eq!(env.platform.health(&work).unwrap(), InstanceHealth::Healthy);
    let link = shortcut::read(&work.app_path).unwrap();
    assert_eq!(link.target, env.platform.installed_launcher());
    assert_eq!(link.arguments, format!("--instance {}", work.id));
    assert_eq!(link.app_id, app_user_model_id(&work));
    assert!(link.icon.is_file());
    let files = fs::read_dir(&env.platform.dest_dir).unwrap().count();
    assert_eq!(files, 1, "only the shortcut");
    assert!(!work.data_dir.exists(), "Claude makes it on first launch");
}

#[test]
fn a_rebuild_repairs_and_replaces_the_icon_and_the_launcher() {
    let mut env = env();
    let mut work = env.made("Work");
    fs::remove_file(env.platform.installed_launcher()).unwrap();
    assert!(env.is_broken(&work));
    env.use_launcher("launcher 2");
    work.icon.badge = Some("W".to_owned());
    env.build(&work).unwrap();
    assert_eq!(env.platform.health(&work).unwrap(), InstanceHealth::Healthy);
    let installed = fs::read(env.platform.installed_launcher()).unwrap();
    assert_eq!(installed, b"launcher 2");
    assert_eq!(env.icons(), 1);
    fs::remove_file(&work.app_path).unwrap();
    assert_eq!(
        env.platform.health(&work).unwrap(),
        InstanceHealth::MissingApp
    );
}

#[test]
fn a_running_launcher_can_be_replaced() {
    let mut env = env();
    let work = env.made("Work");
    // A running executable can be renamed but not written.
    let _running = OpenOptions::new()
        .read(true)
        .share_mode(1 | 4)
        .open(env.platform.installed_launcher())
        .unwrap();
    env.use_launcher("launcher 2");
    env.build(&work).unwrap();
    let installed = fs::read(env.platform.installed_launcher()).unwrap();
    assert_eq!(installed, b"launcher 2");
}

#[test]
fn a_foreign_shortcut_is_never_replaced_or_removed() {
    let env = env();
    let other = env.made("Other");
    let work = env.add("Work");
    fs::copy(&other.app_path, &work.app_path).unwrap();
    let before = fs::read(&work.app_path).unwrap();
    assert!(env.build(&work).is_err());
    assert!(env.is_broken(&work));
    assert_eq!(env.platform.delete(&work, true).unwrap().len(), 1);
    assert_eq!(fs::read(&work.app_path).unwrap(), before);
}

#[test]
fn deleting_recycles_the_data_unless_it_is_kept() {
    let env = env();
    let (work, kept) = (env.made("Work"), env.made("Kept"));
    for instance in [&work, &kept] {
        fs::create_dir_all(&instance.data_dir).unwrap();
        fs::write(instance.data_dir.join("session"), "x").unwrap();
    }
    env.platform.delete(&work, false).unwrap();
    assert!(!work.app_path.exists() && !work.data_dir.exists());
    assert!(env.root.join(r"recycled\Doppel-work\session").is_file());
    env.platform.delete(&kept, true).unwrap();
    assert!(!kept.app_path.exists() && kept.data_dir.join("session").is_file());
    assert_eq!(env.icons(), 0);
}

#[test]
fn a_running_instance_or_a_junction_is_not_deleted() {
    let env = env();
    let work = env.made("Work");
    // At its own path, then only where either edition has its writes redirected.
    for folder in [
        work.data_dir.clone(),
        env.cache(package::FAMILIES[0]),
        env.cache(package::FAMILIES[1]),
    ] {
        fs::create_dir_all(&folder).unwrap();
        let lock = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .share_mode(1)
            .open(folder.join("lockfile"))
            .unwrap();
        assert!(env.platform.is_running(&work).unwrap(), "{folder:?}");
        for keep_data in [false, true] {
            assert!(env.platform.delete(&work, keep_data).is_err());
        }
        assert!(env.platform.quit(&work, QuitMode::Ask).is_err());
        assert!(work.app_path.is_file());
        drop(lock);
        assert!(!env.platform.is_running(&work).unwrap());
        fs::remove_dir_all(&folder).unwrap();
    }

    let precious = env.root.join("precious");
    fs::create_dir_all(&precious).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .args([&work.data_dir, &precious])
        .output()
        .unwrap();
    assert!(made.status.success());
    assert!(env.platform.delete(&work, false).is_err());
    assert!(precious.is_dir() && work.app_path.is_file());
}

#[test]
fn a_rename_leaves_only_the_new_shortcut() {
    let env = env();
    let mut instance = env.made("Work");
    for name in ["Office", "OFFICE"] {
        let before = instance.clone();
        instance.name = name.to_owned();
        instance.app_path = env.build(&instance).unwrap().app_path;
        env.platform.remove_superseded(&before, &instance).unwrap();
        let names: Vec<_> = fs::read_dir(&env.platform.dest_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, [format!("{name}.lnk").as_str()]);
        assert_eq!(
            env.platform.health(&instance).unwrap(),
            InstanceHealth::Healthy
        );
    }
}

#[test]
fn data_inside_the_package_is_reported_and_not_recycled() {
    let env = env();
    let work = env.made("Work");
    assert!(!env.platform.data_locations(&work.data_dir).is_redirected());
    let cache = env.cache(package::FAMILIES[0]);
    fs::create_dir_all(&cache).unwrap();
    assert!(env.platform.data_locations(&work.data_dir).is_redirected());
    let mut shouted = work.clone();
    shouted.data_dir = PathBuf::from(work.data_dir.to_string_lossy().to_uppercase());
    assert!(
        env.platform
            .data_locations(&shouted.data_dir)
            .is_redirected()
    );
    // With and without the folder at its own path.
    assert!(env.platform.delete(&work, false).is_err());
    fs::create_dir_all(&work.data_dir).unwrap();
    assert!(env.platform.delete(&work, false).is_err());
    assert!(cache.is_dir() && work.app_path.is_file());
}

#[test]
fn the_data_is_where_the_package_that_starts_it_writes() {
    let env = env();
    let work = env.made("Work");
    let [site, store] = package::FAMILIES;
    let both = env.root.join("WindowsApps");
    fs::create_dir_all(both.join("AnthropicPBC.Claude_1.0.0.0_x64__fnn82j28hfe8t")).unwrap();
    for family in package::FAMILIES {
        fs::create_dir_all(env.cache(family)).unwrap();
    }
    for (family, other) in [(site, store), (store, site)] {
        let platform = env.platform.clone();
        let platform = platform.preferred_family(Some(family.to_owned()));
        let data = platform.data_locations(&work.data_dir);
        assert_eq!(data.logical, work.data_dir);
        assert_eq!(data.physical, env.cache(family));
        assert_eq!(data.elsewhere, [env.cache(other)]);
    }

    // What only the other edition wrote is not what this one uses, but it is not forgotten or recycled either.
    fs::remove_dir_all(env.cache(site)).unwrap();
    let data = env.platform.data_locations(&work.data_dir);
    assert!(!data.is_redirected() && !data.is_usable() && data.exists());
    assert!(env.platform.delete(&work, false).is_err());
    fs::create_dir_all(&work.data_dir).unwrap();
    assert!(env.platform.delete(&work, false).is_err());
    assert!(work.data_dir.is_dir() && work.app_path.is_file());

    // Without any package, what is left is found.
    fs::remove_dir_all(&both).unwrap();
    let data = env.platform.data_locations(&work.data_dir);
    assert_eq!(data.physical, env.cache(store));
}

#[test]
fn without_claude_there_is_no_base() {
    let env = env();
    assert_eq!(env.platform.base_version().unwrap().as_str(), "1.2.3.0");
    fs::remove_dir_all(env.root.join("WindowsApps")).unwrap();
    assert!(matches!(
        env.platform.discover_base(),
        Err(Error::BaseAppNotFound)
    ));
}

#[test]
fn a_selected_package_is_found_again_after_an_update() {
    let env = env();
    let root = env.root.join("WindowsApps");
    let store = root.join("AnthropicPBC.Claude_1.0.0.0_x64__fnn82j28hfe8t");
    fs::create_dir_all(store.join("app")).unwrap();
    let picked = env
        .platform
        .validate_base(&store.join(r"app\Claude.exe"))
        .unwrap();
    assert_eq!(picked.path, store);
    let platform = env.platform.clone().preferred_family(picked.package_family);
    fs::remove_dir_all(&store).unwrap();
    fs::create_dir_all(root.join("AnthropicPBC.Claude_1.1.0.0_x64__fnn82j28hfe8t")).unwrap();
    assert_eq!(platform.base_version().unwrap().as_str(), "1.1.0.0");
    assert!(platform.validate_base(&env.root).is_err());
}

#[test]
fn a_test_backend_stays_below_its_root() {
    let env = env();
    let mut work = env.add("Work");
    work.data_dir = std::env::temp_dir().join(r"doppel-elsewhere\a\b");
    assert!(env.build(&work).is_err());
}

#[test]
fn a_test_backend_opens_only_the_fake_package_as_the_official_app() {
    let env = env();
    let base = env.platform.discover_base().unwrap();
    // The fake package has no Claude.exe: the attempt fails on that file, inside the test folder, and nothing else
    // (no alias, no activation) is tried.
    let error = env.platform.launch_official(&base).unwrap_err().to_string();
    let exe = env
        .root
        .join(r"WindowsApps\Claude_1.2.3.0_x64__pzs8sxrjxfjjc\app\Claude.exe");
    assert!(error.contains(&exe.display().to_string()), "{error}");
    fs::remove_dir_all(env.root.join("WindowsApps")).unwrap();
    assert!(matches!(
        env.platform.launch_official(&base),
        Err(Error::BaseAppNotFound)
    ));
}
