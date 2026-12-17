use anyhow::Result;

use crate::cli::Commands as CliCommands;
use crate::utils::get_data_dir;

pub use crate::cli::Commands;

impl Commands {
    pub async fn run(cli: crate::cli::Cli) -> Result<()> {
        match cli.command {
            Some(CliCommands::Init) => Self::init().await,
            Some(CliCommands::Get { name }) => Self::get(name).await,
            Some(CliCommands::Set { name, value }) => Self::set(name, value).await,
            Some(CliCommands::Delete { name }) => Self::delete(name).await,
            Some(CliCommands::List) => Self::list().await,
            Some(CliCommands::Reset) => Self::reset().await,
            Some(CliCommands::Service { action }) => match action {
                crate::cli::ServiceCommands::Start => Self::start_service().await,
                crate::cli::ServiceCommands::Stop => Self::stop_service().await,
                crate::cli::ServiceCommands::Status => Self::service_status().await,
            },
            Some(CliCommands::Source { shell }) => Self::source(shell).await,
            Some(CliCommands::Tui) => Self::run_tui().await,
            None => {
                eprintln!("No command provided. Use --help for usage information.");
                Ok(())
            }
        }
    }

    pub async fn init() -> Result<()> {
        let data_dir = get_data_dir();
        
        // Create data directory
        std::fs::create_dir_all(&data_dir)?;
        
        // Initialize database
        crate::db::init_db(&data_dir).await?;
        
        // Initialize keychain entry
        crate::keychain::init_keychain()?;
        
        println!("Initialized envault at {}", data_dir.display());
        Ok(())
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
            None => {
                rpassword::prompt_password("Enter value: ")?
            }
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
                println!("{} (created: {})", name, created_at.format("%Y-%m-%d %H:%M:%S"));
            }
        }
        Ok(())
    }

    pub async fn reset() -> Result<()> {
        // Reset keychain entry
        crate::keychain::reset_keychain()?;
        println!("Keychain entry reset. You will need to set a new password.");
        Ok(())
    }

    pub async fn start_service() -> Result<()> {
        crate::service::start_service().await
    }

    pub async fn stop_service() -> Result<()> {
        crate::service::stop_service().await
    }

    pub async fn service_status() -> Result<()> {
        crate::service::service_status().await
    }

    pub async fn source(_shell: Option<String>) -> Result<()> {
        // Output shell function for the source command
        println!("# Add to your shell config (bash/zsh)");
        println!("envault() {{");
        println!("    local cmd=\"$1\"");
        println!("    shift");
        println!("    case \"$cmd\" in");
        println!("        get) envault-bin get \"$1\" ;;");
        println!("        set) envault-bin set \"$1\" \"$2\" ;;");
        println!("        delete) envault-bin delete \"$1\" ;;");
        println!("        list) envault-bin list ;;");
        println!("        *) envault-bin \"$@\" ;;");
        println!("    esac");
        println!("}}");
        Ok(())
    }

    pub async fn run_tui() -> Result<()> {
        crate::tui::run().await
    }
}
