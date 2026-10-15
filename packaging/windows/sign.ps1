<#
.SYNOPSIS
  Sign djcraft.exe when a certificate is configured; otherwise warn and leave it unsigned.

  DJCRAFT_SIGN_PFX (path) + DJCRAFT_SIGN_PASSWORD  -> signtool with a PFX file.
  Nothing set                                      -> unsigned (fine for local builds).
#>
param([Parameter(Mandatory)] [string] $Path)
$ErrorActionPreference = "Stop"
if (-not $env:DJCRAFT_SIGN_PFX) {
    Write-Warning "No signing certificate configured; $Path stays unsigned."
    return
}
$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending | Select-Object -First 1
if (-not $signtool) { throw "signtool.exe not found (install the Windows SDK)" }
& $signtool.FullName sign /fd SHA256 /td SHA256 /tr http://timestamp.digicert.com /f $env:DJCRAFT_SIGN_PFX /p $env:DJCRAFT_SIGN_PASSWORD $Path
if ($LASTEXITCODE -ne 0) { throw "signing failed" }
