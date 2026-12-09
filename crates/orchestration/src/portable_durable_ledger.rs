//! Write-once host ledger for process-restart replay protection. Caller must
//! provision a trusted, private local directory outside worker control.
//! No protection against host compromise, deletion, rollback or disk snapshots.
use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

const MAX_RECORD: usize = 16 * 1024;

pub struct DurablePortableExecutionLedger {
    root: PathBuf,
}

fn ordinary(m: &fs::Metadata) -> bool {
    if m.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}

impl DurablePortableExecutionLedger {
    /// Open an existing trusted directory. Never create a replacement for a
    /// missing directory. Ancestors, permissions and rollback protection are
    /// the responsibility of the trusted host, not the worker.
    pub fn open(root: &Path) -> Result<Self, PortableBindingError> {
        let m = fs::symlink_metadata(root).map_err(|_| PortableBindingError::Storage)?;
        if !ordinary(&m) || !m.is_dir() {
            return Err(PortableBindingError::Storage);
        }
        Ok(Self {
            root: fs::canonicalize(root).map_err(|_| PortableBindingError::Storage)?,
        })
    }

    fn path(&self, id: &str, suffix: &str) -> Result<PathBuf, PortableBindingError> {
        if !hex(id, 64) || id.bytes().all(|b| b == b'0') {
            return Err(PortableBindingError::InvalidBinding);
        }
        let m = fs::symlink_metadata(&self.root).map_err(|_| PortableBindingError::Storage)?;
        if !ordinary(&m) || !m.is_dir() {
            return Err(PortableBindingError::Storage);
        }
        Ok(self.root.join(format!("{id}.{suffix}")))
    }

    fn exists(path: &Path) -> Result<bool, PortableBindingError> {
        match fs::symlink_metadata(path) {
            Ok(_) => Ok(true), // even a damaged marker blocks reuse
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(_) => Err(PortableBindingError::Storage),
        }
    }

    fn load<T: serde::de::DeserializeOwned>(
        path: &Path,
        absent: PortableBindingError,
    ) -> Result<T, PortableBindingError> {
        use PortableBindingError as E;
        let m = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => return Err(absent),
            Err(_) => return Err(E::Storage),
        };
        if !ordinary(&m) || !m.is_file() || m.len() > MAX_RECORD as u64 {
            return Err(E::Storage);
        }
        let mut bytes = Vec::new();
        File::open(path)
            .map_err(|_| E::Storage)?
            .take((MAX_RECORD + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| E::Storage)?;
        if bytes.len() > MAX_RECORD {
            return Err(E::Storage);
        }
        serde_json::from_slice(&bytes).map_err(|_| E::Storage)
    }

