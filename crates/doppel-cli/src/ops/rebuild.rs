//! `doppel rebuild`: build an instance again from the installed Claude app.
//!
//! This is also what the instance launcher runs (`doppel rebuild <id> --launch`) when the user accepts an
//! update. The launcher exits right after starting it, so with `--launch` the instance may still be running for
//! a moment: [`rebuild`] waits for it to exit first.

use std::thread;
use std::time::{Duration, Instant};

use doppel_core::{Instance, Platform, Version};

use crate::context::Context;
use crate::error::{CliError, Result};
use crate::notify;

use super::{Progress, build_instance};

/// How long `--launch` waits for the running instance to exit before giving up.
pub const DEFAULT_WAIT: Duration = Duration::from_secs(30);
/// How often the running state is polled while waiting.
pub const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Which instances to rebuild.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selector {
    /// One instance, by id, slug or name.
    One(String),
    /// Every instance.
    All,
    /// The instances built from an older Claude than the installed one (skipped versions are ignored).
    Outdated,
}

/// How to rebuild.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebuildOptions {
    /// Open the instance afterwards. Also waits for it to exit before building, and still opens the old
    /// version if the build fails: the launcher that started the rebuild has already exited.
    pub launch: bool,
    /// Post a desktop notification with the result (for runs without a terminal).
    pub notify: bool,
    /// How long to wait for a running instance to exit (only with `launch`).
    pub wait: Duration,
    /// Polling interval of that wait.
    pub poll: Duration,
}

impl Default for RebuildOptions {
    fn default() -> Self {
        Self {
            launch: false,
            notify: false,
            wait: DEFAULT_WAIT,
            poll: POLL_INTERVAL,
        }
    }
}

/// What [`rebuild`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebuildOutcome {
    /// The instance after the rebuild.
    pub instance: Instance,
    /// The version it was built from before.
    pub previous_version: Option<Version>,
    /// Non-fatal problems of the build.
    pub warnings: Vec<String>,
    /// Whether the instance was opened.
    pub launched: bool,
}

/// The instances a [`Selector`] picks.
pub fn targets(ctx: &Context, selector: &Selector) -> Result<Vec<Instance>> {
    Ok(match selector {
        Selector::One(key) => vec![ctx.store.find(key)?],
        Selector::All => ctx.store.list()?,
        Selector::Outdated => {
            let base = ctx.require_base()?;
            ctx.store.outdated(&base.version)?
        }
    })
}

