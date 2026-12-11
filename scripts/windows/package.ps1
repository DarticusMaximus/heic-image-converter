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
function Assert-PathSet {
    param(
        [Parameter(Mandatory = $true)][string]$Directory,
        [Parameter(Mandatory = $true)][string[]]$ExpectedPaths,
        [Parameter(Mandatory = $true)][string]$Where
    )
    $actual = @(Get-StageRelativePaths -StageDirectory $Directory)
    $missing = @($ExpectedPaths | Where-Object { $actual -cnotcontains $_ })
    $unexpected = @($actual | Where-Object { $ExpectedPaths -cnotcontains $_ })
    if ($missing.Count -eq 0 -and $unexpected.Count -eq 0) {
        Write-Host "==> $Where matches the expected $($ExpectedPaths.Count) files"
        return
    }
    $report = New-Object System.Collections.Generic.List[string]
    if ($missing.Count -gt 0) {
        $report.Add('missing: ' + (($missing | Sort-Object) -join ', '))
    }
    if ($unexpected.Count -gt 0) {
        $report.Add('unexpected: ' + (($unexpected | Sort-Object) -join ', '))
    }
    throw ("{0} in {1} do not match the expected {2} files:`n{3}" -f $Where, $Directory, $ExpectedPaths.Count, ($report -join "`n"))
}

function Assert-OnePagerHash {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$ExpectedSha256,
        [Parameter(Mandatory = $true)][string]$Where
    )
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "missing $Path; $Where must carry IT-ONE-PAGER.md"
    }
    $actual = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    $expected = $ExpectedSha256.ToLowerInvariant()
    if (-not [string]::Equals($actual, $expected, [System.StringComparison]::Ordinal)) {
        throw "IT-ONE-PAGER.md SHA-256 mismatch in $Where ($Path): the copy is $actual, -OnePagerSha256 is $expected; the packaged page is not the page the caller hashed"
    }
    Write-Host "==> IT-ONE-PAGER.md matches -OnePagerSha256 in $Where ($actual)"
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

function Reset-WindowsOutput {
    if (-not (Test-Path -LiteralPath $windowsDir -PathType Container)) {
        New-Item -ItemType Directory -Path $windowsDir -Force | Out-Null
        return
    }
    foreach ($entry in @(Get-ChildItem -LiteralPath $windowsDir -Force)) {
        Remove-Item -LiteralPath $entry.FullName -Recurse -Force
    }
}

