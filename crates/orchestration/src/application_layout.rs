//! Infer a bounded logical application layout; reuse the application contract
//! extractor and verifier, never grant execution or invent source bindings.
use crate::contract_draft::{clean, identifier};
use crate::reference_contract::scalar_type;
use crate::{CompositionModel, ExtractedApplicationModel, extract_application_model};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const SYSTEM: &str = "Infer the logical typed layout of the requested stateful application. Return JSON with state_fields, components, uncertainties. Each state field has name and ty. Each component has name, operation_fields (name and ty), updates (array of name and description), result_type, result (description), database_additions (array of name and description of signed additive row deltas). Use exact field and component names stated in the requirement; use one component per named operation. Supported types: i64, bool, String, Vec<i64>. At most 4 state fields, 2-8 components, 4 total state+operation fields per component. Each effect must describe a primitive operation over the pre-update snapshot. Do not invent code, paths, runtime images, credentials, expected outputs, or test cases. If unsupported or ambiguous, use nonempty uncertainties. Otherwise uncertainties is [].";

pub(crate) fn schema() -> Value {
    let field = json!({"type":"object","additionalProperties":false,"required":["name","ty"],"properties":{"name":{"type":"string"},"ty":{"enum":["i64","bool","String","Vec<i64>"]}}});
    let effect = json!({"type":"object","additionalProperties":false,"required":["name","description"],"properties":{"name":{"type":"string"},"description":{"type":"string"}}});
    json!({"type":"object","additionalProperties":false,"required":["state_fields","components","uncertainties"],"properties":{
        "state_fields":{"type":"array","maxItems":4,"items":field},
        "components":{"type":"array","maxItems":8,"items":{"type":"object","additionalProperties":false,"required":["name","operation_fields","updates","result_type","result","database_additions"],"properties":{
            "name":{"type":"string"},"operation_fields":{"type":"array","maxItems":3,"items":field},"updates":{"type":"array","maxItems":4,"items":effect},
            "result_type":{"enum":["i64","bool","String","Vec<i64>"]},"result":{"type":"string"},"database_additions":{"type":"array","maxItems":4,"items":effect}}}},
        "uncertainties":{"type":"array","maxItems":8,"items":{"type":"string"}}}})
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Field {
    name: String,
    ty: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Effect {
    name: String,
    description: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Component {
    name: String,
    operation_fields: Vec<Field>,
    updates: Vec<Effect>,
    result_type: String,
    result: String,
    database_additions: Vec<Effect>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    state_fields: Vec<Field>,
    components: Vec<Component>,
    uncertainties: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    requirement: String,
    traces: Vec<NamedTrace>,
    calibration: Vec<NamedCalibration>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedTrace {
    initial_state: Value,
    transitions: Vec<NamedStep>,
    database: Option<NamedDatabase>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedStep {
    component: String,
    operation: Value,
    expected_state: Value,
    expected_result: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedDatabase {
    python_image_id: String,
    expected_rows: BTreeMap<String, i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedCalibration {
    component: String,
    samples: Vec<crate::application_reference::CalibrationSample>,
}
#[derive(Debug, Serialize)]
pub struct InferredApplicationLayout {
    pub requirement: String,
    pub layout: Value,
    pub unresolved: bool,
    pub evidence_sha256: Option<String>,
    pub extracted: Option<ExtractedApplicationModel>,
    pub execution_authorized: bool,
    pub independently_verified: bool,
    pub assurance: &'static str,
}

fn supported(ty: &str) -> bool {
    matches!(ty, "i64" | "bool" | "String" | "Vec<i64>") && scalar_type(ty).is_ok()
}
fn fields(fields: &[Field]) -> Result<BTreeSet<String>, String> {
    let mut names = BTreeSet::new();
    for f in fields {
        if !identifier(&f.name) || !supported(&f.ty) || !names.insert(f.name.clone()) {
            return Err("invalid or duplicate inferred field".into());
        }
    }
    Ok(names)
}
fn effects(items: &[Effect]) -> Result<BTreeMap<String, String>, String> {
    let mut result = BTreeMap::new();
    for effect in items {
        if !identifier(&effect.name)
            || !clean(&effect.description, 512)
            || result
                .insert(effect.name.clone(), effect.description.clone())
                .is_some()
        {
            return Err("invalid or duplicate inferred effect".into());
        }
    }
    Ok(result)
}
fn validate(layout: &Layout) -> Result<(), String> {
    if layout.uncertainties.len() > 8 || layout.uncertainties.iter().any(|u| !clean(u, 512)) {
        return Err("invalid layout uncertainties".into());
    }
    if !layout.uncertainties.is_empty() {
        if !layout.state_fields.is_empty() || !layout.components.is_empty() {
            return Err("uncertain layout must not propose partial bindings".into());
        }
        return Ok(());
    }
    if !(1..=4).contains(&layout.state_fields.len()) || !(2..=8).contains(&layout.components.len())
    {
        return Err("inferred layout exceeds supported bounds".into());
    }
    let state = fields(&layout.state_fields)?;
    let mut names = BTreeSet::new();
    let mut count = 0;
    for c in &layout.components {
        if !identifier(&c.name)
            || !names.insert(&c.name)
            || !supported(&c.result_type)
            || !clean(&c.result, 512)
            || c.operation_fields.len() + state.len() > 4
            || c.database_additions.len() > 4
            || c.updates.len() > state.len()
        {
            return Err("invalid inferred component".into());
        }
        let operation = fields(&c.operation_fields)?;
        if !state.is_disjoint(&operation) {
            return Err("state and operation field names overlap".into());
        }
        if effects(&c.updates)?.keys().any(|k| !state.contains(k)) {
            return Err("inferred update targets unknown state field".into());
        }
        effects(&c.database_additions)?;
        count += 1 + c.updates.len() + c.database_additions.len();
    }
    if count > 24 {
        return Err("inferred effect budget exceeded".into());
    }
    Ok(())
}

pub fn infer_application_layout(
    model: &dyn CompositionModel,
    requirement: &str,
    evidence: Option<&[u8]>,
) -> Result<InferredApplicationLayout, String> {
    if !clean(requirement, 4096) || evidence.is_some_and(|b| b.len() > 262144) {
        return Err("invalid requirement or evidence bound".into());
    }
    // Evidence is parsed locally, but not included in any layout-model prompt.
    let observed = evidence
        .map(|b| serde_json::from_slice::<Evidence>(b).map_err(|_| "invalid named evidence schema"))
        .transpose()?;
    if observed
        .as_ref()
        .is_some_and(|e| e.requirement != requirement)
    {
        return Err("named evidence requirement differs".into());
    }
    let raw = model.complete(SYSTEM, &json!({"requirement":requirement}))?;
    if raw.len() > 32768 {
        return Err("layout proposal exceeds bound".into());
    }
    let layout: Layout =
        serde_json::from_str(&raw).map_err(|_| "invalid inferred layout schema")?;
    validate(&layout)?;
    let unresolved = !layout.uncertainties.is_empty();
    let extracted = if let Some(e) = observed {
        if unresolved {
            return Err("layout unresolved; acceptance not attempted".into());
        }
        if e.calibration.len() != layout.components.len() || !(1..=4).contains(&e.traces.len()) {
            return Err(
                "named evidence requires separate calibration for every component and 1-4 traces"
                    .into(),
            );
        }
        let route = |name: &str| {
            layout
                .components
                .iter()
                .position(|c| c.name == name)
                .ok_or("unknown observed component name".to_string())
        };
        let mut rules = Vec::new();
        for (i, c) in layout.components.iter().enumerate() {
            rules.push(json!({"group_index":i,"component_index":0,"operation_fields":c.operation_fields,"updates":effects(&c.updates)?,"result_type":c.result_type,"result":c.result,"database_additions":effects(&c.database_additions)?}));
        }
        let mut traces = Vec::new();
        let mut acceptance = Vec::new();
        let mut covered = BTreeSet::new();
        for t in e.traces {
            let mut calls = Vec::new();
            let mut checks = Vec::new();
            for step in t.transitions {
                let i = route(&step.component)?;
                covered.insert(i);
                let call = json!({"group_index":i,"component_index":0,"operation":step.operation});
                let mut check = call.clone();
                check["expected_state"] = step.expected_state;
                check["expected_result"] = step.expected_result;
                calls.push(call);
                checks.push(check);
            }
            let db = t
                .database
                .as_ref()
                .map(|d| json!({"python_image_id":d.python_image_id}));
            let oracle_db = t.database.as_ref().map(
                |d| json!({"python_image_id":d.python_image_id,"expected_rows":d.expected_rows}),
            );
            traces.push(json!({"initial_state":t.initial_state,"transitions":calls,"database":db}));
            acceptance.push(
                json!({"initial_state":t.initial_state,"transitions":checks,"database":oracle_db}),
            );
        }
        if covered.len() != layout.components.len() {
            return Err("holdout does not cover every inferred component".into());
        }
        let mut calibration = Vec::new();
        for c in e.calibration {
            calibration.push(
                json!({"group_index":route(&c.component)?,"component_index":0,"samples":c.samples}),
            );
        }
        let request = json!({"requirement":requirement,"group_sizes":vec![1;layout.components.len()],"state_fields":layout.state_fields,"rules":rules,"traces":traces,"acceptance":acceptance,"calibration":calibration});
        Some(extract_application_model(
            model,
            &serde_json::to_vec(&request).map_err(|_| "request serialization failed")?,
        )?)
    } else {
        None
    };
    Ok(InferredApplicationLayout {
        requirement: requirement.into(),
        layout: serde_json::to_value(&layout).map_err(|_| "layout serialization failed")?,
        unresolved,
        evidence_sha256: evidence.map(|b| format!("{:x}", Sha256::digest(b))),
        extracted,
        execution_authorized: false,
        independently_verified: false,
        assurance: "inferred_logical_layout_advisory_finite_evidence_not_execution_proof",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn layout() -> Value {
        json!({"state_fields":[{"name":"stock","ty":"i64"}],"components":[
            {"name":"receive","operation_fields":[{"name":"quantity","ty":"i64"}],"updates":[{"name":"stock","description":"add quantity to stock"}],"result_type":"i64","result":"return stock plus quantity","database_additions":[]},
            {"name":"ship","operation_fields":[{"name":"quantity","ty":"i64"}],"updates":[{"name":"stock","description":"subtract quantity from stock"}],"result_type":"i64","result":"return stock minus quantity","database_additions":[]}],"uncertainties":[]})
    }
    struct Mock(Value);
    impl CompositionModel for Mock {
        fn complete(&self, system: &str, input: &Value) -> Result<String, String> {
            if system == SYSTEM {
                assert_eq!(input.as_object().unwrap().len(), 1);
                return Ok(self.0.to_string());
            }
            assert_eq!(system, crate::spec_extract::CATALOG_SYSTEM);
            assert!(input.get("acceptance").is_none() && input.get("calibration").is_none());
            let c = input["candidates"].as_array().unwrap();
            assert_eq!(c.len(), 1);
            Ok(json!({"choice":c[0]["id"],"uncertainties":[]}).to_string())
        }
    }
    #[test]
    fn layout_only_never_authorizes_execution() {
        let r = infer_application_layout(&Mock(layout()), "inventory", None).unwrap();
        assert!(!r.execution_authorized && !r.independently_verified && r.extracted.is_none());
        let mut bad = layout();
        bad["components"][1]["name"] = json!("receive");
        assert!(infer_application_layout(&Mock(bad), "inventory", None).is_err());
    }
    #[test]
    fn inferred_routes_feed_existing_contract_extractor() {
        let req = "inventory";
        let evidence = json!({"requirement":req,"traces":[{"initial_state":{"stock":10},"transitions":[
            {"component":"receive","operation":{"quantity":7},"expected_state":{"stock":17},"expected_result":17},
            {"component":"ship","operation":{"quantity":3},"expected_state":{"stock":14},"expected_result":14},
            {"component":"receive","operation":{"quantity":2},"expected_state":{"stock":16},"expected_result":16}]}],
            "calibration":[{"component":"receive","samples":([(5,2,7),(20,4,24),(1,5,6)].into_iter().map(|(s,q,n)|json!({"state":{"stock":s},"operation":{"quantity":q},"expected_state":{"stock":n},"expected_result":n,"expected_database_additions":{}})).collect::<Vec<_>>())},
            {"component":"ship","samples":([(25,4,21),(30,2,28),(8,7,1)].into_iter().map(|(s,q,n)|json!({"state":{"stock":s},"operation":{"quantity":q},"expected_state":{"stock":n},"expected_result":n,"expected_database_additions":{}})).collect::<Vec<_>>())}]});
        let r = infer_application_layout(
            &Mock(layout()),
            req,
            Some(&serde_json::to_vec(&evidence).unwrap()),
        )
        .unwrap();
        assert!(r.extracted.unwrap().evidence_matches);
        let mut bad = evidence;
        bad["traces"][0]["transitions"][0]["component"] = json!("unknown");
        assert!(
            infer_application_layout(
                &Mock(layout()),
                req,
                Some(&serde_json::to_vec(&bad).unwrap())
            )
            .is_err()
        );
    }
}
