mod cli;
mod commands;
mod db;
mod encryption;
mod keychain;
mod tui;
mod service;
mod utils;

use anyhow::Result;
use clap::Parser;
use cli::{Cli, Commands};

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    Commands::run(cli).await
}
