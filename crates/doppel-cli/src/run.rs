//! Runs a parsed command line: calls the operations and prints the results.

use std::io::{self, BufRead, IsTerminal, Write};

use doppel_core::{BuildStep, LoginMode};

use crate::args::{
    AdoptArgs, Cli, Command, CreateArgs, DeleteArgs, EditArgs, IconArgs, InstanceArg, KeptArg,
    LoginArgs, RebuildArgs, RestoreArgs, SettingsCommand, SigningCommand, SigningSetupArgs,
};
use crate::context::Context;
use crate::error::{CliError, EXIT_FAILURE, Result};
use crate::icon::{self, IconChoice};
use crate::ops::edit::{BadgeChange, ConfigDirChange, EditRequest};
use crate::ops::rebuild::{RebuildOptions, Selector};
use crate::ops::{
    self, adopt, create, delete, doctor, edit, list, login, rebuild, restore, settings, signing,
};
use crate::render;

/// Runs the command. Returns the process exit code on success (`0`, or `1` for a report that found problems,
/// after printing it).
pub fn run(cli: Cli) -> Result<u8> {
    let ctx = Context::open(cli.global.options())?;
    match cli.command {
        Command::List(args) if args.kept => cmd_list_kept(&ctx, args.json),
        Command::List(args) => cmd_list(&ctx, args.json),
        Command::Create(args) => cmd_create(&ctx, args),
        Command::Edit(args) => cmd_edit(&ctx, args),
        Command::Rebuild(args) => cmd_rebuild(&ctx, &args),
        Command::Delete(args) => cmd_delete(&ctx, &args),
        Command::Adopt(args) => cmd_adopt(&ctx, &args),
        Command::Restore(args) => cmd_restore(&ctx, &args),
        Command::Forget(args) => cmd_forget(&ctx, &args),
        Command::Open(args) => cmd_open(&ctx, &args),
        Command::Quit(args) => cmd_quit(&ctx, &args),
        Command::Login(args) => cmd_login(&ctx, &args),
        Command::Doctor(args) => cmd_doctor(&ctx, args.json),
        Command::Signing { action } => cmd_signing(&ctx, action),
        Command::Settings { action } => cmd_settings(&ctx, action),
    }
}

/// Prints each build step to stderr when it is a terminal; silent otherwise.
fn progress_printer() -> impl FnMut(BuildStep) {
    let show = io::stderr().is_terminal();
    move |step| {
        if show && step != BuildStep::Done {
            eprintln!(
                "[{}/{}] {}",
                step.index() + 1,
                BuildStep::ALL.len() - 1,
                step.label()
            );
        }
    }
}

fn print_warnings(warnings: &[String]) {
    for warning in warnings {
        eprintln!("warning: {warning}");
    }
}

/// Asks a yes/no question (default no). With `assume_yes` it does not ask; without a terminal it refuses.
fn confirm(question: &str, assume_yes: bool) -> Result<bool> {
    if assume_yes {
        return Ok(true);
    }
    if !io::stdin().is_terminal() {
        return Err(CliError::invalid(
            "this needs your confirmation but there is no terminal; run it again with --yes",
        ));
    }
    eprint!("{question} [y/N] ");
    let _ = io::stderr().flush();
    let mut answer = String::new();
    io::stdin()
        .lock()
        .read_line(&mut answer)
        .map_err(|e| CliError::invalid(format!("cannot read the answer: {e}")))?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_json::to_string_pretty(value)
        .map_err(|e| CliError::invalid(format!("cannot format the output: {e}")))
}

// ---------------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------------

fn cmd_list(ctx: &Context, json: bool) -> Result<u8> {
    let report = list::list(ctx)?;
    if json {
        println!("{}", to_json(&report.entries)?);
    } else {
        println!("{}", render::list(&report));
        if report.base_version.is_none() {
            eprintln!("note: {}", crate::error::BASE_MISSING_MESSAGE);
        }
    }
    Ok(0)
}

fn cmd_list_kept(ctx: &Context, json: bool) -> Result<u8> {
    let entries = restore::kept(ctx)?;
    if json {
        println!("{}", to_json(&entries)?);
    } else {
        println!("{}", render::kept(&entries));
    }
    Ok(0)
}

/// The icon choice of `create`/`edit`: a preset, two colors or an image, or none.
fn icon_choice(args: &IconArgs) -> Result<Option<IconChoice>> {
    if let Some(id) = &args.preset {
        return Ok(Some(IconChoice::Colors(icon::preset_colors(id)?)));
    }
    if let (Some(bg), Some(star)) = (&args.bg, &args.star) {
        return Ok(Some(IconChoice::Colors(icon::colors_from_hex(bg, star)?)));
    }
    if let Some(path) = &args.custom_icon {
        return Ok(Some(IconChoice::Image(ops::expand_path(path)?)));
    }
    Ok(None)
}

