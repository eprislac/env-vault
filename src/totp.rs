use anyhow::Result;
use ring::rand::SecureRandom;
use totp_lite::{totp_custom, Sha1};
use tracing::info;

const TOTP_WINDOW: u64 = 1;

/// Generate a new TOTP secret
pub fn generate_secret() -> String {
    let mut secret = vec![0u8; 10];
    ring::rand::SystemRandom::new()
        .fill(&mut secret)
        .expect("Failed to generate random secret");

    base32_encode(&secret)
}

/// Verify a TOTP code
pub fn verify_code(secret: &str, code: &str) -> Result<bool> {
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    verify_code_at(secret, code, time)
}

fn verify_code_at(secret: &str, code: &str, time: u64) -> Result<bool> {
    let secret_bytes = base32_decode(secret)?;
    let code = code.trim();

    if code.len() != 6 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(anyhow::anyhow!("Code must be 6 digits"));
    }

    let code_num: u32 = code.parse().map_err(|_| anyhow::anyhow!("Invalid code"))?;
    let current_time_step = time / 30;
    for time_step in current_time_step.saturating_sub(TOTP_WINDOW)..=current_time_step + TOTP_WINDOW
    {
        let expected = totp_custom::<Sha1>(30, 6, &secret_bytes, time_step * 30);
        let expected_num: u32 = expected.parse().unwrap_or(0);
        if expected_num == code_num {
            info!("TOTP verified");
            return Ok(true);
        }
    }

    Ok(false)
}

/// Generate provisioning URI for QR code
pub fn get_provisioning_uri(secret: &str, account_name: &str, issuer: &str) -> String {
    format!(
        "otpauth://totp/{}:{}?secret={}&issuer={}",
        urlencoding::encode(issuer),
        urlencoding::encode(account_name),
        secret,
        urlencoding::encode(issuer)
    )
}

/// Generate a QR code using terminal cells with two vertical modules per cell.
pub fn generate_qr_code(uri: &str) -> Result<String> {
    use qrcode::{EcLevel, QrCode};

    let code = QrCode::with_error_correction_level(uri, EcLevel::L)?;
    let width = code.width();
    let quiet_zone = 4;
    let total_width = width + quiet_zone * 2;
    let mut image = String::new();

    for y in (0..total_width).step_by(2) {
        for x in 0..total_width {
            let top_dark = is_dark_module(&code, x, y, quiet_zone, width);
            let bottom_dark = is_dark_module(&code, x, y + 1, quiet_zone, width);
            image.push(match (top_dark, bottom_dark) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        if y + 2 < total_width {
            image.push('\n');
        }
    }

    Ok(image)
}

fn is_dark_module(
    code: &qrcode::QrCode,
    x: usize,
    y: usize,
    quiet_zone: usize,
    width: usize,
) -> bool {
    use qrcode::types::Color;

    x >= quiet_zone
        && x < quiet_zone + width
        && y >= quiet_zone
        && y < quiet_zone + width
        && code[(x - quiet_zone, y - quiet_zone)] == Color::Dark
}

// Base32 encoding
fn base32_encode(data: &[u8]) -> String {
    const BASE32_CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut result = String::new();

    let mut buffer = 0u32;
    let mut bits = 0;

    for byte in data {
        buffer = (buffer << 8) | (*byte as u32);
        bits += 8;

        while bits >= 5 {
            bits -= 5;
            let index = ((buffer >> bits) & 0x1f) as usize;
            result.push(BASE32_CHARS[index] as char);
        }
    }

    if bits > 0 {
        let index = ((buffer << (5 - bits)) & 0x1f) as usize;
        result.push(BASE32_CHARS[index] as char);
    }

    result
}

fn base32_decode(input: &str) -> Result<Vec<u8>> {
    let mut result = Vec::new();
    let mut buffer = 0u32;
    let mut bits = 0;

    for ch in input.chars() {
        if ch == '=' {
            break;
        }

        let value = match ch.to_ascii_uppercase() {
            c @ 'A'..='Z' => (c as u32) - ('A' as u32),
            c @ '2'..='7' => (c as u32) - ('2' as u32) + 26,
            _ => return Err(anyhow::anyhow!("Invalid base32")),
        };

        buffer = (buffer << 5) | value;
        bits += 5;

        if bits >= 8 {
            bits -= 8;
            result.push(((buffer >> bits) & 0xff) as u8);
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{base32_encode, generate_qr_code, verify_code_at};
    use qrcode::{EcLevel, QrCode};

    #[test]
    fn generated_qr_code_uses_half_height_cells_and_quiet_zone() {
        let uri = "otpauth://totp/env-vault:env-vault?secret=JBSWY3DPEHPK3PXP&issuer=env-vault";
        let rendered = generate_qr_code(uri).unwrap();
        let code = QrCode::with_error_correction_level(uri, EcLevel::L).unwrap();
        let width = code.width() + 8;
        let lines: Vec<_> = rendered.lines().collect();

        assert_eq!(lines.len(), width.div_ceil(2));
        assert!(lines.iter().all(|line| line.chars().count() == width));
        assert!(rendered.contains('▀') || rendered.contains('▄'));
        assert!(lines.len() + 2 <= 24);
    }

    #[test]
    fn verification_uses_six_digit_totp_and_returns_false_for_mismatch() {
        let secret = base32_encode(b"12345678901234567890");

        assert_eq!(verify_code_at(&secret, "287082", 59).unwrap(), true);
        assert_eq!(verify_code_at(&secret, "000000", 59).unwrap(), false);
        assert!(verify_code_at(&secret, "12345x", 59).is_err());
    }
}
