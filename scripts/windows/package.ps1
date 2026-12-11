#!/usr/bin/env pwsh

$ErrorActionPreference = 'Stop'

# Paths come from this file, so the gate works from any working directory.
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
Set-Location -LiteralPath $repoRoot

$releaseDir = Join-Path $repoRoot 'src-tauri/target/release'
$exeName = 'heic-image-converter.exe'
$allowedDll = 'WebView2Loader.dll'

function Assert-NativeExit {
    param(
        [Parameter(Mandatory = $true)][int]$Code,
        [Parameter(Mandatory = $true)][string]$What
    )
    if ($Code -ne 0) {
        throw "$What exited $Code; the package gate cannot continue"
    }
}

# The artifact is built from HEAD only, so a staged or untracked file would be
# packed by accident or silently left out; refuse rather than certify it.
function Assert-CleanTree {
    $status = @(& git status --porcelain)
    Assert-NativeExit -Code $LASTEXITCODE -What 'git status --porcelain'
    if ($status.Count -ne 0) {
        $preview = ($status | Select-Object -First 10) -join "`n"
        throw "the working tree is dirty; commit or stash these entries first:`n$preview"
    }
    Write-Host '==> Working tree is clean'
}

function Get-Head {
    $head = (& git rev-parse HEAD | Out-String).Trim()
    Assert-NativeExit -Code $LASTEXITCODE -What 'git rev-parse HEAD'
    if ([string]::IsNullOrWhiteSpace($head)) {
        throw 'git rev-parse HEAD printed nothing; the certified HEAD is unknown'
    }
    return $head
}

function Get-CargoVersion {
    $path = Join-Path $repoRoot 'src-tauri/Cargo.toml'
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "missing $path; the version cross-check needs it"
    }
    $text = Get-Content -LiteralPath $path -Raw
    $match = [regex]::Match($text, '(?m)^version\s*=\s*"([^"]+)"')
    if (-not $match.Success) {
        throw ('{0} has no version line at column 0; expected version = "..."' -f $path)
    }
    return $match.Groups[1].Value
}

function Get-TauriVersion {
    $path = Join-Path $repoRoot 'src-tauri/tauri.conf.json'
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "missing $path; the version cross-check needs it"
    }
    $config = Get-Content -LiteralPath $path -Raw | ConvertFrom-Json
    if (-not $config.version) {
        throw "$path has no version field; expected the JSON top-level version"
    }
    return [string]$config.version
}

# Cargo stamps the exe and Tauri stamps the window and bundle metadata; if the
# two drift, the shipped exe and its paperwork would name different versions.
function Assert-VersionsMatch {
    $cargoVersion = Get-CargoVersion
    $tauriVersion = Get-TauriVersion
    if ($cargoVersion -ne $tauriVersion) {
        throw "version mismatch: src-tauri/Cargo.toml says $cargoVersion, src-tauri/tauri.conf.json says $tauriVersion"
    }
    Write-Host "==> Version $cargoVersion (Cargo.toml and tauri.conf.json agree)"
    return $cargoVersion
}

function Invoke-ReleaseBuild {
    Write-Host '==> Tauri release build (no bundle)'
    & npm run tauri -- build --no-bundle -- --locked
    Assert-NativeExit -Code $LASTEXITCODE -What 'npm run tauri -- build --no-bundle -- --locked'
}

# MSVC links the WebView2 loader statically (webview2-com-sys pulls
# WebView2LoaderStatic), so a DLL beside the exe is a second runtime to ship.
# WebView2Loader.dll is tolerated only because a bundle change could emit it.
function Assert-ReleaseOutput {
    $exePath = Join-Path $releaseDir $exeName
    if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) {
        throw "missing $exePath; the release build did not produce the expected executable"
    }

    $dlls = @(Get-ChildItem -LiteralPath $releaseDir -Filter '*.dll' -File)
    $unexpected = @($dlls | Where-Object { $_.Name -ne $allowedDll })
    if ($unexpected.Count -gt 0) {
        $names = ($unexpected | ForEach-Object { $_.Name }) -join ', '
        throw "release directory contains unexpected DLLs: $names; only $allowedDll is allowed"
    }

    if (@($dlls | Where-Object { $_.Name -eq $allowedDll }).Count -gt 0) {
        Write-Host "release output: $allowedDll emitted (accepted)"
    }
    else {
        Write-Host "release output: no $allowedDll emitted (expected; MSVC links it statically)"
    }

    return $exePath
}

function Write-HandoffFacts {
    param(
        [Parameter(Mandatory = $true)][string]$ExePath,
        [Parameter(Mandatory = $true)][string]$Head
    )

    $exeItem = Get-Item -LiteralPath $ExePath
    Write-Host "exe: $ExePath"
    Write-Host ("exe size: {0} bytes" -f $exeItem.Length)
    Write-Host "certified HEAD: $Head"

    $rustcVersion = (& rustc --version | Out-String).Trim()
    Assert-NativeExit -Code $LASTEXITCODE -What 'rustc --version'
    Write-Host "rustc: $rustcVersion"

    $nodeVersion = (& node --version | Out-String).Trim()
    Assert-NativeExit -Code $LASTEXITCODE -What 'node --version'
    Write-Host "node: $nodeVersion"

    $llvmReadobj = Get-Command -Name 'llvm-readobj' -ErrorAction SilentlyContinue
    if ($null -eq $llvmReadobj) {
        Write-Host 'import table: llvm-readobj is not on PATH; not recorded'
        return
    }

    $imports = @(& llvm-readobj --coff-imports $ExePath)
    $importsExit = $LASTEXITCODE
    if ($importsExit -ne 0) {
        Write-Warning "llvm-readobj --coff-imports exited $importsExit; the import table is not recorded"
        return
    }
    Write-Host 'import table (llvm-readobj --coff-imports):'
    foreach ($line in $imports) {
        Write-Host $line
    }
}

try {
    Assert-CleanTree
    $head = Get-Head
    $version = Assert-VersionsMatch
    Invoke-ReleaseBuild
    $exePath = Assert-ReleaseOutput
    Write-HandoffFacts -ExePath $exePath -Head $head
    Write-Host "package-windows: release build ready for version $version (HEAD $head)"
}
catch {
    [Console]::Error.WriteLine('package gate: FAIL: ' + $_.Exception.Message)
    exit 1
}