fn cmd_create(ctx: &Context, args: CreateArgs) -> Result<u8> {
    let choice = icon_choice(&args.icon)?;
    let badge = args
        .badge
        .as_deref()
        .map(icon::validate_badge)
        .transpose()?;
    let spec = match &choice {
        Some(choice) => icon::spec_from(choice, badge),
        None => doppel_core::IconSpec {
            badge,
            ..doppel_core::IconSpec::default()
        },
    };
    let request = create::CreateRequest {
        name: args.name,
        icon: spec,
        update_check: args.no_update_check.then_some(false),
        claude_config_dir: args.claude_config_dir,
        launch: args.launch,
    };
    let outcome = create::create(ctx, request, &mut progress_printer())?;
    print_warnings(&outcome.warnings);
    let instance = &outcome.instance;
    println!("Created {:?} (slug {}).", instance.name, instance.slug);
    println!("  app:   {}", instance.app_path.display());
    println!("  data:  {}", instance.data_dir.display());
    if let Some(version) = &instance.built_from_version {
        println!("  built from Claude {version}");
    }
    if !outcome.launched {
        println!(
            "Open it with `doppel open {slug}`. To sign in, run `doppel login {slug}`{note}.",
            slug = instance.slug,
            note = match ctx.platform().login_mode() {
                LoginMode::QuitOthers => " (it closes the other Claude apps first)",
                LoginMode::PasteLink => "",
            }
        );
    }
    Ok(0)
}

fn cmd_edit(ctx: &Context, args: EditArgs) -> Result<u8> {
    let badge = if args.no_badge {
        BadgeChange::Clear
    } else {
        args.badge.map_or(BadgeChange::Keep, BadgeChange::Set)
    };
    let claude_config_dir = if args.no_claude_config_dir {
        ConfigDirChange::Clear
    } else {
        args.claude_config_dir
            .map_or(ConfigDirChange::Keep, ConfigDirChange::Set)
    };
    let request = EditRequest {
        name: args.name,
        icon: icon_choice(&args.icon)?,
        badge,
        update_check: args.update_check.map(crate::args::OnOff::as_bool),
        claude_config_dir,
    };
    let outcome = edit::edit(ctx, &args.instance, request, &mut progress_printer())?;
    print_warnings(&outcome.warnings);
    let instance = &outcome.instance;
    if outcome.rebuilt {
        println!(
            "Updated and rebuilt {:?}: {}",
            instance.name,
            instance.app_path.display()
        );
    } else {
        println!("Updated {:?} (no rebuild needed).", instance.name);
    }
    Ok(0)
}

fn cmd_rebuild(ctx: &Context, args: &RebuildArgs) -> Result<u8> {
    let selector = if args.all {
        Selector::All
    } else if args.outdated {
        Selector::Outdated
    } else {
        Selector::One(args.instance.clone().unwrap_or_default())
    };

    if let Selector::One(key) = &selector {
        let options = RebuildOptions {
            launch: args.launch,
            // The launcher starts us without a terminal; the user is not looking at stdout then.
            notify: args.launch && !io::stdin().is_terminal() && !io::stdout().is_terminal(),
            ..RebuildOptions::default()
        };
        let outcome = rebuild::rebuild(ctx, key, &options, &mut progress_printer())?;
        print_warnings(&outcome.warnings);
        println!(
            "Rebuilt {:?}: Claude {} -> {}.",
            outcome.instance.name,
            outcome
                .previous_version
                .as_ref()
                .map_or_else(|| "?".to_owned(), ToString::to_string),
            outcome
                .instance
                .built_from_version
                .as_ref()
                .map_or_else(|| "?".to_owned(), ToString::to_string),
        );
        return Ok(0);
    }

    let instances = rebuild::targets(ctx, &selector)?;
    if instances.is_empty() {
        println!("Nothing to rebuild: every instance is up to date.");
        return Ok(0);
    }
    ctx.require_base()?;
    let show = io::stderr().is_terminal();
    let results = rebuild::rebuild_many(ctx, &instances, &mut |instance, step| {
        if show && step != BuildStep::Done {
            eprintln!("[{}] {}", instance.name, step.label());
        }
    });
    for (instance, result) in &results {
        match result {
            Ok(outcome) => {
                print_warnings(&outcome.warnings);
                println!("Rebuilt {:?}.", instance.name);
            }
            Err(error) => eprintln!("error: could not rebuild {:?}: {error}", instance.name),
        }
    }
    if rebuild::all_succeeded(&results).is_err() {
        return Ok(EXIT_FAILURE);
    }
    Ok(0)
}

