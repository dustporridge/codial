<#
.SYNOPSIS
    Build, verify, and package Codial portable release for Windows (x64).
.DESCRIPTION
    1. Verifies version consistency between `clients/desktop/Cargo.toml` and `server/app/Cargo.toml`.
    2. Compiles server (`codial.exe`) and desktop (`codial-desktop.exe`) in release mode with
       static MSVC CRT (`-C target-feature=+crt-static`) so fresh Windows machines do not need
       Visual C++ Redistributable (`VCRUNTIME140*.dll`).
    3. Assembles them into `clients/desktop/dist/Codial-v<version>-windows-x64/`.
    4. Runs out-of-tree verification (CLI version check, built-in PE DLL dependency audit,
       and isolated `/api/health` smoke test).
    5. Creates a portable `.zip` archive and `.sha256` checksum file.
.EXAMPLE
    .\clients\desktop\packaging\build-windows.ps1
    .\clients\desktop\packaging\build-windows.ps1 -SkipBuild
    .\clients\desktop\packaging\build-windows.ps1 -SkipVerify
#>
param(
    [switch]$SkipBuild,
    [switch]$SkipVerify,
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"

$PackagingDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$DesktopDir   = Split-Path -Parent $PackagingDir
$RepoRoot     = Split-Path -Parent (Split-Path -Parent $DesktopDir)
$ServerDir    = Join-Path $RepoRoot "server"
$DistDir      = Join-Path $DesktopDir "dist"

function Get-CargoVersion {
    param([string]$TomlPath)
    if (-not (Test-Path $TomlPath)) {
        throw "Cargo.toml not found: $TomlPath"
    }
    $content = Get-Content $TomlPath -Raw
    if ($content -match '(?m)^version\s*=\s*"([^"]+)"') {
        return $Matches[1]
    }
    throw "Could not parse version from $TomlPath"
}

function Get-FreeTcpPort {
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = $listener.LocalEndpoint.Port
    $listener.Stop()
    return $port
}

# Pure PowerShell PE32+ (x64) Import Table parser so DLL auditing works without dumpbin in PATH.
function Get-PeImportedDlls {
    param([string]$ExePath)
    $bytes = [System.IO.File]::ReadAllBytes($ExePath)
    $peOffset = [BitConverter]::ToInt32($bytes, 0x3C)
    if ($bytes[$peOffset] -ne 0x50 -or $bytes[$peOffset + 1] -ne 0x45) {
        throw "Invalid PE header in $ExePath"
    }
    $numSections = [BitConverter]::ToUInt16($bytes, $peOffset + 6)
    $optHeaderSize = [BitConverter]::ToUInt16($bytes, $peOffset + 20)
    $optOffset = $peOffset + 24
    $magic = [BitConverter]::ToUInt16($bytes, $optOffset)
    if ($magic -ne 0x20B) {
        throw "Expected PE32+ (x64) binary for $ExePath (magic=0x$($magic.ToString('X')))"
    }

    # Import Table data directory is at OptionalHeader + 120 for PE32+
    $importRva = [BitConverter]::ToUInt32($bytes, $optOffset + 120)
    if ($importRva -eq 0) {
        return @()
    }

    $secTableOffset = $optOffset + $optHeaderSize
    $sections = @()
    for ($i = 0; $i -lt $numSections; $i++) {
        $sOff = $secTableOffset + ($i * 40)
        $sections += [PSCustomObject]@{
            VirtualSize = [BitConverter]::ToUInt32($bytes, $sOff + 8)
            VirtualAddr = [BitConverter]::ToUInt32($bytes, $sOff + 12)
            RawSize     = [BitConverter]::ToUInt32($bytes, $sOff + 16)
            RawPtr      = [BitConverter]::ToUInt32($bytes, $sOff + 20)
        }
    }

    function Convert-RvaToOffset([uint32]$rva) {
        foreach ($s in $sections) {
            $size = [Math]::Max($s.VirtualSize, $s.RawSize)
            if ($rva -ge $s.VirtualAddr -and $rva -lt ($s.VirtualAddr + $size)) {
                return [int]($rva - $s.VirtualAddr + $s.RawPtr)
            }
        }
        return -1
    }

    $descOffset = Convert-RvaToOffset $importRva
    if ($descOffset -lt 0) {
        throw "Could not map import directory RVA in $ExePath"
    }

    $dlls = New-Object System.Collections.Generic.List[string]
    while ($true) {
        $nameRva = [BitConverter]::ToUInt32($bytes, $descOffset + 12)
        if ($nameRva -eq 0) { break }
        $nameOff = Convert-RvaToOffset $nameRva
        if ($nameOff -ge 0) {
            $end = $nameOff
            while ($end -lt $bytes.Length -and $bytes[$end] -ne 0) { $end++ }
            $dlls.Add([System.Text.Encoding]::ASCII.GetString($bytes, $nameOff, $end - $nameOff))
        }
        $descOffset += 20
    }
    return $dlls
}

# 1. Verify version consistency across desktop, server, and optional -Version argument
$DesktopVersion = Get-CargoVersion (Join-Path $DesktopDir "Cargo.toml")
$ServerVersion  = Get-CargoVersion (Join-Path $ServerDir  "app\Cargo.toml")

if ($DesktopVersion -ne $ServerVersion) {
    throw "Version mismatch: clients/desktop/Cargo.toml ($DesktopVersion) != server/app/Cargo.toml ($ServerVersion)"
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    $Version = $DesktopVersion
} else {
    $Normalized = $Version.TrimStart('v')
    if ($Normalized -ne $DesktopVersion) {
        throw "Version mismatch: -Version ($Normalized) != Cargo.toml ($DesktopVersion). Update both Cargo.toml files before releasing."
    }
    $Version = $Normalized
}

$Arch        = "x64"
$PackageName = "Codial-v$Version-windows-$Arch"
$StageDir    = Join-Path $DistDir $PackageName
$ZipPath     = Join-Path $DistDir "$PackageName-portable.zip"
$ShaPath     = "$ZipPath.sha256"

Write-Host "==> Packaging $PackageName (portable, static CRT)" -ForegroundColor Cyan
Write-Host "    Version verified: desktop=$DesktopVersion, server=$ServerVersion" -ForegroundColor DarkGray

# 2. Build release binaries with static MSVC CRT (-C target-feature=+crt-static)
if (-not $SkipBuild) {
    $OldRustFlags = $env:RUSTFLAGS
    $StaticCrtFlag = "-C target-feature=+crt-static"
    if ([string]::IsNullOrWhiteSpace($OldRustFlags)) {
        $env:RUSTFLAGS = $StaticCrtFlag
    } elseif ($OldRustFlags -notmatch '\+crt-static') {
        $env:RUSTFLAGS = "$OldRustFlags $StaticCrtFlag"
    }

    try {
        Write-Host "==> [1/5] Building server (codial.exe) with static CRT..." -ForegroundColor Yellow
        Push-Location $ServerDir
        try {
            cargo build --release --locked
            if ($LASTEXITCODE -ne 0) { throw "Server release build failed (exit $LASTEXITCODE)" }
        } finally {
            Pop-Location
        }

        Write-Host "==> [2/5] Building desktop (codial-desktop.exe) with static CRT..." -ForegroundColor Yellow
        Push-Location $DesktopDir
        try {
            cargo build --release --locked
            if ($LASTEXITCODE -ne 0) { throw "Desktop release build failed (exit $LASTEXITCODE)" }
        } finally {
            Pop-Location
        }
    } finally {
        if ($null -eq $OldRustFlags) {
            Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
        } else {
            $env:RUSTFLAGS = $OldRustFlags
        }
    }
} else {
    Write-Host "==> Skipping cargo build (-SkipBuild)" -ForegroundColor DarkGray
}

$ServerBin  = Join-Path $ServerDir  "target\release\codial.exe"
$DesktopBin = Join-Path $DesktopDir "target\release\codial-desktop.exe"

if (-not (Test-Path $ServerBin))  { throw "Missing server binary: $ServerBin" }
if (-not (Test-Path $DesktopBin)) { throw "Missing desktop binary: $DesktopBin" }

# 3. Assemble staging directory
Write-Host "==> [3/5] Assembling staging directory..." -ForegroundColor Yellow
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
if (Test-Path $ZipPath)  { Remove-Item -Force $ZipPath }
if (Test-Path $ShaPath)  { Remove-Item -Force $ShaPath }

$BinDir = Join-Path $StageDir "bin"
New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
Copy-Item (Join-Path $DesktopDir "assets\icons\LICENSE") (Join-Path $StageDir "LICENSE-Lucide")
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

Data & Storage
--------------
- App config & managed workspaces: %USERPROFILE%\.codial\
- Default new project folder:      %USERPROFILE%\CodialProjects\

Requirements
------------
- Windows 10/11 (64-bit) with Microsoft Edge WebView2 Runtime (pre-installed on Windows 11).
- Node.js (optional, only required when using UI Design Mode with Vite sandbox).
"@
$Utf8NoBom = [System.Text.UTF8Encoding]::new($false)
[System.IO.File]::WriteAllText((Join-Path $StageDir "README.txt"), $ReadmeContent, $Utf8NoBom)

# 4. Self-verification (version check, PE DLL audit, out-of-tree /api/health smoke test)
if (-not $SkipVerify) {
    Write-Host "==> [4/5] Verifying packaged binaries..." -ForegroundColor Yellow

    $StagedDesktop = Join-Path $StageDir "Codial.exe"
    $StagedServer  = Join-Path $BinDir   "codial.exe"

    # 4a. Verify server --version output matches expected version
    $cliVersionOut = (& $StagedServer --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or ($cliVersionOut -notmatch [regex]::Escape($Version))) {
        throw "Server --version check failed. Expected '$Version', got: '$cliVersionOut'"
    }
    Write-Host "    [ok] server --version: $cliVersionOut" -ForegroundColor DarkGray

    # 4b. PE import table DLL dependency audit (forbid dynamic VC++ Runtime & dev DLLs)
    foreach ($exe in @($StagedDesktop, $StagedServer)) {
        $dlls = Get-PeImportedDlls $exe
        $forbidden = $dlls | Where-Object {
            $_ -match '(?i)^(vcruntime|msvcp|concrt|vcomp|ucrtbased|vcruntime\d+d)|(?i)(msys|mingw|cygwin|conda|vcpkg|python|ruby|perl)'
        }
        if ($forbidden) {
            throw "Forbidden non-system DLL dependency in $(Split-Path -Leaf $exe): $($forbidden -join ', ')"
        }
        Write-Host "    [ok] DLL audit passed for $(Split-Path -Leaf $exe) ($($dlls.Count) system DLLs)" -ForegroundColor DarkGray
    }

    # 4c. Out-of-tree sidecar /api/health smoke test with isolated CODIAL_HOME
    $SmokeRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("codial-smoke-" + [guid]::NewGuid().ToString("N"))
    $SmokeHome = Join-Path $SmokeRoot "home"
    $SmokeBin  = Join-Path $SmokeRoot "codial.exe"
    $SmokePort = Get-FreeTcpPort
    $SmokeProc = $null
    $OldHome   = $env:CODIAL_HOME
    try {
        New-Item -ItemType Directory -Force -Path $SmokeHome | Out-Null
        Copy-Item $StagedServer $SmokeBin

        $env:CODIAL_HOME = $SmokeHome
        $SmokeProc = Start-Process -FilePath $SmokeBin `
            -ArgumentList @("serve", "--port", "$SmokePort", "--no-static") `
            -WorkingDirectory $SmokeRoot `
            -WindowStyle Hidden `
            -PassThru

        $healthUrl = "http://127.0.0.1:$SmokePort/api/health"
        $ready = $false
        for ($i = 0; $i -lt 30; $i++) {
            Start-Sleep -Milliseconds 500
            if ($SmokeProc.HasExited) {
                throw "Smoke test server exited prematurely with code $($SmokeProc.ExitCode)"
            }
            try {
                $resp = Invoke-WebRequest -Uri $healthUrl -UseBasicParsing -TimeoutSec 2
                if ($resp.StatusCode -eq 200) {
                    $ready = $true
                    break
                }
            } catch {
                # Retry until ready
            }
        }
        if (-not $ready) {
            throw "Smoke test timed out waiting for $healthUrl"
        }
        Write-Host "    [ok] Out-of-tree /api/health smoke test passed (port $SmokePort)" -ForegroundColor DarkGray
    } finally {
        if ($SmokeProc -and -not $SmokeProc.HasExited) {
            Stop-Process -Id $SmokeProc.Id -Force -ErrorAction SilentlyContinue
            Start-Sleep -Milliseconds 200
        }
        if ($null -eq $OldHome) {
            Remove-Item Env:CODIAL_HOME -ErrorAction SilentlyContinue
        } else {
            $env:CODIAL_HOME = $OldHome
        }
        if (Test-Path $SmokeRoot) {
            Remove-Item -Recurse -Force $SmokeRoot -ErrorAction SilentlyContinue
        }
    }
} else {
    Write-Host "==> [4/5] Skipping verification (-SkipVerify)" -ForegroundColor DarkGray
}

# 5. Compress & hash
Write-Host "==> [5/5] Creating zip archive and SHA256 checksum..." -ForegroundColor Yellow
Compress-Archive -Path $StageDir -DestinationPath $ZipPath -CompressionLevel Optimal

$hash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
$zipFileName = Split-Path -Leaf $ZipPath
[System.IO.File]::WriteAllText($ShaPath, "$hash  $zipFileName`n", [System.Text.Encoding]::ASCII)

$sizeMb = [Math]::Round((Get-Item $ZipPath).Length / 1MB, 2)
Write-Host ""
Write-Host "Done!" -ForegroundColor Green
Write-Host "  Portable ZIP : $ZipPath ($sizeMb MB)"
Write-Host "  SHA256       : $ShaPath"
Write-Host "  Folder       : $StageDir"
