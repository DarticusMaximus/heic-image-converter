#!/usr/bin/env pwsh

param(
    [Parameter(Mandatory = $true)][string]$Inventory,
    [Parameter(Mandatory = $true)][string]$OnePagerSha256
)

$ErrorActionPreference = 'Stop'

# Paths come from this file, so the gate works from any working directory.
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
Set-Location -LiteralPath $repoRoot

$releaseDir = Join-Path $repoRoot 'src-tauri/target/release'
$windowsDir = Join-Path $repoRoot 'src-tauri/target/windows'
$exeName = 'heic-image-converter.exe'
$allowedDll = 'WebView2Loader.dll'
$expectedTargetTriple = 'x86_64-pc-windows-msvc'
$documentPaths = @(
    'LICENSE',
    'THIRD-PARTY-NOTICES.md',
    'THIRD-PARTY-DEPENDENCIES.md',
    'IT-ONE-PAGER.md',
    'licenses/README.md',
    'licenses/SHA256SUMS',
    'licenses/Apache-2.0.txt',
    'licenses/GPL-2.0.txt',
    'licenses/LGPL-3.0.txt'
)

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

    $includeLoader = @($dlls | Where-Object { $_.Name -eq $allowedDll }).Count -gt 0
    if ($includeLoader) {
        Write-Host "release output: $allowedDll emitted; it is staged with the exe so the package keeps working if a build needs it"
    }
    else {
        Write-Host "release output: no $allowedDll emitted (expected; MSVC links it statically); none is staged"
    }

    return [pscustomobject]@{
        ExePath = $exePath
        IncludeLoader = $includeLoader
    }
}

function Assert-OnePagerHashArgument {
    param([Parameter(Mandatory = $true)][string]$Value)
    if ($Value -notmatch '^[0-9a-fA-F]{64}$') {
        throw "-OnePagerSha256 must be 64 hexadecimal characters; got '$Value'"
    }
}

