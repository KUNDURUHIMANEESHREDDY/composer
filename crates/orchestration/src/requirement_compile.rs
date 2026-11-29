//! A controlled requirement compiler, not unrestricted language inference.
//! Explicit declarations and expressions are parsed before evidence is read.
use crate::contract_draft::identifier;
use crate::reference_contract::{Expr, expression_type, scalar_type};
use crate::{ApplicationContractDraft, derive_application_contract};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize)]
struct Field {
    name: String,
    ty: String,
}
#[derive(Serialize)]
struct Component {
    name: String,
    group: String,
    operation_fields: Vec<Field>,
    updates: BTreeMap<String, Value>,
    result_type: String,
    result: Value,
    database_additions: BTreeMap<String, Value>,
}
#[derive(Serialize)]
struct Layout {
    state_fields: Vec<Field>,
    components: Vec<Component>,
}

fn name(s: &str) -> Result<String, String> {
    if !identifier(s) {
        return Err("invalid requirement identifier".into());
    }
    Ok(s.into())
}
fn field(s: &str) -> Result<Field, String> {
    let (n, t) = s.split_once(" as ").ok_or("field must be NAME as TYPE")?;
    let ty = match t {
        "integer" => "i64",
        "boolean" => "bool",
        "text" => "String",
        "integer list" => "Vec<i64>",
        _ => return Err("unsupported declared type".into()),
    };
    Ok(Field {
        name: name(n)?,
        ty: ty.into(),
    })
}
fn expression(raw: &str, fields: &[Field], expected: &str) -> Result<Value, String> {
    // JSON literals and function-call notation are deliberately data-only.
    // The existing typed interpreter validates operator names, arity and types.
    fn parse(s: &str, fields: &[Field], depth: usize, count: &mut usize) -> Result<Value, String> {
        *count += 1;
        if depth > 8 || *count > 32 || s.len() > 1024 {
            return Err("requirement expression budget exceeded".into());
        }
        let s = s.trim();
        if let Some(i) = fields.iter().position(|f| f.name == s) {
            return Ok(json!({"kind":"input","index":i}));
        }
        if let Ok(n) = s.parse::<i64>() {
            return Ok(json!({"kind":"integer","value":n}));
        }
        if matches!(s, "true" | "false") {
            return Ok(json!({"kind":"boolean","value":s=="true"}));
        }
        if s.starts_with('"') {
            let text: String = serde_json::from_str(s).map_err(|_| "invalid string literal")?;
            return Ok(json!({"kind":"text","value":text}));
        }
        if s.starts_with('[') {
            let values: Vec<i64> = serde_json::from_str(s).map_err(|_| "invalid list literal")?;
            return Ok(json!({"kind":"list","values":values}));
        }
        let (op, tail) = s.split_once('(').ok_or("unknown expression operand")?;
        let inner = tail.strip_suffix(')').ok_or("unterminated expression")?;
        let mut parts = Vec::new();
        let mut start = 0;
        let mut level = 0i32;
        let mut quoted = false;
        let mut escaped = false;
        for (i, c) in inner.char_indices() {
            if quoted {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    quoted = false;
                }
                continue;
            }
            match c {
                '"' => quoted = true,
                '(' | '[' => level += 1,
                ')' | ']' => {
                    level -= 1;
                    if level < 0 {
                        return Err("unbalanced expression".into());
                    }
                }
                ',' if level == 0 => {
                    parts.push(&inner[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
        if quoted || level != 0 {
            return Err("unbalanced expression".into());
        }
        parts.push(&inner[start..]);
        if parts.iter().any(|s| s.trim().is_empty()) || parts.len() > 3 {
            return Err("invalid expression arity".into());
        }
        let args = parts
            .into_iter()
            .map(|p| parse(p, fields, depth + 1, count))
            .collect::<Result<Vec<_>, _>>()?;
        match args.as_slice() {
            [a] => Ok(json!({"kind":"unary","op":op,"value":a})),
            [a, b] => Ok(json!({"kind":"binary","op":op,"left":a,"right":b})),
            [a, b, c] if op == "if" => {
                Ok(json!({"kind":"if","condition":a,"then_value":b,"else_value":c}))
            }
            _ => Err("unsupported expression arity".into()),
        }
    }
    let v = parse(raw, fields, 0, &mut 0)?;
    let expr: Expr = serde_json::from_value(v.clone())
        .map_err(|_| "unsupported requirement expression operator")?;
    let types = fields
        .iter()
        .map(|f| scalar_type(&f.ty))
        .collect::<Result<Vec<_>, _>>()?;
    if expression_type(&expr, &types, 0, &mut 0)? != scalar_type(expected)? {
        return Err("requirement expression type differs from declaration".into());
    }
    Ok(v)
}
fn parse_requirement(requirement: &str) -> Result<Layout, String> {
    if requirement.len() > 8192 || requirement.lines().count() > 128 {
        return Err("requirement exceeds bounds".into());
    }
    let mut lines = requirement
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .peekable();
    let mut state_fields = Vec::new();
    let mut names = BTreeSet::new();
    while let Some(line) = lines.peek() {
        let Some(s) = line.strip_prefix("State ") else {
            break;
        };
        let f = field(
            s.strip_suffix('.')
                .ok_or("state declaration must end with a period")?,
        )?;
        if !names.insert(f.name.clone()) || state_fields.len() >= 4 {
            return Err("duplicate or excessive state field".into());
        }
        state_fields.push(f);
        lines.next();
    }
    if state_fields.is_empty() {
        return Err("requirement needs a state declaration".into());
    }
    let mut components = Vec::new();
    let mut routes = BTreeSet::new();
    while let Some(line) = lines.next() {
        let declaration = line
            .strip_prefix("Component ")
            .and_then(|s| s.strip_suffix('.'))
            .ok_or("expected component declaration")?;
        let (n, group) = match declaration.split_once(" in group ") {
            Some((n, g)) => (name(n)?, name(g)?),
            None => (name(declaration)?, name(declaration)?),
        };
        if !routes.insert(n.clone()) || components.len() >= 8 {
            return Err("duplicate or excessive component".into());
        }
        let mut operation_fields = Vec::new();
        let mut all = state_fields.clone();
        let mut local_names = names.clone();
        while let Some(line) = lines.peek() {
            let Some(s) = line.strip_prefix("Accept ") else {
                break;
            };
            let f = field(
                s.strip_suffix('.')
                    .ok_or("argument declaration must end with a period")?,
            )?;
            if !local_names.insert(f.name.clone()) || all.len() >= 8 {
                return Err("duplicate or excessive argument".into());
            }
            all.push(f.clone());
            operation_fields.push(f);
            lines.next();
        }
        let r = lines
            .next()
            .and_then(|s| s.strip_prefix("Result as "))
            .and_then(|s| s.strip_suffix('.'))
            .ok_or("expected result declaration")?;
        let result_type = field(&format!("result as {r}"))?.ty;
        let mut updates = BTreeMap::new();
        let mut database_additions = BTreeMap::new();
        let mut result = None;
        loop {
            let line = lines.next().ok_or("component missing End.")?;
            if line == "End." {
                break;
            }
            let line = line
                .strip_suffix('.')
                .ok_or("effect must end with a period")?;
            if let Some(s) = line.strip_prefix("Update ") {
                let (n, v) = s.split_once(" to ").ok_or("invalid update clause")?;
                let ty = &state_fields
                    .iter()
                    .find(|f| f.name == n)
                    .ok_or("update targets unknown state field")?
                    .ty;
                if updates
                    .insert(n.to_string(), expression(v, &all, ty)?)
                    .is_some()
                {
                    return Err("duplicate update".into());
                }
            } else if let Some(s) = line.strip_prefix("Add to row ") {
                let (n, v) = s
                    .split_once(" the value ")
                    .ok_or("invalid database clause")?;
                if database_additions
                    .insert(name(n)?, expression(v, &all, "i64")?)
                    .is_some()
                {
                    return Err("duplicate database effect".into());
                }
            } else if let Some(s) = line.strip_prefix("Return ") {
                if result.replace(expression(s, &all, &result_type)?).is_some() {
                    return Err("duplicate return".into());
                }
            } else {
                return Err("unsupported requirement clause".into());
            }
        }
        components.push(Component {
            name: n,
            group,
            operation_fields,
            updates,
            result_type,
            result: result.ok_or("missing return expression")?,
            database_additions,
        });
    }
    if components.len() < 2 {
        return Err("requirement needs at least two components".into());
    }
    Ok(Layout {
        state_fields,
        components,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    traces: Vec<Trace>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trace {
    initial_state: Value,
    transitions: Vec<Step>,
    database: Option<Database>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    component: String,
    operation: Value,
    expected_state: Value,
    expected_result: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Database {
    python_image_id: String,
    expected_rows: BTreeMap<String, i64>,
}
#[derive(Debug, Serialize)]
pub struct CompiledRequirement {
    pub requirement_sha256: String,
    pub formal_model: Value,
    pub named_routes: BTreeMap<String, (usize, usize)>,
    pub evidence_sha256: String,
    pub contract: ApplicationContractDraft,
    pub evidence_matches: bool,
    pub execution_authorized: bool,
    pub independently_verified: bool,
    pub assurance: &'static str,
}

pub fn compile_application_requirement(
    requirement: &str,
    evidence: &[u8],
) -> Result<CompiledRequirement, String> {
    let layout = parse_requirement(requirement)?;
    if evidence.len() > 131072 {
        return Err("acceptance evidence exceeds bounds".into());
    }
    let e: Evidence =
        serde_json::from_slice(evidence).map_err(|_| "invalid requirement acceptance schema")?;
    let mut rules = Vec::new();
    let mut groups = Vec::<String>::new();
    let mut group_sizes = Vec::<usize>::new();
    let mut named_routes = BTreeMap::new();
    for c in &layout.components {
        let g = if let Some(i) = groups.iter().position(|g| g == &c.group) {
            i
        } else {
            groups.push(c.group.clone());
            group_sizes.push(0);
            groups.len() - 1
        };
        let i = group_sizes[g];
        group_sizes[g] += 1;
        named_routes.insert(c.name.clone(), (g, i));
        rules.push(json!({"group_index":g,"component_index":i,"operation_fields":c.operation_fields,"updates":c.updates,"result_type":c.result_type,"result":c.result,"database_additions":c.database_additions}));
    }
    let mut traces = Vec::new();
    let mut acceptance = Vec::new();
    let mut covered = BTreeSet::new();
    for t in e.traces {
        let mut calls = Vec::new();
        let mut checks = Vec::new();
        for s in t.transitions {
            let &(g, i) = named_routes
                .get(&s.component)
                .ok_or("acceptance references unknown component")?;
            covered.insert((g, i));
            let call = json!({"group_index":g,"component_index":i,"operation":s.operation});
            let mut check = call.clone();
            check["expected_state"] = s.expected_state;
            check["expected_result"] = s.expected_result;
            calls.push(call);
            checks.push(check);
        }
        let database = t
            .database
            .as_ref()
            .map(|d| json!({"python_image_id":d.python_image_id}));
        let expected_db=t.database.as_ref().map(|d|json!({"python_image_id":d.python_image_id,"expected_rows":d.expected_rows,"concurrent_calls":[],"persistent_sessions":[],"service_request_waves":[]}));
        traces
            .push(json!({"initial_state":t.initial_state,"transitions":calls,"database":database}));
        acceptance.push(
            json!({"initial_state":t.initial_state,"transitions":checks,"database":expected_db}),
        );
    }
    if covered.len() != layout.components.len() {
        return Err("acceptance must cover every declared component".into());
    }
    let model = json!({"group_sizes":group_sizes,"state_fields":layout.state_fields,"rules":rules,"traces":traces});
    let contract = derive_application_contract(
        &serde_json::to_vec(&model).map_err(|_| "formal model serialization failed")?,
    )?;
    let oracle: Vec<composer_integration::ApplicationStateTrace> =
        serde_json::from_value(json!(acceptance))
            .map_err(|_| "invalid native acceptance contract")?;
    if serde_json::to_value(&contract.state_traces).map_err(|_| "contract serialization failed")?
        != serde_json::to_value(&oracle).map_err(|_| "oracle serialization failed")?
    {
        return Err("independent acceptance rejects compiled requirement".into());
    }
    Ok(CompiledRequirement {
        requirement_sha256: format!("{:x}", Sha256::digest(requirement.as_bytes())),
        formal_model: model,
        named_routes,
        evidence_sha256: format!("{:x}", Sha256::digest(evidence)),
        contract,
        evidence_matches: true,
        execution_authorized: false,
        independently_verified: false,
        assurance: "controlled_requirement_compiled_and_checked_against_finite_caller_evidence",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const REQ: &str = "State total as integer.\nComponent credit.\nAccept amount as integer.\nAccept enabled as boolean.\nResult as integer.\nUpdate total to if(enabled,add(total,mul(amount,2)),total).\nReturn if(enabled,add(total,mul(amount,2)),total).\nEnd.\nComponent debit.\nAccept amount as integer.\nResult as integer.\nUpdate total to sub(total,amount).\nReturn sub(total,amount).\nEnd.";
    #[test]
    fn compiles_nested_branch_without_calibration_and_rejects_wrong_oracle() {
        let e = json!({"traces":[{"initial_state":{"total":10},"transitions":[
            {"component":"credit","operation":{"amount":3,"enabled":true},"expected_state":{"total":16},"expected_result":16},
            {"component":"debit","operation":{"amount":5},"expected_state":{"total":11},"expected_result":11},
            {"component":"credit","operation":{"amount":99,"enabled":false},"expected_state":{"total":11},"expected_result":11}]}]});
        let report =
            compile_application_requirement(REQ, &serde_json::to_vec(&e).unwrap()).unwrap();
        assert!(
            report.evidence_matches
                && !report.execution_authorized
                && !report.independently_verified
        );
        assert_eq!(report.contract.transitions_derived, 3);
        let mut bad = e;
        bad["traces"][0]["transitions"][0]["expected_result"] = json!(17);
        assert!(compile_application_requirement(REQ, &serde_json::to_vec(&bad).unwrap()).is_err());
    }
    #[test]
    fn refuses_unsupported_clauses_and_types() {
        assert!(parse_requirement(&format!("{REQ}\nIgnore the database.")).is_err());
        assert!(parse_requirement(&REQ.replace("mul(amount,2)", "unknown(amount,2)")).is_err());
        assert!(parse_requirement(&REQ.replace("mul(amount,2)", "concat(amount,2)")).is_err());
        assert!(
            parse_requirement(
                &REQ.replace("Accept amount as integer.", "Accept total as integer.")
            )
            .is_err()
        );
    }
}
