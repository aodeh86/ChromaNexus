<# Builds the signed per-user NSIS installer: fetch OpenRGB, npm ci, tauri build, verify signatures. #>
param([switch]$SkipInstall)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $env:PATH += ";$env:USERPROFILE\.cargo\bin" }

& "$PSScriptRoot\fetch-openrgb.ps1"
if (-not $SkipInstall) { npm ci; if ($LASTEXITCODE) { throw "npm ci failed" } }
npm run tauri build; if ($LASTEXITCODE) { throw "tauri build failed" }

$ver = (Get-Content src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'src-tauri\target' }
$setup = Get-ChildItem (Join-Path $target 'release\bundle\nsis') -Filter "*_${ver}_*-setup.exe" |
  Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $setup) { throw "Installer not found under $target\release\bundle\nsis" }
$exe = Join-Path $target 'release\chroma-nexus.exe'

# The exe in target\ can be overwritten by other cargo runs after bundling, so check the copy inside the installer.
$files = @($setup.FullName)
$7z = "$env:ProgramFiles\7-Zip\7z.exe"
if (Test-Path $7z) {
  $tmp = Join-Path $env:TEMP 'chroma-installer-check'
  Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
  & $7z x -y "-o$tmp" $setup.FullName chroma-nexus.exe openrgb\OpenRGB.exe | Out-Null
  $files += (Join-Path $tmp 'chroma-nexus.exe'), (Join-Path $tmp 'openrgb\OpenRGB.exe')
} else { $files += $exe }
foreach ($f in $files) {
  $s = Get-AuthenticodeSignature $f
  Write-Host ("{0}`n  status: {1}  signer: {2}" -f $f, $s.Status, $s.SignerCertificate.Subject)
}
Write-Host ("`nInstaller: {0}`nSize: {1:N1} MB" -f $setup.FullName, ($setup.Length / 1MB))
Write-Host "Self-signed: status UnknownError/NotTrusted is expected; SmartScreen shows 'unknown publisher'."
