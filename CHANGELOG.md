# Changelog

All notable changes to Composer are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-25

### Added

- **Acquisition — private-repository credential broker**: when `COMPOSER_GITHUB_TOKEN` is set non-empty, clone/fetch run through an env-token credential helper scoped to `https://github.com` only. The token never enters argv, the clone URL, or `.git/config`; it is scrubbed from non-network Git operations and trace env. Private mode requires an exact 40-hex commit pin before any network operation, with no fallback to unpinned or public checkout. Public HTTPS shallow checkout unchanged.
- **Licensing — SPDX evaluation beyond syntax checks**: identifiers validated against an embedded SPDX License List snapshot (3.29.0), evaluated under allowlist policy v1 (12 permissive licenses; `Allowed`/`ReviewRequired` with reason codes), and pairwise-evaluated against the target repository's declared license (`Compatible`/`ReviewRequired`/`Incompatible`; unknown identifiers or exceptions anywhere cap the verdict at `ReviewRequired`; expressions over 512 tokens fail closed). All layers are local policy heuristics, not legal compatibility determinations; `license_review_required` remains true and human license review is still required.
- **Attestation — producer-signed Feature Capsules**: optional Ed25519 signature over the capsule identity preimage at creation (`--signing-key`, 32-byte seed file, sibling `attestation.json`; `manifest.json` itself remains unsigned). Verification is opt-in via operator-supplied trusted fingerprints (`--trusted-fingerprints`, reports `authenticity_attested`/`signer_fingerprint`); hash-only verification remains consistency-only, not producer authenticity.

### Changed

- Workspace version bumped `0.1.0` → `0.2.0` (all crates share `[workspace.package]` version).

### Verification

- `cargo test -p composer-repository -p composer-intelligence -p composer-integration -p composer-cli --locked --offline` green
- `cargo fmt --all -- --check` clean
- `cargo clippy` clean on touched files
