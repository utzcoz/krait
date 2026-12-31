// SPDX-License-Identifier: GPL-3.0-only

use crate::http::base64_encode;
use ring::rand::SystemRandom;
use ring::signature::{
    EcdsaKeyPair, KeyPair, UnparsedPublicKey, ECDSA_P256_SHA256_FIXED,
    ECDSA_P256_SHA256_FIXED_SIGNING,
};
use std::time::{SystemTime, UNIX_EPOCH};

pub const XBL_SIGNATURE_POLICY_VERSION: u32 = 1;
const XBL_POLICY_V1_MAX_BODY_BYTES: usize = 8192;
const WINDOWS_EPOCH_OFFSET_SECS: u64 = 11_644_473_600;
const FILETIME_TICKS_PER_SEC: u64 = 10_000_000;

pub fn unix_secs_to_filetime(unix_secs: u64) -> u64 {
    unix_secs
        .saturating_add(WINDOWS_EPOCH_OFFSET_SECS)
        .saturating_mul(FILETIME_TICKS_PER_SEC)
}

pub fn current_filetime() -> u64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    unix_secs_to_filetime(secs)
}

pub fn canonical_signing_buffer(
    policy_version: u32,
    filetime: u64,
    method: &str,
    path_and_query: &str,
    authorization: &str,
    body: &[u8],
) -> Vec<u8> {
    let upper = method.to_ascii_uppercase();
    let hashed_body = if policy_version == XBL_SIGNATURE_POLICY_VERSION {
        &body[..body.len().min(XBL_POLICY_V1_MAX_BODY_BYTES)]
    } else {
        body
    };
    let cap = 4
        + 1
        + 8
        + 1
        + upper.len()
        + 1
        + path_and_query.len()
        + 1
        + authorization.len()
        + 1
        + hashed_body.len()
        + 1;
    let mut out = Vec::with_capacity(cap);
    out.extend_from_slice(&policy_version.to_be_bytes());
    out.push(0);
    out.extend_from_slice(&filetime.to_be_bytes());
    out.push(0);
    out.extend_from_slice(upper.as_bytes());
    out.push(0);
    out.extend_from_slice(path_and_query.as_bytes());
    out.push(0);
    out.extend_from_slice(authorization.as_bytes());
    out.push(0);
    out.extend_from_slice(hashed_body);
    out.push(0);
    out
}

fn base64url_encode_nopad(data: &[u8]) -> String {
    base64_encode(data)
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_owned()
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|&b| !matches!(b, b'\r' | b'\n' | b' ' | b'\t'))
        .collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if !cleaned.len().is_multiple_of(4) {
        return Err("invalid base64 length".to_owned());
    }
    let decode_val = |b: u8| -> Result<u8, String> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("invalid base64 character".to_owned()),
        }
    };

    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    let (chunks, _) = cleaned.as_chunks::<4>();
    for (ci, chunk) in chunks.iter().enumerate() {
        let is_last = ci + 1 == chunks.len();
        match chunk {
            [a, b, b'=', b'='] => {
                if !is_last {
                    return Err("invalid base64 padding position".to_owned());
                }
                let v0 = decode_val(*a)?;
                let v1 = decode_val(*b)?;
                if (v1 & 0x0F) != 0 {
                    return Err("non-canonical base64 padding bits".to_owned());
                }
                let n = (u32::from(v0) << 18) | (u32::from(v1) << 12);
                out.push(((n >> 16) & 0xFF) as u8);
            }
            [a, b, c, b'='] => {
                if !is_last {
                    return Err("invalid base64 padding position".to_owned());
                }
                let v0 = decode_val(*a)?;
                let v1 = decode_val(*b)?;
                let v2 = decode_val(*c)?;
                if (v2 & 0x03) != 0 {
                    return Err("non-canonical base64 padding bits".to_owned());
                }
                let n = (u32::from(v0) << 18) | (u32::from(v1) << 12) | (u32::from(v2) << 6);
                out.push(((n >> 16) & 0xFF) as u8);
                out.push(((n >> 8) & 0xFF) as u8);
            }
            [a, b, c, d] => {
                let v0 = decode_val(*a)?;
                let v1 = decode_val(*b)?;
                let v2 = decode_val(*c)?;
                let v3 = decode_val(*d)?;
                let n = (u32::from(v0) << 18)
                    | (u32::from(v1) << 12)
                    | (u32::from(v2) << 6)
                    | u32::from(v3);
                out.push(((n >> 16) & 0xFF) as u8);
                out.push(((n >> 8) & 0xFF) as u8);
                out.push((n & 0xFF) as u8);
            }
        }
    }
    Ok(out)
}