    fn create(
        &self,
        path: &Path,
        bytes: &[u8],
        collision: PortableBindingError,
    ) -> Result<(), PortableBindingError> {
        use PortableBindingError as E;
        if bytes.len() > MAX_RECORD {
            return Err(E::Storage);
        }
        // Exclusive creation is the concurrency gate. Never replace or remove
        // a failed partial write. A partial marker is fail-closed.
        let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(collision),
            Err(_) => return Err(E::Storage),
        };
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| E::Storage)?;
        #[cfg(unix)]
        File::open(&self.root)
            .and_then(|f| f.sync_all())
            .map_err(|_| E::Storage)?;
        Ok(())
    }

    fn binding(&self, id: &str) -> Result<PortableExecutionBinding, PortableBindingError> {
        let path = self.path(id, "request")?;
        let b: PortableExecutionBinding = Self::load(&path, PortableBindingError::Unknown)?;
        if b.request_id != id || b.validate_shape().is_err() {
            return Err(PortableBindingError::Storage);
        }
        Ok(b)
    }

    /// Same independent approval requirement as the in-memory ledger.
    /// The persistent request record is never replaced.
    pub fn register_approved(
        &self,
        binding: PortableExecutionBinding,
        contract: &CapabilityContract,
        input: &[u8],
        trusted_approved_binding_sha256: &str,
    ) -> Result<(), PortableBindingError> {
        use PortableBindingError as E;
        binding.validate(contract, input)?;
        if binding.binding_sha256()? != trusted_approved_binding_sha256 {
            return Err(E::Approval);
        }
        let path = self.path(&binding.request_id, "request")?;
        if Self::exists(&self.path(&binding.request_id, "consumed")?)?
            || Self::exists(&self.path(&binding.request_id, "receipt")?)?
        {
            return Err(E::Duplicate);
        }
        let bytes = serde_json::to_vec(&binding).map_err(|_| E::Storage)?;
        self.create(&path, &bytes, E::Duplicate)
    }

    /// TRUSTED HOST ONLY. Actual measurements and independent verification
    /// remain caller responsibilities; this API checks their correspondence.
    pub fn record_host_verified_result(
        &self,
        observed: &PortableExecutionBinding,
        contract: &CapabilityContract,
        input: &[u8],
        output: &[u8],
        verification_evidence: &[u8],
    ) -> Result<PortableExecutionReceipt, PortableBindingError> {
        use PortableBindingError as E;
        let id = &observed.request_id;
        if Self::exists(&self.path(id, "consumed")?)? {
            return Err(E::Replay);
        }
        let binding = self.binding(id)?;
        if &binding != observed {
            return Err(E::Observation);
        }
        observed.validate(contract, input)?;
        let output_sha256 = digest_checked_frame(output)?;
        contract.decode_output_frame(output).map_err(|_| E::Frame)?;
        let receipt = PortableExecutionReceipt {
            schema_version: VERSION,
            binding,
            output_sha256,
            verification_evidence_sha256: evidence_digest(verification_evidence)?,
        };
        let bytes = serde_json::to_vec(&receipt).map_err(|_| E::Storage)?;
        self.create(&self.path(id, "receipt")?, &bytes, E::Duplicate)?;
        Ok(receipt)
    }

    /// Consumption is committed before returning a value. Concurrent callers
    /// cannot both create the marker. A crash after creation may lose delivery,
    /// but never permits a second delivery while the marker is retained.
    pub fn accept_once(
        &self,
        receipt: &PortableExecutionReceipt,
        contract: &CapabilityContract,
        input: &[u8],
        output: &[u8],
        verification_evidence: &[u8],
    ) -> Result<composer_core::ContractValue, PortableBindingError> {
        use PortableBindingError as E;
        let id = &receipt.binding.request_id;
        let consumed = self.path(id, "consumed")?;
        if Self::exists(&consumed)? {
            return Err(E::Replay);
        }
        let binding = self.binding(id)?;
        let stored: PortableExecutionReceipt =
            Self::load(&self.path(id, "receipt")?, E::NotRecorded)?;
        if stored.schema_version != VERSION
            || stored.binding != binding
            || !hex(&stored.output_sha256, 64)
            || !hex(&stored.verification_evidence_sha256, 64)
        {
            return Err(E::Storage);
        }
        if &stored != receipt
            || digest_checked_frame(output)? != stored.output_sha256
            || evidence_digest(verification_evidence)? != stored.verification_evidence_sha256
        {
            return Err(E::Receipt);
        }
        binding.validate(contract, input)?;
        let value = contract.decode_output_frame(output).map_err(|_| E::Frame)?;
        self.create(&consumed, b"consumed-v1\n", E::Replay)?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use composer_core::{
        CAPABILITY_CONTRACT_VERSION, ContractField, ContractType, ContractValue,
        NetworkRequirement, RuntimeRequirements, StorageRequirement,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            loop {
                let p = std::env::temp_dir().join(format!(
                    "composer-receipt-test-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&p) {
                    Ok(()) => return Self(p),
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("fixture directory: {e}"),
                }
            }
        }
        fn open(&self) -> DurablePortableExecutionLedger {
            DurablePortableExecutionLedger::open(&self.0).unwrap()
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    const EVIDENCE: &[u8] = b"synthetic fixture evidence";
    fn field(name: &str) -> ContractField {
        ContractField {
            name: name.into(),
            description: "fixture".into(),
            data_type: ContractType::Text,
            unit: None,
        }
    }
    fn value(name: &str, text: &str) -> ContractValue {
        ContractValue::Record(BTreeMap::from([(
            name.into(),
            ContractValue::Text(text.into()),
        )]))
    }
    fn fixture() -> (
        CapabilityContract,
        PortableExecutionBinding,
        Vec<u8>,
        Vec<u8>,
    ) {
        let c = CapabilityContract {
            schema_version: CAPABILITY_CONTRACT_VERSION,
            capability_id: "fixture".into(),
            revision: 1,
            description: "fixture".into(),
            inputs: vec![field("input")],
            outputs: vec![field("output")],
            dependencies: vec![],
            runtime: RuntimeRequirements {
                network: NetworkRequirement::None,
                storage: StorageRequirement::None,
                minimum_memory_bytes: None,
                maximum_duration_ms: None,
            },
        };
        let i = c.encode_input_frame(&value("input", "abc")).unwrap();
        let o = c.encode_output_frame(&value("output", "ABC")).unwrap();
        let b = PortableExecutionBinding::prepare(
            "1".repeat(64),
            &c,
            PortableImplementationIdentity {
                repository_url: "https://example.invalid/fixture".into(),
                commit_sha: "a".repeat(40),
                implementation_sha256: "b".repeat(64),
                runtime_sha256: "c".repeat(64),
                dependencies_sha256: "d".repeat(64),
            },
            "e".repeat(64),
            &i,
        )
        .unwrap();
        (c, b, i, o)
    }
    #[test]
    fn reopen_retains_pending_recorded_and_consumed_state() {
        let d = Scratch::new();
        let (c, b, i, o) = fixture();
        d.open()
            .register_approved(b.clone(), &c, &i, &b.binding_sha256().unwrap())
            .unwrap();
        let r = d
            .open()
            .record_host_verified_result(&b, &c, &i, &o, EVIDENCE)
            .unwrap();
        assert_eq!(
            d.open().accept_once(&r, &c, &i, &o, EVIDENCE).unwrap(),
            value("output", "ABC")
        );
        assert_eq!(
            d.open().accept_once(&r, &c, &i, &o, EVIDENCE),
            Err(PortableBindingError::Replay)
        );
        assert_eq!(
            d.open()
                .register_approved(b.clone(), &c, &i, &b.binding_sha256().unwrap()),
            Err(PortableBindingError::Duplicate)
        );
    }
    #[test]
    fn concurrent_admission_only_one_returns_value() {
        let d = Scratch::new();
        let (c, b, i, o) = fixture();
        d.open()
            .register_approved(b.clone(), &c, &i, &b.binding_sha256().unwrap())
            .unwrap();
        let r = d
            .open()
            .record_host_verified_result(&b, &c, &i, &o, EVIDENCE)
            .unwrap();
        let gate = std::sync::Barrier::new(8);
        let results = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        let l = d.open();
                        gate.wait();
                        l.accept_once(&r, &c, &i, &o, EVIDENCE)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|r| **r == Err(PortableBindingError::Replay))
                .count(),
            7
        );
    }
    #[test]
    fn substitutions_and_unapproved_binding_are_rejected() {
        let d = Scratch::new();
        let (c, b, i, o) = fixture();
        let l = d.open();
        assert_eq!(
            l.register_approved(b.clone(), &c, &i, &"0".repeat(64)),
            Err(PortableBindingError::Approval)
        );
        l.register_approved(b.clone(), &c, &i, &b.binding_sha256().unwrap())
            .unwrap();
        let mut other = b.clone();
        other.implementation.runtime_sha256 = "f".repeat(64);
        assert_eq!(
            l.record_host_verified_result(&other, &c, &i, &o, EVIDENCE),
            Err(PortableBindingError::Observation)
        );
        let r = l
            .record_host_verified_result(&b, &c, &i, &o, EVIDENCE)
            .unwrap();
        let bad = c.encode_output_frame(&value("output", "WRONG")).unwrap();
        let mut forged = r.clone();
        forged.output_sha256 = digest(&bad);
        assert_eq!(
            d.open().accept_once(&forged, &c, &i, &bad, EVIDENCE),
            Err(PortableBindingError::Receipt)
        );
        assert!(d.open().accept_once(&r, &c, &i, &o, EVIDENCE).is_ok());
    }
    #[test]
    fn partial_records_fail_closed_and_missing_directory_is_not_recreated() {
        let d = Scratch::new();
        let (c, b, i, o) = fixture();
        let l = d.open();
        let r = PortableExecutionReceipt {
            schema_version: VERSION,
            binding: b.clone(),
            output_sha256: digest(&o),
            verification_evidence_sha256: digest(EVIDENCE),
        };
        let rp = l.path(&b.request_id, "request").unwrap();
        fs::write(&rp, b"{").unwrap();
        assert_eq!(
            l.record_host_verified_result(&b, &c, &i, &o, EVIDENCE),
            Err(PortableBindingError::Storage)
        );
        assert_eq!(
            l.register_approved(b.clone(), &c, &i, &b.binding_sha256().unwrap()),
            Err(PortableBindingError::Duplicate)
        );
        // Test fixture deliberately simulates a separate crash case.
        let d2 = Scratch::new();
        let l = d2.open();
        l.register_approved(b.clone(), &c, &i, &b.binding_sha256().unwrap())
            .unwrap();
        fs::write(l.path(&b.request_id, "receipt").unwrap(), b"{").unwrap();
        assert_eq!(
            l.accept_once(&r, &c, &i, &o, EVIDENCE),
            Err(PortableBindingError::Storage)
        );
        fs::write(l.path(&b.request_id, "consumed").unwrap(), b"").unwrap();
        assert_eq!(
            d2.open().accept_once(&r, &c, &i, &o, EVIDENCE),
            Err(PortableBindingError::Replay)
        );
        let missing = d2.0.join("missing");
        assert!(matches!(
            DurablePortableExecutionLedger::open(&missing),
            Err(PortableBindingError::Storage)
        ));
        assert!(!missing.exists());
    }
}
