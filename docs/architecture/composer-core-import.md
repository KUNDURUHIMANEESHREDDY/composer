# Composer Core archive integration audit

Baseline: native main 3ce8666; Python archive composer-core (1).zip (31 files).
Archive unit suite: 12 passed. Those fixture/mock tests do not establish live application completion.

| Archive modules | Native counterpart | Decision |
| --- | --- | --- |
| intent, models, planner | orchestration assisted, core architecture | Import advisory discovery JSON into the existing native intent validator and scheduler binding request API. No second planner for execution. |
| discovery | repository acquisition, CLI external discovery, semantic retrieval | Keep native provenance rules; suggestions from the Python catalog are not source pins (latest-release and branch fallback occur). |
| brain inspector, extractor graph/locator/slicer/capsule_builder | intelligence analysis and capsule | Retain native multi-language analyzer; Python symbol-level slicing and import-closure proof still require separate verification. |
| brain reasoner, integrator, synthesizer | orchestration assisted/context/glue, integration glue | Keep typed glue and caller-approved contracts; do not execute unrestricted generated Python. |
| verifier, extractor capsule_verifier | integration verifier, scheduler evidence | Do not treat AST/import checks as behavioral verification. Python isolated mode is not a security sandbox. |
| brain runtime_loop, agent, engine | native scheduler and repair | Do not port host subprocess execution, missing-check success, unsupported-runtime success, repair of generated tests, or failed-output publication. |
| rust_bridge, server, CLI, llm_client | native API/CLI/model adapter | Keep one execution authority. Python bridge is advisory and can accept unavailable validation. |

## Safe first integration

Generate the archive's discovery JSON using its offline/mock configuration, then pass the resulting JSON to the native command:

    composer import-core-plan --blueprint discovery.json --output imported.json

The output retains the source blueprint and hashes the original input, normalizes snake_case capability IDs to native kebab-case, checks dependencies using the native intent validator, compiles the original requirement into the existing architecture, and lists unresolved native binding requests. This is strictly advisory: the imported repository URLs, license claims, revision strings and runtime constraints are not approved or enforced execution bindings. Capability waves are not the native execution DAG. No code is downloaded or run. The original architecture and independently reviewed typed bindings remain required for actual execution. Cross-language behavioral verification, candidate acquisition and full application synthesis are not completed by this bridge.
