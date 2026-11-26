<#
Publishes the current version as a GitHub release: tag vX.Y.Z with the installer and latest.json.
  publish-release.ps1 -NotesFile notes.md            build, then publish
  publish-release.ps1 -NotesFile notes.md -UseBuilt  publish what the last build produced
Notes go into the release page and into latest.json (shown in the in-app update prompt).
Requires the gh CLI, logged in.
#>
param(
  [Parameter(Mandatory)][string]$NotesFile,
  [switch]$UseBuilt,
  [switch]$SkipInstall
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
if (-not (Test-Path $NotesFile)) { throw "Notes file not found: $NotesFile" }
$NotesFile = (Resolve-Path $NotesFile).Path

if (-not $UseBuilt) {
  & "$PSScriptRoot\build-release.ps1" -SkipInstall:$SkipInstall -NotesFile $NotesFile
  if ($LASTEXITCODE) { throw "build failed" }
}

$ver = (Get-Content src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version
$tag = "v$ver"
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'src-tauri\target' }
$dir = Join-Path $target 'release\bundle\nsis'
$setup = Get-ChildItem $dir -Filter "*_${ver}_*-setup.exe" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
$latest = Join-Path $dir 'latest.json'
if (-not $setup -or -not (Test-Path $latest)) { throw "Build output for $ver not found in $dir. Run without -UseBuilt." }
if ((Get-Content $latest -Raw | ConvertFrom-Json).version -ne $ver) { throw "latest.json is not for $ver. Rebuild." }

# Stage under the dotted name GitHub would give the asset, so latest.json's URL matches exactly.
$stage = Join-Path $env:TEMP "chroma-release-$ver"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $stage | Out-Null
$installer = Join-Path $stage ($setup.Name -replace ' ', '.')
Copy-Item $setup.FullName $installer
Copy-Item $latest (Join-Path $stage 'latest.json')

gh release create $tag $installer (Join-Path $stage 'latest.json') --repo aodeh86/ChromaNexus --title "Chroma Nexus $ver" --notes-file $NotesFile
if ($LASTEXITCODE) { throw "gh release create failed" }
Write-Host "Published https://github.com/aodeh86/ChromaNexus/releases/tag/$tag"