fn cmd_delete(ctx: &Context, args: &DeleteArgs) -> Result<u8> {
    let instance = ctx.store.find(&args.instance)?;
    let what = if args.keep_data {
        "the app (the data directory is kept)"
    } else {
        "the app and its data directory (your login and chats)"
    };
    if !confirm(
        &format!("Move {what} of {:?} to the Trash?", instance.name),
        args.yes,
    )? {
        return Err(CliError::Cancelled);
    }
    let outcome = delete::delete(ctx, &args.instance, args.keep_data)?;
    print_warnings(&outcome.warnings);
    println!(
        "Deleted {:?}{}.",
        outcome.instance.name,
        if outcome.data_kept {
            format!(" (data kept at {})", outcome.instance.data_dir.display())
        } else {
            String::new()
        }
    );
    if outcome.kept_profile.is_some() {
        println!(
            "Bring it back with the same login and permissions: `doppel restore {}`.",
            outcome.instance.id
        );
    }
    Ok(0)
}

fn cmd_restore(ctx: &Context, args: &RestoreArgs) -> Result<u8> {
    let outcome = restore::restore(
        ctx,
        &args.instance,
        args.name.as_deref(),
        &mut progress_printer(),
    )?;
    print_warnings(&outcome.warnings);
    let instance = &outcome.instance;
    println!("Restored {:?} (slug {}).", instance.name, instance.slug);
    println!("  app:   {}", instance.app_path.display());
    println!("  data:  {} (unchanged)", instance.data_dir.display());
    println!("  bundle id kept: {}", instance.bundle_id);
    Ok(0)
}

fn cmd_forget(ctx: &Context, args: &KeptArg) -> Result<u8> {
    let profile = restore::forget(ctx, &args.instance)?;
    println!("Forgot {:?}; it can no longer be restored.", profile.name);
    println!(
        "Its data folder was not touched and is still at {} (if it exists). Move it to the Trash yourself if you do not need it.",
        profile.data_dir.display()
    );
    Ok(0)
}

fn cmd_adopt(ctx: &Context, args: &AdoptArgs) -> Result<u8> {
    let outcome = adopt::adopt(
        ctx,
        &args.app,
        args.name.as_deref(),
        &mut progress_printer(),
    )?;
    print_warnings(&outcome.warnings);
    let instance = &outcome.instance;
    println!("Adopted {:?} (slug {}).", instance.name, instance.slug);
    println!("  app:   {}", instance.app_path.display());
    println!("  data:  {} (unchanged)", instance.data_dir.display());
    println!("  bundle id kept: {}", instance.bundle_id);
    Ok(0)
}

fn cmd_open(ctx: &Context, args: &InstanceArg) -> Result<u8> {
    let instance = ctx.store.find(&args.instance)?;
    ctx.launch(&instance)?;
    if !ctx.dry_run {
        println!("Opening {:?}.", instance.name);
    }
    Ok(0)
}

fn cmd_quit(ctx: &Context, args: &InstanceArg) -> Result<u8> {
    let instance = ctx.store.find(&args.instance)?;
    ctx.quit(&instance)?;
    if !ctx.dry_run {
        println!("{:?} is not running.", instance.name);
    }
    Ok(0)
}

/// Reads the pasted sign-in link: one line, so the user only has to press Enter.
fn read_link() -> Result<String> {
    use std::io::{BufRead, Read};
    const LIMIT: u64 = 16 * 1024;
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .take(LIMIT)
        .read_line(&mut line)
        .map_err(|_| CliError::invalid("cannot read the sign-in link from standard input"))?;
    Ok(line)
}

fn cmd_login(ctx: &Context, args: &LoginArgs) -> Result<u8> {
    if args.paste {
        if std::io::stdin().is_terminal() {
            println!("Paste the sign-in link (claude://…) and press Enter:");
        }
        let target = login::paste_link(ctx, &args.instance, &read_link()?)?;
        if !ctx.dry_run {
            println!("The link was handed to {:?}.", target.name);
        }
        return Ok(0);
    }
    let plan = login::login_plan(ctx, &args.instance)?;
    if !plan.to_quit.is_empty() {
        println!(
            "To sign in to {:?}, these running apps have to be quit first, so the sign-in link reaches the right one:",
            plan.target.name
        );
        for item in &plan.to_quit {
            println!("  - {}", item.label);
        }
        if plan.to_quit.iter().any(login::QuitItem::official) {
            println!(
                "Quitting the official Claude app ends its current session; save your work there first."
            );
        }
        if !confirm("Quit them and continue?", args.yes)? {
            return Err(CliError::Cancelled);
        }
    }
    let outcome = login::login_execute(ctx, &plan)?;
    if !ctx.dry_run {
        println!("Opening {:?}.", outcome.target.name);
    }
    if plan.mode == LoginMode::PasteLink {
        println!(
            "Sign in with the code sent by e-mail. If the sign-in ends in your browser instead, copy the claude:// link it offers and run `doppel login {} --paste`.",
            plan.target.slug
        );
    }
    if !outcome.quit.is_empty() {
        println!("When you are signed in you can open the other Claude apps again.");
    }
    Ok(0)
}

