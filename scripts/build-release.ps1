<#
Builds the signed per-user NSIS installer: fetch OpenRGB, npm ci, tauri build, verify signatures.
Also signs the update package with .signing\updater.key and writes latest.json next to the installer
(the updater feed the app reads). -NotesFile: text file with the release notes shown in the update prompt.
#>
param([switch]$SkipInstall, [string]$NotesFile)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $env:PATH += ";$env:USERPROFILE\.cargo\bin" }

& "$PSScriptRoot\fetch-openrgb.ps1"
if (-not $SkipInstall) { npm ci; if ($LASTEXITCODE) { throw "npm ci failed" } }
# Update signing key (no password). Tauri signs the installer with it and writes <installer>.sig.
$keyFile = Join-Path $root '.signing\updater.key'
if (-not (Test-Path $keyFile)) { throw "Missing $keyFile. Restore it from backup; a new key breaks updates for installed copies." }
$env:TAURI_SIGNING_PRIVATE_KEY = (Get-Content $keyFile -Raw).Trim()
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ''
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

# Updater feed. GitHub replaces spaces in asset names with dots, so the URL uses the dotted name.
$sig = "$($setup.FullName).sig"
if (-not (Test-Path $sig)) { throw "Update signature not found: $sig (is bundle.createUpdaterArtifacts on?)" }
$asset = $setup.Name -replace ' ', '.'
$notes = if ($NotesFile) { (Get-Content $NotesFile -Raw).Trim() } else { '' }
$feed = [ordered]@{
  version  = $ver
  notes    = $notes
  pub_date = (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd'T'HH:mm:ss'Z'")
  platforms = [ordered]@{
    'windows-x86_64' = [ordered]@{
      signature = (Get-Content $sig -Raw).Trim()
      url       = "https://github.com/aodeh86/ChromaNexus/releases/download/v$ver/$asset"
    }
  }
}
$latest = Join-Path $setup.DirectoryName 'latest.json'
[IO.File]::WriteAllText($latest, ($feed | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding($false)))
Write-Host "Update signature: $sig`nUpdate feed: $latest`nRelease asset name: $asset"
