<#
.SYNOPSIS
    Runs various build tasks for this repo

.DESCRIPTION
    Runs build tasks such as formatting, clippy, testing and building examples across all code in the repo.
    You can specify tasks separated by commas, e.g. './build.ps1 fmtcheck, clippy'

.PARAMETER Task
    One or more tasks to run:
      - all-checks  : Runs fmtcheck, clippy, test, test-stable, examples and e2e-test (default)
      - fmtcheck    : Runs `cargo fmt -- --check` to check formatting
      - fmt         : Runs `cargo fmt` to format code
      - clippy      : Runs clippy with -D warnings across all feature combinations
      - test        : Runs unit and macro expansion tests across all feature combinations
      - test-stable : Runs unit tests across all feature combinations on stable
      - macrotest-refresh : Regenerates macro expansion snapshots across all feature combinations
      - examples    : Builds examples
      - e2e-test    : Runs end-to-end tracing tests (requires Admin privileges)

    All tasks use nightly except for test-stable.

.PARAMETER WdkType
    Type of WDK to use. Possible values: 'System' and 'Nuget'.
      - System : Uses the latest locally installed system WDK
      - Nuget  : Installs a WDK NuGet package
    'System' is the default.

    When -WdkType is 'Nuget', -WdkVersion can be specified to use a specific NuGet package version.

.PARAMETER WdkVersion
    Optional WDK NuGet package version (e.g. '10.0.28000.3231').
    Only available when -WdkType is 'Nuget'. If omitted, installs/uses the latest NuGet package.

    The reason -WdkVersion is not supported with the system WDK is that
    the wdk-build crate used in drivers runs its own separate logic
    when given the root WDK folder of the system WDK under Program Files
    and that could end up being different from the version specified via
    -WdkVersion. Therefore, to avoid surprises, we do not allow -WdkVersion
    to be used with -WdkType System.

.EXAMPLE
    Run all checks using system WDK:

    ./build.ps1

.EXAMPLE
    Run fmtcheck and clippy tasks using system WDK:

    ./build.ps1 fmtcheck, clippy

.EXAMPLE
    Run clippy and test tasks using a specific NuGet WDK:

    ./build.ps1 clippy, test -WdkType Nuget -WdkVersion 10.0.28000.3231

#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [ValidateSet('all-checks', 'fmtcheck', 'fmt', 'clippy', 'test', 'test-stable', 'macrotest-refresh', 'examples', 'e2e-test')]
    [string[]]$Task = @('all-checks'),

    [ValidateSet('System', 'Nuget')]
    [string]$WdkType = 'System',

    [string]$WdkVersion = ''
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if ($WdkType -eq 'System' -and -not [string]::IsNullOrWhiteSpace($WdkVersion)) {
    throw '-WdkVersion can only be specified when -WdkType is Nuget.'
}

$RepoRoot = $PSScriptRoot
$WdkNugetPkgInstallPath = Join-Path ([System.IO.Path]::GetTempPath()) 'wdk'

$NonWorkspaceDirs = @(
    'examples/kmdf-driver'
    'examples/umdf-driver'
    'examples/test-app'
    'crates/wpp/tests/e2e/test-app'
)

$FeatureArgs = @(
    ,@()
    ,@('--features', 'ifr')
    ,@('--features', 'kernel_mode')
    ,@('--all-features')
)

# Runs a shell command
function Invoke-Cmd {
    param(
        [Parameter(Mandatory)]
        [string]$FilePath,

        [string[]]$Arguments = @()
    )

    Write-Host "> $FilePath $($Arguments -join ' ')"
    & $FilePath @Arguments | Out-Host
    if ($LASTEXITCODE -ne 0) {
        throw "Command failed with exit code ${LASTEXITCODE}: $FilePath $($Arguments -join ' ')"
    }
}

# Runs a script block with the given env vars
# restoring original values when done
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

