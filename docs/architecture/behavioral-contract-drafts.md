# Behavioral contract drafts and deterministic reference evaluation

Composer separates candidate selection, contract generation, and execution
authority. Passing a finite set of examples does not prove universal
equivalence.

- draft-behavioral-contract uses the existing explicit model provider to
  propose typed examples. Its report is advisory; malformed proposals are
  rejected after at most three attempts. Reported uncertainties are retained,
  and no Rust draft is emitted for unresolved requirements.
- derive-reference-contract consumes a separate caller-supplied JSON reference
  and, optionally, a prior model draft. The reference is data, not executable
  code. Expected values are recomputed deterministically. Model disagreements
  are recorded and corrected; the prior draft is never modified. Any approval
  or verification claims in the prior draft are ignored.
- compose-discovered-rust --behavioral-only uses already reviewed independent
  tests, exact signatures, pinned source archives, and the existing offline
  Docker verifier. Neither draft command directly dispatches this engine.

Example reference JSON:

{
  "requirement": "Return whether the input is divisible by three.",
  "signature": "ported(i32)->bool",
  "target_crate": "target",
  "expression": {
    "kind": "binary", "op": "eq",
    "left": {
      "kind": "binary", "op": "rem",
      "left": {"kind": "input", "index": 0},
      "right": {"kind": "integer", "value": 3}
    },
    "right": {"kind": "integer", "value": 0}
  }
}

Run composer derive-reference-contract --reference reference.json --output checked.json.
Add --draft draft.json to check a prior model report with the same requirement
and signature. Existing output files are refused. The report includes the
reference SHA-256, recomputed cases, corrections and original uncertainties.

The reference language supports 1-4 integer/boolean inputs, typed input
indices, signed i64 constants, booleans, unary neg/not, binary arithmetic
(add/sub/mul/div/rem), comparisons (eq/ne/lt/le/gt/ge), boolean and/or, and
conditional expressions (if with condition, then_value, else_value).
Arithmetic uses checked i128 mathematical intermediates; division truncates
toward zero, remainder follows signed integer semantics. Declared input and
output widths are checked, with usize/isize restricted to portable 32-bit
ranges. Arithmetic overflow or division by zero refuses the report; wrapping
and saturating arithmetic are not implemented.

Expressions are limited to 32 nodes and depth 8. Automatic probes include
type endpoints, zero, small positive/negative values and neighborhoods of
literal constants. This is bounded sampling, not exhaustive coverage.
Optionally provide a probes array of up to 52 explicit string-valued argument
tuples. Up to 12 model examples may be added, with at most 64 distinct
evaluated cases in the report. Excessive or undefined probes fail closed.

The caller must independently establish that the reference matches the
requirement. A model-derived reference is not independently trustworthy
simply because its interpreter is deterministic. All output remains a draft:
execution_authorized, independently_verified and
specification_independently_verified are false. No candidate code executes,
no test file is installed, and no existing acceptance test is changed.
Unrestricted natural-language specification correctness, floating-point,
string/collection, stateful and cross-language behavioral synthesis remain
outside this reference evaluator's scope.