/// Waits until the instance is not running, at most `wait`. Returns whether it is stopped.
pub fn wait_until_stopped(
    platform: &dyn Platform,
    instance: &Instance,
    wait: Duration,
    poll: Duration,
) -> Result<bool> {
    let deadline = Instant::now() + wait;
    loop {
        if !platform.is_running(instance)? {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        thread::sleep(poll);
    }
}

/// Rebuilds the instance identified by `key`.
///
/// With `options.launch` the call first waits for the instance to exit, then builds, and opens it. If the build
/// fails the error is returned, but the old instance is still opened (with the launcher's update prompt skipped
/// for that one launch, so the update the user just accepted is not offered again) and, with `options.notify`,
/// the error is shown in a notification. The app is rebuilt in the folder it already lives in.
pub fn rebuild(
    ctx: &Context,
    key: &str,
    options: &RebuildOptions,
    progress: Progress<'_>,
) -> Result<RebuildOutcome> {
    let instance = ctx.store.find(key)?;
    let result = build_now(ctx, &instance, options, progress);
    match result {
        Ok((updated, warnings)) => {
            if options.notify {
                let version = updated
                    .built_from_version
                    .as_ref()
                    .map_or_else(String::new, |v| format!(" to Claude {v}"));
                ctx.notify(
                    "Doppel for Claude",
                    &format!("{} was updated{version}.", updated.name),
                );
            }
            if options.launch {
                ctx.launch(&updated)?;
            }
            Ok(RebuildOutcome {
                previous_version: instance.built_from_version,
                instance: updated,
                warnings,
                launched: options.launch,
            })
        }
        Err(error) => {
            if options.launch {
                if options.notify {
                    ctx.notify(
                        "Doppel for Claude",
                        &notify::shorten(
                            &format!("Could not update {}: {error}", instance.name),
                            200,
                        ),
                    );
                }
                // The launcher that asked for this rebuild has exited: do not leave the user without the app. The
                // old launcher would offer the same update again (and loop forever if it keeps failing), so
                // this one launch skips the prompt.
                if instance.app_path.exists() {
                    let _ = ctx.launch_skipping_update_check(&instance);
                }
            }
            Err(error)
        }
    }
}

fn build_now(
    ctx: &Context,
    instance: &Instance,
    options: &RebuildOptions,
    progress: Progress<'_>,
) -> Result<(Instance, Vec<String>)> {
    // Build where the app already lives (an instance adopted in `~/Applications` stays there).
    let platform = ctx.platform_for_instance(instance)?;
    if options.launch {
        // Still running means the launcher is on its way out; if it never stops, the build reports it.
        wait_until_stopped(platform.as_ref(), instance, options.wait, options.poll)?;
    }
    build_instance(ctx, platform.as_ref(), instance, progress)
}

/// Rebuilds several instances, one after the other, collecting each result; it keeps going after a failure.
pub fn rebuild_many(
    ctx: &Context,
    instances: &[Instance],
    progress: &mut dyn FnMut(&Instance, doppel_core::BuildStep),
) -> Vec<(Instance, Result<RebuildOutcome>)> {
    instances
        .iter()
        .map(|instance| {
            let result = rebuild(
                ctx,
                &instance.id.to_string(),
                &RebuildOptions::default(),
                &mut |step| progress(instance, step),
            );
            (instance.clone(), result)
        })
        .collect()
}

/// Turns the results of [`rebuild_many`] into an error when any failed.
pub fn all_succeeded(results: &[(Instance, Result<RebuildOutcome>)]) -> Result<()> {
    let failed = results.iter().filter(|(_, r)| r.is_err()).count();
    if failed == 0 {
        Ok(())
    } else {
        Err(CliError::BatchFailed {
            failed,
            total: results.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::create::{CreateRequest, create};
    use super::super::testing::Env;
    use super::*;
    use doppel_core::IconSpec;
    use std::path::Path;

    fn made(env: &Env, name: &str) -> Instance {
        create(
            &env.ctx,
            CreateRequest {
                name: name.to_owned(),
                icon: IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                launch: false,
            },
            &mut |_| {},
        )
        .unwrap()
        .instance
    }

    fn fast() -> RebuildOptions {
        RebuildOptions {
            wait: Duration::from_millis(200),
            poll: Duration::from_millis(5),
            ..RebuildOptions::default()
        }
    }

    #[test]
    fn rebuild_updates_the_version_and_clears_the_skipped_version() {
        let env = Env::new();
        let instance = made(&env, "Work");
        env.ctx
            .store
            .update(instance.id, |i| {
                i.built_from_version = Some(Version::parse("1.0.0").unwrap());
                i.skipped_version = Some(Version::parse("1.5.0").unwrap());
                Ok(())
            })
            .unwrap();
        let outcome = rebuild(&env.ctx, "work", &fast(), &mut |_| {}).unwrap();
        assert_eq!(outcome.previous_version.unwrap().as_str(), "1.0.0");
        assert_eq!(
            outcome.instance.built_from_version.unwrap().as_str(),
            "2.0.0"
        );
        assert_eq!(outcome.instance.skipped_version, None);
        assert!(!outcome.launched);
        assert_eq!(env.events(), ["build Work", "build Work"]);
    }

    #[test]
    fn a_delete_while_the_rebuild_waits_for_the_instance_to_quit_builds_nothing() {
        use super::super::testing::Hook;
        let env = Env::new();
        let instance = made(&env, "Work");
        env.events(); // the creation build
        env.log.lock().unwrap().events.clear();
        // The instance is still quitting; while the rebuild waits, another process deletes it for good.
        let store = env.ctx.store.clone();
        let app = instance.app_path.clone();
        let id = instance.id;
        env.log.lock().unwrap().on_poll = Some(Hook(Box::new(move || {
            store.remove(id).unwrap();
            std::fs::remove_dir_all(&app).unwrap();
        })));
        let options = RebuildOptions {
            launch: true,
            ..fast()
        };
        let err = rebuild(&env.ctx, "work", &options, &mut |_| {})
            .unwrap_err()
            .to_string();
        assert!(err.contains("was deleted"), "{err}");
        assert!(
            env.events().is_empty(),
            "no build, no launch: {:?}",
            env.events()
        );
        assert!(!instance.app_path.exists(), "no app was installed");
        assert!(env.ctx.store.list().unwrap().is_empty());
    }

    #[test]
    fn launch_waits_for_the_running_instance_then_builds_and_opens_it() {
        let env = Env::new();
        made(&env, "Work");
        env.log.lock().unwrap().running_polls = 3;
        let options = RebuildOptions {
            launch: true,
            notify: true,
            ..fast()
        };
        let outcome = rebuild(&env.ctx, "Work", &options, &mut |_| {}).unwrap();
        assert!(outcome.launched);
        assert_eq!(
            env.log.lock().unwrap().running_polls,
            0,
            "it polled until stopped"
        );
        assert_eq!(env.events(), ["build Work", "build Work", "launch Work"]);
    }

    #[test]
    fn a_failed_launch_rebuild_still_opens_the_old_instance() {
        let env = Env::new();
        made(&env, "Work");
        env.log.lock().unwrap().fail_builds = true;
        let options = RebuildOptions {
            launch: true,
            notify: true,
            ..fast()
        };
        let err = rebuild(&env.ctx, "Work", &options, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("failed on purpose"));
        let events = env.events();
        assert_eq!(
            events.last().unwrap(),
            "launch Work (skip update check)",
            "the recovery launch must not offer the same update again: {events:?}"
        );
        // Without --launch a failure does not open anything (the recovery launch is only for --launch).
        let before = env.events().len();
        assert!(rebuild(&env.ctx, "Work", &fast(), &mut |_| {}).is_err());
        assert_eq!(env.events().len(), before + 1, "only the build attempt");
    }

    #[test]
    fn a_build_records_where_the_base_app_was_found() {
        let env = Env::new();
        assert_eq!(env.ctx.settings().unwrap().resolved_base_app_path, None);
        made(&env, "Work");
        let resolved = env.ctx.settings().unwrap().resolved_base_app_path;
        assert_eq!(resolved.as_deref(), Some(Path::new("/fake/Claude.app")));
        // It is bookkeeping: the explicit setting stays untouched.
        assert_eq!(env.ctx.settings().unwrap().base_app_path, None);
    }

    #[test]
    fn rebuild_builds_in_the_folder_where_the_app_already_lives() {
        let env = Env::new();
        let instance = made(&env, "Work");
        let elsewhere = env.move_app_elsewhere(&instance);
        let outcome = rebuild(&env.ctx, "work", &fast(), &mut |_| {}).unwrap();
        assert_eq!(outcome.instance.app_path, elsewhere.join("Work.app"));
        assert!(elsewhere.join("Work.app/Contents/marker").is_file());
        assert!(
            !env.ctx.apps_dir.join("Work.app").exists(),
            "no second copy in the default apps folder"
        );
        assert_eq!(
            env.ctx.store.find("work").unwrap().app_path,
            elsewhere.join("Work.app")
        );
    }

    #[test]
    fn wait_until_stopped_gives_up_after_the_timeout() {
        let env = Env::new();
        let instance = made(&env, "Work");
        env.log.lock().unwrap().running_polls = usize::MAX;
        let stopped = wait_until_stopped(
            env.ctx.platform(),
            &instance,
            Duration::from_millis(30),
            Duration::from_millis(5),
        )
        .unwrap();
        assert!(!stopped);
    }

    #[test]
    fn selectors_pick_the_right_instances() {
        let env = Env::new();
        let old = made(&env, "Old");
        made(&env, "Fresh");
        env.ctx
            .store
            .update(old.id, |i| {
                i.built_from_version = Some(Version::parse("1.0.0").unwrap());
                Ok(())
            })
            .unwrap();
        let names = |s: Selector| -> Vec<String> {
            targets(&env.ctx, &s)
                .unwrap()
                .into_iter()
                .map(|i| i.name)
                .collect()
        };
        assert_eq!(names(Selector::All), ["Old", "Fresh"]);
        assert_eq!(names(Selector::Outdated), ["Old"]);
        assert_eq!(names(Selector::One("fresh".into())), ["Fresh"]);
        assert!(targets(&env.ctx, &Selector::One("nope".into())).is_err());
    }

    #[test]
    fn batches_continue_after_a_failure_and_report_it() {
        let env = Env::new();
        made(&env, "A");
        made(&env, "B");
        let instances = env.ctx.store.list().unwrap();
        env.log.lock().unwrap().fail_builds = true;
        let results = rebuild_many(&env.ctx, &instances, &mut |_, _| {});
        assert_eq!(results.len(), 2);
        let err = all_succeeded(&results).unwrap_err();
        assert!(matches!(
            err,
            CliError::BatchFailed {
                failed: 2,
                total: 2
            }
        ));
        env.log.lock().unwrap().fail_builds = false;
        let results = rebuild_many(&env.ctx, &instances, &mut |_, _| {});
        assert!(all_succeeded(&results).is_ok());
    }
}
