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

The reference language supports 1-4 integer, Boolean, string (&str or String), or Vec<i64> inputs, typed input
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
general collection types, arbitrary stateful applications, and cross-language
behavioral synthesis remain outside this evaluator's scope.

## Model-extracted specifications with withheld evidence

Use composer extract-reference-spec --evidence evidence.json --provider ollama
--model lfm3:1.7b --output report.json. The evidence file is supplied by the
caller, never sent to the model. Its requirement and exact signature are the
only behavioral description sent, together with the pure/state_transition mode.
The model proposes a restricted expression, not Rust code. A mismatched
observation fails without publishing a report or feeding the expected answer
back to the model. Unresolved ambiguity produces an advisory report and nonzero
exit status. Evidence bytes are hashed. Passing observations is not a proof
that the expression completely captures the requirement.

For pure functions, evidence contains requirement, signature, and cases
(an array of objects with inputs and expected, all string-valued literals).
For a state transition, the signature's first input and return type must be
identical, and traces contain initial state and steps (inputs for the remaining
parameters, plus expected_state). Each evaluated next state becomes the
next step's actual input. At least two distinct traces of two or more steps
are required, with at most eight traces and 64 total steps. No persistent
application state is modified or application code executed.

Additional expression nodes text (value) and list (values of signed i64) are
supported. Unary operations include length (Unicode scalar values, not UTF-8
bytes or grapheme clusters, or element count), ascii_lower, reverse, sum
and sort. Binary operations include contains (substring or integer membership),
concat, and push (append integer to list). Lists have at most 32 elements;
text is bounded at 256 UTF-8 bytes. List-valued argument and result literals
are JSON arrays encoded as strings, with the existing 256-byte literal
bound. Type checking also checks branches that are not evaluated. All
operations remain bounded and side-effect-free. This is a finite transition
interpreter, not a general application simulator.

The live harness tests/test_live_spec_extract.py supplies three fixed
independent evidence sets: Unicode scalar counting, sorted integer lists
with duplicates, and queue append across evolving state. It reports actual
provider success and never replaces a failed output with a scripted model.

The optional --typed-catalog flag enumerates type-compatible primitive input,
unary and binary expressions (1-64 candidates) and asks the model to choose
an exact ID. Candidate construction uses signature types, not evidence or
requirement keywords. Only descriptions and IDs are sent. Nested expressions
and expressions requiring constants use the expression-tree mode instead.
Set COMPOSER_SPEC_CATALOG=1 to run the same live harness in catalog mode.

## Composed expression selection

Use --composed-catalog to enumerate bounded two-operation compositions over
the exact signature, including nested unary/binary expressions and Boolean-
guarded primitive state updates. The catalog is generated from types and the
existing operation table, not requirement keywords. More than 96 candidates
or 16 KiB of catalog description data fails closed. This is not exhaustive
expression synthesis; arbitrary deeper trees, persistent state, concurrency,
and application side effects are not supported by this catalog.

Optionally supply --selection-evidence selection.json with --composed-catalog.
It must have the same requirement, signature and pure/transition mode as the
acceptance evidence. The deterministic interpreter filters candidates on the
separate selection observations, then the model chooses one surviving ID.
Canonical argument tuples, including state/event inputs from traces, must be
disjoint between selection and acceptance. Neither set of raw observations
is sent to the model, although the surviving candidate set depends on the
selection evidence. No final acceptance result is used to select or retry.
Reports include both evidence hashes, counts before and after filtering,
and the extraction mode. All outputs remain advisory finite-evidence matches,
not independent proofs of semantic completeness or execution authorization.

Live harnesses: tests/test_live_spec_composed.py (direct selection) and
tests/test_live_spec_calibrated.py (separate calibration and acceptance).
The first direct LFM3 1.7B run passed 2/4. The calibrated run passed all four
replayed requirements plus two new requirements, with 32 acceptance checks.
The earlier four requirements were known during development of calibration;
only the final two were fresh for that run.

## Application trace reference compiler

Use derive-application-contract --reference model.json --output draft.json.
The caller supplies group_sizes, ordered state_fields (name and ty), rules,
and traces. Each rule identifies group_index/component_index and an optional
concurrent boolean, ordered operation_fields, updates (state field to typed
expression), result_type, result expression, and optional database_additions
(database row key to signed integer delta expression). Expression input slots
are the declared state fields followed by operation fields. State updates,
result and database deltas all read the pre-transition snapshot. Unchanged
state fields retain their values. JSON values must match declared types.

Each trace has initial_state, sequential transitions (group_index,
component_index, operation), and optional database containing a pinned
python_image_id and zero or two concurrent_calls (route, state, operation).
Database rows begin empty; expected final rows are checked sums of explicit
additive effects. Concurrent request outputs use explicit independent
snapshots, not inferred shared-state merges. This does not prove arbitrary
transaction isolation, scheduling, or non-additive database semantics.
The compiler validates the resulting traces with the existing integration
engine and returns an advisory wrapper; no runtime is launched and no
publication is authorized. Independent contract review is still required.
Persistent worker session synthesis is not supported by this compiler.
The live concurrent SQLite fixture compares the derived contract with its
unchanged independently authored oracle, then tests corruption rejection
and successful publication using the original oracle.
