//! Model proposes a bounded expression; independent evidence is withheld from
//! the model and checked by the same deterministic reference interpreter.
use crate::{
    CompositionModel,
    contract_draft::{clean, parse_signature},
    reference_contract::{Expr, evaluate, expression_type, parse_scalar, scalar_type},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub(crate) const SYSTEM: &str = "Extract the behavior into a typed expression. Return JSON {expression,uncertainties}. Expression is a JSON tree, not code. Nodes: {kind:input,index:0} (zero-based argument index), {kind:integer,value:1}, {kind:boolean,value:true}, {kind:text,value:string}, {kind:list,values:[integers]}, {kind:unary,op:NAME,value:expression}, {kind:binary,op:NAME,left:expression,right:expression}, {kind:if,condition:expression,then_value:expression,else_value:expression}. Unary ops: neg,not,length (Unicode scalar count or list length),ascii_lower,reverse,sum,sort. Binary ops: add,sub,mul,div,rem,eq,ne,lt,le,gt,ge,and,or,contains,concat,push. Integer division truncates toward zero. List type Vec<i64>. For a transition signature the first argument is current state; return next state. Use only supported operations, at most 32 nodes, depth 4. For ambiguous or unsupported requirements return expression:null and nonempty uncertainties. Never guess or invent capabilities. Return [] for no uncertainties. No code or approval.";

pub(crate) fn schema() -> Value {
    let mut defs = serde_json::Map::new();
    for d in 0..=4 {
        let mut nodes = vec![
            json!({"type":"object","additionalProperties":false,"required":["kind","index"],"properties":{"kind":{"const":"input"},"index":{"type":"integer","minimum":0,"maximum":3}}}),
            json!({"type":"object","additionalProperties":false,"required":["kind","value"],"properties":{"kind":{"const":"integer"},"value":{"type":"integer"}}}),
            json!({"type":"object","additionalProperties":false,"required":["kind","value"],"properties":{"kind":{"const":"boolean"},"value":{"type":"boolean"}}}),
            json!({"type":"object","additionalProperties":false,"required":["kind","value"],"properties":{"kind":{"const":"text"},"value":{"type":"string","maxLength":256}}}),
            json!({"type":"object","additionalProperties":false,"required":["kind","values"],"properties":{"kind":{"const":"list"},"values":{"type":"array","maxItems":32,"items":{"type":"integer"}}}}),
        ];
        if d > 0 {
            let child = json!({"$ref":format!("#/$defs/expr{}",d-1)});
            nodes.extend([
                json!({"type":"object","additionalProperties":false,"required":["kind","op","value"],"properties":{"kind":{"const":"unary"},"op":{"enum":["neg","not","length","ascii_lower","reverse","sum","sort"]},"value":child}}),
                json!({"type":"object","additionalProperties":false,"required":["kind","op","left","right"],"properties":{"kind":{"const":"binary"},"op":{"enum":["add","sub","mul","div","rem","eq","ne","lt","le","gt","ge","and","or","contains","concat","push"]},"left":child,"right":child}}),
                json!({"type":"object","additionalProperties":false,"required":["kind","condition","then_value","else_value"],"properties":{"kind":{"const":"if"},"condition":child,"then_value":child,"else_value":child}}),
            ]);
        }
        defs.insert(format!("expr{d}"), json!({"anyOf":nodes}));
    }
    json!({"$defs":defs,"type":"object","additionalProperties":false,"required":["expression","uncertainties"],"properties":{"expression":{"anyOf":[{"$ref":"#/$defs/expr4"},{"type":"null"}]},"uncertainties":{"type":"array","maxItems":8,"items":{"type":"string"}}}})
}

pub(crate) const CATALOG_SYSTEM: &str = "Select the single supplied candidate ID whose behavior matches the requirement. Inputs are numbered from zero; input 0 is current state for transitions. Return JSON with choice (exact candidate ID or null if no match) and uncertainties (empty array if clear). Never invent an ID.";
pub(crate) fn catalog_schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["choice","uncertainties"],"properties":{"choice":{"anyOf":[{"type":"string"},{"type":"null"}]},"uncertainties":{"type":"array","maxItems":8,"items":{"type":"string"}}}})
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogProposal {
    choice: Option<String>,
    uncertainties: Vec<String>,
}

