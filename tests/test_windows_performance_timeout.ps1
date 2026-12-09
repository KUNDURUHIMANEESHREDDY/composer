$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
$root = Split-Path $PSScriptRoot -Parent
$measure = Join-Path $root "scripts/measure-windows-release.ps1"
$dir = Join-Path ([IO.Path]::GetTempPath()) ("composer-perf-timeout-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $dir | Out-Null
try {
    $good = Join-Path $dir "success.json"
    & $measure -ExePath $env:ComSpec -ProbeArguments '/d /c echo owned-fixture' -Iterations 5 -Warmup 0 -ProbeTimeoutSeconds 10 -MaxMedianMs 10000 -MaxP95Ms 10000 -MaxPeakWorkingSetMiB 512 -OutputPath $good
    $result = Get-Content $good -Raw | ConvertFrom-Json
    if (-not $result.passed -or $result.samples.Count -ne 5 -or $result.probe_timeout_seconds -ne 10) {
        throw "Normal probe regression"
    }
    $marker = Join-Path $dir "pid.txt"
    $bad = Join-Path $dir "timeout.json"
    $child = "Set-Content -LiteralPath '" + $marker.Replace("'", "''") + "' -Value `$PID; Start-Sleep -Seconds 30"
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($child))
    $ps = Join-Path $env:SystemRoot "System32/WindowsPowerShell/v1.0/powershell.exe"
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $caught = $false
    try {
        & $measure -ExePath $ps -ProbeArguments "-NoProfile -NonInteractive -EncodedCommand $encoded" -Iterations 5 -Warmup 0 -ProbeTimeoutSeconds 5 -OutputPath $bad
    } catch {
        if ($_.Exception.Message -notmatch "Composer probe timed out after 5 seconds") { throw }
        $caught = $true
    }
    $watch.Stop()
    if (-not $caught -or $watch.Elapsed.TotalSeconds -gt 12 -or (Test-Path $bad)) {
        throw "Timeout did not fail closed within the expected bound"
    }
    if (-not (Test-Path $marker)) { throw "Stalled fixture did not start" }
    $childPid = [int](Get-Content $marker)
    if (Get-Process -Id $childPid -ErrorAction SilentlyContinue) {
        throw "Stalled probe process survived timeout"
    }
    Write-Output "PASS normal probe, timeout rejection, no false success evidence, and child cleanup"
    Write-Output ("Timeout observed in {0:F3} seconds" -f $watch.Elapsed.TotalSeconds)
} finally {
    Remove-Item -LiteralPath $dir -Recurse -Force
}
