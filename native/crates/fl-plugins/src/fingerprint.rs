//! The fingerprint of a plugin's script: SHA-256, in lower case hex (`src/plugins/fingerprint.ts`). A different fingerprint from another
//! place asks again.

use sha2::{Digest, Sha256};

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn code_fingerprint(code: &str) -> String {
    sha256_hex(code.as_bytes())
}
