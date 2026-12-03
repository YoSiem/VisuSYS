<#
.SYNOPSIS
    Puts Microsoft's WARP software rasteriser (d3d10warp.dll) next to the test
    binaries so wgpu-based UI snapshot tests run on GPU-less machines.

.DESCRIPTION
    Same approach as wgpu's own CI (xtask install-warp): download the
    Microsoft.Direct3D.WARP NuGet package from nuget.org, extract
    build/native/bin/x64/d3d10warp.dll and copy it into <TargetDir> and
    <TargetDir>/deps, where cargo puts test executables. A warp.txt file
    records the installed version so repeated runs skip the download.

    In CI this step must run AFTER Swatinem/rust-cache, because the cache
    restore overwrites the target directory.

.PARAMETER TargetDir
    Cargo profile output folder, e.g. target/debug. Default: target/debug
    below CARGO_TARGET_DIR or the repository root.

.PARAMETER Version
    Microsoft.Direct3D.WARP package version (matches wgpu's CI).
#>
[CmdletBinding()]
param(
    [string]$TargetDir,
    [string]$Version = '1.0.20'
)

Set-StrictMode -Version 3.0
$ErrorActionPreference = 'Stop'

if (-not $TargetDir) {
    $base = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path (Split-Path -Parent $PSScriptRoot) 'target' }
    $TargetDir = Join-Path $base 'debug'
}
$TargetDir = [System.IO.Path]::GetFullPath($TargetDir)
$stamp = Join-Path $TargetDir 'warp.txt'
if ((Test-Path -LiteralPath $stamp) -and ((Get-Content -LiteralPath $stamp -Raw).Trim() -eq $Version)) {
    Write-Host "WARP $Version already installed in $TargetDir"
    exit 0
}

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) "visusys-warp-$Version"
if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
$pkg = Join-Path $tmp 'warp.zip'
$url = "https://www.nuget.org/api/v2/package/Microsoft.Direct3D.WARP/$Version"

Write-Host "Downloading $url"
& curl.exe -L --fail --retry 5 --retry-all-errors -o $pkg $url
if ($LASTEXITCODE -ne 0) { throw "download of WARP $Version failed" }

& tar.exe -xf $pkg -C $tmp 'build/native/bin/x64/d3d10warp.dll'
if ($LASTEXITCODE -ne 0) { throw 'extracting d3d10warp.dll failed' }
$dll = Join-Path $tmp 'build/native/bin/x64/d3d10warp.dll'

foreach ($dir in @($TargetDir, (Join-Path $TargetDir 'deps'))) {
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Copy-Item -LiteralPath $dll -Destination (Join-Path $dir 'd3d10warp.dll') -Force
    Write-Host "WARP $Version -> $dir"
}
Set-Content -LiteralPath $stamp -Value $Version -Encoding ascii
Remove-Item -LiteralPath $tmp -Recurse -Force
