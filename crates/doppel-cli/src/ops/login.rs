//! `doppel login`: open one instance with everything that could steal its `claude://` callback closed.
//!
//! Signing in to Claude ends with a `claude://` link that macOS hands to *one* app. Any other running Claude
//! (the official one or another instance) may take it instead, so the sign-in lands in the wrong account. The
//! reliable way is to quit the others first.
//!
//! On Windows the link always reaches the official app, so quitting others would not help: nothing is quit
//! ([`LoginMode::PasteLink`]) and the user signs in with an e-mail code, or pastes the link.
//!
//! Quitting the official Claude app can interrupt the user's work, so this module only *plans*
//! ([`login_plan`]) and the caller decides when to [`login_execute`], after asking.

use doppel_core::{BaseApp, Instance, LoginLink, LoginMode};

use crate::context::Context;
use crate::error::Result;

/// One running app that will be quit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuitItem {
    /// Human-readable name ("Work" or "Claude (official app)").
    pub label: String,
    /// What is quit.
    pub target: QuitTarget,
}

impl QuitItem {
    /// Whether it is the official Claude app.
    #[must_use]
    pub fn official(&self) -> bool {
        matches!(self.target, QuitTarget::Official(_))
    }
}

/// An app to quit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuitTarget {
    /// Another Doppel instance.
    Instance(Box<Instance>),
    /// The official Claude app.
    Official(BaseApp),
}

/// What `login` would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginPlan {
    /// How the sign-in works here.
    pub mode: LoginMode,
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

/// Works out which running apps `login` would quit: every other Doppel instance that is running, plus the
/// official Claude app when it is running. Nothing is changed.
pub fn login_plan(ctx: &Context, key: &str) -> Result<LoginPlan> {
    let target = ctx.store.find(key)?;
    let platform = ctx.platform();
    let mode = platform.login_mode();
    let mut to_quit = Vec::new();
    if mode == LoginMode::PasteLink {
        return Ok(LoginPlan {
            mode,
            target,
            to_quit,
        });
    }
    for other in ctx.store.list()? {
        if other.id != target.id && platform.is_running(&other)? {
            to_quit.push(QuitItem {
                label: other.name.clone(),
                target: QuitTarget::Instance(Box::new(other)),
            });
        }
    }
    if let Ok(base) = platform.discover_base() {
        if platform.is_official_running(&base)? {
            to_quit.push(QuitItem {
                label: "Claude (official app)".to_owned(),
                target: QuitTarget::Official(base),
            });
        }
    }
    Ok(LoginPlan {
        mode,
        target,
        to_quit,
    })
}

/// Quits the apps of the plan and opens the target. Call it only after the user confirmed the plan.
pub fn login_execute(ctx: &Context, plan: &LoginPlan) -> Result<LoginOutcome> {
    let mut quit = Vec::new();
    for item in &plan.to_quit {
        match &item.target {
            QuitTarget::Instance(instance) => ctx.quit(instance)?,
            QuitTarget::Official(base) => ctx.quit_official(base)?,
        }
        quit.push(item.label.clone());
    }
    ctx.launch(&plan.target)?;
    Ok(LoginOutcome {
        quit,
        target: plan.target.clone(),
    })
}

/// Hands a pasted sign-in link to an instance. The link is never printed, stored or logged.
pub fn paste_link(ctx: &Context, key: &str, text: &str) -> Result<Instance> {
    let target = ctx.store.find(key)?;
    if ctx.platform().login_mode() != LoginMode::PasteLink {
        return Err(doppel_core::Error::Unsupported(
            "pasting a sign-in link on this system".to_owned(),
        )
        .into());
    }
    let link = LoginLink::parse(text)?;
    ctx.open_link(&target, &link)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::super::create::{CreateRequest, create};
    use super::super::testing::Env;
    use super::*;
    use doppel_core::IconSpec;
    use std::path::PathBuf;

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
    fn a_pasted_link_reaches_only_its_instance() {
        let env = Env::new();
        made(&env, "Work");
        assert!(
            paste_link(&env.ctx, "work", "claude://x").is_err(),
            "copies do not need it"
        );
        env.log.lock().unwrap().package_family = Some("Claude_x".to_owned());
        assert!(paste_link(&env.ctx, "work", "https://x").is_err());
        assert!(paste_link(&env.ctx, "other", "claude://x").is_err());
        paste_link(&env.ctx, "work", " claude://login?code=1 ").unwrap();
        assert_eq!(
            env.events(),
            ["build Work", "link Work claude://login?code=1"]
        );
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
        assert!(plan.to_quit[1].official());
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
    fn nothing_is_quit_where_the_link_is_pasted() {
        let env = Env::new();
        let work = made(&env, "Work");
        let other = made(&env, "Other");
        let mut log = env.log.lock().unwrap();
        log.package_family = Some("Claude_x".to_owned());
        log.running = vec![work.app_path, other.app_path, "/fake/Claude.app".into()];
        drop(log);
        let plan = login_plan(&env.ctx, "work").unwrap();
        assert_eq!(plan.mode, LoginMode::PasteLink);
        assert!(plan.to_quit.is_empty());
        login_execute(&env.ctx, &plan).unwrap();
        assert!(env.events().iter().all(|e| !e.starts_with("quit")));
        assert_eq!(env.events().last().unwrap(), "launch Work");
    }

    #[test]
    fn an_unknown_instance_is_an_error() {
        let env = Env::new();
        assert!(login_plan(&env.ctx, "nope").is_err());
    }
}
