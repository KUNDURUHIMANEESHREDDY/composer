//! Compile a bounded, caller-supplied formal model into advisory application
//! contracts. The existing verifier remains the only execution authority.
use crate::reference_contract::{
    Expr, Scalar, Type, evaluate, expression_type, parse_scalar, scalar_type,
};
use composer_integration::{
    ApplicationConcurrentCall, ApplicationSqliteContract, ApplicationStateTrace,
    ApplicationStateTransition, validate_application_state_traces,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    group_sizes: Vec<usize>,
    state_fields: Vec<Field>,
    rules: Vec<Rule>,
    traces: Vec<Trace>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Field {
    name: String,
    ty: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    group_index: usize,
    component_index: usize,
    #[serde(default)]
    concurrent: bool,
    operation_fields: Vec<Field>,
    updates: BTreeMap<String, Expr>,
    result_type: String,
    result: Expr,
    #[serde(default)]
    database_additions: BTreeMap<String, Expr>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trace {
    initial_state: Value,
    transitions: Vec<Call>,
    database: Option<Database>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    group_index: usize,
    component_index: usize,
    operation: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Concurrent {
    group_index: usize,
    component_index: usize,
    state: Value,
    operation: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Database {
    python_image_id: String,
    #[serde(default)]
    concurrent_calls: Vec<Concurrent>,
}

#[derive(Debug, Serialize)]
pub struct ApplicationContractDraft {
    pub model_sha256: String,
    pub state_traces: Vec<ApplicationStateTrace>,
    pub transitions_derived: usize,
    pub concurrent_calls_derived: usize,
    pub database_contracts_derived: usize,
    pub execution_authorized: bool,
    pub independently_verified: bool,
    pub assurance: &'static str,
}

fn key_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control)
}
fn fields_valid(fields: &[Field]) -> Result<Vec<Type>, String> {
    let mut names = BTreeSet::new();
    fields
        .iter()
        .map(|f| {
            if !key_ok(&f.name) || !names.insert(&f.name) || f.ty == "&str" {
                return Err("invalid or duplicate application field".into());
            }
            scalar_type(&f.ty)
        })
        .collect()
}
fn typed_value(value: &Value, ty: &str) -> Result<Scalar, String> {
    let text = match scalar_type(ty)? {
        Type::Text => value.as_str().ok_or("expected JSON string")?.to_owned(),
        Type::Boolean if value.is_boolean() => value.to_string(),
        Type::Integer if value.is_i64() || value.is_u64() => value.to_string(),
        Type::List if value.is_array() => value.to_string(),
        _ => return Err("JSON value differs from declared type".into()),
    };
    parse_scalar(&text, ty)
}
fn json_value(value: Scalar, ty: &str) -> Result<Value, String> {
    let text = value.text();
    if parse_scalar(&text, ty)? != value {
        return Err("result exceeds declared field type".into());
    }
    if scalar_type(ty)? == Type::Text {
        Ok(json!(text))
    } else {
        serde_json::from_str(&text).map_err(|_| "invalid result JSON".into())
    }
}
fn read_fields(value: &Value, fields: &[Field]) -> Result<Vec<Scalar>, String> {
    let obj = value.as_object().ok_or("expected exact JSON object")?;
    if obj.len() != fields.len() {
        return Err("application object field count differs".into());
    }
    fields
        .iter()
        .map(|f| typed_value(obj.get(&f.name).ok_or("missing application field")?, &f.ty))
        .collect()
}
fn verify_type(expr: &Expr, types: &[Type], expected: Type) -> Result<(), String> {
    if expression_type(expr, types, 0, &mut 0)? != expected {
        return Err("application expression type mismatch".into());
    }
    Ok(())
}
fn run_rule(
    rule: &Rule,
    fields: &[Field],
    state: &Value,
    operation: &Value,
    rows: Option<&mut BTreeMap<String, i64>>,
) -> Result<(Value, Value), String> {
    let mut inputs = read_fields(state, fields)?;
    inputs.extend(read_fields(operation, &rule.operation_fields)?);
    let mut next = state.as_object().ok_or("expected state object")?.clone();
    // All assignments observe the pre-transition snapshot, never partial writes.
    for (field, expr) in &rule.updates {
        let ty = &fields
            .iter()
            .find(|f| f.name == *field)
            .ok_or("unknown updated field")?
            .ty;
        next.insert(field.clone(), json_value(evaluate(expr, &inputs)?, ty)?);
    }
    let result = json_value(evaluate(&rule.result, &inputs)?, &rule.result_type)?;
    if !rule.database_additions.is_empty() {
        let rows = rows.ok_or("database effects require a disposable database contract")?;
        for (key, expr) in &rule.database_additions {
            let Scalar::Integer(delta) = evaluate(expr, &inputs)? else {
                return Err("database delta must be integer".into());
            };
            let delta = i64::try_from(delta).map_err(|_| "database delta exceeds i64")?;
            let row = rows.entry(key.clone()).or_default();
            *row = row.checked_add(delta).ok_or("database row overflow")?;
            if rows.len() > 256 {
                return Err("database row bound exceeded".into());
            }
        }
    }
    Ok((Value::Object(next), result))
}

pub fn derive_application_contract(bytes: &[u8]) -> Result<ApplicationContractDraft, String> {
    if bytes.len() > 131072 {
        return Err("application specification exceeds byte bound".into());
    }
    let m: Model =
        serde_json::from_slice(bytes).map_err(|_| "invalid application specification schema")?;
    if !(2..=16).contains(&m.group_sizes.len())
        || m.group_sizes.iter().any(|n| !(1..=8).contains(n))
        || m.group_sizes.iter().sum::<usize>() > 16
        || !(1..=8).contains(&m.state_fields.len())
        || !(1..=32).contains(&m.rules.len())
        || !(1..=4).contains(&m.traces.len())
    {
        return Err("application specification exceeds structural bounds".into());
    }
    let state_types = fields_valid(&m.state_fields)?;
    let mut rules = BTreeMap::new();
    for r in &m.rules {
        if m.group_sizes
            .get(r.group_index)
            .is_none_or(|n| r.component_index >= *n)
            || r.operation_fields.len() + m.state_fields.len() > 8
            || r.database_additions.len() > 16
            || r.updates.len() > m.state_fields.len()
            || rules
                .insert((r.group_index, r.component_index, r.concurrent), r)
                .is_some()
        {
            return Err("invalid or duplicate application rule".into());
        }
        let mut types = state_types.clone();
        types.extend(fields_valid(&r.operation_fields)?);
        for (field, expr) in &r.updates {
            let i = m
                .state_fields
                .iter()
                .position(|f| f.name == *field)
                .ok_or("unknown updated state field")?;
            verify_type(expr, &types, state_types[i])?;
        }
        verify_type(&r.result, &types, scalar_type(&r.result_type)?)?;
        for (key, expr) in &r.database_additions {
            if !key_ok(key) {
                return Err("invalid database key".into());
            }
            verify_type(expr, &types, Type::Integer)?;
        }
    }
    let mut derived = Vec::new();
    let (mut steps, mut calls, mut databases) = (0, 0, 0);
    for t in &m.traces {
        if !(2..=16).contains(&t.transitions.len()) {
            return Err("invalid trace length".into());
        }
        read_fields(&t.initial_state, &m.state_fields)?;
        let mut state = t.initial_state.clone();
        let mut transitions = Vec::new();
        let mut rows = BTreeMap::new();
        for call in &t.transitions {
            let r = rules
                .get(&(call.group_index, call.component_index, false))
                .ok_or("missing sequential route rule")?;
            let (next, result) = run_rule(
                r,
                &m.state_fields,
                &state,
                &call.operation,
                t.database.as_ref().map(|_| &mut rows),
            )?;
            transitions.push(ApplicationStateTransition {
                group_index: call.group_index,
                component_index: call.component_index,
                operation: call.operation.clone(),
                expected_state: next.clone(),
                expected_result: result,
            });
            state = next;
            steps += 1;
        }
        let database = if let Some(db) = &t.database {
            if !matches!(db.concurrent_calls.len(), 0 | 2) {
                return Err("database batch requires zero or two calls".into());
            }
            let mut concurrent_calls = Vec::new();
            // Each request has an explicit immutable snapshot. Only additive
            // database effects commute; no assumptions about other effects.
            for call in &db.concurrent_calls {
                let r = rules
                    .get(&(call.group_index, call.component_index, true))
                    .ok_or("missing concurrent route rule")?;
                let (next, result) = run_rule(
                    r,
                    &m.state_fields,
                    &call.state,
                    &call.operation,
                    Some(&mut rows),
                )?;
                concurrent_calls.push(ApplicationConcurrentCall {
                    group_index: call.group_index,
                    component_index: call.component_index,
                    input: json!({"state":call.state,"operation":call.operation}),
                    expected_output: json!({"state":next,"result":result}),
                });
                calls += 1;
            }
            databases += 1;
            Some(ApplicationSqliteContract {
                python_image_id: db.python_image_id.clone(),
                expected_rows: rows,
                concurrent_calls,
                persistent_sessions: Vec::new(),
            })
        } else {
            None
        };
        if steps + calls > 32 {
            return Err("application transition budget exceeded".into());
        }
        derived.push(ApplicationStateTrace {
            initial_state: t.initial_state.clone(),
            transitions,
            database,
        });
    }
    validate_application_state_traces(&m.group_sizes, &derived).map_err(|e| e.to_string())?;
    Ok(ApplicationContractDraft {
        model_sha256: format!("{:x}", Sha256::digest(bytes)),
        state_traces: derived,
        transitions_derived: steps,
        concurrent_calls_derived: calls,
        database_contracts_derived: databases,
        execution_authorized: false,
        independently_verified: false,
        assurance: "caller_formal_model_derived_draft_not_independent_application_verification",
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    fn input(index: usize) -> Value {
        json!({"kind":"input","index":index})
    }
    fn integer(value: i64) -> Value {
        json!({"kind":"integer","value":value})
    }
    fn binary(op: &str, l: Value, r: Value) -> Value {
        json!({"kind":"binary","op":op,"left":l,"right":r})
    }
    fn rule(g: usize, c: usize, concurrent: bool) -> Value {
        let next = binary("add", input(0), input(1));
        let mut additions = json!({"value":input(1)});
        if concurrent {
            additions[if g == 1 { "python-ready" } else { "node-ready" }] = integer(1);
        }
        json!({"group_index":g,"component_index":c,"concurrent":concurrent,
            "operation_fields":if concurrent {json!([{"name":"delta","ty":"i64"},{"name":"concurrent","ty":"bool"}])}else{json!([{"name":"delta","ty":"i64"}])},
            "updates":{"value":next},"result_type":"i64","result":next,"database_additions":additions})
    }
    /// Matches the pre-existing independently authored live SQLite oracle;
    /// never derive or modify that oracle from this specification.
    pub(crate) fn concurrent_fixture_model(image: &str) -> Value {
        let calls = [(0, 0, 2), (1, 1, 3), (0, 1, 1), (1, 0, 3), (0, 0, -2)]
            .into_iter()
            .map(|(g, c, d)| json!({"group_index":g,"component_index":c,"operation":{"delta":d}}))
            .collect::<Vec<_>>();
        let concurrent=[(1,0),(0,1)].into_iter().map(|(g,c)|json!({"group_index":g,"component_index":c,"state":{"value":0},"operation":{"delta":3,"concurrent":true}})).collect::<Vec<_>>();
        json!({"group_sizes":[2,2],"state_fields":[{"name":"value","ty":"i64"}],
            "rules":[rule(0,0,false),rule(0,1,false),rule(1,0,false),rule(1,1,false),rule(1,0,true),rule(0,1,true)],
            "traces":[{"initial_state":{"value":0},"transitions":calls,"database":{"python_image_id":image,"concurrent_calls":concurrent}}]})
    }
    #[test]
    fn derives_persisted_rows_and_concurrent_outputs() {
        let image = format!("sha256:{}", "a".repeat(64));
        let spec = concurrent_fixture_model(&image);
        let r = derive_application_contract(&serde_json::to_vec(&spec).unwrap()).unwrap();
        assert_eq!(
            (
                r.transitions_derived,
                r.concurrent_calls_derived,
                r.database_contracts_derived
            ),
            (5, 2, 1)
        );
        assert!(!r.execution_authorized && !r.independently_verified);
        let t = &r.state_traces[0];
        assert_eq!(t.transitions[4].expected_state, json!({"value":7}));
        let db = t.database.as_ref().unwrap();
        assert_eq!(
            db.expected_rows,
            BTreeMap::from([
                ("value".into(), 13),
                ("node-ready".into(), 1),
                ("python-ready".into(), 1)
            ])
        );
        assert_eq!(
            db.concurrent_calls[0].expected_output,
            json!({"state":{"value":3},"result":3})
        );
    }
    #[test]
    fn rejects_unknown_routes_bad_types_and_database_overflow() {
        let image = format!("sha256:{}", "a".repeat(64));
        for change in 0..4 {
            let mut spec = concurrent_fixture_model(&image);
            match change {
                0 => spec["traces"][0]["transitions"][0]["component_index"] = json!(9),
                1 => spec["rules"][0]["updates"]["value"] = json!({"kind":"boolean","value":true}),
                2 => spec["traces"][0]["transitions"][0]["operation"]["delta"] = json!("2"),
                _ => spec["rules"][0]["database_additions"]["value"] = integer(i64::MAX),
            }
            assert!(derive_application_contract(&serde_json::to_vec(&spec).unwrap()).is_err());
        }
    }
    #[test]
    fn nested_updates_read_the_same_pre_transition_snapshot() {
        let mut r = rule(0, 0, false);
        r["database_additions"] = json!({});
        r["updates"] = json!({"value":binary("mul",binary("add",input(0),input(2)),input(1)),"factor":input(0)});
        r["result"] = binary("add", input(0), input(1));
        let rule: Rule = serde_json::from_value(r).unwrap();
        let fields = vec![
            Field {
                name: "value".into(),
                ty: "i64".into(),
            },
            Field {
                name: "factor".into(),
                ty: "i64".into(),
            },
        ];
        let (state, result) = run_rule(
            &rule,
            &fields,
            &json!({"value":2,"factor":3}),
            &json!({"delta":4}),
            None,
        )
        .unwrap();
        assert_eq!(state, json!({"value":18,"factor":2}));
        assert_eq!(result, json!(5));
    }
}
