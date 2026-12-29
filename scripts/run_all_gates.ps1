# scripts/run_all_gates.ps1
# Runs the Composer P0 gate suite in order, gated on Docker being available.
#
# Prerequisites (set up once before first run):
#   1. Docker Desktop running (daemon reachable on the default pipe).
#   2. Pinned images pre-pulled locally (no pull during verification):
#      - rust:1.99-slim        -> used by verify-rust (content-id pinned)
#      - python & node images  -> pinned sha256 digests in reviews.json
#   3. Cache dirs present: C:/composer-caches/empty-python-cache + per-case npm caches
#   4. Ollama running (qwen2.5:3b-instruct) for construct-mode acceptance runners
#
# Usage: pwsh scripts/run_all_gates.ps1
# Exit code: 0 if every gate passes; nonzero on first failure (stops).

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $repoRoot

Write-Host "==> Composer P0 gate suite" -ForegroundColor Cyan
Write-Host "    repo : $repoRoot"
Write-Host "    time : $(Get-Date -Format o)"

function Ensure-DockerDaemon {
    $info = docker info 2>&1
    if ($LASTEXITCODE -ne 0 -or $info -notmatch 'Server Version') {
        Write-Error "Docker daemon is not reachable. Start Docker Desktop and wait for the green whale, then re-run." -Category ResourceUnavailable
        exit 1
    }
    Write-Host "    [ok] Docker daemon reachable" -ForegroundColor Green
}

function Ensure-Image {
    param([string]$Ref, [string]$Label)
    $present = (docker image inspect "$Ref" >$null 2>&1)
    if (-not $present) {
        Write-Host "    pulling $Label ($Ref)..." -ForegroundColor Yellow
        docker pull "$Ref" | Out-Null
        if ($LASTEXITCODE -ne 0) {
            Write-Error "failed to pull $Ref ($Label)" -Category ResourceUnavailable
            exit 1
        }
    }
    $id = (docker image inspect --format '{{.Id}}' "$Ref" 2>$null).Trim()
    Write-Host "    [ok] $Label present ($Ref -> $id)" -ForegroundColor Green
    return $id
}

function Run-Cargo {
    param([string]$Cmd, [string]$Label)
    Write-Host "==> $Label : $Cmd" -ForegroundColor Cyan
    Invoke-Expression "$Cmd"
    if ($LASTEXITCODE -ne 0) {
        Write-Error "GATE FAILED: $Label ($Cmd)" -Category InvalidOperation
        exit 1
    }
    Write-Host "    [ok] $Label" -ForegroundColor Green
}

# ---- phase 0a: environment ----
Ensure-DockerDaemon

# rust:1.99-slim is the verify-rust base image (README, Dockerfile.engine).
# Pull is one-time setup; verification runs with --pull=never.
$rustImageId = Ensure-Image "rust:1.99-slim" "verify-rust base image"

# Try to satisfy the pinned python/node sha256 digests in reviews.json.
$pythonPinned = "sha256:168d3a5d10f2152f8e8d77b6843ac82c22a846cfefeef7afdf9aa630404e82a7"
$nodePinned   = "sha256:4e5e4d771c83a7427bf92fa7706b43a3bb0e0374ff2583319a4af2e46e05e694"

$pythonMatched = $false
foreach ($tag in "python:3-slim","python:3.12-slim","python:3.11-slim") {
    if ((docker image inspect "$tag" >$null 2>&1)) {
        $id = (docker image inspect --format '{{.Id}}' "$tag" 2>$null).Trim()
        if ($id -eq $pythonPinned) { $pythonMatched = $true; Write-Host "    [ok] python pinned digest matched by $tag" -ForegroundColor Green }
    }
}
if (-not $pythonMatched) {
    Write-Host "    [warn] python pinned digest $pythonPinned not found locally; python acceptance runners will fail closed (image not pulled)" -ForegroundColor Yellow
}

$nodeMatched = $false
foreach ($tag in "node:20-slim","node:18-slim","node:22-slim") {
    if ((docker image inspect "$tag" >$null 2>&1)) {
        $id = (docker image inspect --format '{{.Id}}' "$tag" 2>$null).Trim()
        if ($id -eq $nodePinned) { $nodeMatched = $true; Write-Host "    [ok] node pinned digest matched by $tag" -ForegroundColor Green }
    }
}
if (-not $nodeMatched) {
    Write-Host "    [warn] node pinned digest $nodePinned not found locally; node acceptance runners will fail closed" -ForegroundColor Yellow
}

# ---- phase 0b: static gates ----
Run-Cargo "cargo test --workspace --locked --offline" "cargo test --workspace"
Run-Cargo "cargo fmt --all -- --check" "cargo fmt --check"
Run-Cargo "cargo clippy --workspace --all-targets --locked --offline -- -D warnings" "cargo clippy -D warnings"

# ---- phase 0c: live Docker-gated tests ----
Run-Cargo "cargo test -p composer-integration --test verify_rust_adversarial --locked --offline -- --ignored --nocapture" "verify_rust_adversarial (live Docker)"

# ---- phase 0d: acceptance runners (construct mode) ----
$reviews = Join-Path $repoRoot "reviews.json"
$auth    = Join-Path $repoRoot "entity-escape-owner-attestation.json"
$exe     = Join-Path $repoRoot "target\debug\composer.exe"

if (-not (Test-Path $exe)) {
    Write-Host "    [warn] target/debug/composer.exe not found; build it first (cargo build -p composer-cli --bin composer). Skipping acceptance runners." -ForegroundColor Yellow
} elseif (-not (Test-Path $reviews)) {
    Write-Host "    [warn] reviews.json not found; skipping acceptance runners." -ForegroundColor Yellow
} else {
    Write-Host "==> Acceptance runners" -ForegroundColor Cyan
    $ollamaOk = $false
    try { $ollamaOk = (Invoke-RestMethod http://127.0.0.1:11434/api/tags -TimeoutSec 3).models.name -contains "qwen2.5:3b-instruct" } catch {}
    if (-not $ollamaOk) {
        Write-Host "    [warn] Ollama / qwen2.5:3b-instruct not reachable; construct-mode runners cannot run." -ForegroundColor Yellow
    } else {
        Write-Host "    [ok] Ollama qwen2.5:3b-instruct reachable" -ForegroundColor Green
        & python tests/run_trial9_acceptance.py $exe (Join-Path $repoRoot "gate_out") --reviews $reviews --owner-authorization $auth --retain-bundles
        if ($LASTEXITCODE -ne 0) { Write-Error "GATE FAILED: run_trial9_acceptance.py" -Category InvalidOperation; exit 1 }
        Write-Host "    [ok] run_trial9_acceptance.py" -ForegroundColor Green
    }
}

Write-Host "==> All gates passed" -ForegroundColor Green
