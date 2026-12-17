use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(name = "env-vault")]
#[command(about = "A local HashiCorp-Vault-style tool for encrypted secrets")]
#[command(version = "0.1.0")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Initialize env-vault and install its login service
    Install,

    /// Initialize env-vault
    Init,

    /// Get a secret (non-interactive)
    Get {
        /// Name of the secret
        name: String,
    },

    /// Set a secret (non-interactive)
    Set {
        /// Name of the secret
        name: String,
        /// Value of the secret (optional, will prompt if not provided)
        value: Option<String>,
    },

    /// Delete a secret (non-interactive)
    Delete {
        /// Name of the secret
        name: String,
    },

    /// List all secrets (non-interactive)
    List,

    /// Delete the encryption key; existing secrets will become unreadable
    Reset,

    /// Remove env-vault data, Keychain entries, and login services
    Uninstall {
        /// Do not prompt before permanently deleting env-vault data
        #[arg(long)]
        yes: bool,
    },

    /// Start/stop the service
    Service {
        #[command(subcommand)]
        action: ServiceCommands,
    },

    /// Print helper functions for the current shell
    Source {
        /// Shell type (bash, zsh, fish; defaults to $SHELL)
        shell: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum ServiceCommands {
    /// Start the service
    Start {
        /// Daemonize the service (run in background)
        #[arg(short, long)]
        daemon: bool,
    },
    /// Stop the service
    Stop,
    /// Check service status
    Status,
}
