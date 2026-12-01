//! SPAKE2, RFC 9382, the SPAKE2-P256-SHA256-HKDF-HMAC ciphersuite, with key confirmation (`src/share/spake2.ts`). Not a protocol of
//! ours: this is the RFC written out, and the tests run the RFC's own Appendix B vectors through it.
//!
//! Two people who share a short secret each run this over a connection nobody has authenticated. A third party who does not know the
//! secret gets ONE guess per run (they must send a confirmation to find out) and learns nothing they can test offline. Whoever counts
//! the failed confirmations decides how many runs a code survives.
//!
//! Roles: A goes first and uses M, B answers and uses N. The share protocol fixes them: the person receiving is A, sending is B.

use hmac::{Hmac, Mac};
use num_bigint::BigUint;
use p256::elliptic_curve::group::Group;
use p256::elliptic_curve::bigint::Encoding;
use p256::elliptic_curve::Field;
use p256::elliptic_curve::rand_core::{OsRng, RngCore};
use p256::elliptic_curve::sec1::{FromEncodedPoint, ToEncodedPoint};
use p256::elliptic_curve::{Curve, PrimeField};
use p256::{AffinePoint, EncodedPoint, NistP256, ProjectivePoint, Scalar};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// The order of the prime-order group (p in the RFC) minus one, as a number.
pub fn order_minus_one() -> BigUint {
    BigUint::from_bytes_be(&NistP256::ORDER.to_be_bytes()) - 1u32
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn point(compressed_hex: &str) -> ProjectivePoint {
    let ep = EncodedPoint::from_bytes(hex(compressed_hex)).expect("a point");
    ProjectivePoint::from(AffinePoint::from_encoded_point(&ep).expect("on the curve"))
}

/// M and N for P-256, from RFC 9382 section 6 (compressed SEC1).
fn m() -> ProjectivePoint {
    point("02886e2f97ace46e55ba9dd7242579f2993b64e16ef3dcab95afd497333d8fa12f")
}
fn n() -> ProjectivePoint {
    point("03d8bbd6c639c62937b04d997f38c3770719c629d7014d49a24b4f98baa1292b49")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    A,
    B,
}

pub struct Options<'a> {
    pub role: Role,
    /// The password turned into a number in [1, ORDER), 32 bytes big-endian: see `derive.rs`.
    pub w: [u8; 32],
    /// The two identities (RFC 3.3).
    pub id_a: &'a [u8],
    pub id_b: &'a [u8],
    /// Extra data both sides must agree on, mixed into the confirmation keys (RFC section 4).
    pub aad: &'a [u8],
    /// Tests only: the secret scalar, so the RFC's fixed vectors can be reproduced.
    pub x: Option<[u8; 32]>,
}

/// What a finished run leaves, with the parts the RFC's test vectors list.
pub struct Finished {
    /// The shared key (Ke), 16 bytes.
    pub key: [u8; 16],
    /// What to send so the other side can check we agree (cA for role A, cB for role B).
    pub confirm: [u8; 32],
    expected: [u8; 32],
    pub parts: Parts,
}

pub struct Parts {
    pub k: Vec<u8>,
    pub tt: Vec<u8>,
    pub ka: [u8; 16],
    pub kc_a: [u8; 16],
    pub kc_b: [u8; 16],
    pub confirm_a: [u8; 32],
    pub confirm_b: [u8; 32],
}

impl Finished {
    /// Checks what the other side sent. Constant time.
    pub fn verify(&self, theirs: &[u8]) -> bool {
        theirs.len() == 32 && bool::from(theirs.ct_eq(&self.expected))
    }
}

fn le64(n: usize) -> [u8; 8] {
    (n as u64).to_le_bytes()
}

fn len_prefixed(out: &mut Vec<u8>, b: &[u8]) {
    out.extend_from_slice(&le64(b.len()));
    out.extend_from_slice(b);
}

/// A uniformly random scalar in [1, ORDER): 48 bytes reduced, so the lean is below 2^-128.
fn random_scalar() -> Scalar {
    loop {
        let mut wide = [0u8; 48];
        OsRng.fill_bytes(&mut wide);
        let v = BigUint::from_bytes_be(&wide) % order_minus_one() + 1u32;
        if let Some(s) = scalar_from(&v.to_bytes_be()) {
            return s;
        }
    }
}

