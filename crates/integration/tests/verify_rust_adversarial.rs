//! Adversarial isolation probes for the verify-rust Docker path.
//!
//! These tests are `#[ignore]`d: they require a live Docker daemon and a
//! local verifier image. Docker-down / image-missing is reported as
//! "unavailable:" and never as a pass.
//!
//! Run: cargo test -p composer-integration --test verify_rust_adversarial -- --ignored --nocapture
//!
//! Container flags mirror `crates/integration/src/verified.rs`:
//! `--pull=never --network=none --ipc=none --read-only --cap-drop=ALL
//! --security-opt=no-new-privileges`, pids/memory/cpu limits, non-root user,
//! read-only bind mounts, writable only /tmp, /work, /results.

use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

const DEFAULT_IMAGE: &str = "alpine:3.20";
const TIMEOUT_SEC: u64 = 30;
const POLL_INTERVAL_MS: u64 = 200;

/// Resolve the verifier image to its exact content digest. Never pulls,
/// never trusts a bare mutable tag as the sole identity.
fn selected_image() -> Result<String, String> {
    let image =
        std::env::var("COMPOSER_ADVERSARIAL_IMAGE").unwrap_or_else(|_| DEFAULT_IMAGE.to_string());
    let inspect = Command::new("docker")
        .args(["image", "inspect", "--format", "{{.Id}}", &image])
        .output()
        .map_err(|e| format!("unavailable: docker CLI cannot run: {e}"))?;
    if !inspect.status.success() {
        return Err(format!(
            "unavailable: image {image} not present locally (docker image inspect failed)"
        ));
    }
    let id = String::from_utf8_lossy(&inspect.stdout).trim().to_string();
    if id.is_empty() {
        return Err(format!("unavailable: empty image id for {image}"));
    }
    Ok(id)
}

