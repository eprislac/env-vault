mod cli;
mod commands;
mod db;
mod encryption;
mod keychain;
mod legacy_service;
mod logging;
mod totp;
mod tui;
mod update_check;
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
    let uninstalling = matches!(cli.command.as_ref(), Some(CliCommand::Uninstall { .. }));
    if !uninstalling {
        legacy_service::cleanup_legacy_service().await?;
    }

    if should_migrate_legacy_data(&cli) {
        utils::migrate_legacy_data_dir()?;
    }

    if !uninstalling {
        logging::init();
    }

    Commands::run(cli).await
}

fn should_migrate_legacy_data(cli: &Cli) -> bool {
    !matches!(cli.command.as_ref(), Some(CliCommand::Uninstall { .. }))
}
