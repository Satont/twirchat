use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use sha2::Sha256;

use crate::config::DEFAULT_APP_NAME;

const PBKDF2_ITERATIONS: u32 = 100_000;
const SALT_LEN: usize = 16;
const IV_LEN: usize = 12;
const KEY_LEN: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("invalid base64 payload: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("encrypted payload too short")]
    PayloadTooShort,
    #[error("AES-GCM encryption failed")]
    EncryptFailed,
    #[error("AES-GCM decryption failed")]
    DecryptFailed,
    #[error("decrypted payload is not valid UTF-8: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
}

#[cfg(unix)]
pub fn system_hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: `gethostname` writes a NUL-terminated string up to `buf.len()` bytes into `buf`.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast::<libc::c_char>(), buf.len()) };
    if rc != 0 {
        return "localhost".to_string();
    }
    let len = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..len]).into_owned()
}

#[cfg(windows)]
pub fn system_hostname() -> String {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetComputerNameExW(name_type: u32, buffer: *mut u16, size: *mut u32) -> i32;
    }

    const COMPUTER_NAME_DNS_HOSTNAME: u32 = 1;
    let mut len: u32 = 0;
    // SAFETY: Passing null buffer with `len = 0` queries the required WCHAR length.
    unsafe {
        GetComputerNameExW(COMPUTER_NAME_DNS_HOSTNAME, std::ptr::null_mut(), &mut len);
    }
    if len > 1 {
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` has capacity for `len` WCHARs as reported by the first call.
        let ok =
            unsafe { GetComputerNameExW(COMPUTER_NAME_DNS_HOSTNAME, buf.as_mut_ptr(), &mut len) };
        if ok != 0 {
            let written = (len as usize).min(buf.len());
            let name = String::from_utf16_lossy(&buf[..written]);
            if !name.is_empty() {
                return name;
            }
        }
    }
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "localhost".to_string())
}

#[cfg(not(any(unix, windows)))]
pub fn system_hostname() -> String {
    "localhost".to_string()
}

pub fn default_machine_key() -> String {
    let app_name = std::env::var("APP_NAME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_APP_NAME.to_string());
    format!("{app_name}:{}", system_hostname())
}

/// Byte-for-byte compatible with `packages/desktop/src/store/crypto.ts` `xorEncode`.
pub fn xor_encrypt_with_key(plaintext: &str, key: &str) -> String {
    let key_units: Vec<u16> = key.encode_utf16().collect();
    if key_units.is_empty() {
        return BASE64.encode(plaintext.as_bytes());
    }
    let mut out = Vec::with_capacity(plaintext.len());
    for (idx, ch) in plaintext.chars().enumerate() {
        let code_unit = ch as u32;
        let k = u32::from(key_units[idx % key_units.len()]);
        out.push(((code_unit ^ k) & 0xFF) as u8);
    }
    BASE64.encode(out)
}

/// Byte-for-byte compatible with `packages/desktop/src/store/crypto.ts` `xorDecode`.
pub fn xor_decrypt_with_key(encoded: &str, key: &str) -> Result<String, CryptoError> {
    let raw = BASE64.decode(encoded.trim())?;
    let key_units: Vec<u16> = key.encode_utf16().collect();
    if key_units.is_empty() {
        return Ok(String::from_utf8(raw)?);
    }
    let mut out = String::with_capacity(raw.len());
    for (idx, byte) in raw.into_iter().enumerate() {
        let k = u32::from(key_units[idx % key_units.len()]);
        let decoded = (u32::from(byte) ^ k) & 0xFF;
        if let Some(ch) = char::from_u32(decoded) {
            out.push(ch);
        }
    }
    Ok(out)
}

pub fn xor_encrypt(plaintext: &str) -> String {
    xor_encrypt_with_key(plaintext, &default_machine_key())
}

pub fn xor_decrypt(encoded: &str) -> Result<String, CryptoError> {
    xor_decrypt_with_key(encoded, &default_machine_key())
}

fn derive_aes_key(raw_key: &str, salt: &[u8]) -> [u8; KEY_LEN] {
    let mut derived = [0u8; KEY_LEN];
    pbkdf2_hmac::<Sha256>(raw_key.as_bytes(), salt, PBKDF2_ITERATIONS, &mut derived);
    derived
}

/// Byte-for-byte compatible with `packages/desktop/src/store/crypto.ts` `encryptAsync`:
/// `base64(salt[16] || iv[12] || aes_256_gcm_ciphertext_with_tag)` using PBKDF2-SHA256 (100,000 iters).
pub fn aes_encrypt_with_key(plaintext: &str, raw_key: &str) -> Result<String, CryptoError> {
    let mut salt = [0u8; SALT_LEN];
    let mut iv = [0u8; IV_LEN];
    rand::thread_rng().fill_bytes(&mut salt);
    rand::thread_rng().fill_bytes(&mut iv);
    aes_encrypt_with_parts(plaintext, raw_key, salt, iv)
}

pub(crate) fn aes_encrypt_with_parts(
    plaintext: &str,
    raw_key: &str,
    salt: [u8; SALT_LEN],
    iv: [u8; IV_LEN],
) -> Result<String, CryptoError> {
    let key = derive_aes_key(raw_key, &salt);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| CryptoError::EncryptFailed)?;
    let nonce = Nonce::from_slice(&iv);
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|_| CryptoError::EncryptFailed)?;

    let mut payload = Vec::with_capacity(SALT_LEN + IV_LEN + ciphertext.len());
    payload.extend_from_slice(&salt);
    payload.extend_from_slice(&iv);
    payload.extend_from_slice(&ciphertext);
    Ok(BASE64.encode(payload))
}

/// Byte-for-byte compatible with `packages/desktop/src/store/crypto.ts` `decryptAsync`.
pub fn aes_decrypt_with_key(encoded: &str, raw_key: &str) -> Result<String, CryptoError> {
    let payload = BASE64.decode(encoded.trim())?;
    if payload.len() < SALT_LEN + IV_LEN + 16 {
        return Err(CryptoError::PayloadTooShort);
    }
    let salt = &payload[..SALT_LEN];
    let iv = &payload[SALT_LEN..SALT_LEN + IV_LEN];
    let ciphertext = &payload[SALT_LEN + IV_LEN..];

    let key = derive_aes_key(raw_key, salt);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| CryptoError::DecryptFailed)?;
    let nonce = Nonce::from_slice(iv);
    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| CryptoError::DecryptFailed)?;
    Ok(String::from_utf8(plaintext)?)
}

pub fn aes_encrypt(plaintext: &str) -> Result<String, CryptoError> {
    aes_encrypt_with_key(plaintext, &default_machine_key())
}

pub fn aes_decrypt(encoded: &str) -> Result<String, CryptoError> {
    aes_decrypt_with_key(encoded, &default_machine_key())
}
