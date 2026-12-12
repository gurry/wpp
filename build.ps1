<#
.SYNOPSIS
    Runs build, lint, format, test, and WDK installation tasks for the wpp repository.

.DESCRIPTION
    Single entry point used both locally and by GitHub Actions (.github/workflows/ci.yml).
    Running with no arguments executes the full CI pipeline:
    fmtcheck, clippy, test, examples, e2e-test.

.PARAMETER Task
    One or more tasks to run:
      - all         : Run fmtcheck, clippy, test, examples, and e2e-test (default).
      - fmtcheck    : Verify rustfmt formatting across the workspace and standalone crates.
      - fmt         : Format the workspace and standalone crates in place with rustfmt.
      - clippy      : Run clippy with -D warnings across all feature sets and standalone crates.
      - test        : Run unit tests across all feature combinations.
      - examples    : Build test-app, kmdf-driver, and umdf-driver examples.
      - e2e-test    : Run ignored end-to-end ETW tracing tests (requires Admin or Performance Log Users).
      - install-wdk : Install Microsoft.Windows.WDK.x64 via NuGet and export WDK paths.

.PARAMETER WdkVersion
    Version of the Microsoft.Windows.WDK.x64 NuGet package to install.

.PARAMETER WdkRoot
    Directory where NuGet installs WDK packages.

.EXAMPLE
    .\build.ps1

.EXAMPLE
    .\build.ps1 fmtcheck, clippy, test

.EXAMPLE
    .\build.ps1 fmt
#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [ValidateSet('all', 'fmtcheck', 'fmt', 'clippy', 'test', 'examples', 'e2e-test', 'install-wdk')]
    [string[]]$Task = @('all'),

    [string]$WdkVersion = '10.0.28000.3231',

    [string]$WdkRoot = 'C:\wdk'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot = $PSScriptRoot

$StandaloneManifests = @(
    'examples/kmdf-driver/Cargo.toml'
    'examples/umdf-driver/Cargo.toml'
    'examples/test-app/Cargo.toml'
    'crates/wpp/tests/fixtures/test-app/Cargo.toml'
)

function Invoke-CommandChecked {
    param(
        [Parameter(Mandatory)]
        [string]$FilePath,

        [string[]]$Arguments = @()
    )

    Write-Host "> $FilePath $($Arguments -join ' ')"
    & $FilePath @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "Command failed with exit code ${LASTEXITCODE}: $FilePath $($Arguments -join ' ')"
    }
}

function Invoke-WithEnv {
    param(
        [Parameter(Mandatory)]
        [hashtable]$Variables,

        [Parameter(Mandatory)]
        [scriptblock]$ScriptBlock
    )

    $saved = @{}
    foreach ($key in $Variables.Keys) {
        $envPath = "Env:$key"
        if (Test-Path -LiteralPath $envPath) {
            $saved[$key] = (Get-Item -LiteralPath $envPath).Value
        } else {
            $saved[$key] = $null
        }
        Set-Item -LiteralPath $envPath -Value $Variables[$key]
    }

    try {
        & $ScriptBlock
    } finally {
        foreach ($key in $saved.Keys) {
            $envPath = "Env:$key"
            if ($null -eq $saved[$key]) {
                Remove-Item -LiteralPath $envPath -ErrorAction SilentlyContinue
            } else {
                Set-Item -LiteralPath $envPath -Value $saved[$key]
            }
        }
    }
}

function Get-HostArch {
    try {
        $arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
    } catch {
        $arch = $env:PROCESSOR_ARCHITECTURE
    }

    switch -Regex ($arch) {
        'Arm64|ARM64' { return 'arm64' }
        'X86|x86'     { return 'x86' }
        default       { return 'x64' }
    }
}

function Get-ArchSearchOrder {
    $hostArch = Get-HostArch
    if ($hostArch -eq 'arm64') {
        return @('arm64', 'x64', 'x86')
    }
    if ($hostArch -eq 'x86') {
        return @('x86', 'x64', 'arm64')
    }
    return @('x64', 'x86', 'arm64')
}

