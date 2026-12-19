# P0 Cross-Registry Application Specifications

This document specifies the exact requirements, schemas, test cases, and edge cases for the three P0 applications that must be built using cross-registry discovery and construction.

---

## 1. number-to-words
**Direction**: JavaScript Producer → Python Consumer  
**Producer Language**: JavaScript  
**Consumer Language**: Python

### Producer (JavaScript)
- **Description**: Parse a base-ten integer string
- **Input**: `{ "number": "text" }` — base-ten integer as string
- **Output**: `{ "integer": "number" }` — parsed integer

### Consumer (Python)
- **Description**: Convert a nonnegative integer to English cardinal words
- **Input**: `{ "number": "integer" }` — nonnegative integer
- **Output**: `{ "words": "text" }` — English cardinal words

### Test Samples (Input → Intermediate → Expected Output)

| Input String | Parsed Integer | Expected Words |
|--------------|----------------|----------------|
| `"7"`        | 7              | `"seven"`      |
| `"42"`       | 42             | `"forty-two"`  |
| `"100"`      | 100            | `"one hundred"`|
| `"19"`       | 19             | `"nineteen"`   |
| `"81"`       | 81             | `"eighty-one"` |

### Graph Test Cases (5 total — all 5 samples)
Each case: `{ "0": { "number": "<input_string>" } }` → `{ "0": { "integer": <parsed> }, "1": { "words": "<expected>" } }`

### Component Edge Cases
No extra component edge cases defined (empty array in component_edges.json).

---

## 2. roman-parity
**Direction**: Python Producer → JavaScript Consumer  
**Producer Language**: Python  
**Consumer Language**: JavaScript

### Producer (Python)
- **Description**: Convert a valid Roman numeral to an integer
- **Input**: `{ "roman": "text" }` — valid Roman numeral string
- **Output**: `{ "number": "integer" }` — integer value

### Consumer (JavaScript)
- **Description**: Check whether an integer is even
- **Input**: `{ "number": "integer" }` — integer
- **Output**: `{ "even": "boolean" }` — true if even, false if odd

### Test Samples (Input → Intermediate → Expected Output)

| Roman Numeral | Integer | Even? |
|---------------|---------|-------|
| `"IV"`        | 4       | `true`  |
| `"IX"`        | 9       | `false` |
| `"XII"`       | 12      | `true`  |
| `"XX"`        | 20      | `true`  |
| `"XXI"`       | 21      | `false` |

### Graph Test Cases (5 total — all 5 samples)
Each case: `{ "0": { "roman": "<roman>" } }` → `{ "0": { "number": <integer> }, "1": { "even": <bool> } }`

### Component Edge Cases (Extra Cases for Consumer)
**Producer extra cases**: None (empty array)

**Consumer extra cases** (3 edge cases for parity checking):
| Input Number | Expected Even |
|--------------|---------------|
| `0`          | `true`        |
| `-2`         | `true`        |
| `-3`         | `false`       |

These test the consumer's handling of zero and negative integers.

---

## 3. entity-escape
**Direction**: Python Producer → Python Consumer  
**Producer Language**: Python  
**Consumer Language**: Python

### Producer (Python)
- **Description**: Decode HTML named and numeric character references
- **Input**: `{ "text": "text" }` — HTML-encoded text with entities
- **Output**: `{ "decoded": "text" }` — decoded plain text

### Consumer (Python)
- **Description**: Escape ampersands and angle brackets for HTML text content
- **Input**: `{ "text": "text" }` — plain text
- **Output**: `{ "escaped": "text" }` — HTML-escaped text

### Test Samples (Input → Decoded → Re-escaped)

| Input (Encoded) | Decoded | Expected Escaped Output |
|-----------------|---------|-------------------------|
| `"&lt;b&gt;"`           | `"<b>"`        | `"&lt;b&gt;"`           |
| `"A &amp; B"`          | `"A & B"`      | `"A &amp; B"`           |
| `"&#65;"`              | `"A"`          | `"A"`                   |
| `"&#38;"`              | `"&"`          | `"&amp;"`               |
| `"&lt;tag&gt; &amp; text"` | `"<tag> & text"` | `"&lt;tag&gt; &amp; text"` |

### Graph Test Cases (5 total — all 5 samples)
Each case: `{ "0": { "text": "<input>" } }` → `{ "0": { "decoded": "<decoded>" }, "1": { "escaped": "<escaped>" } }`

### Component Edge Cases
No extra component edge cases defined (empty array in component_edges.json).

---

## Discovery/Construction Pipeline (from run_cross_registry_remaining.py)

### Requirement Structure
For each app, the requirement is:
```
"Build a {lang} producer and a {lang2} consumer. Producer: {d1}. Consumer: {d2}. The consumer depends on the producer and uses its result as its input."
```

### Slots Construction
- **Slot 0 (Producer)**: Uses first 3 samples for contract cases: `[(x, y) for x, y, z in samples[:3]]`
- **Slot 1 (Consumer)**: Uses first 3 samples for contract cases: `[(y, z) for x, y, z in samples[:3]]`

### Graph Cases
All 5 samples used: `case({"0": {f1[0]: x}}, {"0": {f2[0]: y}, "1": {f4[0]: z}}) for x, y, z in samples`

### Extra Cases Integration
Component edges from `cross_registry_remaining_component_edges.json` are merged into each component's `contract_cases`.

### Acceptance Criteria (Graph Mode)
When running with `--reviews` (graph construction mode):
1. `result["published"]` = true
2. `result["runtime"]["polyglot_verified"]` = true
3. `result["runtime"]["runtime_family_count"]` = 2 (polyglot)
4. `result["runtime"]["graph_cases_passed"]` = 5 (all 5 graph cases)
4. `result["runtime"]["all_graph_node_outputs_independently_verified"]` = true
5. `result["runtime"]["component_count"]` = 2
6. Each component's `contract_cases_passed` equals its total contract cases (3 base + extra)

### Discovery Mode
When running without `--reviews` (discover mode):
- `result["discovery_only"]` = true
- `result["execution_authorized"]` = false
- No output directory created

---

## Execution Commands

```bash
# Discovery mode (no approvals needed)
python tests/run_cross_registry_remaining.py <composer_exe> <output_dir> --case number-to-words
python tests/run_cross_registry_remaining.py <composer_exe> <output_dir> --case roman-parity
python tests/run_cross_registry_remaining.py <composer_exe> <output_dir> --case entity-escape

# Graph construction mode (requires --reviews and optionally --owner-authorization)
python tests/run_cross_registry_remaining.py <composer_exe> <output_dir> --reviews <reviews.json> --case number-to-words
python tests/run_cross_registry_remaining.py <composer_exe> <output_dir> --reviews <reviews.json> --case roman-parity
python tests/run_cross_registry_remaining.py <composer_exe> <output_dir> --reviews <reviews.json> --case entity-escape
```

---

## Summary of Key Differences

| App | Producer → Consumer | Cross-Language | Extra Edge Cases |
|-----|---------------------|----------------|------------------|
| number-to-words | JS → Python | Yes | None |
| roman-parity | Python → JS | Yes | **3 consumer edge cases**: 0, -2, -3 |
| entity-escape | Python → Python | No (same language) | None |

The **roman-parity** application is the only one with additional component edge cases beyond the 5 main graph cases, specifically testing the parity consumer's handling of zero and negative integers.