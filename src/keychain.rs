use anyhow::Result;
use keyring::Entry;
use tracing::{debug, error, info};

const SERVICE_NAME: &str = "env-vault";
const SERVICE_2FA: &str = "env-vault-2fa";
const SERVICE_API_TOKEN: &str = "env-vault-api-token";
const LEGACY_SERVICE_NAME: &str = "envault";
const LEGACY_SERVICE_2FA: &str = "envault-2fa";

pub fn init_keychain() -> Result<()> {
    debug!("Initializing keychain entry");
    let entry = Entry::new(SERVICE_NAME, "env-vault")?;

    match entry.get_password() {
        Ok(_) => {
            debug!("Keychain entry already exists, skipping initialization");
        }
        Err(keyring::Error::NoEntry) => {
            if !migrate_legacy_entry(&entry, LEGACY_SERVICE_NAME, "envault")? {
                debug!("Keychain entry not found, generating new key");
                let key = crate::encryption::generate_key();
                let hex_key = hex::encode(key);
                entry.set_password(&hex_key)?;
                info!("Successfully initialized keychain entry with new encryption key");
            }
        }
        Err(e) => {
            error!("Failed to check keychain: {}", e);
            return Err(anyhow::anyhow!("Failed to check keychain: {}", e));
        }
    }

    migrate_legacy_entry(
        &Entry::new(SERVICE_2FA, "env-vault")?,
        LEGACY_SERVICE_2FA,
        "envault",
    )?;

    Ok(())
}

fn migrate_legacy_entry(entry: &Entry, legacy_service: &str, legacy_user: &str) -> Result<bool> {
    match entry.get_password() {
        Ok(_) => return Ok(false),
        Err(keyring::Error::NoEntry) => {}
        Err(error) => {
            return Err(anyhow::anyhow!(
                "Failed to check new keychain entry: {error}"
            ))
        }
    }

    let legacy_entry = Entry::new(legacy_service, legacy_user)?;
    match legacy_entry.get_password() {
        Ok(password) => {
            entry.set_password(&password)?;
            info!("Migrated an existing env-vault keychain entry");
            Ok(true)
        }
        Err(keyring::Error::NoEntry) => Ok(false),
        Err(error) => Err(anyhow::anyhow!(
            "Failed to read legacy keychain entry: {error}"
        )),
    }
}

pub fn get_key() -> Result<[u8; 32]> {
    debug!("Retrieving encryption key from keychain");
    let entry = Entry::new(SERVICE_NAME, "env-vault")?;
    let hex_password = entry.get_password()?;

    // Decode hex string back to bytes
    let bytes = hex::decode(&hex_password).map_err(|e| {
        error!("Failed to decode hex key from keychain: {}", e);
        anyhow::anyhow!("Failed to decode hex key from keychain: {}", e)
    })?;

    if bytes.len() != 32 {
        error!(
            "Invalid key length in keychain: expected 32, got {}",
            bytes.len()
        );
        return Err(anyhow::anyhow!(
            "Invalid key length in keychain: expected 32, got {}",
            bytes.len()
        ));
    }

    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);

    debug!("Successfully retrieved encryption key from keychain");
    Ok(key)
}

pub fn reset_keychain() -> Result<()> {
    debug!("Resetting keychain entry");
    let entry = Entry::new(SERVICE_NAME, "env-vault")?;
    match entry.delete_credential() {
        Ok(_) => {}
        Err(keyring::Error::NoEntry) => {}
        Err(e) => return Err(anyhow::anyhow!("Failed to reset keychain: {}", e)),
    }
    info!("Successfully reset keychain entry");
    Ok(())
}

pub fn remove_all_env_vault_entries() -> Result<()> {
    for (service, user) in [
        (SERVICE_NAME, "env-vault"),
        (SERVICE_2FA, "env-vault"),
        (SERVICE_API_TOKEN, "env-vault"),
        (LEGACY_SERVICE_NAME, "envault"),
        (LEGACY_SERVICE_2FA, "envault"),
    ] {
        delete_entry(service, user)?;
    }

    Ok(())
}

pub fn remove_legacy_api_token_entry() -> Result<()> {
    delete_entry(SERVICE_API_TOKEN, "env-vault")
}

fn delete_entry(service: &str, user: &str) -> Result<()> {
    let entry = Entry::new(service, user)?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(anyhow::anyhow!(
            "Failed to remove Keychain entry {service}: {error}"
        )),
    }
}

#[allow(dead_code)]
pub fn get_password_from_user(prompt: &str) -> Result<String> {
    Ok(rpassword::prompt_password(prompt)?)
}

/// Get TOTP secret from keychain
pub fn get_totp_secret() -> Result<Option<String>> {
    let entry = Entry::new(SERVICE_2FA, "env-vault")?;
    get_optional_password(&entry)
}

fn get_optional_password(entry: &Entry) -> Result<Option<String>> {
    match entry.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(anyhow::anyhow!("Failed to get TOTP secret: {}", error)),
    }
}

/// Set TOTP secret in keychain
pub fn set_totp_secret(secret: &str) -> Result<()> {
    let entry = Entry::new(SERVICE_2FA, "env-vault")?;
    entry.set_password(secret)?;
    Ok(())
}

/// Remove TOTP secret from keychain (disable 2FA)
pub fn remove_totp_secret() -> Result<()> {
    if let Ok(entry) = Entry::new(SERVICE_2FA, "env-vault") {
        let _ = entry.delete_credential();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_keychain_read_distinguishes_missing_entries() {
        let entry = Entry::new("env-vault-test-optional-totp", "test-user").unwrap();
        let _ = entry.delete_credential();

        assert_eq!(get_optional_password(&entry).unwrap(), None);

        entry.set_password("test-totp-secret").unwrap();
        assert_eq!(
            get_optional_password(&entry).unwrap(),
            Some("test-totp-secret".to_string())
        );
        entry.delete_credential().unwrap();
    }

    #[test]
    fn deleting_keychain_entry_is_idempotent() {
        let service = "env-vault-uninstall-test";
        let user = "test-user";
        let entry = Entry::new(service, user).unwrap();
        entry.set_password("test-only-value").unwrap();

        delete_entry(service, user).unwrap();
        assert!(matches!(entry.get_password(), Err(keyring::Error::NoEntry)));
        delete_entry(service, user).unwrap();
    }
}