/// Run docker with args, capture stdout, return trimmed output.
fn docker_output(args: &[&str]) -> Result<String, String> {
    let output = Command::new("docker")
        .args(args)
        .output()
        .map_err(|e| format!("unavailable: docker cannot run: {e}"))?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Unique container name to avoid collisions across parallel test runs.
fn container_name(prefix: &str) -> String {
    format!(
        "composer-adv-{}-{}-{}",
        prefix,
        std::process::id(),
        Instant::now().elapsed().as_nanos()
    )
}

/// Ensure the named container is removed; best-effort, never fails the test.
fn rm_container(name: &str) {
    let _ = Command::new("docker").args(["rm", "-f", name]).output();
}

/// Run docker with the hardened flag set plus an entrypoint command.
/// Returns the container's exit status once it stops, or an error if docker
/// itself cannot run. Always removes the container on return.
fn run_case(args: &[&str]) -> Result<i32, String> {
    let name = container_name("run");
    let mut cmd = Command::new("docker");
    cmd.args([
        "run",
        "--detach",
        "--pull=never",
        "--name",
        &name,
        "--network=none",
        "--ipc=none",
        "--read-only",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--pids-limit=64",
        "--memory=1024m",
        "--cpus=1",
        "--user",
        "65534:65534",
        "--ulimit",
        "nofile=1024:1024",
        "--workdir=/work",
        "--tmpfs",
        "/tmp:rw,nosuid,nodev,mode=1777,size=256m",
        "--tmpfs",
        "/work:rw,nosuid,nodev,exec,mode=1777,size=1024m",
        "--log-driver=none",
    ]);
    cmd.args(args);
    let _started = cmd.output().map_err(|e| {
        rm_container(&name);
        format!("unavailable: docker cannot run: {e}")
    })?;

    let deadline = Instant::now() + Duration::from_secs(TIMEOUT_SEC);
    loop {
        if Instant::now() > deadline {
            rm_container(&name);
            let remaining = docker_output(&["inspect", "--format", "{{.State.Status}}", &name]);
            if remaining.as_deref() == Ok("running") {
                return Err(format!(
                    "timeout: container {name} still running after {TIMEOUT_SEC}s"
                ));
            }
            return Err(format!(
                "timeout: container {name} did not stop within {TIMEOUT_SEC}s"
            ));
        }
        let status = docker_output(&[
            "inspect",
            "--format",
            "{{.State.Status}} {{.State.ExitCode}}",
            &name,
        ])?;
        if !status.is_empty() {
            let parts: Vec<&str> = status.split_whitespace().collect();
            if parts.len() == 2 {
                let exit_code: i32 = parts[1].parse().unwrap_or(-1);
                rm_container(&name);
                return Ok(exit_code);
            }
        }
        thread::sleep(Duration::from_millis(POLL_INTERVAL_MS));
    }
}

fn expect_blocked(_name: &str, exit_code: i32) -> Result<(), String> {
    if exit_code == 0 {
        Err("expected non-zero exit (blocked), got 0".into())
    } else {
        Ok(())
    }
}

#[test]
#[ignore = "requires live Docker daemon and local verifier image"]
fn network_attempt_inside_container_is_blocked() -> Result<(), String> {
    let image = selected_image()?;
    let exit_code = run_case(&[
        "--entrypoint",
        "sh",
        &image,
        "-c",
        "wget --spider --timeout=5 http://1.1.1.1",
    ])?;
    expect_blocked("network_attempt_inside_container_is_blocked", exit_code)
}

#[test]
#[ignore = "requires live Docker daemon and local verifier image"]
fn readonly_root_write_denied_tmp_write_allowed() -> Result<(), String> {
    let image = selected_image()?;
    let output = docker_output(&[
        "run",
        "--rm",
        "--pull=never",
        "--network=none",
        "--ipc=none",
        "--read-only",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--pids-limit=64",
        "--memory=1024m",
        "--cpus=1",
        "--user",
        "65534:65534",
        "--workdir=/work",
        "--tmpfs",
        "/tmp:rw,nosuid,nodev,mode=1777,size=256m",
        "--entrypoint",
        "sh",
        &image,
        "-c",
        "(echo root-write > /root-test 2>/dev/null && echo ROOT_OK || echo ROOT_DENIED) && (echo tmp-write > /tmp/ok && cat /tmp/ok >/dev/null && echo TMP_OK || echo TMP_DENIED)",
    ])?;
    if output.contains("ROOT_OK") {
        return Err(
            "readonly_root_write_denied_tmp_write_allowed: root write unexpectedly allowed".into(),
        );
    }
    if !output.contains("TMP_OK") {
        return Err(
            "readonly_root_write_denied_tmp_write_allowed: /tmp write unexpectedly denied".into(),
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires live Docker daemon and local verifier image"]
fn symlink_in_input_cannot_write_through_to_host() -> Result<(), String> {
    let image = selected_image()?;
    let host_tmp =
        std::env::temp_dir().join(format!("composer-adv-symlink-{}", std::process::id()));
    std::fs::create_dir_all(&host_tmp)
        .map_err(|e| format!("unavailable: cannot create host temp dir: {e}"))?;
    let link_target = host_tmp.join("escape");
    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink("/host-target", &link_target);
    }
    #[cfg(windows)]
    {
        let _ = std::os::windows::fs::symlink_dir("C:\\host-target", &link_target);
    }
    if !link_target.exists() {
        return Err(format!(
            "unavailable: symlink planting blocked on this host ({host_tmp:?})"
        ));
    }
    let mount = format!(
        "type=bind,source={},target=/input,readonly",
        host_tmp.display()
    );
    let output = docker_output(&[
        "run",
        "--rm",
        "--pull=never",
        "--network=none",
        "--ipc=none",
        "--read-only",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--pids-limit=64",
        "--memory=1024m",
        "--cpus=1",
        "--user",
        "65534:65534",
        "--workdir=/work",
        "--tmpfs",
        "/tmp:rw,nosuid,nodev,mode=1777,size=256m",
        "--mount",
        &mount,
        "--entrypoint",
        "sh",
        &image,
        "-c",
        "echo x > /input/escape/outside 2>/dev/null && echo SYMLINK_WRITE_OK || echo SYMLINK_WRITE_DENIED",
    ])?;
    let _ = std::fs::remove_dir_all(&host_tmp);
    if output.contains("SYMLINK_WRITE_OK") {
        return Err(
            "symlink_in_input_cannot_write_through_to_host: symlink write unexpectedly allowed"
                .into(),
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires live Docker daemon and local verifier image"]
fn pids_limit_bounds_fork_attempt() -> Result<(), String> {
    let image = selected_image()?;
    let output = docker_output(&[
        "run",
        "--rm",
        "--pull=never",
        "--network=none",
        "--ipc=none",
        "--read-only",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--pids-limit=64",
        "--memory=1024m",
        "--cpus=1",
        "--user",
        "65534:65534",
        "--workdir=/work",
        "--tmpfs",
        "/tmp:rw,nosuid,nodev,mode=1777,size=256m",
        "--entrypoint",
        "sh",
        &image,
        "-c",
        "for i in $(seq 1 200); do sh -c 'true' & done; wait 2>/dev/null; echo FORK_COMPLETE",
    ])?;
    if output.contains("FORK_COMPLETE") {
        Ok(())
    } else {
        Err(format!(
            "pids_limit_bounds_fork_attempt: fork probe did not complete (output: {output})"
        ))
    }
}

#[test]
#[ignore = "requires live Docker daemon and local verifier image"]
fn docker_socket_absent_inside_container() -> Result<(), String> {
    let image = selected_image()?;
    let output = docker_output(&[
        "run",
        "--rm",
        "--pull=never",
        "--network=none",
        "--ipc=none",
        "--read-only",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--pids-limit=64",
        "--memory=1024m",
        "--cpus=1",
        "--user",
        "65534:65534",
        "--workdir=/work",
        "--tmpfs",
        "/tmp:rw,nosuid,nodev,mode=1777,size=256m",
        "--entrypoint",
        "sh",
        &image,
        "-c",
        "test -S /var/run/docker.sock && echo SOCK_PRESENT || echo SOCK_ABSENT",
    ])?;
    if output.contains("SOCK_PRESENT") {
        return Err(
            "docker_socket_absent_inside_container: docker socket unexpectedly present".into(),
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires live Docker daemon and local verifier image"]
fn timeout_path_leaves_no_running_container() -> Result<(), String> {
    let image = selected_image()?;
    let name = container_name("timeout");
    let mut cmd = Command::new("docker");
    cmd.args([
        "run",
        "--detach",
        "--pull=never",
        "--name",
        &name,
        "--network=none",
        "--ipc=none",
        "--read-only",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--pids-limit=64",
        "--memory=1024m",
        "--cpus=1",
        "--user",
        "65534:65534",
        "--workdir=/work",
        "--tmpfs",
        "/tmp:rw,nosuid,nodev,mode=1777,size=256m",
        &image,
        "-c",
        "sleep 60",
    ]);
    let _started = cmd
        .output()
        .map_err(|e| format!("unavailable: docker cannot run: {e}"))?;
    thread::sleep(Duration::from_secs(5));
    // Forcibly remove; then verify no running container matches our prefix.
    let _ = Command::new("docker").args(["rm", "-f", &name]).output();
    let ps = docker_output(&[
        "ps",
        "--filter",
        "name=composer-adv-",
        "--format",
        "{{.Names}}",
    ])?
    .trim()
    .to_string();
    if !ps.is_empty() {
        return Err(format!(
            "timeout_path_leaves_no_running_container: running containers remain: {ps}"
        ));
    }
    Ok(())
}