function Get-LatestVersionedDir {
    param(
        [Parameter(Mandatory)]
        [string]$ParentPath,

        [string]$Filter = '10.*'
    )

    if (-not (Test-Path -LiteralPath $ParentPath -PathType Container)) {
        return $null
    }

    $sorted = @(Get-ChildItem -LiteralPath $ParentPath -Directory -Filter $Filter |
        ForEach-Object {
            if ($_.Name -match '(\d+\.\d+\.\d+\.\d+)') {
                [pscustomobject]@{ Dir = $_; Version = [version]$Matches[1] }
            }
        } |
        Sort-Object Version -Descending)

    if ($sorted.Count -eq 0) {
        return $null
    }

    return $sorted[0].Dir
}

function Find-WdkLibDir {
    param(
        [Parameter(Mandatory)]
        [string]$ContentRoot,

        [Parameter(Mandatory)]
        [string]$Arch
    )

    $libRoot = Join-Path $ContentRoot 'Lib'
    if (-not (Test-Path -LiteralPath $libRoot -PathType Container)) {
        return $null
    }

    $candidates = @(Get-ChildItem -LiteralPath $libRoot -Directory -Filter '10.*' |
        ForEach-Object {
            if ($_.Name -match '(\d+\.\d+\.\d+\.\d+)') {
                [pscustomobject]@{ Dir = $_; Version = [version]$Matches[1] }
            }
        } |
        Sort-Object Version -Descending)

    foreach ($candidate in $candidates) {
        $umLib = Join-Path (Join-Path (Join-Path $candidate.Dir.FullName 'um') $Arch) 'WppRecorderUM.lib'
        $kmLib = Join-Path (Join-Path (Join-Path $candidate.Dir.FullName 'km') $Arch) 'WppRecorder.lib'
        if ((Test-Path -LiteralPath $umLib -PathType Leaf) -and
            (Test-Path -LiteralPath $kmLib -PathType Leaf)) {
            return $candidate.Dir.FullName
        }
    }

    return $null
}

function Invoke-InstallWdk {
    if ([string]::IsNullOrWhiteSpace($WdkVersion)) {
        throw 'WdkVersion parameter is empty.'
    }

    if (-not (Get-Command nuget -ErrorAction SilentlyContinue)) {
        throw "Unable to find 'nuget' on PATH. Install NuGet CLI or install the Windows Driver Kit (WDK) locally."
    }

    Invoke-CommandChecked -FilePath 'nuget' -Arguments @(
        'install', 'Microsoft.Windows.WDK.x64',
        '-Version', $WdkVersion,
        '-NonInteractive',
        '-Source', 'https://api.nuget.org/v3/index.json',
        '-OutputDirectory', $WdkRoot
    )

    $wdkPkg = Join-Path $WdkRoot "Microsoft.Windows.WDK.x64.$WdkVersion"
    if (-not (Test-Path -LiteralPath $wdkPkg -PathType Container)) {
        throw "Unable to locate Microsoft.Windows.WDK.x64 package at '$wdkPkg'."
    }

    $wdkContentRoot = Join-Path $wdkPkg 'c'
    $libRoot = Join-Path $wdkContentRoot 'Lib'
    if (-not (Test-Path -LiteralPath $libRoot -PathType Container)) {
        throw "Expected WDK Lib directory at '$libRoot'."
    }

    $libDir = Get-LatestVersionedDir -ParentPath $libRoot -Filter '10.*'
    if (-not $libDir) {
        throw "Unable to locate versioned SDK Lib directory under '$libRoot'."
    }

    $wdkLibDir = $libDir.FullName
    Write-Host "Using WDKContentRoot: $wdkContentRoot"
    Write-Host "Using WDK Lib directory: $wdkLibDir"

    $env:WDKContentRoot = $wdkContentRoot
    $env:WDK_LIB_DIR = $wdkLibDir

    if (-not [string]::IsNullOrWhiteSpace($env:GITHUB_ENV)) {
        @(
            "WDKContentRoot=$wdkContentRoot"
            "WDK_LIB_DIR=$wdkLibDir"
        ) | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
    }

    if (-not [string]::IsNullOrWhiteSpace($env:GITHUB_OUTPUT)) {
        @(
            "wdk-content-root=$wdkContentRoot"
            "wdk-lib-dir=$wdkLibDir"
        ) | Out-File -FilePath $env:GITHUB_OUTPUT -Encoding utf8 -Append
    }

    return [pscustomobject]@{
        ContentRoot = $wdkContentRoot
        LibDir      = $wdkLibDir
    }
}

