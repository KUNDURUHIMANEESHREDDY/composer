//! Producer Ed25519 attestation for Feature Capsules.
//!
//! The signed preimage is the exact byte string already used to derive the
//! capsule_id: the versioned domain prefix followed by the compact JSON
//! serialization of the manifest with an empty capsule_id. The pretty-printed
//! `manifest.json` is never signed. A signature only establishes producer
//! authenticity when it verifies against an operator-supplied trusted
//! fingerprint; hash consistency alone attests nothing.

use std::{collections::HashSet, fs, path::Path};

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::{CapsuleError, CapsuleManifest};

/// Domain separator for the capsule identity/signature preimage (v1).
pub const CAPSULE_PREIMAGE_DOMAIN: &[u8] = b"composer-source-capsule-v1\0";

/// Sibling manifest naming the producer signature inside a capsule root.
pub const ATTESTATION_FILE_NAME: &str = "attestation.json";

const SUPPORTED_SCHEMA_VERSION: u32 = 1;
const SUPPORTED_ALGORITHM: &str = "ed25519";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapsuleAttestation {
    pub schema_version: u32,
    pub algorithm: String,
    pub public_key_hex: String,
    pub fingerprint_sha256: String,
    pub signature_hex: String,
}

/// Redacted failures: no key material, signature bytes, or key-file content
/// is ever included in these messages.
#[derive(Debug, Error)]
pub enum AttestationVerificationError {
    #[error("capsule attestation is unsupported or malformed")]
    Malformed,
    #[error("capsule attestation fingerprint does not match its public key")]
    FingerprintMismatch,
    #[error("capsule signer is not in the trusted fingerprint set")]
    UntrustedSigner,
    #[error("capsule recomputed identity does not match the stored capsule_id")]
    CapsuleIdMismatch,
    #[error("capsule attestation signature is invalid")]
    InvalidSignature,
    #[error("capsule manifest could not be serialized for attestation")]
    Serialization(#[from] serde_json::Error),
}

/// Canonical signing preimage for a manifest whose `capsule_id` is empty:
/// domain prefix + compact JSON serialization.
pub fn capsule_signing_preimage(
    manifest_with_empty_id: &CapsuleManifest,
) -> Result<Vec<u8>, serde_json::Error> {
    let mut preimage = CAPSULE_PREIMAGE_DOMAIN.to_vec();
    preimage.extend_from_slice(&serde_json::to_vec(manifest_with_empty_id)?);
    Ok(preimage)
}

/// Lowercase hex SHA-256 of a 32-byte Ed25519 public key.
pub fn fingerprint_sha256_hex(public_key_bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(public_key_bytes))
}

/// Load the raw 32-byte Ed25519 seed from `signing_key_path` and sign the
/// capsule preimage. The seed is read into memory only and never serialized
/// or logged; anything other than exactly 32 readable bytes is a redacted
/// [`CapsuleError::InvalidSigningKey`].
pub fn attest_capsule_preimage(
    signing_key_path: &Path,
    preimage: &[u8],
) -> Result<CapsuleAttestation, CapsuleError> {
    let seed = fs::read(signing_key_path).map_err(|_| CapsuleError::InvalidSigningKey)?;
    let seed_bytes: [u8; 32] = seed
        .try_into()
        .map_err(|_| CapsuleError::InvalidSigningKey)?;
    let signing_key = SigningKey::from_bytes(&seed_bytes);
    let public_key_bytes = signing_key.verifying_key().to_bytes();
    let signature = signing_key.sign(preimage);
    Ok(CapsuleAttestation {
        schema_version: SUPPORTED_SCHEMA_VERSION,
        algorithm: SUPPORTED_ALGORITHM.to_owned(),
        public_key_hex: hex_encode(&public_key_bytes),
        fingerprint_sha256: fingerprint_sha256_hex(&public_key_bytes),
        signature_hex: hex_encode(&signature.to_bytes()),
    })
}

/// Verify producer authenticity of `manifest` against an operator-supplied
/// trusted fingerprint set and return the signer fingerprint.
///
/// The fingerprint is always derived from the attestation's public key and
/// checked against both the stored fingerprint field and the trusted set;
/// the signature is then verified with that same public key over the
/// recomputed preimage, whose digest must reproduce the stored capsule_id.
/// Trusted inputs are normalized (trimmed, lowercased) before comparison.
pub fn verify_capsule_attestation(
    manifest: &CapsuleManifest,
    attestation: &CapsuleAttestation,
    trusted_fingerprints: &[String],
) -> Result<String, AttestationVerificationError> {
    if attestation.schema_version != SUPPORTED_SCHEMA_VERSION
        || attestation.algorithm != SUPPORTED_ALGORITHM
    {
        return Err(AttestationVerificationError::Malformed);
    }
    let public_key_bytes: [u8; 32] = hex_decode_array(&attestation.public_key_hex)
        .ok_or(AttestationVerificationError::Malformed)?;
    let signature_bytes: [u8; 64] = hex_decode_array(&attestation.signature_hex)
        .ok_or(AttestationVerificationError::Malformed)?;

    let derived_fingerprint = fingerprint_sha256_hex(&public_key_bytes);
    if !attestation
        .fingerprint_sha256
        .trim()
        .eq_ignore_ascii_case(&derived_fingerprint)
    {
        return Err(AttestationVerificationError::FingerprintMismatch);
    }
    let trusted: HashSet<String> = trusted_fingerprints
        .iter()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .collect();
    if !trusted.contains(&derived_fingerprint) {
        return Err(AttestationVerificationError::UntrustedSigner);
    }

    let verifying_key = VerifyingKey::from_bytes(&public_key_bytes)
        .map_err(|_| AttestationVerificationError::Malformed)?;
    let signature = Signature::from_bytes(&signature_bytes);

    let mut preimage_manifest = manifest.clone();
    let stored_capsule_id = preimage_manifest.capsule_id.clone();
    preimage_manifest.capsule_id = String::new();
    let preimage = capsule_signing_preimage(&preimage_manifest)?;
    let recomputed_capsule_id = format!("capsule-{:x}", Sha256::digest(&preimage));
    if recomputed_capsule_id != stored_capsule_id {
        return Err(AttestationVerificationError::CapsuleIdMismatch);
    }

    verifying_key
        .verify(&preimage, &signature)
        .map_err(|_| AttestationVerificationError::InvalidSignature)?;
    Ok(derived_fingerprint)
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hex_decode_array<const N: usize>(value: &str) -> Option<[u8; N]> {
    let bytes = hex_decode(value)?;
    bytes.try_into().ok()
}

fn hex_decode(value: &str) -> Option<Vec<u8>> {
    let value = value.trim();
    if !value.len().is_multiple_of(2) {
        return None;
    }
    let mut result = Vec::with_capacity(value.len() / 2);
    let raw = value.as_bytes();
    for index in (0..raw.len()).step_by(2) {
        let high = hex_digit_value(raw[index])?;
        let low = hex_digit_value(raw[index + 1])?;
        result.push((high << 4) | low);
    }
    Some(result)
}

fn hex_digit_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_sha256_of_public_key() {
        let public_key = [3u8; 32];
        let expected: String = Sha256::digest(public_key)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(fingerprint_sha256_hex(&public_key), expected);
        assert_eq!(expected.len(), 64);
    }
}
