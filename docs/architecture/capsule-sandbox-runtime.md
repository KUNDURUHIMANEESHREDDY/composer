# P1 Capsule Sandbox Runtime Design

## 1. Container Spec

**Image:** `scripts/Dockerfile.capsule-runtime`
**Base:** `docker.io/library/rust@sha256:f6c4a35d21dbb3c89d7a8d058b09c39a47dd02d7` (pinned digest)
**Runtimes:** Rust (rustc/cargo), Node.js + npm + TypeScript 5.5.4, Python 3 + pip
**User:** non-root `capsule` (UID 10001/GID 10001)
**Working dir:** `/workspace` (capsule workspace mount point)
**Scratch:** `/scratch` (writable tmpfs for build artifacts)

## 2. Resource Limits (applied at `docker run` time by the host orchestrator)

| Limit | Value | Purpose |
|---|---|---|
| Memory | `512m` | Prevent host memory exhaustion |
| CPU | `1` (`--cpus=1`) | Prevent CPU starvation |
| PIDs | `64` (`--pids-limit=64`) | Prevent fork bombs |
| File descriptors | `256` (`--ulimit nofile=256:256`) | Prevent fd exhaustion |
| Wall-clock timeout | `240s` (host-enforced via supervisor) | Prevent infinite loops |
| Root filesystem | read-only (`--read-only`) | Prevent host filesystem writes |
| Tmpfs | `/tmp` and `/scratch` bounded | Bounded writable scratch |

## 3. Isolation Rules

- **Network:** `--network=none` (offline by default). Network access only when explicitly permitted via capability flag, and then restricted to an allowlisted endpoint set.
- **IPC:** `--ipc=none` (isolated IPC namespace)
- **PID namespace:** container-isolated (default Docker behavior)
- **Mount namespace:** capsule workspace bind-mounted read-only at `/workspace`; scratch tmpfs at `/scratch`; no host paths exposed
- **Capabilities:** `--cap-drop=ALL`, `--security-opt=no-new-privileges`
- **Seccomp:** Docker default profile applies
- **User:** non-root `10001:10001`
- **Image pull:** `--pull=never` (only locally pinned images execute; no remote fetch at runtime)
- **Container lifecycle:** `--rm` (auto-remove on exit); host forcibly removes on timeout/error

## 4. Volume Mounting Strategy

| Source | Target | Mode | Purpose |
|---|---|---|---|
| capsule workspace (host) | `/workspace` | `ro` | Capsule source + manifests; read-only to prevent mutation |
| tmpfs | `/scratch` | `rw` (bounded size, e.g. 100m) | Build artifacts, cargo target dir, node_modules, pycache |
| tmpfs | `/tmp` | `rw` (bounded) | OS temp files |
| (optional) Cargo registry cache | `/home/capsule/.cargo/registry` | `ro` | Offline dependency resolution |
| (optional) result dir | `/out` | `rw` | Captured artifacts output |

The capsule workspace is **never** mounted writable. All writes go to `/scratch` or `/tmp` which are destroyed with the container.

## 5. Exit Code Schema

| Exit Code | Meaning | Triggered By |
|---|---|---|
| `0` | Success | Capsule compiled and ran, all checks passed |
| `1` | General failure | Compilation error, test failure, runtime error |
| `2` | Timeout | Wall-clock limit exceeded (host-enforced) |
| `3` | Security violation | Network attempt, mount escape, capability escalation, forbidden syscall |

The host orchestrator maps Docker's exit code and OOM-killed status:
- Docker exit 137 (OOM kill) → mapped to exit code `2` (resource exhaustion treated as timeout-class failure)
- Docker exit 125 (Docker daemon error) → mapped to exit code `1`
- Security violations detected by the runtime supervisor (e.g. egress network socket opened despite `--network=none`) → exit code `3`

## 6. Logging Format

All output captured as structured JSON lines (one JSON object per line) written to a host-side evidence file:

```json
{"ts":"2026-12-20T00:00:00Z","stream":"stdout","data":"capsule output line"}
{"ts":"2026-12-20T00:00:01Z","stream":"stderr","data":"rustc warning: ..."}
{"ts":"2026-12-20T00:00:02Z","stream":"event","event":"container_start","image_id":"sha256:..."}
{"ts":"2026-12-20T00:00:05Z","stream":"event","event":"container_exit","exit_code":0,"duration_ms":4500}
```

- `stdout` and `stderr` are captured separately and tagged.
- Bounded log size (max 10 MiB); truncated with a marker if exceeded.
- Container forcibly removed after exit; logs retained in host evidence file.

## 7. Reproducibility

- Image pinned by content digest (`@sha256:...`), not tag.
- `--pull=never` guarantees no remote image fetch at runtime.
- Same capsule source + same image digest + same resource limits → deterministic result.
- Capsule workspace mounted read-only; no host state leaks in.
- Build artifacts confined to `/scratch` (destroyed per run).

## 8. Security Notes

Docker alone is not production-grade hostile-code isolation (see `docs/architecture/verification-hardening.md`). For untrusted third-party capsules, use gVisor `runsc` runtime (`COMPOSER_VERIFIER_RUNTIME=runsc`) or a dedicated microVM runner. This design is the P1 slice; P2 adds VM-grade hardening.
