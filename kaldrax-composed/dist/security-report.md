# Kaldrax Security Report (wave 10, task t11)

Generated: 2026-12-20T14:24:17.808540+00:00
Scan target: kaldrax-composed/third_party/
Scan type: dependency_vulnerability, secret_scan
Read-only: True (no installs, no upstream build scripts executed)

## Summary
- Components scanned: 7
- High-risk components: provider-adapters

## Findings per component

### persistent-memory
- License: MIT
- Dependency risk: low
- Dependency closure count: 16
- Isolation status: in-process SQLite (bundled offline build); no daemon, namespace-isolated
- Dependency findings: none flagged

### bounded-execution
- License: Apache-2.0
- Dependency risk: low
- Dependency closure count: 3
- Isolation status: in-process library; no host daemon required
- Dependency findings: none flagged

### agent-coordination
- License: MIT
- Dependency risk: low
- Dependency closure count: 3
- Isolation status: in-process library; no host daemon required
- Dependency findings: none flagged

### repository-intelligence
- License: MIT
- Dependency risk: low
- Dependency closure count: 36
- Isolation status: in-process library; no host daemon required
- Dependency findings: none flagged

### provider-adapters
- License: MIT
- Dependency risk: high
- Dependency closure count: 23
- Isolation status: in-process library; no host daemon required
- Dependency findings:
  - tokenizers: heavy transitive footprint (tokenizer library)
  - huggingface-hub: heavy transitive footprint (model hub client)
  - boto3: heavy transitive footprint (AWS SDK)

### local-cli
- License: MIT
- Dependency risk: low
- Dependency closure count: 5
- Isolation status: in-process library; no host daemon required
- Dependency findings: none flagged

### isolated-workspace
- License: Apache-2.0
- Dependency risk: medium
- Dependency closure count: 3
- Isolation status: container isolation requires Docker daemon (daemon unreachable on host); skipped container steps
- Dependency findings:
  - requests: common package with historical CVEs; pin and audit
  - urllib3: common package with historical CVEs; pin and audit

## Flagged items

- provider-adapters (litellm): heavy transitive footprint includes boto3, huggingface-hub, tokenizers — increases supply-chain surface and license review scope.
- isolated-workspace (docker-py): container isolation requires a Docker daemon; the daemon is unreachable on this host, so container steps are skipped and isolation is not exercised in this build.

## Secret scan

- Total potential secret matches requiring review: 7
  - provider-adapters: 6 match(es)
  - isolated-workspace: 1 match(es)

## Methodology
- Dependency vulnerability scan: static review of recorded dependency closures in provenance.json (no package installation, no network).
- Secret scan: read-only regex scan of source files under third_party/ (`.git` excluded); matches require manual review.
- No fabricated success; findings reflect actual recorded source state.
