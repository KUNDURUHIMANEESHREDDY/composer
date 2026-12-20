//! Derive a portable CapabilityContract from a ProjectSpec capability
//! requirement. The produced declaration is portable and implementation-free:
//! it carries no runtime allocation, permission grant, or behavioral claim.

use crate::specification::CapabilityRequirement;
use crate::{
    CAPABILITY_CONTRACT_VERSION, CapabilityContract, CapabilityContractError, ContractField,
    ContractType, NetworkRequirement, RuntimeRequirements, StorageRequirement,
};

/// Build a capability contract declaration from a single capability requirement.
///
/// The produced contract is validated before it is returned, so every
/// CapabilityContract this function yields satisfies its own invariants.
/// The capability id, description and revision are derived from the requirement.
/// No runtime requirements (network, storage, memory, duration) are invented:
/// they remain at their default/None values. Inputs and outputs are declarations
/// only — no behavior is simulated.
pub fn contract_from_requirement(
    requirement: &CapabilityRequirement,
) -> Result<CapabilityContract, CapabilityContractError> {
    let contract = CapabilityContract {
        schema_version: CAPABILITY_CONTRACT_VERSION,
        capability_id: requirement.id.clone(),
        revision: 1,
        description: requirement.description.clone(),
        inputs: vec![],
        outputs: vec![ContractField {
            name: "result".into(),
            description: requirement.description.clone(),
            data_type: ContractType::Text,
            unit: None,
        }],
        dependencies: vec![],
        runtime: RuntimeRequirements {
            network: NetworkRequirement::None,
            storage: StorageRequirement::None,
            minimum_memory_bytes: None,
            maximum_duration_ms: None,
        },
    };
    contract.validate()?;
    Ok(contract)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn requirement() -> CapabilityRequirement {
        CapabilityRequirement {
            id: "user-authentication".to_owned(),
            description: "User sign-in and session management.".to_owned(),
            priority: crate::specification::CapabilityPriority::Medium,
        }
    }

    fn spec() -> crate::specification::ProjectSpec {
        crate::specification::ProjectSpec {
            name: "Task Platform".to_owned(),
            description: "A task platform assembled from reusable capabilities.".to_owned(),
            capabilities: vec![requirement()],
            constraints: Default::default(),
        }
    }

    #[test]
    fn converts_project_spec_capability_into_valid_contract() {
        let spec = spec();
        let contract = contract_from_requirement(&spec.capabilities[0])
            .expect("derived contract must validate");

        assert_eq!(contract.schema_version, CAPABILITY_CONTRACT_VERSION);
        assert_eq!(contract.capability_id, "user-authentication");
        assert_eq!(contract.revision, 1);
        assert_eq!(contract.description, spec.capabilities[0].description);
        assert!(contract.inputs.is_empty());
        assert!(!contract.outputs.is_empty());
        assert!(contract.dependencies.is_empty());
        assert_eq!(contract.runtime.network, NetworkRequirement::None);
        assert_eq!(contract.runtime.storage, StorageRequirement::None);
        assert_eq!(contract.runtime.minimum_memory_bytes, None);
        assert_eq!(contract.runtime.maximum_duration_ms, None);
    }

    #[test]
    fn rejects_invalid_capability_id() {
        let mut req = requirement();
        req.id = "User Authentication".into();
        assert_eq!(
            contract_from_requirement(&req),
            Err(CapabilityContractError::Identity)
        );
    }

    #[test]
    fn rejects_empty_or_whitespace_description() {
        let mut req = requirement();
        req.description = "   ".into();
        assert_eq!(
            contract_from_requirement(&req),
            Err(CapabilityContractError::Field)
        );
    }
}
