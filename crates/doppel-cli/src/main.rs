//! `doppel`: headless command-line interface for Doppel for Claude. The logic lives in the `doppel_cli` library.

use std::process::ExitCode;

use clap::Parser;
use doppel_cli::args::Cli;
use doppel_cli::error::CliError;

fn run() -> anyhow::Result<u8> {
    let cli = Cli::parse();
    Ok(doppel_cli::run::run(cli)?)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            match error.downcast_ref::<CliError>() {
                Some(CliError::BaseMissing) => eprintln!("{error}"),
                _ => eprintln!("error: {error:#}"),
            }
            ExitCode::from(
                error
                    .downcast_ref::<CliError>()
                    .map_or(doppel_cli::EXIT_FAILURE, CliError::exit_code),
            )
        }
    }
}