function Resolve-Wdk {
    $arch = Get-HostArch
    $candidateRoots = New-Object System.Collections.Generic.List[string]

    if (-not [string]::IsNullOrWhiteSpace($env:WDKContentRoot)) {
        $candidateRoots.Add($env:WDKContentRoot)
    }

    if (Test-Path -LiteralPath $WdkRoot -PathType Container) {
        $pinnedPkg = Join-Path (Join-Path $WdkRoot "Microsoft.Windows.WDK.x64.$WdkVersion") 'c'
        if ((Test-Path -LiteralPath $pinnedPkg -PathType Container) -and (-not $candidateRoots.Contains($pinnedPkg))) {
            $candidateRoots.Add($pinnedPkg)
        }

        $otherPkgs = @(Get-ChildItem -LiteralPath $WdkRoot -Directory -Filter 'Microsoft.Windows.WDK.*' |
            ForEach-Object {
                if ($_.Name -match '(\d+\.\d+\.\d+\.\d+)') {
                    [pscustomobject]@{ Path = (Join-Path $_.FullName 'c'); Version = [version]$Matches[1] }
                }
            } |
            Sort-Object Version -Descending)

        foreach ($pkg in $otherPkgs) {
            if (-not $candidateRoots.Contains($pkg.Path)) {
                $candidateRoots.Add($pkg.Path)
            }
        }
    }

    if (-not [string]::IsNullOrWhiteSpace(${env:ProgramFiles(x86)})) {
        $systemWdk = Join-Path (Join-Path ${env:ProgramFiles(x86)} 'Windows Kits') '10'
        if (-not $candidateRoots.Contains($systemWdk)) {
            $candidateRoots.Add($systemWdk)
        }
    }

    foreach ($root in $candidateRoots) {
        if (-not (Test-Path -LiteralPath $root -PathType Container)) {
            continue
        }
        $libDir = Find-WdkLibDir -ContentRoot $root -Arch $arch
        if ($libDir) {
            Write-Host "Using WDKContentRoot: $root"
            Write-Host "Using WDK Lib directory: $libDir"
            return [pscustomobject]@{
                ContentRoot = $root
                LibDir      = $libDir
                Arch        = $arch
            }
        }
    }

    Write-Host 'No local WDK installation found; falling back to NuGet install-wdk...'
    $installed = Invoke-InstallWdk
    return [pscustomobject]@{
        ContentRoot = $installed.ContentRoot
        LibDir      = $installed.LibDir
        Arch        = $arch
    }
}

function Invoke-Fmt {
    param([switch]$Check)

    $extraArgs = if ($Check) { @('--', '--check') } else { @() }

    Invoke-CommandChecked -FilePath 'cargo' -Arguments (@('+nightly', 'fmt', '--all') + $extraArgs)
    foreach ($manifest in $StandaloneManifests) {
        Invoke-CommandChecked -FilePath 'cargo' -Arguments (@('+nightly', 'fmt', '--manifest-path', $manifest) + $extraArgs)
    }
}