# Returns host CPU arch
function Get-HostArch {
    try {
        $arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
    } catch {
        $arch = $env:PROCESSOR_ARCHITECTURE
    }

    switch ($arch) {
        'arm64'                   { return 'arm64' }
        { $_ -in 'x64', 'amd64' } { return 'x64' }
        default                   { throw "Unsupported host architecture '$arch'." }
    }
}

# Returns all version dirs under WDK's Lib dir sorted newest-first
function Get-WdkLibDirs {
    param(
        [Parameter(Mandatory)]
        [string]$WdkContentRoot
    )

    $libDir = Join-Path $WdkContentRoot 'Lib'
    if (-not (Test-Path -LiteralPath $libDir -PathType Container)) {
        return @()
    }

    $arch = Get-HostArch
    return @(Get-ChildItem -LiteralPath $libDir -Directory |
        ForEach-Object {
            if ($_.Name -match '^(\d+\.\d+\.\d+\.\d+)$') {
                [pscustomobject]@{ Path = $_.FullName; Version = [version]$Matches[1] }
            }
        } |
        Where-Object {
            # Make sure the recorder libs actually exist for this version folder
            (Test-Path -LiteralPath (Join-Path (Join-Path (Join-Path $_.Path 'um') $arch) 'WppRecorderUM.lib') -PathType Leaf) -and
            (Test-Path -LiteralPath (Join-Path (Join-Path (Join-Path $_.Path 'km') $arch) 'WppRecorder.lib') -PathType Leaf)
        } |
        Sort-Object Version -Descending)
}

# Returns an arch-specific NuGet package name
function Get-NugetPkgName {
    $arch = Get-HostArch
    return "Microsoft.Windows.WDK.$arch"
}

# Looks for an installed NuGet WDK package of a specific version
# and returns its content root if found or $null.
# If version is omitted, uses the highest installed version.
function Get-WdkNugetPkg {
    param(
        [string]$Version = ''
    )

    $wdkNugetPkgName = Get-NugetPkgName

    if (-not [string]::IsNullOrWhiteSpace($Version)) {
        $contentRoot = Join-Path (Join-Path $WdkNugetPkgInstallPath "$wdkNugetPkgName.$Version") 'c'
        if (Get-WdkLibDirs $contentRoot) {
            return $contentRoot
        }

        return $null
    }

    # No version specified so get the latest installed version
    return Get-ChildItem -LiteralPath $WdkNugetPkgInstallPath -Directory -Filter "$wdkNugetPkgName.*" |
        ForEach-Object {
            if ($_.Name -match '(\d+\.\d+\.\d+\.\d+)$') {
                [pscustomobject]@{ Path = (Join-Path $_.FullName 'c'); Version = [version]$Matches[1] }
            }
        } |
        Sort-Object Version -Descending |
        Where-Object { Get-WdkLibDirs $_.Path } |
        Select-Object -First 1 -ExpandProperty Path
}

# Installs the WDK NuGet package of a specific version
# or the latest if version is omitted
function Invoke-InstallNugetPkg {
    param(
        [string]$Version = ''
    )

    $versionLabel = if ([string]::IsNullOrWhiteSpace($Version)) { 'latest' } else { $Version }
    Write-Host "Installing WDK Nuget package $versionLabel in '$WdkNugetPkgInstallPath'..."

    if (-not (Get-Command nuget -ErrorAction SilentlyContinue)) {
        throw "Unable to find 'nuget' on PATH. Install it with 'winget install Microsoft.NuGet'"
    }

    $wdkNugetPkgName = Get-NugetPkgName

    $nugetArgs = @(
        'install', $wdkNugetPkgName,
        '-NonInteractive',
        '-Source', 'https://api.nuget.org/v3/index.json',
        '-OutputDirectory', $WdkNugetPkgInstallPath
    )

    if (-not [string]::IsNullOrWhiteSpace($Version)) {
        $nugetArgs += @('-Version', $Version)
    }

    Invoke-Cmd 'nuget' $nugetArgs

    $pkg = Get-WdkNugetPkg $Version
    if (-not $pkg) {
        throw "Failed to install WDK Nuget package $versionLabel"
    }

    return $pkg
}

