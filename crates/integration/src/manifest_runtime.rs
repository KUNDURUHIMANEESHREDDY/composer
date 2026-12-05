//! Invoke Composer's bundled, reviewed-cache provisioner from verified source
//! manifest bytes. The LLM supplies neither shell commands nor dependencies.
use crate::{VerifiedRustError, external_discovery::bounded_command_with_timeout, verify_capsule};
use serde_json::Value;
use std::{fs, path::Path, process::Command, time::Duration};

pub fn provision_verified_manifest(
    capsule: &Path,
    work: &Path,
    ecosystem: &str,
    cache: &Path,
    base: &str,
) -> Result<Value, VerifiedRustError> {
    let verified = verify_capsule(capsule)?;
    if !matches!(ecosystem, "python" | "npm") || !cache.is_dir() || !cache.is_absolute() {
        return Err(VerifiedRustError::Unsafe(
            "reviewed absolute cache required".into(),
        ));
    }
    let manifest = if ecosystem == "npm" {
        "package.json"
    } else if verified
        .manifest
        .files
        .iter()
        .any(|f| f.capsule_path.replace('\\', "/") == "context/manifests/setup.cfg")
    {
        "setup.cfg"
    } else if verified
        .manifest
        .files
        .iter()
        .any(|f| f.capsule_path.replace('\\', "/") == "context/manifests/pyproject.toml")
    {
        "pyproject.toml"
    } else {
        "requirements.txt"
    };
    let expected = verified
        .manifest
        .files
        .iter()
        .find(|f| {
            f.file_kind == "dependency_manifest"
                && f.capsule_path.replace('\\', "/") == format!("context/manifests/{manifest}")
        })
        .ok_or_else(|| {
            VerifiedRustError::Unsafe("verified static dependency manifest required".into())
        })?;
    fs::create_dir(work)?;
    for (name, content) in [
        (
            "provision-discovered-manifest.py",
            include_str!("../../../scripts/provision-discovered-manifest.py"),
        ),
        (
            "provision-library-runtime.py",
            include_str!("../../../scripts/provision-library-runtime.py"),
        ),
        (
            "resolve-native-dependencies.py",
            include_str!("../../../scripts/resolve-native-dependencies.py"),
        ),
    ] {
        fs::write(work.join(name), content)?;
    }
    let mut command = Command::new(if cfg!(windows) {
        "python.exe"
    } else {
        "python3"
    });
    command
        .arg("-I")
        .arg(work.join("provision-discovered-manifest.py"))
        .arg(ecosystem)
        .arg("--manifest-root")
        .arg(verified.root.join("context/manifests"))
        .arg("--cache")
        .arg(cache)
        .arg("--base-image-id")
        .arg(base)
        .arg("--reviewed-local-cache");
    let raw = bounded_command_with_timeout(
        &mut command,
        "verified manifest provisioning",
        Duration::from_secs(300),
    )?;
    let proof: Value = serde_json::from_str(&raw)?;
    let image = proof["runtime_image_id"].as_str().unwrap_or("");
    if proof["manifest"]["sha256"] != expected.sha256
        || proof["manifest"]["path"] != manifest
        || proof["ecosystem"] != ecosystem
        || proof["installation_exit_code"] != 0
        || proof["dependency_requirements_inferred_from_static_manifest"] != true
        || image.len() != 71
        || !image.starts_with("sha256:")
        || !image[7..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(VerifiedRustError::Unsafe(
            "invalid manifest provisioning evidence".into(),
        ));
    }
    Ok(proof)
}
