<#
.SYNOPSIS
  Build the portable DjCraft zip for Windows (no installer needed).

.DESCRIPTION
  Release build with the C runtime linked statically (+crt-static), so djcraft.exe runs on a
  clean Windows 10/11 without the Visual C++ Redistributable. The zip holds:
    DjCraft\djcraft.exe, djcraft-cli.exe, portable.txt (switches on portable mode), README.txt, licences.
  Output: dist\djcraft-<version>-windows-<arch>-portable.zip and its .sha256.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File packaging\windows\package.ps1
  powershell -File packaging\windows\package.ps1 -Arch x86
#>
param(
    [ValidateSet("x64", "x86", "arm64")] [string] $Arch = "x64",
    [switch] $SkipBuild
)
$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot\..\.."
Set-Location $root

$triple = @{ x64 = "x86_64-pc-windows-msvc"; x86 = "i686-pc-windows-msvc"; arm64 = "aarch64-pc-windows-msvc" }[$Arch]
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value

if (-not $SkipBuild) {
    $envName = "CARGO_TARGET_" + ($triple.ToUpper() -replace '-', '_') + "_RUSTFLAGS"
    Set-Item "env:$envName" "-C target-feature=+crt-static"
    $env:DJCRAFT_REQUIRE_WINRES = "1"
    rustup target add $triple | Out-Null
    cargo build --release --locked -p djcraft -p djcraft-cli --target $triple
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
}

$exe = "target\$triple\release\djcraft.exe"
$cli = "target\$triple\release\djcraft-cli.exe"
foreach ($f in $exe, $cli) { if (-not (Test-Path $f)) { throw "$f not found" } }

$stage = "dist\stage-$Arch\DjCraft"
Remove-Item -Recurse -Force "dist\stage-$Arch" -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe, $cli $stage
Copy-Item packaging\windows\portable.txt $stage
Copy-Item LICENSE-MIT, LICENSE-APACHE, NOTICE $stage
Copy-Item ATTRIBUTION.md "$stage\ATTRIBUTION.txt"
Copy-Item README.md "$stage\README.txt"

if (Test-Path packaging\windows\sign.ps1) {
    foreach ($f in "djcraft.exe", "djcraft-cli.exe") { & packaging\windows\sign.ps1 -Path "$stage\$f" }
}

$zip = "dist\djcraft-$version-windows-$Arch-portable.zip"
Remove-Item $zip -ErrorAction SilentlyContinue
Compress-Archive -Path $stage -DestinationPath $zip -CompressionLevel Optimal
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
"$hash  $(Split-Path $zip -Leaf)" | Set-Content "$zip.sha256" -Encoding ascii
Remove-Item -Recurse -Force "dist\stage-$Arch"

$size = [math]::Round((Get-Item $zip).Length / 1MB, 1)
Write-Host "Built $zip ($size MB)"
Write-Host "SHA-256 $hash"