# Finds a system-installed WDK and returns its WDK content root, or $null if not found
function Get-SystemWdk {
    $progFilesX86 = ${env:ProgramFiles(x86)}
    if ([string]::IsNullOrWhiteSpace($progFilesX86)) {
        throw "Env var 'ProgramFiles(x86)' is not set."
    }

    $systemWdkPath = Join-Path (Join-Path $progFilesX86 'Windows Kits') '10'
    $libFolders = @(Get-WdkLibDirs $systemWdkPath)
    if ($libFolders.Count -gt 0) {
        return $systemWdkPath
    }

    return $null
}

# Resolves the WDK content root for the selected -WdkType
# For 'System', uses the locally installed system WDK.
# For 'Nuget', installs the requested $WdkVersion (or latest if version is omitted).
function Resolve-Wdk {
    param(
        [Parameter(Mandatory)]
        [ValidateSet('System', 'Nuget')]
        [string]$WdkType,

        [string]$WdkVersion = ''
    )

    if ($WdkType -eq 'System') {
        $systemWdk = Get-SystemWdk
        if (-not $systemWdk) {
            throw 'No system WDK found'
        }

        Write-Host "Using system WDK at $systemWdk"
        return $systemWdk
    }

    if (-not [string]::IsNullOrWhiteSpace($WdkVersion) -and -not [version]::TryParse($WdkVersion, [ref]$null)) {
        throw "Invalid WDK version '$WdkVersion'."
    }

    $nugetWdk = Invoke-InstallNugetPkg $WdkVersion
    Write-Host "Using NuGet WDK at $nugetWdk"

    return $nugetWdk
}

# Runs cargo fmt
function Invoke-Fmt {
    param([switch]$Check)

    $extraArgs = if ($Check) { @('--', '--check') } else { @() }

    Invoke-Cmd 'cargo' (@('+nightly', 'fmt', '--all') + $extraArgs)

    foreach ($dir in $NonWorkspaceDirs) {
        Invoke-Cmd 'cargo' (@('+nightly', 'fmt', '--manifest-path', (Join-Path $dir 'Cargo.toml')) + $extraArgs)
    }
}

# Runs clippy for all feature combinations
function Invoke-Clippy {
    param(
        [Parameter(Mandatory)]
        [string]$WdkContentRoot
    )

    $runClippy = {
        param([string[]]$ExtraArgs = @())
        Invoke-Cmd 'cargo' (
            @('+nightly', 'clippy', '--locked', '--all-targets') + $ExtraArgs + @('--', '-D', 'warnings')
        )
    }

    Invoke-WithEnv @{ WDKContentRoot = $WdkContentRoot } {
        foreach ($features in $FeatureArgs) {
            & $runClippy $features
        }

        foreach ($dir in $NonWorkspaceDirs) {
            Push-Location (Join-Path $RepoRoot $dir)
            try {
                & $runClippy @('--all-features')
            } finally {
                Pop-Location
            }
        }
    }
}

# Runs cargo test for all feature combinations
function Invoke-Test {
    param(
        [Parameter(Mandatory)]
        [string]$WdkContentRoot,
        [switch]$Stable
    )

    $channel = if ($Stable) { '+stable' } else { '+nightly' }
    $wdkLibDir = Get-WdkLibDirs $WdkContentRoot | Select-Object -First 1
    if (-not $wdkLibDir) {
        throw "Unable to locate WDK Lib directory under $(Join-Path $WdkContentRoot 'Lib')"
    }

    $wdkLibDir = $wdkLibDir.Path

    $arch = Get-HostArch
    $umLibDir = Join-Path (Join-Path $wdkLibDir 'um') $arch
    $kmLibDir = Join-Path (Join-Path $wdkLibDir 'km') $arch

    Write-Host "Using UM WPP recorder lib dir: $umLibDir"
    Write-Host "Using KM WPP recorder lib dir: $kmLibDir"

    # Using CARGO_ENCODED_RUSTFLAGS so paths with spaces (e.g. Program Files) work and
    # flags do not leak into examples, which rely on .cargo/config.toml based rustflags
    $encodedRustflags = @('-L', "native=$umLibDir", '-L', "native=$kmLibDir") -join [char]0x1F
    Invoke-WithEnv @{
        CARGO_ENCODED_RUSTFLAGS = $encodedRustflags
        MACROTEST = $null  # Make sure macrotest does not inadvertently refresh snapshots during test runs
    } {
        foreach ($features in $FeatureArgs) {
            Invoke-Cmd 'cargo' (@($channel, 'test', '--locked') + $features)
        }
    }
}