fn typed_catalog(
    params: &[crate::reference_contract::Type],
    output: crate::reference_contract::Type,
) -> Result<Vec<Value>, String> {
    let mut candidates = Vec::new();
    let mut add = |behavior: String, expression: Value| -> Result<(), String> {
        let node: Expr = serde_json::from_value(expression.clone())
            .map_err(|_| "internal catalog expression invalid")?;
        if expression_type(&node, params, 0, &mut 0).ok() == Some(output) {
            candidates.push(json!({"id":format!("c{}",candidates.len()),"behavior":behavior,"expression":expression}));
        }
        Ok(())
    };
    let input = |i| json!({"kind":"input","index":i});
    let unary = [
        ("neg", "arithmetic negation"),
        ("not", "boolean negation"),
        ("length", "count Unicode scalar values or list elements"),
        ("ascii_lower", "ASCII lowercase"),
        ("reverse", "reverse order"),
        ("sum", "sum integer list elements"),
        (
            "sort",
            "sort signed integers ascending retaining duplicates",
        ),
    ];
    let binary = [
        ("add", "add"),
        ("sub", "subtract second from first"),
        ("mul", "multiply"),
        ("div", "divide first by second truncating toward zero"),
        ("rem", "signed remainder"),
        ("eq", "equal"),
        ("ne", "not equal"),
        ("lt", "first less than second"),
        ("le", "first less than or equal to second"),
        ("gt", "first greater than second"),
        ("ge", "first greater than or equal to second"),
        ("and", "boolean and"),
        ("or", "boolean or"),
        ("contains", "first contains second"),
        ("concat", "concatenate first followed by second"),
        (
            "push",
            "append second integer to end of first list retaining order and duplicates",
        ),
    ];
    for i in 0..params.len() {
        add(format!("return input {i} unchanged"), input(i))?;
        for (op, desc) in unary {
            add(
                format!("{desc} of input {i}"),
                json!({"kind":"unary","op":op,"value":input(i)}),
            )?;
        }
        for j in 0..params.len() {
            if i == j {
                continue;
            }
            for (op, desc) in binary {
                add(
                    format!("{desc}: input {i}, input {j}"),
                    json!({"kind":"binary","op":op,"left":input(i),"right":input(j)}),
                )?;
            }
        }
    }
    if candidates.is_empty() || candidates.len() > 64 {
        return Err(
            "typed catalog requires 1-64 eligible operations; use expression-tree mode".into(),
        );
    }
    Ok(candidates)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    requirement: String,
    signature: String,
    #[serde(default)]
    cases: Vec<Case>,
    #[serde(default)]
    traces: Vec<Trace>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    inputs: Vec<String>,
    expected: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Trace {
    initial: String,
    steps: Vec<Step>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    inputs: Vec<String>,
    expected_state: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    expression: Option<Expr>,
    uncertainties: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct ExtractedSpecification {
    pub requirement: String,
    pub signature: String,
    pub expression: Option<Value>,
    pub uncertainties: Vec<String>,
    pub evidence_sha256: String,
    pub cases_checked: usize,
    pub transition_steps_checked: usize,
    pub evidence_matches: bool,
    pub specification_independently_verified: bool,
    pub execution_authorized: bool,
    pub assurance: &'static str,
}
pub fn extract_reference_spec(
    model: &dyn CompositionModel,
    evidence: &[u8],
) -> Result<ExtractedSpecification, String> {
    extract_inner(model, evidence, false)
}
pub fn extract_catalog_spec(
    model: &dyn CompositionModel,
    evidence: &[u8],
) -> Result<ExtractedSpecification, String> {
    extract_inner(model, evidence, true)
}
fn extract_inner(
    model: &dyn CompositionModel,
    evidence: &[u8],
    catalog: bool,
) -> Result<ExtractedSpecification, String> {
    if evidence.len() > 65536 {
        return Err("evidence exceeds byte bound".into());
    }
    let e: Evidence =
        serde_json::from_slice(evidence).map_err(|_| "invalid independent evidence schema")?;
    if !clean(&e.requirement, 4096) {
        return Err("invalid requirement".into());
    }
    let (_, params, result) = parse_signature(&e.signature)?;
    if !(1..=4).contains(&params.len()) || e.cases.len() > 64 || e.traces.len() > 8 {
        return Err("invalid evidence bounds".into());
    }
    let types = params
        .iter()
        .map(|t| scalar_type(t))
        .collect::<Result<Vec<_>, _>>()?;
    let output_type = scalar_type(result)?;
    let mut unique = BTreeSet::new();
    for c in &e.cases {
        if c.inputs.len() != params.len() {
            return Err("evidence arity mismatch".into());
        }
        let canonical = c
            .inputs
            .iter()
            .zip(&params)
            .map(|(v, t)| parse_scalar(v, t).map(|s| s.text()))
            .collect::<Result<Vec<_>, _>>()?;
        parse_scalar(&c.expected, result)?;
        if !unique.insert(canonical) {
            return Err("duplicate evidence inputs".into());
        }
    }
    let transition_count = e.traces.iter().map(|t| t.steps.len()).sum::<usize>();
    if !e.traces.is_empty() {
        if params[0] != result || params.len() < 2 || e.traces.len() < 2 || transition_count > 64 {
            return Err("traces require 2-8 sequences with matching state input/output type and at least one event input".into());
        }
        let mut sequences = BTreeSet::new();
        for t in &e.traces {
            if !(2..=16).contains(&t.steps.len()) {
                return Err("each trace needs 2-16 steps".into());
            }
            let initial = parse_scalar(&t.initial, params[0])?.text();
            let mut key = vec![vec![initial]];
            for step in &t.steps {
                if step.inputs.len() != params.len() - 1 {
                    return Err("transition input arity mismatch".into());
                }
                key.push(
                    step.inputs
                        .iter()
                        .zip(&params[1..])
                        .map(|(v, t)| parse_scalar(v, t).map(|s| s.text()))
                        .collect::<Result<Vec<_>, _>>()?,
                );
                parse_scalar(&step.expected_state, result)?;
            }
            if !sequences.insert(key) {
                return Err("duplicate state trace".into());
            }
        }
    } else {
        let minimum = if params == ["bool"] { 2 } else { 3 };
        if unique.len() < minimum {
            return Err("insufficient independent cases".into());
        }
    }
    // Never send expected values, probe inputs, trace initial state, or
    // observed mismatches to the proposer. No test-guided retries.
    let mode = if e.traces.is_empty() {
        "pure"
    } else {
        "state_transition"
    };
    let p: Proposal = if catalog {
        let candidates = typed_catalog(&types, output_type)?;
        let descriptions = candidates
            .iter()
            .map(|c| json!({"id":c["id"],"behavior":c["behavior"]}))
            .collect::<Vec<_>>();
        let raw=model.complete(CATALOG_SYSTEM,&json!({"requirement":e.requirement,"signature":e.signature,"mode":mode,"candidates":descriptions}))?;
        if raw.len() > 32768 {
            return Err("specification proposal exceeds bound".into());
        }
        let chosen: CatalogProposal =
            serde_json::from_str(&raw).map_err(|_| "invalid catalog proposal")?;
        let expression = match chosen.choice {
            None => None,
            Some(id) => {
                let candidate = candidates
                    .iter()
                    .find(|c| c["id"].as_str() == Some(id.as_str()))
                    .ok_or("model chose an unknown typed expression ID")?;
                Some(
                    serde_json::from_value(candidate["expression"].clone())
                        .map_err(|_| "invalid typed expression")?,
                )
            }
        };
        Proposal {
            expression,
            uncertainties: chosen.uncertainties,
        }
    } else {
        let raw = model.complete(
            SYSTEM,
            &json!({"requirement":e.requirement,"signature":e.signature,"mode":mode}),
        )?;
        if raw.len() > 32768 {
            return Err("specification proposal exceeds bound".into());
        }
        serde_json::from_str(&raw).map_err(|_| "invalid specification proposal")?
    };
    if p.uncertainties.len() > 8 || p.uncertainties.iter().any(|u| !clean(u, 512)) {
        return Err("invalid specification uncertainties".into());
    }
    let mut report = ExtractedSpecification {
        requirement: e.requirement,
        signature: e.signature.clone(),
        expression: None,
        uncertainties: p.uncertainties,
        evidence_sha256: format!("{:x}", Sha256::digest(evidence)),
        cases_checked: 0,
        transition_steps_checked: 0,
        evidence_matches: false,
        specification_independently_verified: false,
        execution_authorized: false,
        assurance: "model_extracted_specification_finite_evidence_only",
    };
    let Some(expr) = p.expression else {
        if report.uncertainties.is_empty() {
            return Err("missing expression and uncertainty".into());
        }
        return Ok(report);
    };
    if expression_type(&expr, &types, 0, &mut 0)? != output_type {
        return Err("proposed expression type differs from signature".into());
    }
    report.expression =
        Some(serde_json::to_value(&expr).map_err(|_| "expression serialization failed")?);
    if !report.uncertainties.is_empty() {
        return Ok(report);
    }
    for (i, c) in e.cases.iter().enumerate() {
        let inputs = c
            .inputs
            .iter()
            .zip(&params)
            .map(|(v, t)| parse_scalar(v, t))
            .collect::<Result<Vec<_>, _>>()?;
        let expected = parse_scalar(&c.expected, result)?;
        let actual = evaluate(&expr, &inputs)?;
        if actual != expected {
            return Err(format!(
                "independent case {i} rejected proposed specification"
            ));
        }
        report.cases_checked += 1;
    }
    for (i, t) in e.traces.iter().enumerate() {
        let mut state = parse_scalar(&t.initial, params[0])?;
        for (j, step) in t.steps.iter().enumerate() {
            let mut inputs = vec![state];
            inputs.extend(
                step.inputs
                    .iter()
                    .zip(&params[1..])
                    .map(|(v, t)| parse_scalar(v, t))
                    .collect::<Result<Vec<_>, _>>()?,
            );
            state = evaluate(&expr, &inputs)?;
            if state != parse_scalar(&step.expected_state, result)? {
                return Err(format!(
                    "independent trace {i} step {j} rejected proposed specification"
                ));
            }
            report.transition_steps_checked += 1;
        }
    }
    report.evidence_matches = true;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Proposer(Value);
    impl CompositionModel for Proposer {
        fn complete(&self, system: &str, input: &Value) -> Result<String, String> {
            assert_eq!(system, SYSTEM);
            assert_eq!(input.as_object().unwrap().len(), 3);
            assert!(input.get("cases").is_none() && input.get("traces").is_none());
            Ok(json!({"expression":self.0,"uncertainties":[]}).to_string())
        }
    }
    fn evidence(requirement: &str, signature: &str, cases: Value, traces: Value) -> Vec<u8> {
        serde_json::to_vec(
            &json!({"requirement":requirement,"signature":signature,"cases":cases,"traces":traces}),
        )
        .unwrap()
    }
    #[test]
    fn catalog_rejects_unknown_ids_and_withholds_evidence() {
        struct Select(bool);
        impl CompositionModel for Select {
            fn complete(&self, system: &str, input: &Value) -> Result<String, String> {
                assert_eq!(system, CATALOG_SYSTEM);
                assert_eq!(input.as_object().unwrap().len(), 4);
                assert!(input.get("cases").is_none() && input.get("traces").is_none());
                let c = input["candidates"].as_array().unwrap();
                assert!(c.iter().all(|c| c.get("expression").is_none()));
                let id = if self.0 {
                    c.iter()
                        .find(|c| c["behavior"].as_str().unwrap().contains("ascending"))
                        .unwrap()["id"]
                        .clone()
                } else {
                    json!("unknown")
                };
                Ok(json!({"choice":id,"uncertainties":[]}).to_string())
            }
        }
        let e = evidence(
            "Sort integers",
            "ported(Vec<i64>)->Vec<i64>",
            json!([{"inputs":["[]"],"expected":"[]"},{"inputs":["[3,1,3]"],"expected":"[1,3,3]"},{"inputs":["[-1,2,-3]"],"expected":"[-3,-1,2]"}]),
            json!([]),
        );
        assert!(
            extract_catalog_spec(&Select(true), &e)
                .unwrap()
                .evidence_matches
        );
        assert!(extract_catalog_spec(&Select(false), &e).is_err());
    }
    #[test]
    fn text_scalar_length_withheld_examples() {
        let e = evidence(
            "Count Unicode scalar values",
            "ported(&str)->usize",
            json!([
            {"inputs":[""],"expected":"0"},{"inputs":["a b"],"expected":"3"},{"inputs":["\u{e9}\u{1f642}"],"expected":"2"}]),
            json!([]),
        );
        let r = extract_reference_spec(
            &Proposer(json!({"kind":"unary","op":"length","value":{"kind":"input","index":0}})),
            &e,
        )
        .unwrap();
        assert_eq!(r.cases_checked, 3);
        assert!(
            r.evidence_matches
                && !r.execution_authorized
                && !r.specification_independently_verified
        );
    }
    #[test]
    fn list_sort_and_wrong_proposal_rejected() {
        let e = evidence(
            "Sort integers ascending",
            "ported(Vec<i64>)->Vec<i64>",
            json!([
            {"inputs":["[]"],"expected":"[]"},{"inputs":["[3,1,3]"],"expected":"[1,3,3]"},{"inputs":["[0,-2,1]"],"expected":"[-2,0,1]"}]),
            json!([]),
        );
        let expr =
            |op| Proposer(json!({"kind":"unary","op":op,"value":{"kind":"input","index":0}}));
        assert!(
            extract_reference_spec(&expr("sort"), &e)
                .unwrap()
                .evidence_matches
        );
        assert!(extract_reference_spec(&expr("reverse"), &e).is_err());
    }
    #[test]
    fn state_transition_replays_evolving_state_and_rejects_wrong_transition() {
        let e = evidence(
            "Append an integer to the queue",
            "step(Vec<i64>,i64)->Vec<i64>",
            json!([]),
            json!([
            {"initial":"[]","steps":[{"inputs":["2"],"expected_state":"[2]"},{"inputs":["-1"],"expected_state":"[2,-1]"}]},
            {"initial":"[7]","steps":[{"inputs":["7"],"expected_state":"[7,7]"},{"inputs":["0"],"expected_state":"[7,7,0]"}]}]),
        );
        let r=extract_reference_spec(&Proposer(json!({"kind":"binary","op":"push","left":{"kind":"input","index":0},"right":{"kind":"input","index":1}})),&e).unwrap();
        assert_eq!(r.transition_steps_checked, 4);
        assert!(r.evidence_matches);
        assert!(extract_reference_spec(&Proposer(json!({"kind":"input","index":0})), &e).is_err());
    }
    #[test]
    fn ambiguity_and_unsupported_nodes_never_authorize_execution() {
        struct Ambiguous;
        impl CompositionModel for Ambiguous {
            fn complete(&self, _: &str, _: &Value) -> Result<String, String> {
                Ok(r#"{"expression":null,"uncertainties":["Unspecified ordering"]}"#.into())
            }
        }
        let e = evidence(
            "Reorder values",
            "ported(Vec<i64>)->Vec<i64>",
            json!([
            {"inputs":["[]"],"expected":"[]"},{"inputs":["[2,1]"],"expected":"[1,2]"},{"inputs":["[0]"],"expected":"[0]"}]),
            json!([]),
        );
        let r = extract_reference_spec(&Ambiguous, &e).unwrap();
        assert!(!r.evidence_matches && !r.execution_authorized);
        assert!(
            extract_reference_spec(&Proposer(json!({"kind":"code","source":"panic!()"})), &e)
                .is_err()
        );
    }
}
