<#
Creates a self-signed code-signing certificate (CN=Adel Odeh (AO)) in Cert:\CurrentUser\My.
NOT added to any trusted root store. Exports the public .cer to .signing\ (gitignored) and saves
the thumbprint to scripts\.signing.local (gitignored) for sign.ps1. Re-running reuses a valid cert.
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$subject = 'CN=Adel Odeh (AO)'
$cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
  Where-Object { $_.Subject -eq $subject -and $_.NotAfter -gt (Get-Date).AddDays(30) } |
  Sort-Object NotAfter -Descending | Select-Object -First 1
if (-not $cert) {
  $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $subject `
    -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 -KeyExportPolicy NonExportable `
    -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddYears(3)
  Write-Host "Created certificate."
} else { Write-Host "Reusing existing certificate." }
$dir = Join-Path $root '.signing'
New-Item -ItemType Directory -Force $dir | Out-Null
Export-Certificate -Cert $cert -FilePath (Join-Path $dir 'chroma-nexus-signing.cer') | Out-Null
Set-Content (Join-Path $PSScriptRoot '.signing.local') $cert.Thumbprint -NoNewline
Write-Host "Thumbprint: $($cert.Thumbprint)"
Write-Host "Expires:    $($cert.NotAfter)"
Write-Host "Public cert: $dir\chroma-nexus-signing.cer"