function Invoke-Clippy {
    $wdk = Resolve-Wdk

    Invoke-WithEnv -Variables @{ WDKContentRoot = $wdk.ContentRoot } -ScriptBlock {
        Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+nightly', 'clippy', '--locked', '--workspace', '--all-targets', '--', '-D', 'warnings')
        Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+nightly', 'clippy', '--locked', '--workspace', '--all-targets', '--features', 'ifr', '--', '-D', 'warnings')
        Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+nightly', 'clippy', '--locked', '--workspace', '--all-targets', '--features', 'kernel_mode', '--', '-D', 'warnings')
        Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+nightly', 'clippy', '--locked', '--workspace', '--all-targets', '--all-features', '--', '-D', 'warnings')

        foreach ($manifest in $StandaloneManifests) {
            Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+nightly', 'clippy', '--locked', '--manifest-path', $manifest, '--all-targets', '--all-features', '--', '-D', 'warnings')
        }
    }
}

function Invoke-Test {
    $wdk = Resolve-Wdk
    $umLibDir = Join-Path (Join-Path $wdk.LibDir 'um') $wdk.Arch
    $kmLibDir = Join-Path (Join-Path $wdk.LibDir 'km') $wdk.Arch

    if (-not (Test-Path -LiteralPath (Join-Path $umLibDir 'WppRecorderUM.lib') -PathType Leaf)) {
        throw "Unable to locate WppRecorderUM.lib in '$umLibDir'."
    }
    if (-not (Test-Path -LiteralPath (Join-Path $kmLibDir 'WppRecorder.lib') -PathType Leaf)) {
        throw "Unable to locate WppRecorder.lib in '$kmLibDir'."
    }

    Write-Host "Using WDK user-mode lib directory: $umLibDir"
    Write-Host "Using WDK kernel-mode lib directory: $kmLibDir"

    # Scoped via CARGO_ENCODED_RUSTFLAGS so paths with spaces (e.g. Program Files) work and
    # flags do not leak into examples, which rely on .cargo/config.toml rustflags.
    $encodedRustflags = @('-L', "native=$umLibDir", '-L', "native=$kmLibDir") -join [char]0x1F
    Invoke-WithEnv -Variables @{ CARGO_ENCODED_RUSTFLAGS = $encodedRustflags } -ScriptBlock {
        Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+stable', 'test', '--locked')
        Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+stable', 'test', '--locked', '--features', 'ifr')
        Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+stable', 'test', '--locked', '--features', 'kernel_mode')
        Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+stable', 'test', '--locked', '--all-features')
    }
}

function Invoke-Examples {
    $wdk = Resolve-Wdk

    Write-Host 'Building examples/test-app'
    Push-Location (Join-Path (Join-Path $RepoRoot 'examples') 'test-app')
    try {
        Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+nightly', 'build', '--locked')
    } finally {
        Pop-Location
    }

    Invoke-WithEnv -Variables @{ WDKContentRoot = $wdk.ContentRoot } -ScriptBlock {
        foreach ($driver in @('kmdf-driver', 'umdf-driver')) {
            Write-Host "Building examples/$driver"
            Push-Location (Join-Path (Join-Path $RepoRoot 'examples') $driver)
            try {
                Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+nightly', 'build', '--locked')
            } finally {
                Pop-Location
            }
        }
    }
}

