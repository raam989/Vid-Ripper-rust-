//! Password protection of the history.
//!
//! The password is never stored, only its salted hash: PBKDF2-HMAC-SHA256, 200,000 rounds, 16-byte
//! salt. The format ({salt, hash, iters} in hex) matches the Python version, so a password set
//! there works here too.

use serde_json::{Value, json};

pub const LOCK_ITERS: u32 = 200_000;
pub const LOCK_MIN_LEN: usize = 4;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn derive(password: &str, salt: &[u8], iters: u32) -> [u8; 32] {
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), salt, iters, &mut out);
    out
}

/// Salted hash of a password ({salt, hash, iters}).
pub fn make_lock(password: &str) -> Value {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).expect("véletlenszám");
    let digest = derive(password, &salt, LOCK_ITERS);
    json!({"salt": hex(&salt), "hash": hex(&digest), "iters": LOCK_ITERS})
}

/// Is the password correct. The comparison takes constant time (does not reveal where it differs).
pub fn check_lock(lock: &Value, password: &str) -> bool {
    let (Some(salt), Some(hash), Some(iters)) = (
        lock.get("salt").and_then(Value::as_str).and_then(unhex),
        lock.get("hash").and_then(Value::as_str),
        lock.get("iters").and_then(Value::as_u64),
    ) else {
        return false;
    };
    let digest = hex(&derive(password, &salt, iters as u32));
    digest.len() == hash.len() && digest.bytes().zip(hash.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jelszo() {
        let lock = make_lock("titok123");
        assert!(check_lock(&lock, "titok123"));
        assert!(!check_lock(&lock, "titok124"));
        assert!(crate::settings::valid_lock(Some(&lock)));
    }

    #[test]
    fn python_formatum() {
        // result of Python hashlib.pbkdf2_hmac("sha256", b"abcd", bytes(16), 1000).hex()
        let lock = json!({"salt": "00000000000000000000000000000000", "hash": "9600d06688348bfa551c55a0b63f9cd42a3acee30fafd22e82f23cca90b815e1", "iters": 1000});
        assert!(check_lock(&lock, "abcd"));
        assert!(!check_lock(&lock, "abce"));
    }
}