fn scalar_from(be: &[u8]) -> Option<Scalar> {
    if be.len() > 32 {
        return None;
    }
    let mut b = [0u8; 32];
    b[32 - be.len()..].copy_from_slice(be);
    let s: Option<Scalar> = Scalar::from_repr(b.into()).into();
    s.filter(|s| !bool::from(s.is_zero()))
}

/// The key schedule of RFC 9382 section 4, from the transcript.
pub fn schedule(tt: &[u8], aad: &[u8]) -> ([u8; 16], Parts) {
    let hash = Sha256::digest(tt);
    let mut ke = [0u8; 16];
    ke.copy_from_slice(&hash[..16]);
    let mut ka = [0u8; 16];
    ka.copy_from_slice(&hash[16..32]);
    // KcA || KcB = KDF(Ka, nil, "ConfirmationKeys" || AAD, 32). HKDF with no salt uses a block of zeros, which is "nil".
    let hk = hkdf::Hkdf::<Sha256>::new(None, &ka);
    let mut info = b"ConfirmationKeys".to_vec();
    info.extend_from_slice(aad);
    let mut kc = [0u8; 32];
    hk.expand(&info, &mut kc).expect("32 bytes");
    let (mut kc_a, mut kc_b) = ([0u8; 16], [0u8; 16]);
    kc_a.copy_from_slice(&kc[..16]);
    kc_b.copy_from_slice(&kc[16..]);
    let mac = |k: &[u8; 16]| -> [u8; 32] {
        let mut m = <Hmac<Sha256> as Mac>::new_from_slice(k).expect("any key length");
        m.update(tt);
        m.finalize().into_bytes().into()
    };
    let (confirm_a, confirm_b) = (mac(&kc_a), mac(&kc_b));
    (ke, Parts { k: Vec::new(), tt: tt.to_vec(), ka, kc_a, kc_b, confirm_a, confirm_b })
}

pub struct Spake2<'a> {
    o: Options<'a>,
    x: Scalar,
    w: Scalar,
    /// The message to send the other side: 65 bytes, an uncompressed point.
    pub message: [u8; 65],
}

impl<'a> Spake2<'a> {
    pub fn new(o: Options<'a>) -> Result<Spake2<'a>, &'static str> {
        let w = scalar_from(&o.w).ok_or("spake2: w out of range")?;
        let x = match o.x {
            Some(b) => scalar_from(&b).ok_or("spake2: x out of range")?,
            None => random_scalar(),
        };
        let mine = if o.role == Role::A { m() } else { n() };
        // pA = w*M + x*P, pB = w*N + y*P
        let p = mine * w + ProjectivePoint::GENERATOR * x;
        let enc = p.to_affine().to_encoded_point(false);
        let mut message = [0u8; 65];
        message.copy_from_slice(enc.as_bytes());
        Ok(Spake2 { o, x, w, message })
    }

    /// Takes the other side's message and finishes. None for anything that is not a valid message from a real run: a point that is not on
    /// the curve, the wrong length, or one that would force the shared point to be zero.
    pub fn finish(self, theirs: &[u8]) -> Option<Finished> {
        // Only the uncompressed form is part of this ciphersuite's wire format.
        if theirs.len() != 65 || theirs[0] != 4 {
            return None;
        }
        let ep = EncodedPoint::from_bytes(theirs).ok()?;
        let peer: Option<AffinePoint> = AffinePoint::from_encoded_point(&ep).into();
        let peer = ProjectivePoint::from(peer?);
        // K = h*x*(pPeer - w*PeerM), with h = 1 on P-256.
        let their_m = if self.o.role == Role::A { n() } else { m() };
        let base = peer - their_m * self.w;
        if bool::from(base.is_identity()) {
            return None;
        }
        let k_point = base * self.x;
        if bool::from(k_point.is_identity()) {
            return None;
        }
        let k = k_point.to_affine().to_encoded_point(false).as_bytes().to_vec();
        let (p_a, p_b): (&[u8], &[u8]) = if self.o.role == Role::A { (&self.message, theirs) } else { (theirs, &self.message) };
        let mut tt = Vec::new();
        for part in [self.o.id_a, self.o.id_b, p_a, p_b, &k, &self.o.w[..]] {
            len_prefixed(&mut tt, part);
        }
        let (key, mut parts) = schedule(&tt, self.o.aad);
        parts.k = k;
        let (mine, expected) = if self.o.role == Role::A { (parts.confirm_a, parts.confirm_b) } else { (parts.confirm_b, parts.confirm_a) };
        Some(Finished { key, confirm: mine, expected, parts })
    }
}
