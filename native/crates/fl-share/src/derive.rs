//! What a code turns into: where to meet (public) and the password number for the handshake (secret) (`src/share/derive.ts`).

use crate::code::ShareCode;
use crate::spake2::order_minus_one;
use num_bigint::BigUint;
use sha2::{Digest, Sha256};

/// The two parties' names in the handshake (RFC 9382 section 3.3). Fixed, so each side knows which part it plays.
pub const ID_RECEIVER: &[u8] = b"frameling share v1 receiver";
pub const ID_SENDER: &[u8] = b"frameling share v1 sender";

/// The meeting place: a hash of the first words only. The secret words are not in it, in any form.
pub fn topic_for(meet: &[String]) -> [u8; 32] {
    Sha256::digest(format!("frameling share v1 meet\n{}", meet.join("-")).as_bytes()).into()
}

/// A slow, memory-hungry hash (scrypt, RFC 7914) between the words and the handshake, as RFC 9382 section 3.2 asks. It is not what
/// keeps the code safe (the handshake and the guess limit are), but it makes each guess cost real memory.
pub fn secret_to_w(code: &ShareCode) -> [u8; 32] {
    let salt = format!("frameling share v1 secret\n{}", code.meet.join("-"));
    // N = 2^15, r = 8, p = 1, as today's.
    let params = scrypt::Params::new(15, 8, 1, 64).expect("scrypt parameters");
    let mut key = [0u8; 64];
    scrypt::scrypt(code.secret.join("-").as_bytes(), salt.as_bytes(), &params, &mut key).expect("scrypt output length");
    // 64 bytes reduced into [1, ORDER), so the lean from the reduction is far below anything that matters (RFC 9382 3.2).
    let n = BigUint::from_bytes_be(&key);
    let w = n % order_minus_one() + 1u32;
    let be = w.to_bytes_be();
    let mut out = [0u8; 32];
    out[32 - be.len()..].copy_from_slice(&be);
    out
}
