<#
Signing hook called by Tauri (bundle.windows.signCommand) for the exe and the installer: sign.ps1 <file>.
Thumbprint: env CHROMA_CERT_THUMBPRINT, else scripts\.signing.local (untracked). Neither: skip with a warning.
#>
param([Parameter(Mandatory)][string]$File)
$ErrorActionPreference = 'Stop'
# Third-party binaries (bundled OpenRGB and its DLLs) keep their original publisher; only our own files are signed.
if ($File -match '[\\/]openrgb[\\/]') { Write-Host "Skipping third-party file: $File"; exit 0 }
$thumb = $env:CHROMA_CERT_THUMBPRINT
$local = Join-Path $PSScriptRoot '.signing.local'
if (-not $thumb -and (Test-Path $local)) { $thumb = (Get-Content $local -Raw).Trim() }
if (-not $thumb) { Write-Warning "No signing thumbprint (set CHROMA_CERT_THUMBPRINT or run scripts\make-cert.ps1); leaving $File unsigned."; exit 0 }

$st = Get-Command signtool.exe -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source
if (-not $st) {
  $kits = "${env:ProgramFiles(x86)}\Windows Kits\10\bin"
  $st = Get-ChildItem $kits -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match '\\x64\\' } | Sort-Object FullName -Descending |
    Select-Object -First 1 -ExpandProperty FullName
}
if (-not $st) { throw "signtool.exe not found. Install the Windows SDK: winget install Microsoft.WindowsSDK.10.0.26100" }

$ts = if ($env:CHROMA_TIMESTAMP_URL) { $env:CHROMA_TIMESTAMP_URL } else { 'http://timestamp.digicert.com' }
& $st sign /sha1 $thumb /fd sha256 /tr $ts /td sha256 /d "Chroma Nexus" $File
if ($LASTEXITCODE -ne 0) {
  Write-Warning "Timestamped signing failed; retrying without timestamp."
  & $st sign /sha1 $thumb /fd sha256 /d "Chroma Nexus" $File
  if ($LASTEXITCODE -ne 0) { throw "signtool failed for $File" }
}
