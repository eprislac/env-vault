use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "envault")]
#[command(about = "A local HashiCorp-Vault-style tool for encrypted secrets")]
#[command(version = "0.1.0")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Initialize envault
    Init,

    /// Get a secret
    Get {
        /// Name of the secret
        name: String,
    },

    /// Set a secret
    Set {
        /// Name of the secret
        name: String,
        /// Value of the secret (optional, will prompt if not provided)
        value: Option<String>,
    },

    /// Delete a secret
    Delete {
        /// Name of the secret
        name: String,
    },

    /// List all secrets
    List,

    /// Reset keychain entry
    Reset,

    /// Start/stop the service
    Service {
        #[command(subcommand)]
        action: ServiceCommands,
    },

    /// Source shell commands
    Source {
        /// Shell type (bash, zsh, fish)
        shell: Option<String>,
    },

    /// Run TUI mode
    Tui,
}

#[derive(Subcommand)]
pub enum ServiceCommands {
    /// Start the service
    Start,
    /// Stop the service
    Stop,
    /// Check service status
    Status,
}
