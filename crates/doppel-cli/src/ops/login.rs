//! `doppel login`: open one instance with everything that could steal its `claude://` callback closed.
//!
//! Signing in to Claude ends with a `claude://` link that macOS hands to *one* app. Any other running Claude
//! (the official one or another instance) may take it instead, so the sign-in lands in the wrong account. The
//! reliable way is to quit the others first.
//!
//! Quitting the official Claude app can interrupt the user's work, so this module only *plans*
//! ([`login_plan`]) and the caller decides when to [`login_execute`], after asking.

use std::path::PathBuf;

use doppel_core::{IconSpec, Instance};

use crate::context::Context;
use crate::error::Result;
use crate::inspect::OFFICIAL_BUNDLE_ID;

/// One running app that will be quit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuitItem {
    /// Human-readable name ("Work" or "Claude (official app)").
    pub label: String,
    /// Whether it is the official Claude app.
    pub official: bool,
    /// The app, as an [`Instance`]-shaped value the backend can quit.
    pub instance: Instance,
}

/// What `login` would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginPlan {
    /// The instance to open.
    pub target: Instance,
    /// The running apps to quit first (empty when none is running).
    pub to_quit: Vec<QuitItem>,
}

/// What [`login_execute`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginOutcome {
    /// Labels of the apps that were quit.
    pub quit: Vec<String>,
    /// The instance that was opened.
    pub target: Instance,
}

/// A stand-in [`Instance`] for the official app, so the backend can ask it to quit.
fn official_stub(app_path: PathBuf) -> Instance {
    Instance {
        id: uuid::Uuid::nil(),
        slug: "official".to_owned(),
        name: "Claude".to_owned(),
        bundle_id: OFFICIAL_BUNDLE_ID.to_owned(),
        app_path,
        data_dir: PathBuf::new(),
        icon: IconSpec::default(),
        update_check: false,
        skipped_version: None,
        built_from_version: None,
        claude_config_dir: None,
        created_at: chrono::Utc::now(),
    }
}

/// Works out which running apps `login` would quit: every other Doppel instance that is running, plus the
/// official Claude app when it is running. Nothing is changed.
pub fn login_plan(ctx: &Context, key: &str) -> Result<LoginPlan> {
    let target = ctx.store.find(key)?;
    let platform = ctx.platform();
    let mut to_quit = Vec::new();
    for other in ctx.store.list()? {
        if other.id != target.id && platform.is_running(&other)? {
            to_quit.push(QuitItem {
                label: other.name.clone(),
                official: false,
                instance: other,
            });
        }
    }
    if let Ok(base) = platform.discover_base() {
        let stub = official_stub(base.path);
        if platform.is_running(&stub)? {
            to_quit.push(QuitItem {
                label: "Claude (official app)".to_owned(),
                official: true,
                instance: stub,
            });
        }
    }
    Ok(LoginPlan { target, to_quit })
}

/// Quits the apps of the plan and opens the target. Call it only after the user confirmed the plan.
pub fn login_execute(ctx: &Context, plan: &LoginPlan) -> Result<LoginOutcome> {
    let mut quit = Vec::new();
    for item in &plan.to_quit {
        ctx.quit(&item.instance)?;
        quit.push(item.label.clone());
    }
    ctx.launch(&plan.target)?;
    Ok(LoginOutcome {
        quit,
        target: plan.target.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::create::{CreateRequest, create};
    use super::super::testing::Env;
    use super::*;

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

    #[test]
    fn nothing_is_quit_when_nothing_else_is_running() {
        let env = Env::new();
        made(&env, "Work");
        let plan = login_plan(&env.ctx, "work").unwrap();
        assert!(plan.to_quit.is_empty());
        let outcome = login_execute(&env.ctx, &plan).unwrap();
        assert!(outcome.quit.is_empty());
        assert_eq!(env.events(), ["build Work", "launch Work"]);
    }

    #[test]
    fn running_instances_and_the_official_app_are_listed_but_not_the_target() {
        let env = Env::new();
        let work = made(&env, "Work");
        let other = made(&env, "Other");
        made(&env, "Idle");
        env.log.lock().unwrap().running = vec![
            work.app_path.clone(),
            other.app_path.clone(),
            PathBuf::from("/fake/Claude.app"),
        ];
        let plan = login_plan(&env.ctx, "Work").unwrap();
        let labels: Vec<_> = plan.to_quit.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Other", "Claude (official app)"]);
        assert!(plan.to_quit[1].official);
        assert_eq!(plan.target.name, "Work");
        // Planning changed nothing.
        assert!(env.events().iter().all(|e| !e.starts_with("quit")));

        let outcome = login_execute(&env.ctx, &plan).unwrap();
        assert_eq!(outcome.quit, ["Other", "Claude (official app)"]);
        let events = env.events();
        assert_eq!(
            events[events.len() - 3..],
            ["quit Other", "quit Claude", "launch Work"]
        );
    }

    #[test]
    fn an_unknown_instance_is_an_error() {
        let env = Env::new();
        assert!(login_plan(&env.ctx, "nope").is_err());
    }
}
