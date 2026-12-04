//! One voter's mark for one vote (`src/votes/hash.ts`): a hash of the vote's salt and the voter's id, cut to 128 bits. The same id
//! gives the same mark inside one vote (that is how "one vote each" is counted) and an unrelated one in the next (a new salt), so
//! marks cannot be matched up between votes. The id itself is never kept.

use sha2::{Digest, Sha256};

/// The SHA-256 of `bytes` as 64 lower-case hex characters.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let d = Sha256::digest(bytes);
    d.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn voter_mark(salt: &[u8], id: &str) -> String {
    let mut joined = salt.to_vec();
    joined.extend_from_slice(id.as_bytes());
    sha256_hex(&joined)[..32].to_string()
}

/// A fresh salt from the system's random source.
pub fn fresh_salt() -> Vec<u8> {
    let mut s = vec![0u8; 16];
    if getrandom::getrandom(&mut s).is_err() {
        // No random source: fall back on the clock and the address of a local, which is still different each time.
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let h = Sha256::digest(format!("{t}{:p}", &s).as_bytes());
        s.copy_from_slice(&h[..16]);
    }
    s
}
