use anyhow::Result;
use keyring::Entry;

const SERVICE_NAME: &str = "envault-2";

pub fn init_keychain() -> Result<()> {
    // Check if keychain entry already exists
    let entry = Entry::new(SERVICE_NAME, "envault")?;
    
    match entry.get_password() {
        Ok(_) => {
            // Keychain entry already exists, do nothing
        }
        Err(keyring::Error::NoEntry) => {
            // Generate new key and store in keychain
            let key = crate::encryption::generate_key();
            entry.set_password(&String::from_utf8_lossy(&key))?;
        }
        Err(e) => {
            return Err(anyhow::anyhow!("Failed to check keychain: {}", e));
        }
    }
    
    Ok(())
}

pub fn get_key() -> Result<[u8; 32]> {
    let entry = Entry::new(SERVICE_NAME, "envault")?;
    let password = entry.get_password()?;
    
    if password.len() != 32 {
        return Err(anyhow::anyhow!("Invalid key length in keychain"));
    }
    
    let mut key = [0u8; 32];
    key.copy_from_slice(password.as_bytes());
    
    Ok(key)
}

pub fn reset_keychain() -> Result<()> {
    let entry = Entry::new(SERVICE_NAME, "envault")?;
    entry.delete_credential()?;
    Ok(())
}

pub fn get_password_from_user(prompt: &str) -> Result<String> {
    Ok(rpassword::prompt_password(prompt)?)
}