function Invoke-MacrotestRefresh {
    Invoke-WithEnv @{ MACROTEST = 'overwrite' } {
        foreach ($features in $FeatureArgs) {
            Invoke-Cmd 'cargo' (@('+nightly', 'test', '--locked', '-p', 'wpp', '--test', 'macrotest') + $features)
        }
    }
}

# Builds all examples
function Invoke-Examples {
    param(
        [Parameter(Mandatory)]
        [string]$WdkContentRoot
    )

    Write-Host 'Building examples/test-app'
    Push-Location (Join-Path (Join-Path $RepoRoot 'examples') 'test-app')
    try {
        Invoke-Cmd 'cargo' @('+nightly', 'build', '--locked')
    } finally {
        Pop-Location
    }

    Invoke-WithEnv @{ WDKContentRoot = $WdkContentRoot } {
        foreach ($driver in @('kmdf-driver', 'umdf-driver')) {
            Write-Host "Building examples/$driver"
            Push-Location (Join-Path (Join-Path $RepoRoot 'examples') $driver)
            try {
                Invoke-Cmd 'cargo' @('+nightly', 'build', '--locked')
            } finally {
                Pop-Location
            }
        }
    }
}

# Checks if the current shell has admin privileges
function Test-IsAdmin {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)

    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

# Runs end-to-end tests
function Invoke-E2eTest {
    Invoke-Cmd 'cargo' @('+nightly', 'test', '--locked', '-p', 'wpp', '--test', 'e2e', '--', '--ignored', '--nocapture')
}

$tasksToRun = [ordered]@{}
foreach ($t in $Task) {
    $items = if ($t -eq 'all-checks') {
        @('fmtcheck', 'clippy', 'test', 'test-stable', 'examples', 'e2e-test')
    } else {
        @($t)
    }
    foreach ($item in $items) {
        $tasksToRun[$item.ToLowerInvariant()] = $true
    }
}

if (('e2e-test' -in $tasksToRun.Keys) -and -not (Test-IsAdmin)) {
    throw "The 'e2e-test' task requires admin privileges. Re-run from an elevated terminal"
}

if (($tasksToRun.Keys | Where-Object { $_ -in 'test', 'macrotest-refresh' }) -and -not (Get-Command cargo-expand -ErrorAction SilentlyContinue)) {
    throw "Macrotest-related tasks require 'cargo-expand'. Install it with 'cargo install --locked --version 1.0.130 cargo-expand'"
}

if ($tasksToRun.Keys | Where-Object { $_ -in 'clippy', 'test', 'test-stable', 'examples' }) {
    $wdkContentRoot = Resolve-Wdk $WdkType $WdkVersion
}

Push-Location $RepoRoot
try {
    foreach ($currentTask in $tasksToRun.Keys) {
        Write-Host "`n===> $currentTask" -ForegroundColor Cyan
        switch ($currentTask) {
            'fmtcheck'    { Invoke-Fmt -Check }
            'fmt'         { Invoke-Fmt }
            'clippy'      { Invoke-Clippy $wdkContentRoot }
            'test'        { Invoke-Test $wdkContentRoot }
            'test-stable' { Invoke-Test $wdkContentRoot -Stable }
            'macrotest-refresh' { Invoke-MacrotestRefresh }
            'examples'    { Invoke-Examples $wdkContentRoot }
            'e2e-test'    { Invoke-E2eTest }
        }
    }
} finally {
    Pop-Location
}
