<#
.SYNOPSIS
    Builds (optionally) and assembles the portable VisuSYS release archive.

.DESCRIPTION
    Produces, in -OutDir (default: dist/):

      VisuSYS-<version>-windows-x64.zip
        visusys.exe, visusys-cli.exe
        integration/codesys/*.py          IronPython scripts for the CODESYS IDE
        icons/*.ico
        LICENSE, NOTICE.md, CHANGELOG.md
        THIRD_PARTY_LICENSES.html         when cargo-about is installed
        README.txt                        quick start
      VisuSYS-<version>-windows-x64.zip.sha256   (sha256sum format)
      SHA256SUMS.txt

    The same script runs in .github/workflows/release.yml and locally.
    Use -WhatIf for a dry run: it checks all inputs, prints what would happen
    and reports missing inputs as warnings instead of failing.

.PARAMETER Version
    Version without the leading "v". Defaults to [workspace.package].version
    in Cargo.toml. A different value fails unless -AllowVersionMismatch.

.PARAMETER Target
    Rust target triple. Default: x86_64-pc-windows-msvc.

.PARAMETER TargetDir
    Cargo target directory. Default: `cargo metadata` target_directory
    (respects CARGO_TARGET_DIR and .cargo/config.toml), else <Root>/target.

.PARAMETER BinDir
    Folder that holds the two release executables.
    Default: <TargetDir>/<Target>/release.

.PARAMETER OutDir
    Output folder. Default: <Root>/dist.

.PARAMETER Build
    Run `cargo build --release --locked --target <Target>` for visusys-app and
    visusys-cli first.

.PARAMETER RequireLicenses
    Fail when THIRD_PARTY_LICENSES.html cannot be generated (used in CI).

.EXAMPLE
    ./scripts/package.ps1 -Build
.EXAMPLE
    ./scripts/package.ps1 -WhatIf
.EXAMPLE
    ./scripts/package.ps1 -Version 0.1.0 -BinDir D:\build\release -OutDir D:\out
#>
[CmdletBinding(SupportsShouldProcess = $true)]
param(
    [string]$Version,
    [string]$Target = 'x86_64-pc-windows-msvc',
    [string]$TargetDir,
    [string]$BinDir,
    [string]$OutDir,
    [string]$Root,
    [switch]$Build,
    [switch]$RequireLicenses,
    [switch]$AllowVersionMismatch
)

Set-StrictMode -Version 3.0
$ErrorActionPreference = 'Stop'

$dryRun = [bool]$WhatIfPreference
$problems = [System.Collections.Generic.List[string]]::new()

function Stop-Packaging([string]$Message) {
    if ($dryRun) {
        $problems.Add($Message)
        Write-Warning "would fail: $Message"
    } else {
        throw "package.ps1: $Message"
    }
}

# Runs a native command quietly and returns its stdout, or $null when it is
# missing or fails. (Windows PowerShell turns native stderr into errors when
# $ErrorActionPreference is Stop, hence the local override.)
function Get-NativeOutput([string]$Exe, [string[]]$Arguments) {
    $ErrorActionPreference = 'Continue'
    try {
        $out = & $Exe @Arguments 2>$null
        if ($LASTEXITCODE -eq 0) { return ($out -join "`n") }
    } catch { }
    return $null
}

function Invoke-Native([string]$Exe, [string[]]$Arguments) {
    Write-Host "> $Exe $($Arguments -join ' ')"
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "package.ps1: '$Exe $($Arguments -join ' ')' failed with exit code $LASTEXITCODE" }
}

# ------------------------------------------------------------- inputs -------
if (-not $Root) { $Root = Split-Path -Parent $PSScriptRoot }
$Root = (Resolve-Path -LiteralPath $Root).Path
if (-not $OutDir) { $OutDir = Join-Path $Root 'dist' }
$OutDir = [System.IO.Path]::GetFullPath($OutDir)

$cargoToml = Get-Content -LiteralPath (Join-Path $Root 'Cargo.toml') -Raw
$wsVersion = $null
$m = [regex]::Match($cargoToml, '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"')
if ($m.Success) { $wsVersion = $m.Groups[1].Value }

if (-not $Version) {
    if (-not $wsVersion) { throw 'package.ps1: no -Version given and none found in Cargo.toml [workspace.package]' }
    $Version = $wsVersion
}
$Version = $Version.TrimStart('v')
if ($Version -notmatch '^\d+\.\d+\.\d+([-+][0-9A-Za-z.-]+)?$') {
    throw "package.ps1: '$Version' is not a semantic version"
}
if ($wsVersion -and $Version -ne $wsVersion -and -not $AllowVersionMismatch) {
    Stop-Packaging "version $Version does not match Cargo.toml workspace version $wsVersion (bump Cargo.toml or pass -AllowVersionMismatch)"
}

$appCrates = @('visusys-app', 'visusys-cli')
$exeNames = @('visusys.exe', 'visusys-cli.exe')
foreach ($c in $appCrates) {
    if (-not (Test-Path -LiteralPath (Join-Path $Root "crates/$c/Cargo.toml"))) {
        if ($Build) {
            Stop-Packaging "crates/$c does not exist yet, so its binary cannot be built. Package once the app and CLI crates are in the workspace."
        }
    }
}

if (-not $TargetDir) {
    $meta = Get-NativeOutput 'cargo' @('metadata', '--format-version', '1', '--no-deps', '--manifest-path', (Join-Path $Root 'Cargo.toml'))
    if ($meta) { $TargetDir = ($meta | ConvertFrom-Json).target_directory }
    if (-not $TargetDir) {
        $TargetDir = Join-Path $Root 'target'
        Write-Warning "cargo metadata failed; assuming target directory $TargetDir"
    }
}
if (-not $BinDir) { $BinDir = Join-Path (Join-Path $TargetDir $Target) 'release' }

$stageName = "VisuSYS-$Version-windows-x64"
$stage = Join-Path $OutDir $stageName
$zip = Join-Path $OutDir "$stageName.zip"

Write-Host "VisuSYS packaging"
Write-Host "  version : $Version"
Write-Host "  target  : $Target"
Write-Host "  binaries: $BinDir"
Write-Host "  output  : $zip"
if ($dryRun) { Write-Host '  mode    : dry run (-WhatIf)' }

# -------------------------------------------------------------- build -------
if ($Build -and $problems.Count -eq 0) {
    $cargoArgs = @('build', '--release', '--locked', '--target', $Target) + ($appCrates | ForEach-Object { @('-p', $_) })
    if ($PSCmdlet.ShouldProcess("cargo $($cargoArgs -join ' ')", 'Build')) {
        Invoke-Native 'cargo' $cargoArgs
    }
}

$exes = foreach ($e in $exeNames) { Join-Path $BinDir $e }
foreach ($e in $exes) {
    if (-not (Test-Path -LiteralPath $e -PathType Leaf)) {
        if (-not ($Build -and $dryRun)) {
            Stop-Packaging "missing $e. Build first (cargo build --release --target $Target -p visusys-app -p visusys-cli) or pass -Build / -BinDir."
        }
    }
}

$scripts = @(Get-ChildItem -LiteralPath (Join-Path $Root 'integration/codesys') -Filter '*.py' -File -ErrorAction SilentlyContinue)
if ($scripts.Count -eq 0) { Stop-Packaging 'no integration/codesys/*.py scripts found' }
$icons = @('assets/visusys.ico', 'assets/visusys-command.ico') | ForEach-Object { Join-Path $Root $_ }
$docs = @('LICENSE', 'NOTICE.md', 'CHANGELOG.md') | ForEach-Object { Join-Path $Root $_ }
foreach ($f in $icons + $docs) {
    if (-not (Test-Path -LiteralPath $f -PathType Leaf)) { Stop-Packaging "missing $f" }
}

if ($dryRun -and $problems.Count -gt 0) {
    Write-Host ''
    Write-Host "dry run: $($problems.Count) problem(s) would stop a real run:"
    $problems | ForEach-Object { Write-Host "  - $_" }
}

# -------------------------------------------------------------- stage -------
if ($PSCmdlet.ShouldProcess($stage, 'Create staging folder')) {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    New-Item -ItemType Directory -Force -Path (Join-Path $stage 'integration/codesys') | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $stage 'icons') | Out-Null
}
foreach ($e in $exes) {
    if ($PSCmdlet.ShouldProcess($e, "Copy to $stageName/")) { Copy-Item -LiteralPath $e -Destination $stage }
}
foreach ($s in $scripts) {
    if ($PSCmdlet.ShouldProcess($s.FullName, "Copy to $stageName/integration/codesys/")) {
        Copy-Item -LiteralPath $s.FullName -Destination (Join-Path $stage 'integration/codesys')
    }
}
foreach ($i in $icons) {
    if ($PSCmdlet.ShouldProcess($i, "Copy to $stageName/icons/")) { Copy-Item -LiteralPath $i -Destination (Join-Path $stage 'icons') }
}
foreach ($d in $docs) {
    if ($PSCmdlet.ShouldProcess($d, "Copy to $stageName/")) { Copy-Item -LiteralPath $d -Destination $stage }
}

# ----------------------------------------------------- third-party licences -
$licensesOut = Join-Path $stage 'THIRD_PARTY_LICENSES.html'
$haveAbout = [bool](Get-NativeOutput 'cargo' @('about', '--version'))
if ($haveAbout) {
    $aboutArgs = @('about', 'generate', '--workspace', '--manifest-path', (Join-Path $Root 'Cargo.toml'),
        '--config', (Join-Path $Root 'about.toml'), '--output-file', $licensesOut,
        (Join-Path $Root 'scripts/about.hbs'))
    if ($PSCmdlet.ShouldProcess($licensesOut, 'cargo about generate')) {
        Invoke-Native 'cargo' $aboutArgs
    }
} elseif ($RequireLicenses) {
    Stop-Packaging 'cargo-about is not installed (cargo install cargo-about --locked); THIRD_PARTY_LICENSES.html is required'
} else {
    Write-Warning 'cargo-about is not installed: THIRD_PARTY_LICENSES.html is NOT included. Do not publish this archive.'
}

# ------------------------------------------------------------- README -------
$readme = @"
VisuSYS $Version - fast editor for CODESYS 3.5 visualizations
https://github.com/YoSiem/VisuSYS

Requirements
  * Windows 10 or 11, x64.
  * For copy/paste with CODESYS and the IDE button: CODESYS 3.5.22.30 or newer.

Quick start
  1. Unzip this folder anywhere you can write to, for example
     %LOCALAPPDATA%\Programs\VisuSYS. No installer and no admin rights needed.
  2. Start visusys.exe.
     The executables are not code-signed. Windows SmartScreen may show
     "Windows protected your PC": check the SHA-256 checksum published on the
     release page, then choose "More info" > "Run anyway".
  3. Optional - add the VisuSYS command and toolbar button to CODESYS
     (close CODESYS first; everything stays in your user profile):
        visusys-cli.exe codesys install --toolbar
     or use Tools > CODESYS Integration... in the editor.
     Remove it again with:
        visusys-cli.exe codesys uninstall
  4. Copy elements in VisuSYS with Ctrl+C and paste them into a CODESYS
     visualization with Ctrl+V (and the other way round).

Command line
  visusys-cli.exe --help

Contents
  visusys.exe, visusys-cli.exe   the editor and the command-line tool
  integration\codesys\           IronPython scripts that run inside CODESYS
  icons\                         application and command icons
  LICENSE                        MIT licence
  NOTICE.md                      trademarks, interoperability, attributions
  THIRD_PARTY_LICENSES.html      licences of the bundled Rust crates
  CHANGELOG.md                   what changed in this version

CODESYS is a registered trademark of CODESYS GmbH. VisuSYS is an independent
community project and is not affiliated with or endorsed by CODESYS GmbH.
Report problems at https://github.com/YoSiem/VisuSYS/issues
"@
if ($PSCmdlet.ShouldProcess((Join-Path $stage 'README.txt'), 'Write quick start')) {
    # CRLF for Notepad users on older Windows builds
    [System.IO.File]::WriteAllText((Join-Path $stage 'README.txt'), ($readme -replace "`r?`n", "`r`n"), [System.Text.UTF8Encoding]::new($false))
}

# ----------------------------------------------------- zip + checksums ------
if ($PSCmdlet.ShouldProcess($zip, 'Create zip archive')) {
    if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
    # Build the archive entry by entry: Windows PowerShell's ZipFile.CreateFromDirectory
    # writes backslashes into entry names, which other unzip tools reject.
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [System.IO.Compression.ZipFile]::Open($zip, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        $prefix = $stage.TrimEnd('\', '/').Length + 1
        foreach ($file in (Get-ChildItem -LiteralPath $stage -Recurse -File | Sort-Object FullName)) {
            $entry = "$stageName/" + $file.FullName.Substring($prefix).Replace('\', '/')
            [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $file.FullName, $entry,
                [System.IO.Compression.CompressionLevel]::Optimal)
        }
    } finally {
        $archive.Dispose()
    }
}
if ($PSCmdlet.ShouldProcess("$zip.sha256", 'Write SHA-256 checksums')) {
    $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    $line = "$hash  $stageName.zip"
    $utf8 = [System.Text.UTF8Encoding]::new($false)
    [System.IO.File]::WriteAllText("$zip.sha256", "$line`n", $utf8)
    [System.IO.File]::WriteAllText((Join-Path $OutDir 'SHA256SUMS.txt'), "$line`n", $utf8)
    Write-Host "SHA-256 $line"
}

if ($dryRun) {
    if ($problems.Count -gt 0) {
        Write-Host "dry run finished with $($problems.Count) blocking problem(s) (see warnings above)."
    } else {
        Write-Host 'dry run finished: a real run would succeed with these inputs.'
    }
} else {
    Write-Host "done: $zip"
}
