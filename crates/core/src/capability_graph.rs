//! A validated assembly of contracts, edges, fan-ins, and projections into a
//! single CapabilityGraph with a defined root input/output boundary.
//! Data-only validation: no execution, scheduling, authentication, or worker
//! authority. An accepted graph establishes declared shape compatibility only.
use crate::{
    CapabilityContract, CapabilityContractError, CapabilityEdge, CapabilityEdgeError,
    CapabilityFanIn, CapabilityFanInError, CapabilityOutputProjection, CapabilityProjectionError,
    NetworkRequirement, RuntimeRequirements, StorageRequirement, validate_capability_contracts,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// A single validated capability graph: a closed set of contracts plus the
/// dataflow edges, fan-ins, and projections that connect them, with designated
/// root input and root output capability boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityGraph {
    /// All contracts in the graph, keyed by capability_id.
    pub contracts: BTreeMap<String, CapabilityContract>,
    /// Declared dataflow edges between producer and consumer contracts.
    pub edges: Vec<CapabilityEdge>,
    /// Multi-producer input assemblies for consumer contracts.
    pub fan_ins: Vec<CapabilityFanIn>,
    /// Explicit output-value transforms from source to destination contracts.
    pub projections: Vec<CapabilityOutputProjection>,
    /// Capability ids designated as graph entry points.
    pub root_inputs: BTreeSet<String>,
    /// Capability ids designated as graph exit points.
    pub root_outputs: BTreeSet<String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CapabilityGraphError {
    #[error("invalid contract set: {0}")]
    Contract(#[from] CapabilityContractError),
    #[error("missing contract: {0}")]
    MissingContract(String),
    #[error("invalid edge: {0}")]
    Edge(#[from] CapabilityEdgeError),
    #[error("invalid fan-in: {0}")]
    FanIn(#[from] CapabilityFanInError),
    #[error("invalid projection: {0}")]
    Projection(#[from] CapabilityProjectionError),
    #[error("root input does not reference a contract: {0}")]
    RootInput(String),
    #[error("root output does not reference a contract: {0}")]
    RootOutput(String),
}

impl CapabilityGraph {
    /// Validate the full graph assembly: closed acyclic contract set, every
    /// edge/fan-in/projection references valid contracts with matching
    /// revisions, and root boundaries reference existing contracts.
    ///
    /// No execution, scheduling, or worker authority is checked. Returns an
    /// error for any invalid input — never panics.
    pub fn validate(&self) -> Result<(), CapabilityGraphError> {
        use CapabilityGraphError as E;

        // 1. Validate the closed, acyclic contract set.
        let contract_list: Vec<CapabilityContract> = self.contracts.values().cloned().collect();
        validate_capability_contracts(&contract_list).map_err(E::Contract)?;

        // 2. Root boundaries must reference existing contracts.
        for id in &self.root_inputs {
            if !self.contracts.contains_key(id) {
                return Err(E::RootInput(id.clone()));
            }
        }
        for id in &self.root_outputs {
            if !self.contracts.contains_key(id) {
                return Err(E::RootOutput(id.clone()));
            }
        }

        // 3. Validate each edge against its producer and consumer contracts.
        for edge in &self.edges {
            let producer = self
                .contract_by_id_and_revision(&edge.producer.capability_id, edge.producer.revision)
                .ok_or_else(|| E::MissingContract(edge.producer.capability_id.clone()))?;
            let consumer = self
                .contract_by_id_and_revision(&edge.consumer.capability_id, edge.consumer.revision)
                .ok_or_else(|| E::MissingContract(edge.consumer.capability_id.clone()))?;
            edge.validate(producer, consumer).map_err(E::Edge)?;
        }

        // 4. Validate each fan-in against its consumer and producer contracts.
        for fan_in in &self.fan_ins {
            let consumer = self
                .contract_by_id_and_revision(
                    &fan_in.consumer.capability_id,
                    fan_in.consumer.revision,
                )
                .ok_or_else(|| E::MissingContract(fan_in.consumer.capability_id.clone()))?;
            let mut producers = Vec::new();
            for mapping in &fan_in.producers {
                let producer = self
                    .contract_by_id_and_revision(
                        &mapping.producer.capability_id,
                        mapping.producer.revision,
                    )
                    .ok_or_else(|| E::MissingContract(mapping.producer.capability_id.clone()))?;
                producers.push(producer);
            }
            fan_in.validate(consumer, &producers).map_err(E::FanIn)?;
        }

        // 5. Validate each projection against its source and destination contracts.
        for projection in &self.projections {
            let source = self
                .contract_by_id_and_revision(
                    &projection.source.capability_id,
                    projection.source.revision,
                )
                .ok_or_else(|| E::MissingContract(projection.source.capability_id.clone()))?;
            let destination = self
                .contract_by_id_and_revision(
                    &projection.destination.capability_id,
                    projection.destination.revision,
                )
                .ok_or_else(|| E::MissingContract(projection.destination.capability_id.clone()))?;
            projection
                .validate(source, destination)
                .map_err(E::Projection)?;
        }

        Ok(())
    }

    /// Look up a contract by capability_id and exact revision.
    fn contract_by_id_and_revision(&self, id: &str, revision: u32) -> Option<&CapabilityContract> {
        self.contracts.get(id).filter(|c| c.revision == revision)
    }

    /// Aggregate the declared runtime requirements of every contract in this
    /// graph into a single combined declaration.
    ///
    /// Declarations only — never enforced as allocations or timeouts, and never
    /// used for scheduling, execution, or worker authority.
    ///
    /// - network: Required if ANY contract requires it, else None.
    /// - storage: Persistent if ANY is Persistent, else Temporary if ANY is
    ///   Temporary, else None.
    /// - minimum_memory_bytes: max of all Some values; None if all None.
    /// - maximum_duration_ms: min of all Some values; None if all None.
    ///
    /// Returns None when the graph has no contracts.
    pub fn aggregated_runtime_requirements(&self) -> Option<RuntimeRequirements> {
        if self.contracts.is_empty() {
            return None;
        }
        let mut network = NetworkRequirement::None;
        let mut storage = StorageRequirement::None;
        let mut memory: Option<u64> = None;
        let mut duration: Option<u64> = None;
        for contract in self.contracts.values() {
            match contract.runtime.network {
                NetworkRequirement::Required => network = NetworkRequirement::Required,
                NetworkRequirement::None => {}
            }
            match contract.runtime.storage {
                StorageRequirement::Persistent => storage = StorageRequirement::Persistent,
                StorageRequirement::Temporary => {
                    if storage != StorageRequirement::Persistent {
                        storage = StorageRequirement::Temporary;
                    }
                }
                StorageRequirement::None => {}
            }
            memory = match (memory, contract.runtime.minimum_memory_bytes) {
                (None, v) => v,
                (Some(m), Some(v)) => Some(m.max(v)),
                (Some(m), None) => Some(m),
            };
            duration = match (duration, contract.runtime.maximum_duration_ms) {
                (None, v) => v,
                (Some(d), Some(v)) => Some(d.min(v)),
                (Some(d), None) => Some(d),
            };
        }
        Some(RuntimeRequirements {
            network,
            storage,
            minimum_memory_bytes: memory,
            maximum_duration_ms: duration,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ContractType as T;
    use crate::{
        CAPABILITY_CONTRACT_VERSION, CapabilityDependency, CapabilityFieldMapping,
        CapabilityProducerMapping, ContractField, NetworkRequirement, OutputTransform,
        RuntimeRequirements, StorageRequirement,
    };
    use CapabilityGraphError as E;

    fn field(name: &str, data_type: T) -> ContractField {
        ContractField {
            name: name.into(),
            description: "fixture".into(),
            data_type,
            unit: None,
        }
    }

    fn contract(
        id: &str,
        inputs: Vec<ContractField>,
        outputs: Vec<ContractField>,
        deps: Vec<CapabilityDependency>,
    ) -> CapabilityContract {
        CapabilityContract {
            schema_version: CAPABILITY_CONTRACT_VERSION,
            capability_id: id.into(),
            revision: 1,
            description: "fixture capability".into(),
            inputs,
            outputs,
            dependencies: deps,
            runtime: RuntimeRequirements {
                network: NetworkRequirement::None,
                storage: StorageRequirement::None,
                minimum_memory_bytes: None,
                maximum_duration_ms: None,
            },
        }
    }

    fn dependency(id: &str, revision: u32) -> CapabilityDependency {
        CapabilityDependency {
            capability_id: id.into(),
            revision,
        }
    }

    fn identity(c: &CapabilityContract) -> CapabilityDependency {
        CapabilityDependency {
            capability_id: c.capability_id.clone(),
            revision: c.revision,
        }
    }

    fn mapping(source: &str, target: &str) -> CapabilityFieldMapping {
        CapabilityFieldMapping {
            source: source.into(),
            target: target.into(),
        }
    }

    #[test]
    fn valid_graph_with_edge_is_accepted() {
        let source = contract("source", vec![], vec![field("result", T::Text)], vec![]);
        let sink = contract(
            "sink",
            vec![field("value", T::Text)],
            vec![field("done", T::Boolean)],
            vec![dependency("source", 1)],
        );
        let edge = CapabilityEdge {
            producer: dependency("source", 1),
            consumer: dependency("sink", 1),
            fields: vec![mapping("result", "value")],
        };
        let graph = CapabilityGraph {
            contracts: BTreeMap::from([("source".into(), source), ("sink".into(), sink)]),
            edges: vec![edge],
            fan_ins: vec![],
            projections: vec![],
            root_inputs: BTreeSet::from(["source".into()]),
            root_outputs: BTreeSet::from(["sink".into()]),
        };
        graph.validate().unwrap();
    }

    #[test]
    fn invalid_edge_is_rejected() {
        let source = contract(
            "source",
            vec![],
            vec![field(
                "result",
                T::Integer {
                    minimum: 0,
                    maximum: 10,
                },
            )],
            vec![],
        );
        let sink = contract(
            "sink",
            vec![field(
                "value",
                T::Integer {
                    minimum: 0,
                    maximum: 5,
                },
            )],
            vec![field("done", T::Boolean)],
            vec![dependency("source", 1)],
        );
        let edge = CapabilityEdge {
            producer: dependency("source", 1),
            consumer: dependency("sink", 1),
            fields: vec![mapping("result", "value")],
        };
        let graph = CapabilityGraph {
            contracts: BTreeMap::from([("source".into(), source), ("sink".into(), sink)]),
            edges: vec![edge],
            fan_ins: vec![],
            projections: vec![],
            root_inputs: BTreeSet::new(),
            root_outputs: BTreeSet::new(),
        };
        assert_eq!(
            graph.validate(),
            Err(E::Edge(CapabilityEdgeError::Range("input.value".into())))
        );
    }

    #[test]
    fn missing_contract_referenced_is_rejected() {
        let source = contract("source", vec![], vec![field("result", T::Text)], vec![]);
        let edge = CapabilityEdge {
            producer: dependency("unknown", 1),
            consumer: dependency("source", 1),
            fields: vec![mapping("result", "value")],
        };
        let graph = CapabilityGraph {
            contracts: BTreeMap::from([("source".into(), source)]),
            edges: vec![edge],
            fan_ins: vec![],
            projections: vec![],
            root_inputs: BTreeSet::new(),
            root_outputs: BTreeSet::new(),
        };
        assert_eq!(graph.validate(), Err(E::MissingContract("unknown".into())));
    }

    #[test]
    fn dependency_cycle_is_rejected() {
        let a = contract(
            "a",
            vec![],
            vec![field("out", T::Text)],
            vec![dependency("b", 1)],
        );
        let b = contract(
            "b",
            vec![],
            vec![field("out", T::Text)],
            vec![dependency("a", 1)],
        );
        let graph = CapabilityGraph {
            contracts: BTreeMap::from([("a".into(), a), ("b".into(), b)]),
            edges: vec![],
            fan_ins: vec![],
            projections: vec![],
            root_inputs: BTreeSet::new(),
            root_outputs: BTreeSet::new(),
        };
        assert_eq!(
            graph.validate(),
            Err(E::Contract(CapabilityContractError::DependencyCycle))
        );
    }

    #[test]
    fn root_boundary_must_reference_existing_contracts() {
        let dummy = contract("dummy", vec![], vec![field("out", T::Text)], vec![]);
        let graph = CapabilityGraph {
            contracts: BTreeMap::from([("dummy".into(), dummy.clone())]),
            edges: vec![],
            fan_ins: vec![],
            projections: vec![],
            root_inputs: BTreeSet::from(["missing".into()]),
            root_outputs: BTreeSet::from(["also-missing".into()]),
        };
        assert_eq!(graph.validate(), Err(E::RootInput("missing".into())));
        let graph = CapabilityGraph {
            contracts: BTreeMap::from([("dummy".into(), dummy)]),
            edges: vec![],
            fan_ins: vec![],
            projections: vec![],
            root_inputs: BTreeSet::new(),
            root_outputs: BTreeSet::from(["also-missing".into()]),
        };
        assert_eq!(graph.validate(), Err(E::RootOutput("also-missing".into())));
    }

    #[test]
    fn fan_in_and_projection_are_validated_against_contract_map() {
        let left = contract("left", vec![], vec![field("result", T::Text)], vec![]);
        let right = contract("right", vec![], vec![field("result", T::Text)], vec![]);
        let join = contract(
            "join",
            vec![field("l", T::Text), field("r", T::Text)],
            vec![field("done", T::Boolean)],
            vec![dependency("left", 1), dependency("right", 1)],
        );
        let fan_in = CapabilityFanIn {
            consumer: identity(&join),
            producers: vec![
                CapabilityProducerMapping {
                    producer: identity(&left),
                    fields: vec![mapping("result", "l")],
                },
                CapabilityProducerMapping {
                    producer: identity(&right),
                    fields: vec![mapping("result", "r")],
                },
            ],
        };
        let proj_src = contract(
            "proj-src",
            vec![],
            vec![field(
                "items",
                T::List {
                    item: Box::new(T::Text),
                },
            )],
            vec![],
        );
        let proj_dst = contract(
            "proj-dst",
            vec![],
            vec![field(
                "result",
                T::Integer {
                    minimum: 0,
                    maximum: 4,
                },
            )],
            vec![dependency("proj-src", 1)],
        );
        let projection = CapabilityOutputProjection {
            source: identity(&proj_src),
            destination: identity(&proj_dst),
            source_field: "items".into(),
            destination_field: "result".into(),
            transform: OutputTransform::ListLength { max_items: 4 },
        };
        let graph = CapabilityGraph {
            contracts: BTreeMap::from([
                ("left".into(), left),
                ("right".into(), right),
                ("join".into(), join),
                ("proj-src".into(), proj_src),
                ("proj-dst".into(), proj_dst),
            ]),
            edges: vec![],
            fan_ins: vec![fan_in],
            projections: vec![projection],
            root_inputs: BTreeSet::new(),
            root_outputs: BTreeSet::new(),
        };
        graph.validate().unwrap();
    }

    #[test]
    fn graph_serializes_without_authority_fields() {
        let source = contract("source", vec![], vec![field("result", T::Text)], vec![]);
        let graph = CapabilityGraph {
            contracts: BTreeMap::from([("source".into(), source)]),
            edges: vec![],
            fan_ins: vec![],
            projections: vec![],
            root_inputs: BTreeSet::new(),
            root_outputs: BTreeSet::new(),
        };
        let data = serde_json::to_value(&graph).unwrap();
        assert!(data.get("execution_authorized").is_none());
        assert!(data.get("scheduling").is_none());
        assert_eq!(
            serde_json::from_value::<CapabilityGraph>(data).unwrap(),
            graph
        );
    }

    fn contract_with_runtime(id: &str, runtime: RuntimeRequirements) -> CapabilityContract {
        let mut c = contract(id, vec![], vec![field("out", T::Text)], vec![]);
        c.runtime = runtime;
        c
    }

    fn empty_graph() -> CapabilityGraph {
        CapabilityGraph {
            contracts: BTreeMap::new(),
            edges: vec![],
            fan_ins: vec![],
            projections: vec![],
            root_inputs: BTreeSet::new(),
            root_outputs: BTreeSet::new(),
        }
    }

    fn none_runtime() -> RuntimeRequirements {
        RuntimeRequirements {
            network: NetworkRequirement::None,
            storage: StorageRequirement::None,
            minimum_memory_bytes: None,
            maximum_duration_ms: None,
        }
    }

    #[test]
    fn aggregated_runtime_requirements_empty_graph_returns_none() {
        assert_eq!(empty_graph().aggregated_runtime_requirements(), None);
    }

    #[test]
    fn aggregated_runtime_requirements_all_none_defaults() {
        let a = contract_with_runtime("a", none_runtime());
        let b = contract_with_runtime("b", none_runtime());
        let mut graph = empty_graph();
        graph.contracts.insert("a".into(), a);
        graph.contracts.insert("b".into(), b);
        assert_eq!(
            graph.aggregated_runtime_requirements(),
            Some(none_runtime())
        );
    }

    #[test]
    fn aggregated_runtime_requirements_mixed_network_becomes_required() {
        let none = contract_with_runtime("none", none_runtime());
        let required = contract_with_runtime(
            "required",
            RuntimeRequirements {
                network: NetworkRequirement::Required,
                ..none_runtime()
            },
        );
        let mut graph = empty_graph();
        graph.contracts.insert("none".into(), none);
        graph.contracts.insert("required".into(), required);
        assert_eq!(
            graph.aggregated_runtime_requirements().map(|r| r.network),
            Some(NetworkRequirement::Required)
        );
    }

    #[test]
    fn aggregated_runtime_requirements_mixed_storage_persistent_wins() {
        let temporary = contract_with_runtime(
            "temporary",
            RuntimeRequirements {
                storage: StorageRequirement::Temporary,
                ..none_runtime()
            },
        );
        let persistent = contract_with_runtime(
            "persistent",
            RuntimeRequirements {
                storage: StorageRequirement::Persistent,
                ..none_runtime()
            },
        );
        let mut graph = empty_graph();
        graph.contracts.insert("temporary".into(), temporary);
        graph.contracts.insert("persistent".into(), persistent);
        assert_eq!(
            graph.aggregated_runtime_requirements().map(|r| r.storage),
            Some(StorageRequirement::Persistent)
        );
    }

    #[test]
    fn aggregated_runtime_requirements_storage_temporary_when_no_persistent() {
        let temporary = contract_with_runtime(
            "temporary",
            RuntimeRequirements {
                storage: StorageRequirement::Temporary,
                ..none_runtime()
            },
        );
        let none = contract_with_runtime("none", none_runtime());
        let mut graph = empty_graph();
        graph.contracts.insert("temporary".into(), temporary);
        graph.contracts.insert("none".into(), none);
        assert_eq!(
            graph.aggregated_runtime_requirements().map(|r| r.storage),
            Some(StorageRequirement::Temporary)
        );
    }

    #[test]
    fn aggregated_runtime_requirements_memory_is_max() {
        let small = contract_with_runtime(
            "small",
            RuntimeRequirements {
                minimum_memory_bytes: Some(256),
                ..none_runtime()
            },
        );
        let large = contract_with_runtime(
            "large",
            RuntimeRequirements {
                minimum_memory_bytes: Some(1024),
                ..none_runtime()
            },
        );
        let none_mem = contract_with_runtime("none-mem", none_runtime());
        let mut graph = empty_graph();
        graph.contracts.insert("small".into(), small);
        graph.contracts.insert("large".into(), large);
        graph.contracts.insert("none-mem".into(), none_mem);
        assert_eq!(
            graph
                .aggregated_runtime_requirements()
                .and_then(|r| r.minimum_memory_bytes),
            Some(1024)
        );
    }

    #[test]
    fn aggregated_runtime_requirements_duration_is_min() {
        let short = contract_with_runtime(
            "short",
            RuntimeRequirements {
                maximum_duration_ms: Some(500),
                ..none_runtime()
            },
        );
        let long = contract_with_runtime(
            "long",
            RuntimeRequirements {
                maximum_duration_ms: Some(5000),
                ..none_runtime()
            },
        );
        let none_dur = contract_with_runtime("none-dur", none_runtime());
        let mut graph = empty_graph();
        graph.contracts.insert("short".into(), short);
        graph.contracts.insert("long".into(), long);
        graph.contracts.insert("none-dur".into(), none_dur);
        assert_eq!(
            graph
                .aggregated_runtime_requirements()
                .and_then(|r| r.maximum_duration_ms),
            Some(500)
        );
    }
}