function Find-TracingToolsDir {
    if (-not [string]::IsNullOrWhiteSpace($env:WDK_BIN_PATH)) {
        if ((Test-Path -LiteralPath (Join-Path $env:WDK_BIN_PATH 'tracepdb.exe') -PathType Leaf) -and
            (Test-Path -LiteralPath (Join-Path $env:WDK_BIN_PATH 'tracefmt.exe') -PathType Leaf)) {
            return $env:WDK_BIN_PATH
        }
        throw "WDK_BIN_PATH is set to '$env:WDK_BIN_PATH', but tracepdb.exe and/or tracefmt.exe were not found there."
    }

    $arches = Get-ArchSearchOrder
    $binRoots = New-Object System.Collections.Generic.List[string]

    if (-not [string]::IsNullOrWhiteSpace(${env:ProgramFiles(x86)})) {
        $binRoots.Add((Join-Path (Join-Path (Join-Path ${env:ProgramFiles(x86)} 'Windows Kits') '10') 'bin'))
    }
    if (-not [string]::IsNullOrWhiteSpace($env:WDKContentRoot)) {
        $wdkBin = Join-Path $env:WDKContentRoot 'bin'
        if (-not $binRoots.Contains($wdkBin)) {
            $binRoots.Add($wdkBin)
        }
    }

    foreach ($binRoot in $binRoots) {
        if (-not (Test-Path -LiteralPath $binRoot -PathType Container)) {
            continue
        }

        $versionedDirs = @(Get-ChildItem -LiteralPath $binRoot -Directory -Filter '10.*' |
            ForEach-Object {
                if ($_.Name -match '(\d+\.\d+\.\d+\.\d+)') {
                    [pscustomobject]@{ Path = $_.FullName; Version = [version]$Matches[1] }
                }
            } |
            Sort-Object Version -Descending |
            Select-Object -ExpandProperty Path)

        $searchDirs = New-Object System.Collections.Generic.List[string]
        foreach ($dir in $versionedDirs) {
            $searchDirs.Add($dir)
        }
        $searchDirs.Add($binRoot)

        foreach ($dir in $searchDirs) {
            foreach ($arch in $arches) {
                $archDir = Join-Path $dir $arch
                if ((Test-Path -LiteralPath (Join-Path $archDir 'tracepdb.exe') -PathType Leaf) -and
                    (Test-Path -LiteralPath (Join-Path $archDir 'tracefmt.exe') -PathType Leaf)) {
                    return $archDir
                }
            }
        }
    }

    throw 'Unable to locate tracepdb.exe and tracefmt.exe. Install the Windows Driver Kit (WDK) or set WDK_BIN_PATH.'
}

function Invoke-E2eTest {
    $toolsDir = Find-TracingToolsDir
    Write-Host "Using tracing tools from: $toolsDir"

    $toolchain = if (-not [string]::IsNullOrWhiteSpace($env:WPP_E2E_TOOLCHAIN)) { $env:WPP_E2E_TOOLCHAIN } else { 'nightly' }
    $keepArtifacts = if (-not [string]::IsNullOrWhiteSpace($env:WPP_E2E_KEEP_ARTIFACTS)) { $env:WPP_E2E_KEEP_ARTIFACTS } else { '1' }

    Invoke-WithEnv -Variables @{
        WDK_BIN_PATH           = $toolsDir
        WPP_E2E_TOOLCHAIN      = $toolchain
        WPP_E2E_KEEP_ARTIFACTS = $keepArtifacts
    } -ScriptBlock {
        Invoke-CommandChecked -FilePath 'cargo' -Arguments @('+stable', 'test', '--locked', '-p', 'wpp', '--test', 'e2e', '--', '--ignored', '--nocapture')
    }
}

$expandedTasks = New-Object System.Collections.Generic.List[string]
foreach ($t in $Task) {
    if ($t -eq 'all') {
        foreach ($ciTask in @('fmtcheck', 'clippy', 'test', 'examples', 'e2e-test')) {
            $expandedTasks.Add($ciTask)
        }
    } else {
        $expandedTasks.Add($t)
    }
}

Push-Location $RepoRoot
try {
    foreach ($currentTask in $expandedTasks) {
        Write-Host "`n=== Task: $currentTask ===" -ForegroundColor Cyan
        switch ($currentTask) {
            'fmtcheck'    { Invoke-Fmt -Check }
            'fmt'         { Invoke-Fmt }
            'clippy'      { Invoke-Clippy }
            'test'        { Invoke-Test }
            'examples'    { Invoke-Examples }
            'e2e-test'    { Invoke-E2eTest }
            'install-wdk' { $null = Invoke-InstallWdk }
        }
    }
} finally {
    Pop-Location
}
