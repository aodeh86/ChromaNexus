# Runs every check; stops at the first failure. Author: Adel Odeh (AO).
$ErrorActionPreference = 'Stop'
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root 'src-tauri\Cargo.toml'

function Step([string]$name, [scriptblock]$cmd) {
    Write-Host "`n=== $name ===" -ForegroundColor Cyan
    & $cmd
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAILED: $name" -ForegroundColor Red
        exit $LASTEXITCODE
    }
}

Push-Location $root
try {
    Step 'cargo fmt --check' { cargo fmt --manifest-path $manifest -- --check }
    Step 'cargo clippy' { cargo clippy --manifest-path $manifest --all-targets -- -D warnings }
    Step 'cargo test' { cargo test --manifest-path $manifest }
    Step 'npm run check' { npm run check }
    Step 'npm run test' { npm run test }
    Write-Host "`nAll checks passed." -ForegroundColor Green
}
finally {
    Pop-Location
}
