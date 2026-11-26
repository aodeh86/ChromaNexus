<#
Copies OpenRGB into src-tauri/resources/openrgb/ so Tauri bundles it as <resource_dir>/openrgb/OpenRGB.exe.
Binaries are not committed (see .gitignore).

Source: -Source <dir>, default C:\Program Files\OpenRGB (winget install OpenRGB.OpenRGB).
On another build machine install it with winget, or download the Windows 64-bit release from
https://openrgb.org (releases: https://gitlab.com/CalcProgrammer1/OpenRGB/-/releases), unzip it,
and pass -Source <unzipped folder>. Version used: 1.1.0.
#>
param([string]$Source = "C:\Program Files\OpenRGB")
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$dest = Join-Path $root 'src-tauri\resources\openrgb'
$lic  = Join-Path $root 'src-tauri\resources\licenses'

if (-not (Test-Path (Join-Path $Source 'OpenRGB.exe'))) {
  throw "OpenRGB.exe not found in '$Source'. Run: winget install OpenRGB.OpenRGB  (or pass -Source <folder>)."
}
New-Item -ItemType Directory -Force $dest | Out-Null
# Program files only: skip the user's config/profiles/logs and the uninstaller.
# Files already present and identical are left alone (a running OpenRGB may lock them).
$skip = 'service_config', 'logs', 'plugins'
Get-ChildItem $Source -Recurse -File -Force | ForEach-Object {
  $rel = $_.FullName.Substring($Source.TrimEnd('\').Length + 1)
  if (($rel.Split('\')[0] -in $skip) -or $_.Name -like 'unins*') { return }
  $to = Join-Path $dest $rel
  New-Item -ItemType Directory -Force (Split-Path $to) | Out-Null
  if ((Test-Path $to) -and ((Get-FileHash $to).Hash -eq (Get-FileHash $_.FullName).Hash)) { return }
  Copy-Item $_.FullName $to -Force
}
Copy-Item (Join-Path $lic 'OpenRGB-COPYING-GPL-2.0.txt') (Join-Path $dest 'COPYING-GPL-2.0.txt') -Force
Copy-Item (Join-Path $lic 'OpenRGB-SOURCE-OFFER.txt') (Join-Path $dest 'SOURCE-OFFER.txt') -Force
$n = (Get-ChildItem $dest -Recurse -File).Count
Write-Host "OpenRGB copied to $dest ($n files)"
