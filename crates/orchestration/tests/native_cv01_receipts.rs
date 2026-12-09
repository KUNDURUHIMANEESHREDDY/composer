//! Opt-in first-party native CV01 receipt qualification. No discovered code
//! or production dispatch. Measurements describe frozen fixture files and
//! local image identity, not runtime attestation.
use composer_core::{
    CAPABILITY_CONTRACT_VERSION, CapabilityContract, CapabilityDependency, ContractField,
    ContractType as T, ContractValue as V, NetworkRequirement, RuntimeRequirements,
    StorageRequirement,
};
use composer_orchestration::{
    DurablePortableExecutionLedger, PortableBindingError, PortableExecutionBinding,
    PortableImplementationIdentity, PortableScheduleError, PortableScheduler, PortableStage,
    PortableStageInput, PortableStageStatus,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

#[path = "../../core/tests/fixtures/cv01/supervisor.rs"]
mod supervisor;

const SOURCE_REVISION: &str = "23095524c2dec45599c38d9110631ff863563e04";
const FLAGS: &[&str] = &[
    "--rm",
    "--pull=never",
    "-i",
    "--network=none",
    "--ipc=none",
    "--read-only",
    "--cap-drop=ALL",
    "--security-opt=no-new-privileges",
    "--pids-limit=64",
    "--memory=512m",
    "--cpus=1",
    "--user",
    "65534:65534",
    "--ulimit",
    "nofile=256:256",
    "--log-driver=none",
];
const TIMEOUT: Duration = Duration::from_secs(20);

struct Worker {
    id: &'static str,
    image: &'static str,
    executable: &'static str,
    filename: &'static str,
    script: &'static [u8],
}
const PY: Worker = Worker {
    id: "python-transform",
    image: "sha256:168d3a5d10f2152f8e8d77b6843ac82c22a846cfefeef7afdf9aa630404e82a7",
    executable: "python3",
    filename: "peer.py",
    script: include_bytes!("../../core/tests/fixtures/cv01/peer.py"),
};
const JS: Worker = Worker {
    id: "javascript-transform",
    image: "sha256:4e5e4d771c83a7427bf92fa7706b43a3bb0e0374ff2583319a4af2e46e05e694",
    executable: "node",
    filename: "peer.cjs",
    script: include_bytes!("../../core/tests/fixtures/cv01/peer.cjs"),
};

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn field(name: &str, data_type: T) -> ContractField {
    ContractField {
        name: name.into(),
        description: "fixture field".into(),
        data_type,
        unit: None,
    }
}
fn contract(worker: &Worker, dependencies: Vec<CapabilityDependency>) -> CapabilityContract {
    let fields = vec![
        field("binary", T::Bytes),
        field(
            "integer",
            T::Integer {
                minimum: i64::MIN,
                maximum: i64::MAX,
            },
        ),
        field("text", T::Text),
    ];
    CapabilityContract {
        schema_version: CAPABILITY_CONTRACT_VERSION,
        capability_id: worker.id.into(),
        revision: 1,
        description: "native CV01 first-party transform fixture".into(),
        inputs: fields.clone(),
        outputs: fields,
        dependencies,
        runtime: RuntimeRequirements {
            network: NetworkRequirement::None,
            storage: StorageRequirement::None,
            minimum_memory_bytes: None,
            maximum_duration_ms: Some(20_000),
        },
    }
}
fn value(binary: Vec<u8>, integer: i64, text: &str) -> V {
    V::Record(
        [
            ("binary".into(), V::Bytes(binary)),
            ("integer".into(), V::Integer(integer)),
            ("text".into(), V::Text(text.into())),
        ]
        .into_iter()
        .collect(),
    )
}
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn scratch() -> Scratch {
    let root = std::env::temp_dir().join(format!(
        "composer-native-receipts-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    Scratch(root)
}
fn measured(
    worker: &Worker,
    path: &Path,
    input: &[u8],
    expected: &[u8],
) -> PortableImplementationIdentity {
    // Test-only staged artifact measurement, no JSON behavioral adapter.
    let meta = fs::symlink_metadata(path).unwrap();
    assert!(meta.is_file() && !meta.file_type().is_symlink() && meta.len() <= 64 * 1024);
    let bytes = fs::read(path).unwrap();
    let image = supervisor::run(
        Command::new("docker").args(["image", "inspect", "--format", "{{.Id}}", worker.image]),
        &[],
        Duration::from_secs(10),
    )
    .unwrap();
    assert!(image.status.success());
    assert_eq!(
        String::from_utf8(image.stdout).unwrap().trim(),
        worker.image
    );
    let declaration = serde_json::to_vec(&serde_json::json!({
        "domain":"composer-native-cv01-first-party-fixture-v1",
        "script":worker.filename,"script_sha256":hash(&bytes),
        "entrypoint":worker.executable,"mode":"transform","flags":FLAGS,
        "timeout_ms":TIMEOUT.as_millis() as u64,
        "reviewed_input_sha256":hash(input),"reviewed_output_sha256":hash(expected)
    }))
    .unwrap();
    PortableImplementationIdentity {
        repository_url: "https://github.com/KUNDURUHIMANEESHREDDY/composer".into(),
        commit_sha: SOURCE_REVISION.into(),
        implementation_sha256: hash(&declaration),
        runtime_sha256: worker.image.strip_prefix("sha256:").unwrap().into(),
        // Fixture has no additional staged dependencies. Image contents are
        // represented separately by its immutable ID, not a closure proof.
        dependencies_sha256: hash(b"composer-native-fixture-no-staged-dependencies-v1"),
    }
}
fn execute(worker: &Worker, path: &Path, input: &[u8], name: &str) -> Vec<u8> {
    assert_eq!(fs::read(path).unwrap(), worker.script);
    let mount = format!(
        "type=bind,source={},target=/fixture/{},readonly",
        path.display(),
        worker.filename
    );
    let mut cmd = Command::new("docker");
    cmd.arg("run").args(FLAGS).args([
        "--name",
        name,
        "--mount",
        &mount,
        "--entrypoint",
        worker.executable,
        worker.image,
        &format!("/fixture/{}", worker.filename),
        "transform",
    ]);
    let output = supervisor::run(&mut cmd, input, TIMEOUT);
    if output.is_err() {
        let _ = supervisor::run(
            Command::new("docker").args(["rm", "-f", name]),
            &[],
            Duration::from_secs(10),
        );
    }
    let output = output.expect("supervised first-party fixture");
    assert!(output.status.success(), "{:?}", output.status);
    assert!(output.stderr.is_empty());
    output.stdout
}

#[test]
#[ignore = "requires exact cached Python and Node images; first-party fixture only"]
fn live_native_cv01_measured_durable_pipeline() {
    let scratch = scratch();
    let root = &scratch.0;
    let ledger_dir = root.join("ledger");
    fs::create_dir(&ledger_dir).unwrap();
    let ledger = DurablePortableExecutionLedger::open(&ledger_dir).unwrap();
    let py = contract(&PY, vec![]);
    let js = contract(
        &JS,
        vec![CapabilityDependency {
            capability_id: py.capability_id.clone(),
            revision: py.revision,
        }],
    );
    composer_core::validate_capability_contracts(&[py.clone(), js.clone()]).unwrap();
    let first = value(
        vec![0, 255, 128],
        9_007_199_254_740_993,
        "caf\u{e9}\u{1f600}\0",
    );
    let middle = value(
        vec![128, 255, 0],
        9_007_199_254_740_994,
        "caf\u{e9}\u{1f600}\0:py",
    );
    let last = value(
        vec![0, 255, 128],
        9_007_199_254_740_995,
        "caf\u{e9}\u{1f600}\0:py:js",
    );
    let mut input = py.encode_input_frame(&first).unwrap();
    let edge = composer_core::CapabilityEdge {
        producer: CapabilityDependency {
            capability_id: py.capability_id.clone(),
            revision: py.revision,
        },
        consumer: CapabilityDependency {
            capability_id: js.capability_id.clone(),
            revision: js.revision,
        },
        fields: py
            .outputs
            .iter()
            .map(|field| composer_core::CapabilityFieldMapping {
                source: field.name.clone(),
                target: field.name.clone(),
            })
            .collect(),
    };
    let mut scheduler = PortableScheduler::new(
        vec![
            PortableStage {
                contract: py.clone(),
                input: PortableStageInput::Root(input.clone()),
            },
            PortableStage {
                contract: js.clone(),
                input: PortableStageInput::Edge(edge),
            },
        ],
        &ledger_dir,
    )
    .unwrap();
    assert_eq!(scheduler.ready(), vec![py.capability_id.clone()]);
    assert_eq!(
        scheduler.ready_input(&js.capability_id),
        Err(PortableScheduleError::State)
    );
    let start = Instant::now();
    for (index, (worker, c, expected)) in [(&PY, &py, &middle), (&JS, &js, &last)]
        .into_iter()
        .enumerate()
    {
        assert_eq!(scheduler.ready(), vec![c.capability_id.clone()]);
        assert_eq!(scheduler.ready_input(&c.capability_id).unwrap(), input);
        let path = root.join(worker.filename);
        fs::write(&path, worker.script).unwrap();
        let expected_frame = c.encode_output_frame(expected).unwrap();
        let id = hash(format!("{}-{}", root.display(), index).as_bytes());
        let prepare = || {
            PortableExecutionBinding::prepare(
                id.clone(),
                c,
                measured(worker, &path, &input, &expected_frame),
                hash(b"synthetic-first-party-native-fixture-approval-only"),
                &input,
            )
            .unwrap()
        };
        let binding = prepare();
        let approved = binding.binding_sha256().unwrap(); // synthetic fixture approval
        assert_eq!(
            ledger.register_approved(binding.clone(), c, &input, &"0".repeat(64)),
            Err(PortableBindingError::Approval)
        );
        // Changed actual script bytes and changed independent expectations both
        // invalidate the original approval. Neither candidate is executed.
        fs::write(&path, b"changed fixture").unwrap();
        let changed = prepare();
        assert_ne!(
            binding.implementation.implementation_sha256,
            changed.implementation.implementation_sha256
        );
        assert_eq!(
            ledger.register_approved(changed, c, &input, &approved),
            Err(PortableBindingError::Approval)
        );
        fs::write(&path, worker.script).unwrap();
        let changed = PortableExecutionBinding::prepare(
            id.clone(),
            c,
            measured(worker, &path, &input, &input),
            binding.authorization_packet_sha256.clone(),
            &input,
        )
        .unwrap();
        assert_eq!(
            ledger.register_approved(changed, c, &input, &approved),
            Err(PortableBindingError::Approval)
        );
        assert_eq!(prepare(), binding);
        scheduler
            .register_approved(&c.capability_id, binding.clone(), &approved)
            .unwrap();
        assert!(scheduler.ready().is_empty());
        let name = format!("composer-native-receipt-{}-{}", &id[..20], index);
        let actual = execute(worker, &path, &input, &name);
        // Verification is on actual native worker bytes, not an encoded
        // expected value. No intermediate JSON conversion of capability data.
        assert_eq!(c.decode_output_frame(&actual).unwrap(), *expected);
        assert_eq!(actual, expected_frame);
        let observed = prepare();
        assert_eq!(observed, binding);
        let evidence = serde_json::to_vec(&serde_json::json!({
            "fixture_only":true,"worker":worker.id,"binding_sha256":approved,
            "input_sha256":hash(&input),"actual_cv01_sha256":hash(&actual),
            "reviewed_cv01_sha256":hash(&expected_frame),"actual_bytes_equal_reviewed":true,
            "output_origin":"native_worker_stdout"
        }))
        .unwrap();
        let receipt = scheduler
            .admit_host_verified(&c.capability_id, &observed, &actual, &evidence)
            .unwrap();
        assert_eq!(receipt.output_sha256, hash(&actual));
        assert_eq!(
            scheduler.status(&c.capability_id),
            Ok(PortableStageStatus::Admitted)
        );
        assert_eq!(
            scheduler.admitted_frame(&c.capability_id).unwrap(),
            actual.as_slice()
        );
        let reopened = DurablePortableExecutionLedger::open(&ledger_dir).unwrap();
        assert_eq!(
            reopened.accept_once(&receipt, c, &input, &actual, &evidence),
            Err(PortableBindingError::Replay)
        );
        assert_eq!(
            scheduler.admit_host_verified(&c.capability_id, &observed, &actual, &evidence),
            Err(PortableScheduleError::State)
        );
        println!(
            "{} native output sha256 {} admitted once",
            worker.id, receipt.output_sha256
        );
        // The next iteration checks the scheduler's mapped input equals
        // the admitted bytes exactly for this identity mapping.
        input = actual;
    }
    assert_eq!(js.decode_output_frame(&input).unwrap(), last);
    assert!(scheduler.ready().is_empty());
    println!(
        "two measured native CV01 worker receipts and downstream handoff passed in {:?}",
        start.elapsed()
    );
}
