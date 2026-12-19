//! Read-only provider access policy. A blocked account must not be routed around.
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderFailureKind {
    AccountSuspended,
    Authentication,
    AccessDenied,
    RateLimited,
    TransientNetwork,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ProviderFailure {
    pub provider: &'static str,
    pub kind: ProviderFailureKind,
    pub http_status: Option<u16>,
}

impl std::fmt::Display for ProviderFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {:?} (HTTP {:?}); provider access must be reviewed",
            self.provider, self.kind, self.http_status
        )
    }
}
impl ProviderFailure {
    pub fn stops_acquisition(self) -> bool {
        matches!(
            self.kind,
            ProviderFailureKind::AccountSuspended
                | ProviderFailureKind::Authentication
                | ProviderFailureKind::AccessDenied
                | ProviderFailureKind::RateLimited
        )
    }
    fn durable_block(self) -> bool {
        matches!(
            self.kind,
            ProviderFailureKind::AccountSuspended
                | ProviderFailureKind::Authentication
                | ProviderFailureKind::AccessDenied
        )
    }
}
pub fn classify_github_failure(stderr: &str) -> ProviderFailure {
    let s = stderr.to_ascii_lowercase();
    let status = [401u16, 403, 429, 404, 500, 502, 503, 504]
        .into_iter()
        .find(|n| s.contains(&format!("http {n}")) || s.contains(&format!("http/{n}")));
    let kind = if s.contains("account was suspended") || s.contains("account is suspended") {
        ProviderFailureKind::AccountSuspended
    } else if status == Some(429)
        || s.contains("rate limit exceeded")
        || s.contains("secondary rate limit")
    {
        ProviderFailureKind::RateLimited
    } else if status == Some(401)
        || s.contains("bad credentials")
        || s.contains("authentication required")
        || s.contains("not logged into")
        || s.contains("gh auth login")
    {
        ProviderFailureKind::Authentication
    } else if status == Some(403)
        || s.contains("resource not accessible")
        || s.contains("permission denied")
    {
        ProviderFailureKind::AccessDenied
    } else if matches!(status, Some(500 | 502 | 503 | 504))
        || [
            "could not resolve host",
            "no such host",
            "connection refused",
            "connection reset",
            "connection timed out",
            "i/o timeout",
            "network is unreachable",
            "temporary failure in name resolution",
        ]
        .iter()
        .any(|x| s.contains(x))
    {
        ProviderFailureKind::TransientNetwork
    } else {
        ProviderFailureKind::Unknown
    };
    ProviderFailure {
        provider: "github",
        kind,
        http_status: status,
    }
}

