# Documentation rules
## When docs must be updated
Documentation must be updated whenever user-observable behavior changes:
- New CLI command, flag, or subcommand
- New contract, interface, or capsule field
- New failure class or repair behavior
- New environment variable or config option
- Change to an existing command's behavior or output
Internal refactors with no user-observable effect do not require doc updates.
## Where docs live
Architecture decisions and system overviews: docs/architecture/
Validation evidence, trial results, and acceptance records: docs/validation/
Agent-facing repo guidance: AGENTS.md (repo root) and nested AGENTS.md per crate
Do not create new top-level doc directories without explicit approval.
Every doc must state what changed, which files are affected, and any verification performed (build/test results, evidence location).
No simulated success, no invented metrics, no AI-generated screenshots or mockups.
Only measured results and owner-attested evidence.
If a claim cannot be evidenced, mark it as pending or omit it - do not fabricate.
## Owner attestation
Changes to security-relevant behavior (isolation, license gates, dependency adoption, Docker verification) require owner-attested evidence before the doc is considered complete.
## Ordering
Doc updates happen after implementation is verified and before or alongside the changelog entry. Never document unimplemented work.