# The zip is written entry by entry instead of through Compress-Archive, which
# names entries with the host's separator: under Windows PowerShell 5.1 that is
# a backslash, and every extractor but Expand-Archive then reads folder\file as
# one flat name. Prefixing each relative path with the stage folder's leaf name
# and replacing backslashes here makes a 5.1 host and a 7 host write the same
# shape, so the one-top-level-folder contract holds on either.
function New-PackageZip {
    param([Parameter(Mandatory = $true)][string]$StageDirectory)
    $stageRoot = (Get-Item -LiteralPath $StageDirectory).FullName.TrimEnd([System.IO.Path]::DirectorySeparatorChar, [System.IO.Path]::AltDirectorySeparatorChar)
    $rootEntry = Split-Path -Leaf $stageRoot
    $zipPath = Join-Path $windowsDir ($rootEntry + '.zip')

    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    if (Test-Path -LiteralPath $zipPath -PathType Leaf) {
        Remove-Item -LiteralPath $zipPath -Force
    }
    # Create truncates, but the file is removed first so the archive is never
    # opened over a handle an extractor left behind.
    $archive = [System.IO.Compression.ZipFile]::Open($zipPath, [System.IO.Compression.ZipArchiveMode]::Create)
    $prefix = $stageRoot + [System.IO.Path]::DirectorySeparatorChar
    try {
        foreach ($file in @(Get-ChildItem -LiteralPath $stageRoot -Recurse -File)) {
            $relative = $file.FullName.Substring($prefix.Length).Replace('\', '/')
            $entryName = $rootEntry + '/' + $relative
            $entry = $archive.CreateEntry($entryName, [System.IO.Compression.CompressionLevel]::Optimal)
            $source = [System.IO.File]::Open($file.FullName, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::Read)
            try {
                $target = $entry.Open()
                try {
                    $source.CopyTo($target)
                }
                finally {
                    $target.Dispose()
                }
            }
            finally {
                $source.Dispose()
            }
        }
    }
    finally {
        $archive.Dispose()
    }

    if (-not (Test-Path -LiteralPath $zipPath -PathType Leaf)) {
        throw "the zip writer did not produce $zipPath; the package has no artifact"
    }
    return $zipPath
}

# The writer above puts forward slashes in every entry name by construction, so
# this is an invariant on the artifact rather than a host gate: a backslash here
# means the zip came from somewhere other than this script. Directory entries
# are never written, so only file entries are inspected.
function Assert-ZipEntrySeparators {
    param([Parameter(Mandatory = $true)][string]$ZipPath)
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [System.IO.Compression.ZipFile]::OpenRead($ZipPath)
    try {
        $entryCount = $archive.Entries.Count
        $backslashed = @($archive.Entries | Where-Object { $_.FullName.Contains('\') } | ForEach-Object { $_.FullName })
    }
    finally {
        $archive.Dispose()
    }
    if ($backslashed.Count -gt 0) {
        $preview = ($backslashed | Select-Object -First 5) -join ', '
        throw ("{0} has {1} of {2} entries whose names use backslashes, e.g. {3}: the entry names are not forward-slash paths, so the archive would extract as one flat file name on anything but Expand-Archive; refusing to certify it" -f $ZipPath, $backslashed.Count, $entryCount, $preview)
    }
    Write-Host "==> Every zip entry name uses forward slashes ($entryCount entries)"
}

function Expand-PackageZip {
    param(
        [Parameter(Mandatory = $true)][string]$ZipPath,
        [Parameter(Mandatory = $true)][string]$ExtractDirectory
    )
    New-Item -ItemType Directory -Path $ExtractDirectory -Force | Out-Null
    Expand-Archive -LiteralPath $ZipPath -DestinationPath $ExtractDirectory -Force
}

function Get-ZipRootDirectory {
    param(
        [Parameter(Mandatory = $true)][string]$ExtractDirectory,
        [Parameter(Mandatory = $true)][string]$ExpectedName
    )
    $entries = @(Get-ChildItem -LiteralPath $ExtractDirectory -Force)
    if ($entries.Count -eq 0) {
        throw "the zip extracted nothing into $ExtractDirectory; expected the single folder $ExpectedName"
    }
    if ($entries.Count -gt 1) {
        $names = ($entries | ForEach-Object { $_.Name }) -join ', '
        throw "the zip has $($entries.Count) top-level entries ($names); expected the single folder $ExpectedName, so an extract leaves one directory"
    }
    if (-not $entries[0].PSIsContainer) {
        throw "the zip's only top-level entry is the file $($entries[0].Name); expected the folder $ExpectedName"
    }
    if ($entries[0].Name -cne $ExpectedName) {
        throw "the zip's top-level folder is '$($entries[0].Name)'; expected '$ExpectedName'"
    }
    return $entries[0].FullName
}

function Assert-MzHeader {
    param([Parameter(Mandatory = $true)][string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "missing $Path; the zip must carry the release executable"
    }
    $stream = [System.IO.File]::Open($Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::Read)
    try {
        $header = New-Object byte[] 2
        $read = $stream.Read($header, 0, 2)
    }
    finally {
        $stream.Dispose()
    }
    if ($read -ne 2) {
        throw "$Path is shorter than the two bytes of an MSVC PE header; expected MZ"
    }
    if ($header[0] -ne 0x4D -or $header[1] -ne 0x5A) {
        throw ('{0} starts with 0x{1:X2} 0x{2:X2}; expected 0x4D 0x5A (MZ), so the zip does not carry a Windows executable' -f $Path, $header[0], $header[1])
    }
}

function Assert-ZipRoundTrip {
    param(
        [Parameter(Mandatory = $true)][string]$ZipPath,
        [Parameter(Mandatory = $true)][string]$ExtractDirectory,
        [Parameter(Mandatory = $true)][string]$StageDirectory,
        [Parameter(Mandatory = $true)][string[]]$ExpectedPaths,
        [Parameter(Mandatory = $true)][string]$ExpectedOnePagerSha256
    )
    $expectedRoot = Split-Path -Leaf $StageDirectory
    $extractedRoot = Get-ZipRootDirectory -ExtractDirectory $ExtractDirectory -ExpectedName $expectedRoot
    Assert-PathSet -Directory $extractedRoot -ExpectedPaths $ExpectedPaths -Where "the contents extracted from $ZipPath"

    $separator = [System.IO.Path]::DirectorySeparatorChar
    foreach ($relative in $ExpectedPaths) {
        $stagedPath = Join-Path $StageDirectory ($relative.Replace('/', $separator))
        $extractedPath = Join-Path $extractedRoot ($relative.Replace('/', $separator))
        $stagedHash = (Get-FileHash -LiteralPath $stagedPath -Algorithm SHA256).Hash.ToLowerInvariant()
        $extractedHash = (Get-FileHash -LiteralPath $extractedPath -Algorithm SHA256).Hash.ToLowerInvariant()
        if (-not [string]::Equals($stagedHash, $extractedHash, [System.StringComparison]::Ordinal)) {
            throw "zip round-trip hash mismatch for ${relative}: extracted $extractedHash, staged $stagedHash; the archive does not carry the staged bytes"
        }
    }
    Write-Host "==> Every extracted file matches its staged SHA-256 ($($ExpectedPaths.Count) files)"

    Assert-MzHeader -Path (Join-Path $extractedRoot $exeName)
    Write-Host "==> Extracted $exeName starts with MZ"

    Assert-OnePagerHash -Path (Join-Path $extractedRoot 'IT-ONE-PAGER.md') -ExpectedSha256 $ExpectedOnePagerSha256 -Where "the extracted zip $ZipPath"
}

function Write-ZipHashFile {
    param(
        [Parameter(Mandatory = $true)][string]$ZipPath,
        [Parameter(Mandatory = $true)][string]$Sha256
    )
    $hashPath = $ZipPath + '.sha256'
    $fileName = Split-Path -Leaf $ZipPath
    # sha256sum -c reads "<hex><two spaces><name>"; ASCII with one LF and no BOM
    # is the one encoding coreutils and Git Bash compare byte for byte.
    $expectedText = $Sha256 + '  ' + $fileName + "`n"
    [System.IO.File]::WriteAllText($hashPath, $expectedText, (New-Object System.Text.ASCIIEncoding))
    $actual = [System.IO.File]::ReadAllBytes($hashPath)
    $expected = (New-Object System.Text.ASCIIEncoding).GetBytes($expectedText)
    if ($actual.Length -ne $expected.Length) {
        throw "the .sha256 file $hashPath is $($actual.Length) bytes; expected exactly $($expected.Length) bytes of '<64 lowercase hex><two spaces>$fileName' plus a newline"
    }
    for ($i = 0; $i -lt $expected.Length; $i++) {
        if ($actual[$i] -ne $expected[$i]) {
            throw "the .sha256 file $hashPath differs at byte $i; expected '<64 lowercase hex><two spaces>$fileName' plus a newline, which sha256sum -c requires"
        }
    }
    Write-Host "==> $hashPath is one sha256sum -c line naming $fileName"
    return $hashPath
}

function Assert-WindowsOutput {
    param(
        [Parameter(Mandatory = $true)][string]$ZipPath,
        [Parameter(Mandatory = $true)][string]$HashPath
    )
    $expected = @((Split-Path -Leaf $ZipPath), (Split-Path -Leaf $HashPath))
    $actual = @(Get-ChildItem -LiteralPath $windowsDir -Force | ForEach-Object { $_.Name })
    $missing = @($expected | Where-Object { $actual -cnotcontains $_ })
    $unexpected = @($actual | Where-Object { $expected -cnotcontains $_ })
    if ($missing.Count -gt 0 -or $unexpected.Count -gt 0) {
        $report = New-Object System.Collections.Generic.List[string]
        if ($missing.Count -gt 0) {
            $report.Add('missing: ' + (($missing | Sort-Object) -join ', '))
        }
        if ($unexpected.Count -gt 0) {
            $report.Add('unexpected: ' + (($unexpected | Sort-Object) -join ', '))
        }
        throw ("{0} must hold only the zip and its .sha256:`n{1}" -f $windowsDir, ($report -join "`n"))
    }
    Write-Host "==> $windowsDir holds only $($expected -join ' and ')"
}

function Write-ArtifactFacts {
    param(
        [Parameter(Mandatory = $true)][string]$ExePath,
        [Parameter(Mandatory = $true)][string]$ZipPath,
        [Parameter(Mandatory = $true)][string]$ZipSha256,
        [Parameter(Mandatory = $true)][string]$Head
    )

    $exeItem = Get-Item -LiteralPath $ExePath
    $zipItem = Get-Item -LiteralPath $ZipPath
    Write-Host "artifact: $ZipPath"
    Write-Host ("artifact size: {0} bytes" -f $zipItem.Length)
    Write-Host "artifact SHA-256: $ZipSha256"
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
    $extractDir = $null
    try {
        Assert-OnePagerHashArgument -Value $OnePagerSha256
        Assert-Inventory -Path $Inventory
        Assert-CleanTree
        $head = Get-Head
        $version = Assert-VersionsMatch
        Reset-WindowsOutput
        Invoke-ReleaseBuild
        $release = Assert-ReleaseOutput
        $includeLoader = [bool]$release.IncludeLoader
        $stageDir = Invoke-Stage -Version $version -ExePath $release.ExePath -InventoryPath $Inventory -IncludeLoader $includeLoader
        $expected = @(Get-ExpectedRelativePaths -IncludeLoader $includeLoader)
        Assert-PathSet -Directory $stageDir -ExpectedPaths $expected -Where 'the staged package'
        Assert-OnePagerHash -Path (Join-Path $stageDir 'IT-ONE-PAGER.md') -ExpectedSha256 $OnePagerSha256 -Where 'the stage'
        Write-StageFacts -StageDirectory $stageDir -IncludeLoader $includeLoader

        $zipPath = New-PackageZip -StageDirectory $stageDir
        Assert-ZipEntrySeparators -ZipPath $zipPath
        $extractDir = Join-Path ([System.IO.Path]::GetTempPath()) ('heic-image-converter-zip-check-' + [System.Guid]::NewGuid().ToString('N'))
        Expand-PackageZip -ZipPath $zipPath -ExtractDirectory $extractDir
        Assert-ZipRoundTrip -ZipPath $zipPath -ExtractDirectory $extractDir -StageDirectory $stageDir -ExpectedPaths $expected -ExpectedOnePagerSha256 $OnePagerSha256

        $zipSha256 = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        $hashPath = Write-ZipHashFile -ZipPath $zipPath -Sha256 $zipSha256
        Write-ArtifactFacts -ExePath $release.ExePath -ZipPath $zipPath -ZipSha256 $zipSha256 -Head $head

        Remove-Item -LiteralPath $stageDir -Recurse -Force
        Assert-WindowsOutput -ZipPath $zipPath -HashPath $hashPath
        Write-Host "package-windows: PASS (artifact: $zipPath, SHA-256: $zipSha256)"
    }
    catch {
        [Console]::Error.WriteLine('package gate: FAIL: ' + $_.Exception.Message)
        exit 1
    }
    finally {
        if ($null -ne $extractDir -and (Test-Path -LiteralPath $extractDir)) {
            Remove-Item -LiteralPath $extractDir -Recurse -Force
        }
    }
}

# Dot-sourcing defines these functions without running the gate, which is how
# the staged-set check is exercised against a deliberately damaged stage.
if ($MyInvocation.InvocationName -ne '.') {
    Invoke-PackageGate
}