static SESSION_BLOCK: OnceLock<ProviderFailure> = OnceLock::new();
pub fn provider_access_block_path() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }?;
    Some(base.join("Composer").join("provider-access-block.json"))
}
// Presence, unreadability, or a symlink is a fail-closed block, not an
// authorization document. Legitimate restoration is a separate owner action.
fn marker_blocks(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}
pub fn ensure_provider_access() -> Result<(), crate::VerifiedRustError> {
    if let Some(f) = SESSION_BLOCK.get() {
        return Err(crate::VerifiedRustError::Provider(*f));
    }
    let Some(path) = provider_access_block_path() else {
        return Err(crate::VerifiedRustError::Dependency(
            "provider access policy location unavailable; acquisition blocked".into(),
        ));
    };
    if marker_blocks(&path) {
        return Err(crate::VerifiedRustError::Dependency(
            "provider access blocked: official restoration and owner review required".into(),
        ));
    }
    Ok(())
}
pub(crate) fn observe_github_failure(f: ProviderFailure) {
    if f.stops_acquisition() {
        let _ = SESSION_BLOCK.set(f);
    }
    if f.durable_block()
        && let Some(path) = provider_access_block_path()
        && let Some(parent) = path.parent()
    {
        // Never overwrite existing policy. A failed write still leaves the
        // in-process terminal latch closed.
        if std::fs::create_dir_all(parent).is_ok()
            && let Ok(mut file) = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
        {
            let _ = serde_json::to_writer(&mut file, &f);
            let _ = file.sync_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categories_are_distinct_and_suspension_wins() {
        for (text, kind, status) in [
            (
                "gh: Sorry. Your account was suspended (HTTP 403)",
                ProviderFailureKind::AccountSuspended,
                Some(403),
            ),
            (
                "gh: Bad credentials (HTTP 401)",
                ProviderFailureKind::Authentication,
                Some(401),
            ),
            (
                "gh: API rate limit exceeded (HTTP 403)",
                ProviderFailureKind::RateLimited,
                Some(403),
            ),
            ("HTTP 429", ProviderFailureKind::RateLimited, Some(429)),
            (
                "gh: Forbidden (HTTP 403)",
                ProviderFailureKind::AccessDenied,
                Some(403),
            ),
            (
                "dial tcp: no such host",
                ProviderFailureKind::TransientNetwork,
                None,
            ),
            ("HTTP 503", ProviderFailureKind::TransientNetwork, Some(503)),
            ("HTTP 404", ProviderFailureKind::Unknown, Some(404)),
        ] {
            let f = classify_github_failure(text);
            assert_eq!((f.kind, f.http_status), (kind, status));
            assert_eq!(
                f.stops_acquisition(),
                !matches!(
                    kind,
                    ProviderFailureKind::TransientNetwork | ProviderFailureKind::Unknown
                )
            );
            assert!(!f.to_string().contains(text));
        }
    }
    #[test]
    fn block_marker_is_fail_closed_even_if_malformed() {
        let d = std::env::temp_dir().join(format!(
            "composer-provider-fixture-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir(&d).unwrap();
        let p = d.join("provider-access-block.json");
        assert!(!marker_blocks(&p));
        std::fs::write(&p, b"malformed fixture").unwrap();
        assert!(marker_blocks(&p));
        std::fs::remove_file(&p).unwrap();
        std::fs::create_dir(&p).unwrap();
        assert!(marker_blocks(&p));
        std::fs::remove_dir(&p).unwrap();
        std::fs::remove_dir(&d).unwrap();
    }
    #[test]
    fn local_suspension_child_fixture() {
        if std::env::var("COMPOSER_PROVIDER_INERT_FIXTURE").as_deref() != Ok("1") {
            return;
        }
        // Only this isolated child receives a temporary config directory.
        let f = classify_github_failure("gh: Sorry. Your account was suspended (HTTP 403)");
        assert!(ensure_provider_access().is_ok());
        observe_github_failure(f);
        assert!(
            matches!(ensure_provider_access(),Err(crate::VerifiedRustError::Provider(x)) if x==f)
        );
        assert!(marker_blocks(&provider_access_block_path().unwrap()));
        // Passing a deliberately nonexistent executable proves that the guard
        // stops dispatch before spawn rather than reporting spawn failure.
        let mut command = std::process::Command::new("composer-fixture-never-spawn.exe");
        assert!(
            matches!(crate::external_discovery::bounded_command_with_timeout(&mut command,"public GitHub discovery",std::time::Duration::from_millis(100)),Err(crate::VerifiedRustError::Provider(x)) if x==f)
        );
    }
    #[test]
    #[ignore = "inert fresh-process test; requires an existing provider block"]
    fn existing_block_rejects_all_guarded_dispatches() {
        let path = provider_access_block_path().expect("policy location");
        assert!(marker_blocks(&path));
        let blocked = |e: crate::VerifiedRustError| matches!(e,crate::VerifiedRustError::Dependency(ref message) if message.contains("provider access blocked:"));
        assert!(ensure_provider_access().is_err_and(blocked));
        for operation in [
            "public GitHub discovery",
            "public PyPI metadata",
            "public npm metadata",
            "public crates.io index lookup",
            "registry metadata",
        ] {
            let mut cmd =
                std::process::Command::new("composer-inert-fixture-never-spawn-7fdad.exe");
            let result = crate::external_discovery::bounded_command_with_timeout(
                &mut cmd,
                operation,
                std::time::Duration::from_millis(100),
            );
            assert!(
                result.is_err_and(blocked),
                "{operation}: expected block before spawn"
            );
            println!("BLOCKED_BEFORE_SPAWN {operation}");
        }
    }

    #[test]
    fn suspension_stops_dispatch_and_persists_across_processes() {
        let d = std::env::temp_dir().join(format!(
            "composer-provider-process-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir(&d).unwrap();
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "provider_access::tests::local_suspension_child_fixture",
            "--nocapture",
        ])
        .env("COMPOSER_PROVIDER_INERT_FIXTURE", "1")
        .env("LOCALAPPDATA", &d)
        .env("XDG_CONFIG_HOME", &d);
        let status = cmd.status().unwrap();
        assert!(status.success());
        assert!(marker_blocks(
            &d.join("Composer").join("provider-access-block.json")
        ));
        // Start distinct child processes after the original latch is gone.
        for _ in 0..2 {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "provider_access::tests::existing_block_rejects_all_guarded_dispatches",
                    "--ignored",
                    "--nocapture",
                ])
                .env("LOCALAPPDATA", &d)
                .env("XDG_CONFIG_HOME", &d)
                .status()
                .unwrap();
            assert!(status.success());
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    #[ignore = "requires hash-bound retained Acquisition 19 stderr logs; offline only"]
    fn retained_suspension_logs() {
        use sha2::{Digest, Sha256};
        let path = std::env::var("COMPOSER_RETAINED_PROVIDER_LOGS").unwrap();
        let rows: Vec<serde_json::Value> =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(rows.len(), 7);
        for row in rows {
            let raw = std::fs::read(row["path"].as_str().unwrap()).unwrap();
            assert_eq!(
                format!("{:x}", Sha256::digest(&raw)),
                row["sha256"].as_str().unwrap()
            );
            let f = classify_github_failure(&String::from_utf8_lossy(&raw));
            assert_eq!(f.kind, ProviderFailureKind::AccountSuspended);
            assert_eq!(f.http_status, Some(403));
            assert!(f.stops_acquisition());
            assert!(f.durable_block());
        }
    }
}