pub struct XblRequestSigner {
    key_pair: EcdsaKeyPair,
    rng: SystemRandom,
    pkcs8_bytes: Vec<u8>,
}

impl Drop for XblRequestSigner {
    fn drop(&mut self) {
        for b in &mut self.pkcs8_bytes {
            // SAFETY: volatile write prevents the compiler from eliding key zeroization.
            unsafe {
                core::ptr::write_volatile(b, 0u8);
            }
        }
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    }
}

impl XblRequestSigner {
    pub fn generate() -> Result<Self, String> {
        let rng = SystemRandom::new();
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
            .map_err(|_| "failed to generate P-256 signing key".to_owned())?;
        Self::from_pkcs8(doc.as_ref())
    }

    pub fn from_pkcs8(pkcs8: &[u8]) -> Result<Self, String> {
        let rng = SystemRandom::new();
        let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8, &rng)
            .map_err(|_| "failed to parse P-256 PKCS#8 key".to_owned())?;
        Ok(Self {
            key_pair,
            rng,
            pkcs8_bytes: pkcs8.to_vec(),
        })
    }

    pub fn pkcs8_bytes(&self) -> &[u8] {
        &self.pkcs8_bytes
    }

    pub fn public_key_bytes(&self) -> &[u8] {
        self.key_pair.public_key().as_ref()
    }

    /// Returns a JWK JSON string (`crv: P-256`, `kty: EC`, `x`, `y`) for proof-key binding.
    pub fn public_key_jwk(&self) -> Result<String, String> {
        let pub_bytes = self.public_key_bytes();
        if pub_bytes.len() != 65 || pub_bytes[0] != 0x04 {
            return Err("unexpected uncompressed P-256 public key length".to_owned());
        }
        let x = base64url_encode_nopad(&pub_bytes[1..33]);
        let y = base64url_encode_nopad(&pub_bytes[33..65]);
        Ok(format!(
            "{{\"kty\":\"EC\",\"crv\":\"P-256\",\"x\":\"{x}\",\"y\":\"{y}\"}}"
        ))
    }

    pub fn sign_request_at(
        &self,
        filetime: u64,
        method: &str,
        path_and_query: &str,
        authorization: &str,
        body: &[u8],
    ) -> Result<String, String> {
        let canonical = canonical_signing_buffer(
            XBL_SIGNATURE_POLICY_VERSION,
            filetime,
            method,
            path_and_query,
            authorization,
            body,
        );
        let sig = self
            .key_pair
            .sign(&self.rng, &canonical)
            .map_err(|_| "ECDSA P-256 signing failed".to_owned())?;
        let sig_bytes = sig.as_ref();
        if sig_bytes.len() != 64 {
            return Err("unexpected ECDSA P-256 raw signature length".to_owned());
        }
        let mut header = Vec::with_capacity(4 + 8 + 64);
        header.extend_from_slice(&XBL_SIGNATURE_POLICY_VERSION.to_be_bytes());
        header.extend_from_slice(&filetime.to_be_bytes());
        header.extend_from_slice(sig_bytes);
        Ok(base64_encode(&header))
    }

    pub fn sign_request(
        &self,
        method: &str,
        path_and_query: &str,
        authorization: &str,
        body: &[u8],
    ) -> Result<String, String> {
        self.sign_request_at(
            current_filetime(),
            method,
            path_and_query,
            authorization,
            body,
        )
    }

    pub fn verify_signature(
        public_key_uncompressed: &[u8],
        signature_header_b64: &str,
        method: &str,
        path_and_query: &str,
        authorization: &str,
        body: &[u8],
    ) -> Result<u64, String> {
        let raw = base64_decode(signature_header_b64)?;
        if raw.len() != 76 {
            return Err(format!(
                "expected 76 decoded signature bytes, got {}",
                raw.len()
            ));
        }
        let policy = u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]);
        if policy != XBL_SIGNATURE_POLICY_VERSION {
            return Err(format!("unsupported signature policy version {policy}"));
        }
        let filetime = u64::from_be_bytes([
            raw[4], raw[5], raw[6], raw[7], raw[8], raw[9], raw[10], raw[11],
        ]);
        let sig = &raw[12..76];
        let canonical = canonical_signing_buffer(
            policy,
            filetime,
            method,
            path_and_query,
            authorization,
            body,
        );
        let pub_key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, public_key_uncompressed);
        pub_key
            .verify(&canonical, sig)
            .map_err(|_| "ECDSA P-256 signature verification failed".to_owned())?;
        Ok(filetime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_unix_seconds_to_windows_filetime() {
        assert_eq!(unix_secs_to_filetime(0), 116_444_736_000_000_000);
        assert_eq!(
            unix_secs_to_filetime(1_700_000_000),
            (1_700_000_000 + 11_644_473_600) * 10_000_000
        );
    }

    #[test]
    fn canonical_buffer_layout_matches_policy_v1() {
        let ft = 0x0102_0304_0506_0708u64;
        let buf = canonical_signing_buffer(1, ft, "post", "/batch?op=read", "XBL3.0 x=a;b", b"{}");
        assert_eq!(&buf[0..4], &[0, 0, 0, 1]);
        assert_eq!(buf[4], 0);
        assert_eq!(&buf[5..13], &ft.to_be_bytes());
        assert_eq!(buf[13], 0);
        assert_eq!(&buf[14..18], b"POST");
        assert_eq!(buf[18], 0);
        assert!(buf.ends_with(b"{}\0"));
    }

    #[test]
    fn sign_verify_roundtrip_and_tamper_rejection() {
        let signer = XblRequestSigner::generate().unwrap();
        let jwk = signer.public_key_jwk().unwrap();
        assert!(jwk.contains("\"crv\":\"P-256\""));
        assert!(jwk.contains("\"kty\":\"EC\""));

        let ft = unix_secs_to_filetime(1_750_000_000);
        let b64 = signer
            .sign_request_at(ft, "POST", "/xsts/authorize", "XBL3.0 x=u;t", b"{\"a\":1}")
            .unwrap();
        // 76 raw bytes encode to exactly 104 RFC 4648 base64 characters.
        assert_eq!(b64.len(), 104);

        let verified_ft = XblRequestSigner::verify_signature(
            signer.public_key_bytes(),
            &b64,
            "POST",
            "/xsts/authorize",
            "XBL3.0 x=u;t",
            b"{\"a\":1}",
        )
        .unwrap();
        assert_eq!(verified_ft, ft);

        // Tampering with body must fail verification.
        assert!(XblRequestSigner::verify_signature(
            signer.public_key_bytes(),
            &b64,
            "POST",
            "/xsts/authorize",
            "XBL3.0 x=u;t",
            b"{\"a\":2}",
        )
        .is_err());

        // Round-trip through PKCS#8 bytes produces a valid verifying signer.
        let reloaded = XblRequestSigner::from_pkcs8(signer.pkcs8_bytes()).unwrap();
        assert_eq!(reloaded.public_key_bytes(), signer.public_key_bytes());

        // Reject malformed base64 padding and trailing garbage.
        assert_eq!(base64_decode("Zg==").unwrap(), b"f");
        assert_eq!(base64_decode("Zm8=").unwrap(), b"fo");
        assert!(base64_decode("Zg==ABCD").is_err());
        assert!(base64_decode("Zh==").is_err());
        assert!(base64_decode("Zm9=").is_err());
        assert!(base64_decode("Zg=").is_err());
    }
}
