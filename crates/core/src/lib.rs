//! Shared domain types and deterministic validation for Software Composer.

mod architecture;
mod specification;

pub use architecture::{
    ApplicationArchetype, ArchitectureDecision, ArchitectureError, ArchitectureFailureReport,
    ArchitecturePlan, ArchitectureRepair, ArchitectureRisk, ArchitectureStatus,
    ArchitectureSummary, DecisionCategory, DecisionRisk, DecisionStatus, ExecutionWave,
    FailureClass, FailureObservation, RegenerationCorrection, RegenerationProposal, RepairAction,
    RepairStrategy, SubsystemPlan, MAX_INFERRED_CAPABILITIES, compile_architecture, compile_inferred_architecture,
    executable_regeneration, regenerate_architecture, repair_architecture,
};
pub use specification::{
    CapabilityPriority, CapabilityRequirement, ProjectConstraints, ProjectSpec, SpecValidationError,
};
