# Adapters, dependency closure, and typed repair slices

Three bounded increments, in order. They widen existing engines; they do
not claim general-purpose adapters, a new dependency solver, or
unrestricted autonomous repair.

## General JSON adapters

`compile_json_adapter` (`crates/integration/src/json_adapter.rs`) now
accepts:

- Dotted source/target paths for nested objects, depth 1–4, each segment
  a safe identifier.
- A trailing `[]` on the last segment for a bounded list (≤256) of the
  declared scalar; list-ness must match on both sides.
- Duplicate leaf paths and leaf/intermediate prefix collisions are
  rejected at compile time.

The generated Python adapter validates that the input tree is exactly the
declared leaf set (rejecting extra or missing keys at any depth), checks
every scalar (safe-integer range, bool/text distinction, list element
types), and builds the nested output tree. Flat mappings keep their
previous semantics.

Limits: no arbitrary expressions, no lists of objects, no optional or
defaulted fields, no unit conversions. Callers must still submit generated
adapters to their independent verifier.

## Dependency closure reporting

`analyze_cargo_lock` (`crates/integration/src/dependencies.rs`) analyzes an
already-resolved `Cargo.lock` (bounded to 1 MiB / 10,000 packages):

- Source-less packages are reported as workspace roots; their locked
  dependencies are direct, everything else reachable is transitive.
- Unreachable packages, names locked at multiple versions, and dependency
  references with no matching package are reported explicitly.

This is reporting over Cargo's own resolution result. It selects no
versions, modifies no lockfile, and authorizes no package. Other
ecosystems keep using their native resolvers/inventories.

## Typed repair classification

`RepairFailureClass` (`crates/orchestration/src/construction_repair.rs`)
replaces the `&'static str` reason in the bounded repair loop:

- Five variants serializing to the same snake_case strings already stored
  in proof history (`stage_selection_rejected`, `stage_contract_rejected`,
  `interface_rejected`, `integration_contract_rejected`,
  `proposal_rejected`), so existing evidence remains readable.
- `from_error` keeps the previous substring rules and precedence:
  integrity/license/bounds/destination signals are never repairable, and
  unknown failures stay unclassified.
- Repair scope, candidate exclusion, fresh staging per attempt, and full
  reverification behavior are unchanged.

Limits: classification is still keyed on known error-message categories
produced inside Composer; it is not a general root-cause diagnosis and
sends no verifier output or expected values to the repair model.
