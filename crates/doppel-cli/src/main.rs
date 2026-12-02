//! `doppel`: headless command-line interface for Doppel for Claude. Subcommands land in a later milestone.

use clap::Parser;

/// Manage multiple isolated instances of the Claude Desktop app.
#[derive(Debug, Parser)]
#[command(name = "doppel", version, about)]
struct Cli {}

fn main() {
    let _cli = Cli::parse();
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
