<#
.SYNOPSIS
    Build and package Codial portable release for Windows (x64).
.DESCRIPTION
    Compiles server (`codial.exe`) and desktop (`codial-desktop.exe`) in release mode,
    assembles them into `clients/desktop/dist/Codial-v<version>-windows-x64/`,
    creates a portable `.zip` archive, and writes a `.sha256` checksum file.
.EXAMPLE
    .\packaging\build-windows.ps1
    .\packaging\build-windows.ps1 -SkipBuild
#>
param(
    [switch]$SkipBuild,
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"

$PackagingDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$DesktopDir   = Split-Path -Parent $PackagingDir
$RepoRoot     = Split-Path -Parent (Split-Path -Parent $DesktopDir)
$ServerDir    = Join-Path $RepoRoot "server"
$DistDir      = Join-Path $DesktopDir "dist"

# 1. Read version from clients/desktop/Cargo.toml if not provided
if ([string]::IsNullOrWhiteSpace($Version)) {
    $cargoToml = Get-Content (Join-Path $DesktopDir "Cargo.toml") -Raw
    if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1]
    } else {
        throw "Could not parse version from clients/desktop/Cargo.toml"
    }
}

$Arch = "x64"
$PackageName = "Codial-v$Version-windows-$Arch"
$StageDir    = Join-Path $DistDir $PackageName
$ZipPath     = Join-Path $DistDir "$PackageName-portable.zip"
$ShaPath     = "$ZipPath.sha256"

Write-Host "==> Packaging $PackageName (portable)" -ForegroundColor Cyan

# 2. Build release binaries
if (-not $SkipBuild) {
    Write-Host "==> [1/4] Building server (codial.exe)..." -ForegroundColor Yellow
    Push-Location $ServerDir
    try {
        cargo build --release --locked
        if ($LASTEXITCODE -ne 0) { throw "Server release build failed (exit $LASTEXITCODE)" }
    } finally {
        Pop-Location
    }

    Write-Host "==> [2/4] Building desktop (codial-desktop.exe)..." -ForegroundColor Yellow
    Push-Location $DesktopDir
    try {
        cargo build --release --locked
        if ($LASTEXITCODE -ne 0) { throw "Desktop release build failed (exit $LASTEXITCODE)" }
    } finally {
        Pop-Location
    }
} else {
    Write-Host "==> Skipping cargo build (-SkipBuild)" -ForegroundColor DarkGray
}

$ServerBin  = Join-Path $ServerDir  "target\release\codial.exe"
$DesktopBin = Join-Path $DesktopDir "target\release\codial-desktop.exe"

if (-not (Test-Path $ServerBin))  { throw "Missing server binary: $ServerBin" }
if (-not (Test-Path $DesktopBin)) { throw "Missing desktop binary: $DesktopBin" }

# 3. Assemble staging directory
Write-Host "==> [3/4] Assembling staging directory..." -ForegroundColor Yellow
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
if (Test-Path $ZipPath)  { Remove-Item -Force $ZipPath }
if (Test-Path $ShaPath)  { Remove-Item -Force $ShaPath }

$BinDir = Join-Path $StageDir "bin"
New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
Copy-Item (Join-Path $DesktopDir "assets/icons/LICENSE") (Join-Path $StageDir "LICENSE-Lucide")
Copy-Item $DesktopBin (Join-Path $StageDir "Codial.exe")
Copy-Item $ServerBin  (Join-Path $BinDir   "codial.exe")

$LicensePath = Join-Path $RepoRoot "LICENSE"
if (Test-Path $LicensePath) {
    Copy-Item $LicensePath (Join-Path $StageDir "LICENSE")
}

$ReadmeContent = @"
Codial v$Version (Windows $Arch Portable)
=========================================

Quick Start
-----------
1. Extract this folder anywhere on your computer.
2. Double-click Codial.exe to launch Codial.
   (If Windows SmartScreen warns about an unrecognized app, click "More info" -> "Run anyway".)
3. Keep the bin/ folder alongside Codial.exe (Codial automatically starts and stops the local backend).

Requirements
------------
- Windows 10/11 (64-bit) with Microsoft Edge WebView2 Runtime (pre-installed on Windows 11).
- Node.js (optional, only required when using UI Design Mode with Vite sandbox).
"@
Set-Content -Path (Join-Path $StageDir "README.txt") -Value $ReadmeContent -Encoding UTF8

# 4. Compress & hash
Write-Host "==> [4/4] Creating zip archive and SHA256 checksum..." -ForegroundColor Yellow
Compress-Archive -Path $StageDir -DestinationPath $ZipPath -CompressionLevel Optimal

$hash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
$zipFileName = Split-Path -Leaf $ZipPath
Set-Content -Path $ShaPath -Value "$hash  $zipFileName" -Encoding ASCII

$sizeMb = [Math]::Round((Get-Item $ZipPath).Length / 1MB, 2)
Write-Host ""
Write-Host "Done!" -ForegroundColor Green
Write-Host "  Portable ZIP : $ZipPath ($sizeMb MB)"
Write-Host "  SHA256       : $ShaPath"
Write-Host "  Folder       : $StageDir"
