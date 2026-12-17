mod cli;
mod commands;
mod db;
mod encryption;
mod keychain;
mod logging;
mod service;
mod totp;
mod tui;
mod utils;

#[cfg(test)]
mod tests;

use anyhow::Result;
use clap::Parser;
use cli::{Cli, Commands as CliCommand};
use commands::Commands;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    if should_migrate_legacy_data(&cli) {
        utils::migrate_legacy_data_dir()?;
    }

    if !matches!(cli.command.as_ref(), Some(CliCommand::Uninstall { .. })) {
        logging::init();
    }

    if should_auto_install(&cli) {
        service::ensure_service_installed().await?;
    }
    Commands::run(cli).await
}

fn should_migrate_legacy_data(cli: &Cli) -> bool {
    !matches!(cli.command.as_ref(), Some(CliCommand::Uninstall { .. }))
}

fn should_auto_install(cli: &Cli) -> bool {
    !matches!(
        cli.command.as_ref(),
        Some(
            CliCommand::Install
                | CliCommand::Init
                | CliCommand::Uninstall { .. }
                | CliCommand::Source { .. }
                | CliCommand::Service { .. }
        )
    )
}
