use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Key as AesKey, Nonce,
};
use anyhow::Result;
use ring::rand::SecureRandom;

pub type AesGcm = Aes256Gcm;

pub fn generate_key() -> [u8; 32] {
    let mut key = [0u8; 32];
    ring::rand::SystemRandom::new()
        .fill(&mut key)
        .expect("Failed to generate random key");
    key
}

pub fn encrypt(plaintext: &[u8], key: &[u8]) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let key = AesKey::<AesGcm>::from_slice(key);
    let cipher = AesGcm::new(key);
    
    let mut nonce = [0u8; 12];
    ring::rand::SystemRandom::new()
        .fill(&mut nonce)
        .expect("Failed to generate nonce");
    
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce), plaintext)
        .map_err(|e| anyhow::anyhow!("Encryption failed: {}", e))?;
    
    Ok((ciphertext, nonce.to_vec(), vec![]))
}

pub fn decrypt(ciphertext: &[u8], nonce: &[u8], _tag: &[u8], key: &[u8]) -> Result<String> {
    let key = AesKey::<AesGcm>::from_slice(key);
    let cipher = AesGcm::new(key);
    
    let plaintext = cipher
        .decrypt(Nonce::from_slice(nonce), ciphertext)
        .map_err(|e| anyhow::anyhow!("Decryption failed: {}", e))?;
    
    let plaintext_str = String::from_utf8(plaintext)
        .map_err(|e| anyhow::anyhow!("Invalid UTF-8 in plaintext: {}", e))?;
    
    Ok(plaintext_str)
}
