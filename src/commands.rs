use anyhow::Result;

use crate::cli::Commands as CliCommands;
use crate::utils::get_data_dir;

pub use crate::cli::Commands;

impl Commands {
    pub async fn run(cli: crate::cli::Cli) -> Result<()> {
        match cli.command {
            Some(CliCommands::Install) => Self::install().await,
            Some(CliCommands::Init) => Self::init().await,
            Some(CliCommands::Get { name }) => Self::get(name).await,
            Some(CliCommands::Set { name, value }) => Self::set(name, value).await,
            Some(CliCommands::Delete { name }) => Self::delete(name).await,
            Some(CliCommands::List) => Self::list().await,
            Some(CliCommands::Reset) => Self::reset().await,
            Some(CliCommands::Uninstall { yes }) => Self::uninstall(yes).await,
            Some(CliCommands::Service { action }) => match action {
                crate::cli::ServiceCommands::Start { daemon } => Self::start_service(daemon).await,
                crate::cli::ServiceCommands::Stop => Self::stop_service().await,
                crate::cli::ServiceCommands::Status => Self::service_status().await,
            },
            Some(CliCommands::Source { shell }) => Self::source(shell).await,
            None => {
                // Default to TUI mode
                Self::run_tui().await
            }
        }
    }

    pub async fn init() -> Result<()> {
        let data_dir = get_data_dir();

        // Create data directory
        std::fs::create_dir_all(&data_dir)?;

        // Initialize database
        crate::db::ensure_db_initialized().await?;

        // Initialize keychain entry
        crate::keychain::init_keychain()?;

        println!("Initialized env-vault at {}", data_dir.display());
        Ok(())
    }

    pub async fn install() -> Result<()> {
        #[cfg(target_os = "macos")]
        {
            Self::init().await?;
            crate::service::install_service().await?;
            println!("Env-Vault will start at login and stop at logout or restart.");
            println!("Add shell helpers with: env-vault source");
            Ok(())
        }

        #[cfg(not(target_os = "macos"))]
        {
            anyhow::bail!("The login service installer is currently supported on macOS only");
        }
    }

    pub async fn get(name: String) -> Result<()> {
        crate::db::ensure_db_initialized().await?;

        let secret = crate::db::get_secret(&name).await?;
        match secret {
            Some((encrypted_data, iv, tag, _created_at)) => {
                let key = crate::keychain::get_key()?;
                let plaintext = crate::encryption::decrypt(&encrypted_data, &iv, &tag, &key)?;
                println!("{}", plaintext);
                Ok(())
            }
            None => {
                eprintln!("Secret '{}' not found", name);
                std::process::exit(1);
            }
        }
    }

    pub async fn set(name: String, value: Option<String>) -> Result<()> {
        crate::db::ensure_db_initialized().await?;

        let value = match value {
            Some(v) => v,
            None => rpassword::prompt_password("Enter value: ")?,
        };

        let key = crate::keychain::get_key()?;
        let (encrypted_data, iv, tag) = crate::encryption::encrypt(value.as_bytes(), &key)?;

        crate::db::insert_secret(&name, &encrypted_data, &iv, &tag).await?;

        println!("Secret '{}' saved successfully", name);
        Ok(())
    }

    pub async fn delete(name: String) -> Result<()> {
        crate::db::ensure_db_initialized().await?;

        if crate::db::delete_secret(&name).await? {
            println!("Secret '{}' deleted", name);
        } else {
            eprintln!("Secret '{}' not found", name);
            std::process::exit(1);
        }
        Ok(())
    }

    pub async fn list() -> Result<()> {
        crate::db::ensure_db_initialized().await?;

        let secrets = crate::db::list_secrets().await?;
        if secrets.is_empty() {
            println!("No secrets found");
        } else {
            for (name, created_at) in secrets {
                println!(
                    "{} (created: {})",
                    name,
                    created_at.format("%Y-%m-%d %H:%M:%S")
                );
            }
        }
        Ok(())
    }

    pub async fn reset() -> Result<()> {
        // Delete the key; existing database records remain encrypted with it.
        crate::keychain::reset_keychain()?;
        println!(
            "Encryption key removed. Existing secrets can no longer be decrypted. \
             Run `env-vault init` to create a fresh key."
        );
        Ok(())
    }

    pub async fn uninstall(yes: bool) -> Result<()> {
        #[cfg(target_os = "macos")]
        {
            if !yes && !confirm_uninstall()? {
                println!("Uninstall cancelled.");
                return Ok(());
            }

            let plan = crate::service::prepare_uninstall().await?;
            crate::utils::remove_app_data(&plan.data_roots)?;
            crate::keychain::remove_all_env_vault_entries()?;
            crate::service::finish_uninstall(plan)?;

            println!(
                "Env-Vault data, Keychain entries, and LaunchAgents removed. \
                 Remove the binary with `cargo uninstall env-vault`."
            );
            println!("Remove any Env-Vault shell helper snippets from your shell configuration manually.");
            Ok(())
        }

        #[cfg(not(target_os = "macos"))]
        {
            let _ = yes;
            anyhow::bail!("Complete uninstall is currently supported on macOS only")
        }
    }

    pub async fn start_service(daemon: bool) -> Result<()> {
        crate::service::start_service(daemon).await
    }

    pub async fn stop_service() -> Result<()> {
        crate::service::stop_service().await
    }

    pub async fn service_status() -> Result<()> {
        crate::service::service_status().await
    }

    pub async fn source(shell: Option<String>) -> Result<()> {
        let shell = shell
            .or_else(|| std::env::var("SHELL").ok())
            .and_then(|shell| {
                std::path::Path::new(&shell)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .ok_or_else(|| anyhow::anyhow!("Specify a shell: env-vault source bash|zsh|fish"))?;

        print!("{}", shell_integration(&shell)?);
        Ok(())
    }

    pub async fn run_tui() -> Result<()> {
        crate::tui::run().await
    }
}

#[cfg(target_os = "macos")]
fn confirm_uninstall() -> Result<bool> {
    use std::io::{self, Write};

    print!(
        "This permanently deletes all env-vault secrets and local data. \
         Type DELETE to continue: "
    );
    io::stdout().flush()?;

    let mut confirmation = String::new();
    io::stdin().read_line(&mut confirmation)?;
    Ok(confirmation.trim() == "DELETE")
}

fn shell_integration(shell: &str) -> Result<&'static str> {
    match shell {
        "bash" | "zsh" => Ok("# Env-Vault shell helpers\n\
                 env_vault_get() { env-vault get \"$1\"; }\n\
                 env_vault_set() { env-vault set \"$1\" \"$2\"; }\n\
                 env_vault_delete() { env-vault delete \"$1\"; }\n\
                 env_vault_list() { env-vault list; }\n"),
        "fish" => Ok("# Env-Vault shell helpers\n\
                 function env_vault_get\n\
                     env-vault get $argv[1]\n\
                 end\n\
                 function env_vault_set\n\
                     env-vault set $argv[1] \"$argv[2]\"\n\
                 end\n\
                 function env_vault_delete\n\
                     env-vault delete $argv[1]\n\
                 end\n\
                 function env_vault_list\n\
                     env-vault list\n\
                 end\n"),
        _ => anyhow::bail!(
            "Unsupported shell '{}'. Supported shells: bash, zsh, fish",
            shell
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_integration_matches_requested_shell() {
        assert!(shell_integration("zsh")
            .unwrap()
            .contains("env_vault_get()"));
        assert!(shell_integration("fish")
            .unwrap()
            .contains("function env_vault_get"));
        assert!(shell_integration("pwsh").is_err());
    }
}
