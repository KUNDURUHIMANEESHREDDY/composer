//! Deterministic SHA-256 digest over canonical capability contract bytes.
//! No execution, authentication, contract negotiation or transport I/O.
//! The digest is caller-managed revision identity, not proof of provenance.
use crate::{CapabilityContract, CapabilityContractError};
use sha2::{Digest, Sha256};

/// Canonical byte representation of a capability contract, used as digest input.
///
/// Serializes directly to bytes rather than via `serde_json::to_value`, so map
/// iteration order cannot affect the result. Struct fields serialize in
/// declaration order and collections serialize in a stable order, making the
/// bytes deterministic for an identical contract.
///
/// The contract must already have passed `CapabilityContract::validate` (which
/// enforces MAX_DEPTH=8, MAX_FIELDS=32, MAX_TYPES=256) before this is called,
/// so serialization is infallible for validated contracts.
fn canonical_bytes(contract: &CapabilityContract) -> Result<Vec<u8>, CapabilityContractError> {
    serde_json::to_vec(contract).map_err(|_| CapabilityContractError::Field)
}

/// SHA-256 digest over the canonical bytes of a capability contract.
///
/// Validates the declaration before serializing so unvalidated contracts can
/// never trigger unbounded serialization (denial of service). Pins every
/// revision to immutable contract bytes. Caller-managed revision identity only
/// — not authentication and not proof of provenance.
pub fn contract_digest(contract: &CapabilityContract) -> Result<[u8; 32], CapabilityContractError> {
    contract.validate()?;
    let mut hasher = Sha256::new();
    hasher.update(canonical_bytes(contract)?);
    Ok(hasher.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CAPABILITY_CONTRACT_VERSION, CapabilityContractError, ContractField, ContractType,
        NetworkRequirement, RuntimeRequirements, StorageRequirement,
    };

    fn field(name: &str, data_type: ContractType) -> ContractField {
        ContractField {
            name: name.into(),
            description: "test field".into(),
            data_type,
            unit: None,
        }
    }

    fn contract(id: &str, revision: u32) -> CapabilityContract {
        CapabilityContract {
            schema_version: CAPABILITY_CONTRACT_VERSION,
            capability_id: id.into(),
            revision,
            description: "A reusable capability".into(),
            inputs: vec![field("text", ContractType::Text)],
            outputs: vec![field(
                "count",
                ContractType::Integer {
                    minimum: 0,
                    maximum: i64::MAX,
                },
            )],
            dependencies: vec![],
            runtime: RuntimeRequirements {
                network: NetworkRequirement::None,
                storage: StorageRequirement::None,
                minimum_memory_bytes: Some(1024),
                maximum_duration_ms: Some(1000),
            },
        }
    }

    /// Nest a type inside `depth` layers of `List`. MAX_DEPTH is 8, so depth 8
    /// pushes the innermost type past the limit and must be rejected.
    fn deeply_nested_type(depth: usize) -> ContractType {
        let mut ty = ContractType::Text;
        for _ in 0..depth {
            ty = ContractType::List { item: Box::new(ty) };
        }
        ty
    }

    #[test]
    fn digest_is_deterministic_for_same_contract() -> Result<(), CapabilityContractError> {
        let a = contract_digest(&contract("count-bytes", 1))?;
        let b = contract_digest(&contract("count-bytes", 1))?;
        assert_eq!(a, b);
        Ok(())
    }

    #[test]
    fn digest_changes_with_revision() -> Result<(), CapabilityContractError> {
        let v1 = contract_digest(&contract("count-bytes", 1))?;
        let v2 = contract_digest(&contract("count-bytes", 2))?;
        assert_ne!(v1, v2);
        Ok(())
    }

    #[test]
    fn digest_changes_with_capability_id() -> Result<(), CapabilityContractError> {
        let a = contract_digest(&contract("alpha", 1))?;
        let b = contract_digest(&contract("beta", 1))?;
        assert_ne!(a, b);
        Ok(())
    }

    #[test]
    fn digest_output_is_32_bytes() -> Result<(), CapabilityContractError> {
        let digest = contract_digest(&contract("count-bytes", 1))?;
        assert_eq!(digest.len(), 32);
        Ok(())
    }

    #[test]
    fn rejects_invalid_contract_before_serialization() {
        // Deep nesting beyond MAX_DEPTH must be rejected, never serialized.
        let mut c = contract("deep", 1);
        c.outputs[0].data_type = deeply_nested_type(8);
        assert_eq!(
            contract_digest(&c),
            Err(CapabilityContractError::StructuralLimit)
        );

        // More than MAX_FIELDS inputs must be rejected, never serialized.
        let mut c = contract("many", 1);
        c.inputs = (0..33)
            .map(|i| field(&format!("f{i}"), ContractType::Text))
            .collect();
        assert_eq!(
            contract_digest(&c),
            Err(CapabilityContractError::StructuralLimit)
        );
    }
}
