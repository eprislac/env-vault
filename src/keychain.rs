use anyhow::Result;
use keyring::Entry;
use tracing::{debug, error, info};

const SERVICE_NAME: &str = "envault";
const SERVICE_2FA: &str = "envault-2fa";

pub fn init_keychain() -> Result<()> {
    debug!("Initializing keychain entry");
    let entry = Entry::new(SERVICE_NAME, "envault")?;

    match entry.get_password() {
        Ok(_) => {
            debug!("Keychain entry already exists, skipping initialization");
        }
        Err(keyring::Error::NoEntry) => {
            debug!("Keychain entry not found, generating new key");
            let key = crate::encryption::generate_key();
            let hex_key = hex::encode(key);
            entry.set_password(&hex_key)?;
            info!("Successfully initialized keychain entry with new encryption key");
        }
        Err(e) => {
            error!("Failed to check keychain: {}", e);
            return Err(anyhow::anyhow!("Failed to check keychain: {}", e));
        }
    }

    Ok(())
}

pub fn get_key() -> Result<[u8; 32]> {
    debug!("Retrieving encryption key from keychain");
    let entry = Entry::new(SERVICE_NAME, "envault")?;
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
    let entry = Entry::new(SERVICE_NAME, "envault")?;
    match entry.delete_credential() {
        Ok(_) => {}
        Err(keyring::Error::NoEntry) => {}
        Err(e) => return Err(anyhow::anyhow!("Failed to reset keychain: {}", e)),
    }
    info!("Successfully reset keychain entry");
    Ok(())
}

#[allow(dead_code)]
pub fn get_password_from_user(prompt: &str) -> Result<String> {
    Ok(rpassword::prompt_password(prompt)?)
}

/// Check if 2FA is set up
pub fn has_totp_secret() -> bool {
    if let Ok(entry) = Entry::new(SERVICE_2FA, "envault") {
        entry.get_password().is_ok()
    } else {
        false
    }
}

/// Get TOTP secret from keychain
pub fn get_totp_secret() -> Result<String> {
    let entry = Entry::new(SERVICE_2FA, "envault")?;
    entry
        .get_password()
        .map_err(|e| anyhow::anyhow!("Failed to get TOTP secret: {}", e))
}

/// Set TOTP secret in keychain
pub fn set_totp_secret(secret: &str) -> Result<()> {
    let entry = Entry::new(SERVICE_2FA, "envault")?;
    entry.set_password(secret)?;
    Ok(())
}

/// Remove TOTP secret from keychain (disable 2FA)
pub fn remove_totp_secret() -> Result<()> {
    if let Ok(entry) = Entry::new(SERVICE_2FA, "envault") {
        let _ = entry.delete_credential();
    }
    Ok(())
}