# The committed inventory describes the Linux build, so a Windows package must
# be handed a freshly generated one; the header is where the target triple is
# stated, and a Linux inventory here would ship the wrong dependency list.
function Assert-Inventory {
    param([Parameter(Mandatory = $true)][string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "missing -Inventory file: $Path; generate it with scripts/appimage/dependencies.sh --write-target $expectedTargetTriple <output-path>"
    }
    $head = (Get-Content -LiteralPath $Path -TotalCount 20) -join "`n"
    if ($head.IndexOf($expectedTargetTriple, [System.StringComparison]::Ordinal) -lt 0) {
        throw "$Path does not name $expectedTargetTriple in its header; regenerate it with scripts/appimage/dependencies.sh --write-target $expectedTargetTriple <output-path>"
    }
    Write-Host "==> Windows inventory names $expectedTargetTriple ($Path)"
}

# One list owns the package's contents, so the stage check here and the zip
# check that follows cannot disagree about what ships.
function Get-ExpectedRelativePaths {
    param([Parameter(Mandatory = $true)][bool]$IncludeLoader)
    $paths = @($exeName) + $documentPaths
    if ($IncludeLoader) {
        $paths += $allowedDll
    }
    return $paths
}

function Get-StageDirectory {
    param([Parameter(Mandatory = $true)][string]$Version)
    return Join-Path $windowsDir ('heic-image-converter-{0}-windows-x64' -f $Version)
}

function Get-DocumentSource {
    param(
        [Parameter(Mandatory = $true)][string]$RelativePath,
        [Parameter(Mandatory = $true)][string]$InventoryPath
    )
    if ($RelativePath -eq 'THIRD-PARTY-DEPENDENCIES.md') {
        return $InventoryPath
    }
    return Join-Path $repoRoot $RelativePath
}

# Documents are copied, never rewritten: a later edit to the page or the licence
# files reaches the package through this copy and nowhere else.
function Copy-StageFile {
    param(
        [Parameter(Mandatory = $true)][string]$Source,
        [Parameter(Mandatory = $true)][string]$Destination
    )
    if (-not (Test-Path -LiteralPath $Source -PathType Leaf)) {
        throw "missing $Source; it is one of the package files"
    }
    $parent = Split-Path -Parent $Destination
    if (-not (Test-Path -LiteralPath $parent -PathType Container)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    Copy-Item -LiteralPath $Source -Destination $Destination -Force
}

function Invoke-Stage {
    param(
        [Parameter(Mandatory = $true)][string]$Version,
        [Parameter(Mandatory = $true)][string]$ExePath,
        [Parameter(Mandatory = $true)][string]$InventoryPath,
        [Parameter(Mandatory = $true)][bool]$IncludeLoader
    )
    $stageDir = Get-StageDirectory -Version $Version
    # The stage is rebuilt from nothing every run: a file left by an earlier run
    # would otherwise be counted as package content, and a removed document
    # would be silently supplied by a stale copy.
    if (Test-Path -LiteralPath $stageDir) {
        Remove-Item -LiteralPath $stageDir -Recurse -Force
    }
    New-Item -ItemType Directory -Path $stageDir -Force | Out-Null

    Copy-StageFile -Source $ExePath -Destination (Join-Path $stageDir $exeName)
    foreach ($document in $documentPaths) {
        $destination = Join-Path $stageDir ($document.Replace('/', [System.IO.Path]::DirectorySeparatorChar))
        $source = Get-DocumentSource -RelativePath $document -InventoryPath $InventoryPath
        Copy-StageFile -Source $source -Destination $destination
    }
    if ($IncludeLoader) {
        Copy-StageFile -Source (Join-Path $releaseDir $allowedDll) -Destination (Join-Path $stageDir $allowedDll)
    }
    return $stageDir
}

function Get-StageRelativePaths {
    param([Parameter(Mandatory = $true)][string]$StageDirectory)
    $root = (Get-Item -LiteralPath $StageDirectory).FullName.TrimEnd([System.IO.Path]::DirectorySeparatorChar)
    $prefix = $root + [System.IO.Path]::DirectorySeparatorChar
    $paths = @(Get-ChildItem -LiteralPath $root -Recurse -File | ForEach-Object {
        $_.FullName.Substring($prefix.Length).Replace('\', '/')
    })
    return $paths
}

# Both directions are checked on purpose: a missing file means the package is
# incomplete, and an extra file means something other than the nine documents
# and the exe reached the artifact.
function Assert-StageContents {
    param(
        [Parameter(Mandatory = $true)][string]$StageDirectory,
        [Parameter(Mandatory = $true)][string[]]$ExpectedPaths
    )
    $actual = @(Get-StageRelativePaths -StageDirectory $StageDirectory)
    $missing = @($ExpectedPaths | Where-Object { $actual -cnotcontains $_ })
    $unexpected = @($actual | Where-Object { $ExpectedPaths -cnotcontains $_ })
    if ($missing.Count -eq 0 -and $unexpected.Count -eq 0) {
        Write-Host "==> Staged set matches the expected $($ExpectedPaths.Count) files"
        return
    }
    $report = New-Object System.Collections.Generic.List[string]
    if ($missing.Count -gt 0) {
        $report.Add('missing: ' + (($missing | Sort-Object) -join ', '))
    }
    if ($unexpected.Count -gt 0) {
        $report.Add('unexpected: ' + (($unexpected | Sort-Object) -join ', '))
    }
    throw ("staged package contents in {0} do not match the expected {1} files:`n{2}" -f $StageDirectory, $ExpectedPaths.Count, ($report -join "`n"))
}

function Assert-StagedOnePager {
    param(
        [Parameter(Mandatory = $true)][string]$StageDirectory,
        [Parameter(Mandatory = $true)][string]$ExpectedSha256
    )
    $path = Join-Path $StageDirectory 'IT-ONE-PAGER.md'
    $staged = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    $expected = $ExpectedSha256.ToLowerInvariant()
    if (-not [string]::Equals($staged, $expected, [System.StringComparison]::Ordinal)) {
        throw "IT-ONE-PAGER.md SHA-256 mismatch: staged copy is $staged, -OnePagerSha256 is $expected; the packaged page is not the page the caller hashed"
    }
    Write-Host "==> Staged IT-ONE-PAGER.md matches -OnePagerSha256 ($staged)"
}

function Write-StageFacts {
    param(
        [Parameter(Mandatory = $true)][string]$StageDirectory,
        [Parameter(Mandatory = $true)][bool]$IncludeLoader
    )
    $paths = @(Get-StageRelativePaths -StageDirectory $StageDirectory)
    Write-Host "staged $($paths.Count) files in $StageDirectory"
    foreach ($path in $paths) {
        Write-Host "staged: $path"
    }
    if ($IncludeLoader) {
        Write-Host "staged: $allowedDll (the build emitted it; the zip must stay runnable when a build needs it)"
    }
    else {
        Write-Host "staged: no $allowedDll (the build did not emit it)"
    }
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

function Invoke-PackageGate {
    try {
        Assert-OnePagerHashArgument -Value $OnePagerSha256
        Assert-Inventory -Path $Inventory
        Assert-CleanTree
        $head = Get-Head
        $version = Assert-VersionsMatch
        Invoke-ReleaseBuild
        $release = Assert-ReleaseOutput
        $includeLoader = [bool]$release.IncludeLoader
        $stageDir = Invoke-Stage -Version $version -ExePath $release.ExePath -InventoryPath $Inventory -IncludeLoader $includeLoader
        $expected = @(Get-ExpectedRelativePaths -IncludeLoader $includeLoader)
        Assert-StageContents -StageDirectory $stageDir -ExpectedPaths $expected
        Assert-StagedOnePager -StageDirectory $stageDir -ExpectedSha256 $OnePagerSha256
        Write-StageFacts -StageDirectory $stageDir -IncludeLoader $includeLoader
        Write-HandoffFacts -ExePath $release.ExePath -Head $head
        Write-Host "package-windows: staged $($expected.Count) files for version $version (HEAD $head); the zip archive and its .sha256 are not written yet"
    }
    catch {
        [Console]::Error.WriteLine('package gate: FAIL: ' + $_.Exception.Message)
        exit 1
    }
}

# Dot-sourcing defines these functions without running the gate, which is how
# the staged-set check is exercised against a deliberately damaged stage.
if ($MyInvocation.InvocationName -ne '.') {
    Invoke-PackageGate
}