fn cmd_doctor(ctx: &Context, json: bool) -> Result<u8> {
    let report = doctor::doctor(ctx)?;
    if json {
        println!("{}", to_json(&report)?);
    } else {
        println!("{}", render::doctor(&report));
    }
    Ok(if report.ok() { 0 } else { EXIT_FAILURE })
}

fn cmd_settings(ctx: &Context, action: SettingsCommand) -> Result<u8> {
    match action {
        SettingsCommand::Get(args) => {
            let view = settings::get(ctx)?;
            if args.json {
                println!("{}", to_json(&view)?);
            } else {
                println!("{}", render::settings(&view));
            }
        }
        SettingsCommand::Set { key, value } => {
            let view = settings::set(ctx, &key, &value)?;
            println!("{}", render::settings(&view));
        }
    }
    Ok(0)
}

fn cmd_signing(ctx: &Context, action: SigningCommand) -> Result<u8> {
    match action {
        SigningCommand::Status(args) => {
            let view = signing::status(ctx)?;
            if args.json {
                println!("{}", to_json(&view)?);
            } else {
                println!("{}", render::signing(&view));
            }
            Ok(0)
        }
        SigningCommand::Setup(args) => cmd_signing_setup(ctx, &args),
        SigningCommand::Use { choice } => {
            let view = signing::use_choice(ctx, &choice)?;
            println!("{}", render::settings(&view));
            let status = signing::status(ctx)?;
            if let Some(note) = status.note {
                eprintln!("note: {note}");
            }
            Ok(0)
        }
    }
}

fn cmd_signing_setup(ctx: &Context, args: &SigningSetupArgs) -> Result<u8> {
    use doppel_core::{LocalSigningAction, LocalSigningStatus};

    let current = ctx.platform().local_signing_status()?;
    if !signing::setup_needed(&current, args.renew) {
        println!(
            "Doppel Local Signing is already set up: {}.",
            render::local_signing_line(&current)
        );
        return Ok(0);
    }
    let explanation = match &current {
        LocalSigningStatus::Untrusted { .. } => {
            "The \"Doppel Local Signing\" certificate is in your login keychain but macOS does not trust it for code signing. \
             Doppel will add that trust again and keep the certificate, so the privacy permissions you already granted stay valid. \
             macOS will ask for your password once."
        }
        LocalSigningStatus::Expiring { .. } => {
            "The \"Doppel Local Signing\" certificate is expiring or has expired. Doppel will create a new one in your login keychain and trust it for code signing. \
             Instances signed with the old one have a different identity, so macOS will ask again for the privacy permissions you granted them (Screen Recording, Accessibility, ...). \
             macOS will ask for your password once."
        }
        _ => {
            "A certificate named \"Doppel Local Signing\" will be created in your login keychain and trusted for code signing. \
             It is generated on this Mac, never leaves it, and is the stable identity that lets macOS keep the privacy permissions of your instances between rebuilds. \
             macOS will ask for your password once."
        }
    };
    println!("{explanation}");
    if !confirm("Continue?", args.yes)? {
        return Err(CliError::Cancelled);
    }
    if ctx.dry_run {
        println!("dry-run: set up Doppel Local Signing");
        return Ok(0);
    }
    let outcome = signing::setup(ctx, args.renew)?;
    println!(
        "{}",
        match outcome.action {
            LocalSigningAction::Created => "Created the Doppel Local Signing certificate.",
            LocalSigningAction::TrustRepaired => "Added the trust for code signing again.",
            LocalSigningAction::Renewed =>
                "Created a new Doppel Local Signing certificate. Grant the privacy permissions to your instances again.",
            LocalSigningAction::AlreadyReady => "Nothing to do.",
        }
    );
    println!(
        "Doppel Local Signing: {}.",
        render::local_signing_line(&outcome.status)
    );
    Ok(0)
}
