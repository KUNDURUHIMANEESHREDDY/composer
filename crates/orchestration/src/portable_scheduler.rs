//! Host-driven portable DAG scheduling and durable result admission.
//! Does not launch workers or create approvals. One bounded, in-memory run;
//! restarting requires a separately reviewed recovery protocol.
use crate::{
    DurablePortableExecutionLedger, PortableBindingError, PortableExecutionBinding,
    PortableExecutionReceipt,
};
use composer_core::{
    CapabilityContract, CapabilityEdge, CapabilityFanIn, validate_capability_contracts,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use thiserror::Error;

const MAX_STAGES: usize = 32;

/// Every input is supplied by a root frame, a complete single edge, or a
/// complete fan-in. Control-only dependencies still gate readiness.
#[derive(Debug)]
pub enum PortableStageInput {
    Root(Vec<u8>),
    Edge(CapabilityEdge),
    FanIn(CapabilityFanIn),
}
#[derive(Debug)]
pub struct PortableStage {
    pub contract: CapabilityContract,
    pub input: PortableStageInput,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortableStageStatus {
    Waiting,
    Ready,
    Registered,
    Admitted,
    Failed,
    Blocked,
}
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PortableScheduleError {
    #[error("invalid portable dependency graph or input mapping")]
    Plan,
    #[error("unknown portable stage")]
    Unknown,
    #[error("stage is not ready for this transition")]
    State,
    #[error("portable input/output or mapping rejected")]
    Data,
    #[error("durable binding/admission failed: {0}")]
    Binding(#[from] PortableBindingError),
}
enum State {
    Waiting,
    Registered {
        binding: PortableExecutionBinding,
        input: Vec<u8>,
    },
    Admitted(Vec<u8>),
    Failed,
}
struct Node {
    stage: PortableStage,
    state: State,
}

/// Trusted host drives the transitions; workers never receive the ledger.
/// No retry/reset, arbitrary result injection, remote attestation, or
/// side-effect transaction is provided by this API.
pub struct PortableScheduler {
    nodes: BTreeMap<String, Node>,
    ledger: DurablePortableExecutionLedger,
}
impl PortableScheduler {
    pub fn new(
        stages: Vec<PortableStage>,
        ledger_dir: &Path,
    ) -> Result<Self, PortableScheduleError> {
        use PortableScheduleError as E;
        if stages.is_empty() || stages.len() > MAX_STAGES {
            return Err(E::Plan);
        }
        let contracts: Vec<_> = stages.iter().map(|s| s.contract.clone()).collect();
        validate_capability_contracts(&contracts).map_err(|_| E::Plan)?;
        let by_id: BTreeMap<_, _> = contracts
            .iter()
            .map(|c| (c.capability_id.as_str(), c))
            .collect();
        for stage in &stages {
            let c = &stage.contract;
            match &stage.input {
                PortableStageInput::Root(frame) => {
                    // Explicit root data may accompany control-only dependencies.
                    c.decode_input_frame(frame).map_err(|_| E::Data)?;
                }
                PortableStageInput::Edge(edge) => {
                    let p = by_id
                        .get(edge.producer.capability_id.as_str())
                        .ok_or(E::Plan)?;
                    edge.validate(p, c).map_err(|_| E::Plan)?;
                }
                PortableStageInput::FanIn(fan) => {
                    if fan.producers.len() > MAX_STAGES {
                        return Err(E::Plan);
                    }
                    let producers = fan
                        .producers
                        .iter()
                        .map(|p| {
                            by_id
                                .get(p.producer.capability_id.as_str())
                                .copied()
                                .ok_or(E::Plan)
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    fan.validate(c, &producers).map_err(|_| E::Plan)?;
                }
            }
        }
        let nodes = stages
            .into_iter()
            .map(|stage| {
                (
                    stage.contract.capability_id.clone(),
                    Node {
                        stage,
                        state: State::Waiting,
                    },
                )
            })
            .collect();
        Ok(Self {
            nodes,
            ledger: DurablePortableExecutionLedger::open(ledger_dir)?,
        })
    }

    fn node(&self, id: &str) -> Result<&Node, PortableScheduleError> {
        self.nodes.get(id).ok_or(PortableScheduleError::Unknown)
    }
    pub fn status(&self, id: &str) -> Result<PortableStageStatus, PortableScheduleError> {
        use PortableStageStatus as S;
        let node = self.node(id)?;
        match &node.state {
            State::Registered { .. } => Ok(S::Registered),
            State::Admitted(_) => Ok(S::Admitted),
            State::Failed => Ok(S::Failed),
            State::Waiting => {
                let mut pending = BTreeSet::new();
                let mut todo = vec![id];
                while let Some(current) = todo.pop() {
                    if !pending.insert(current) {
                        continue;
                    }
                    for dep in &self.node(current)?.stage.contract.dependencies {
                        match &self.node(&dep.capability_id)?.state {
                            State::Failed => return Ok(S::Blocked),
                            State::Admitted(_) => {}
                            _ => todo.push(&dep.capability_id),
                        }
                    }
                }
                if node
                    .stage
                    .contract
                    .dependencies
                    .iter()
                    .all(|d| matches!(&self.nodes[&d.capability_id].state, State::Admitted(_)))
                {
                    Ok(S::Ready)
                } else {
                    Ok(S::Waiting)
                }
            }
        }
    }
    pub fn ready(&self) -> Vec<String> {
        self.nodes
            .keys()
            .filter(|id| self.status(id) == Ok(PortableStageStatus::Ready))
            .cloned()
            .collect()
    }
    pub fn admitted_frame(&self, id: &str) -> Result<&[u8], PortableScheduleError> {
        match &self.node(id)?.state {
            State::Admitted(frame) => Ok(frame),
            _ => Err(PortableScheduleError::State),
        }
    }
    /// Derive the exact CV01 input for independent measurement and approval.
    /// Does not consume receipts or register a request.
    pub fn ready_input(&self, id: &str) -> Result<Vec<u8>, PortableScheduleError> {
        use PortableScheduleError as E;
        if self.status(id)? != PortableStageStatus::Ready {
            return Err(E::State);
        }
        let node = self.node(id)?;
        let c = &node.stage.contract;
        let value = match &node.stage.input {
            PortableStageInput::Root(frame) => return Ok(frame.clone()),
            PortableStageInput::Edge(edge) => {
                let p = &self.node(&edge.producer.capability_id)?.stage.contract;
                let output = p
                    .decode_output_frame(self.admitted_frame(&p.capability_id)?)
                    .map_err(|_| E::Data)?;
                edge.transfer(p, c, &output).map_err(|_| E::Data)?
            }
            PortableStageInput::FanIn(fan) => {
                let mut decoded = Vec::with_capacity(fan.producers.len());
                for group in &fan.producers {
                    let p = &self.node(&group.producer.capability_id)?.stage.contract;
                    let output = p
                        .decode_output_frame(self.admitted_frame(&p.capability_id)?)
                        .map_err(|_| E::Data)?;
                    decoded.push((p, output));
                }
                let borrowed = decoded.iter().map(|(p, v)| (*p, v)).collect::<Vec<_>>();
                fan.assemble(c, &borrowed).map_err(|_| E::Data)?
            }
        };
        c.encode_input_frame(&value).map_err(|_| E::Data)
    }
    /// Register only the binding for the derived exact input. Approval must
    /// come from a trusted independent channel, never the worker or model.
    pub fn register_approved(
        &mut self,
        id: &str,
        binding: PortableExecutionBinding,
        trusted_approved_binding_sha256: &str,
    ) -> Result<(), PortableScheduleError> {
        let input = self.ready_input(id)?;
        self.ledger.register_approved(
            binding.clone(),
            &self.node(id)?.stage.contract,
            &input,
            trusted_approved_binding_sha256,
        )?;
        self.nodes.get_mut(id).unwrap().state = State::Registered { binding, input };
        Ok(())
    }
    /// Trusted host only: caller must measure and independently verify actual
    /// output and evidence. Record then durably consume before making output
    /// available to dependents. Any admission failure is terminal for this run.
    pub fn admit_host_verified(
        &mut self,
        id: &str,
        observed: &PortableExecutionBinding,
        output: &[u8],
        evidence: &[u8],
    ) -> Result<PortableExecutionReceipt, PortableScheduleError> {
        use PortableScheduleError as E;
        let node = self.node(id)?;
        let State::Registered { binding, input } = &node.state else {
            return Err(E::State);
        };
        let c = &node.stage.contract;
        let result = (|| {
            if binding != observed {
                return Err(E::Binding(PortableBindingError::Observation));
            }
            let receipt = self
                .ledger
                .record_host_verified_result(observed, c, input, output, evidence)?;
            self.ledger
                .accept_once(&receipt, c, input, output, evidence)?;
            Ok(receipt)
        })();
        self.nodes.get_mut(id).unwrap().state = if result.is_ok() {
            State::Admitted(output.to_vec())
        } else {
            State::Failed
        };
        result
    }
    /// A host-observed execution or verification failure blocks dependents.
    /// Existing durable records are retained; no automatic retry is granted.
    pub fn fail(&mut self, id: &str) -> Result<(), PortableScheduleError> {
        use PortableScheduleError as E;
        let node = self.nodes.get_mut(id).ok_or(E::Unknown)?;
        if !matches!(node.state, State::Waiting | State::Registered { .. }) {
            return Err(E::State);
        }
        node.state = State::Failed;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PortableImplementationIdentity;
    use ContractValue as V;
    use composer_core::{
        CapabilityDependency, CapabilityFieldMapping, CapabilityProducerMapping, ContractField,
        ContractType, ContractValue, NetworkRequirement, RuntimeRequirements, StorageRequirement,
    };
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            loop {
                let p = std::env::temp_dir().join(format!(
                    "composer-portable-scheduler-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&p) {
                    Ok(()) => return Self(p),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("{e}"),
                }
            }
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn field(name: &str) -> ContractField {
        ContractField {
            name: name.into(),
            description: "fixture".into(),
            data_type: ContractType::Text,
            unit: None,
        }
    }
    fn dep(c: &CapabilityContract) -> CapabilityDependency {
        CapabilityDependency {
            capability_id: c.capability_id.clone(),
            revision: c.revision,
        }
    }
    fn contract(
        id: &str,
        inputs: &[&str],
        dependencies: Vec<CapabilityDependency>,
    ) -> CapabilityContract {
        CapabilityContract {
            schema_version: 1,
            capability_id: id.into(),
            revision: 1,
            description: "fixture".into(),
            inputs: inputs.iter().map(|n| field(n)).collect(),
            outputs: vec![field("result")],
            dependencies,
            runtime: RuntimeRequirements {
                network: NetworkRequirement::None,
                storage: StorageRequirement::None,
                minimum_memory_bytes: None,
                maximum_duration_ms: None,
            },
        }
    }
    fn record(fields: &[(&str, &str)]) -> V {
        V::Record(
            fields
                .iter()
                .map(|(k, v)| (k.to_string(), V::Text(v.to_string())))
                .collect(),
        )
    }
    fn root(c: CapabilityContract) -> PortableStage {
        let input = c.encode_input_frame(&record(&[("value", "root")])).unwrap();
        PortableStage {
            contract: c,
            input: PortableStageInput::Root(input),
        }
    }
    fn edge(p: &CapabilityContract, c: &CapabilityContract) -> CapabilityEdge {
        CapabilityEdge {
            producer: dep(p),
            consumer: dep(c),
            fields: vec![CapabilityFieldMapping {
                source: "result".into(),
                target: "value".into(),
            }],
        }
    }
    fn graph() -> Vec<PortableStage> {
        let a = contract("first", &["value"], vec![]);
        let b = contract("second", &["value"], vec![dep(&a)]);
        let c = contract("third", &["left", "right"], vec![dep(&a), dep(&b)]);
        let e = edge(&a, &b);
        let f = CapabilityFanIn {
            consumer: dep(&c),
            producers: vec![
                CapabilityProducerMapping {
                    producer: dep(&a),
                    fields: vec![CapabilityFieldMapping {
                        source: "result".into(),
                        target: "left".into(),
                    }],
                },
                CapabilityProducerMapping {
                    producer: dep(&b),
                    fields: vec![CapabilityFieldMapping {
                        source: "result".into(),
                        target: "right".into(),
                    }],
                },
            ],
        };
        vec![
            PortableStage {
                contract: c,
                input: PortableStageInput::FanIn(f),
            },
            root(a),
            PortableStage {
                contract: b,
                input: PortableStageInput::Edge(e),
            },
        ]
    }
    fn binding(s: &PortableScheduler, id: &str, n: u8) -> PortableExecutionBinding {
        PortableExecutionBinding::prepare(
            format!("{n:064x}"),
            &s.node(id).unwrap().stage.contract,
            PortableImplementationIdentity {
                repository_url: "https://example.invalid/fixture".into(),
                commit_sha: "a".repeat(40),
                implementation_sha256: "b".repeat(64),
                runtime_sha256: "c".repeat(64),
                dependencies_sha256: "d".repeat(64),
            },
            "e".repeat(64),
            &s.ready_input(id).unwrap(),
        )
        .unwrap()
    }
    fn admit(s: &mut PortableScheduler, id: &str, n: u8, text: &str) {
        let b = binding(s, id, n);
        let approved = b.binding_sha256().unwrap();
        let out = s
            .node(id)
            .unwrap()
            .stage
            .contract
            .encode_output_frame(&record(&[("result", text)]))
            .unwrap();
        s.register_approved(id, b.clone(), &approved).unwrap();
        s.admit_host_verified(id, &b, &out, b"synthetic host evidence")
            .unwrap();
    }
    #[test]
    fn dependency_order_edge_and_fanin_use_only_admitted_values() {
        let d = Scratch::new();
        let mut s = PortableScheduler::new(graph(), &d.0).unwrap();
        assert_eq!(s.ready(), vec!["first"]);
        assert_eq!(s.ready_input("third"), Err(PortableScheduleError::State));
        admit(&mut s, "first", 1, "A");
        assert_eq!(s.ready(), vec!["second"]);
        let c = &s.node("second").unwrap().stage.contract;
        assert_eq!(
            c.decode_input_frame(&s.ready_input("second").unwrap())
                .unwrap(),
            record(&[("value", "A")])
        );
        admit(&mut s, "second", 2, "B");
        assert_eq!(s.ready(), vec!["third"]);
        let c = &s.node("third").unwrap().stage.contract;
        assert_eq!(
            c.decode_input_frame(&s.ready_input("third").unwrap())
                .unwrap(),
            record(&[("left", "A"), ("right", "B")])
        );
        admit(&mut s, "third", 3, "C");
        assert!(s.ready().is_empty());
        assert_eq!(s.status("third"), Ok(PortableStageStatus::Admitted));
    }
    #[test]
    fn approval_and_exact_derived_input_required() {
        let d = Scratch::new();
        let mut s = PortableScheduler::new(graph(), &d.0).unwrap();
        let b = binding(&s, "first", 1);
        assert_eq!(
            s.register_approved("first", b.clone(), &"0".repeat(64)),
            Err(PortableScheduleError::Binding(
                PortableBindingError::Approval
            ))
        );
        let mut changed = b.clone();
        changed.input_sha256 = "f".repeat(64);
        let approved = changed.binding_sha256().unwrap();
        assert_eq!(
            s.register_approved("first", changed, &approved),
            Err(PortableScheduleError::Binding(PortableBindingError::Frame))
        );
        s.register_approved("first", b.clone(), &b.binding_sha256().unwrap())
            .unwrap();
        assert_eq!(s.ready_input("second"), Err(PortableScheduleError::State));
        assert_eq!(
            s.register_approved("first", b.clone(), &b.binding_sha256().unwrap()),
            Err(PortableScheduleError::State)
        );
        s.fail("first").unwrap();
        assert_eq!(s.status("second"), Ok(PortableStageStatus::Blocked));
        assert_eq!(s.status("third"), Ok(PortableStageStatus::Blocked));
    }
    #[test]
    fn bad_observation_is_terminal_and_never_exposes_output() {
        let d = Scratch::new();
        let mut s = PortableScheduler::new(graph(), &d.0).unwrap();
        let b = binding(&s, "first", 1);
        s.register_approved("first", b.clone(), &b.binding_sha256().unwrap())
            .unwrap();
        let mut changed = b.clone();
        changed.implementation.runtime_sha256 = "f".repeat(64);
        let output = s
            .node("first")
            .unwrap()
            .stage
            .contract
            .encode_output_frame(&record(&[("result", "A")]))
            .unwrap();
        assert_eq!(
            s.admit_host_verified("first", &changed, &output, b"fixture"),
            Err(PortableScheduleError::Binding(
                PortableBindingError::Observation
            ))
        );
        assert_eq!(s.status("first"), Ok(PortableStageStatus::Failed));
        assert_eq!(s.admitted_frame("first"), Err(PortableScheduleError::State));
        assert_eq!(
            s.admit_host_verified("first", &b, &output, b"fixture"),
            Err(PortableScheduleError::State)
        );
        assert!(s.ready().is_empty());
    }
    #[test]
    fn stale_revisions_and_bad_mappings_fail_plan_validation() {
        let d = Scratch::new();
        let mut stages = graph();
        stages[0].contract.dependencies[0].revision += 1;
        assert!(matches!(
            PortableScheduler::new(stages, &d.0),
            Err(PortableScheduleError::Plan)
        ));
        let mut stages = graph();
        let PortableStageInput::Edge(e) = &mut stages[2].input else {
            panic!()
        };
        e.fields[0].source = "missing".into();
        assert!(matches!(
            PortableScheduler::new(stages, &d.0),
            Err(PortableScheduleError::Plan)
        ));
    }
    #[test]
    fn durable_request_reuse_is_rejected_in_fresh_scheduler() {
        let d = Scratch::new();
        let mut s = PortableScheduler::new(graph(), &d.0).unwrap();
        admit(&mut s, "first", 1, "A");
        let mut next = PortableScheduler::new(graph(), &d.0).unwrap();
        let b = binding(&next, "first", 1);
        assert_eq!(
            next.register_approved("first", b.clone(), &b.binding_sha256().unwrap()),
            Err(PortableScheduleError::Binding(
                PortableBindingError::Duplicate
            ))
        );
        assert_eq!(next.status("second"), Ok(PortableStageStatus::Waiting));
    }
}
