# Requirements-only upstream selection (metadata gate)

The new composer-discover-requirements binary takes an explicitly selected
Ollama model and a natural-language requirement. It infers product capabilities,
queries public GitHub repository metadata using bounded language/query inputs,
accepts only observed candidate IDs, and pins chosen public repositories to
commits after rechecking repository identity. No supplied component catalog
is needed. Selection is advisory; source acquisition, API compatibility,
license approval, dependency admission, and independent execution are separate
gates. The model receives no acceptance oracle or credentials.

Run the discovery-only holdout harness:
`python tests/test_live_requirement_discovery.py target/debug/composer-discover-requirements.exe qwen3.5:0.8b report.json`

The ten authored holdout requirements and independent output cases are stored
in tests/requirements-only-polyglot-holdout.json. The harness passes only the
natural-language requirement to the executable and checks the observed
candidate identity, commit format and requested language coverage. It does not
claim application execution; application verification remains zero until a
source-to-executable constructor and independent verifier are connected.

On December 1, 2026 the CLI compiled and the first live trial ran. The model
chose Rust for both Python and Rust capabilities; both metadata searches
returned zero candidates. The trial failed. The remaining nine trials were
not attempted. See docs/validation/requirements-only-discovery-20261201.json.
