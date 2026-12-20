//! Shared domain types and deterministic validation for Software Composer.

mod architecture;
mod capability_contract;
mod capability_digest;
mod capability_edges;
mod capability_fanin;
mod capability_graph;
mod capability_projection;
mod capability_values;
mod capability_wire;
mod requirement_to_contract;
mod specification;

pub use architecture::{
    ApplicationArchetype, ArchitectureDecision, ArchitectureError, ArchitectureFailureReport,
    ArchitecturePlan, ArchitectureRepair, ArchitectureRisk, ArchitectureStatus,
    ArchitectureSummary, DecisionCategory, DecisionRisk, DecisionStatus, ExecutionWave,
    FailureClass, FailureObservation, MAX_INFERRED_CAPABILITIES, RegenerationCorrection,
    RegenerationProposal, RepairAction, RepairStrategy, SubsystemPlan, compile_architecture,
    compile_inferred_architecture, executable_regeneration, regenerate_architecture,
    repair_architecture,
};
pub use requirement_to_contract::contract_from_requirement;

pub use specification::{
    CapabilityPriority, CapabilityRequirement, ProjectConstraints, ProjectSpec, SpecValidationError,
};

pub use capability_contract::{
    CAPABILITY_CONTRACT_VERSION, CapabilityContract, CapabilityContractError, CapabilityDependency,
    ContractField, ContractType, JSON_SAFE_INTEGER_MAX, NetworkRequirement, RuntimeRequirements,
    StorageRequirement, validate_capability_contracts,
};

pub use capability_digest::contract_digest;

pub use capability_values::{CapabilityValueError, ContractValue};

pub use capability_edges::{CapabilityEdge, CapabilityEdgeError, CapabilityFieldMapping};

pub use capability_wire::{CapabilityWireError, MAX_CAPABILITY_FRAME_BYTES};

pub use capability_fanin::{CapabilityFanIn, CapabilityFanInError, CapabilityProducerMapping};

pub use capability_graph::{CapabilityGraph, CapabilityGraphError};

pub use capability_projection::{
    CapabilityOutputProjection, CapabilityProjectionError, OutputTransform,
};
