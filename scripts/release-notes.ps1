<#
.SYNOPSIS
    Prints the CHANGELOG.md section of one version (Keep a Changelog format),
    for use as GitHub Release notes.

.PARAMETER Version
    Version with or without the leading "v", e.g. 0.1.0. The section heading
    must look like "## [0.1.0] - 2026-12-24".

.PARAMETER Changelog
    Path to the changelog. Default: CHANGELOG.md in the repository root.

.PARAMETER OutFile
    Write the notes to this file instead of stdout.

.EXAMPLE
    ./scripts/release-notes.ps1 -Version v0.1.0 -OutFile dist/RELEASE_NOTES.md
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Changelog,
    [string]$OutFile
)

Set-StrictMode -Version 3.0
$ErrorActionPreference = 'Stop'

$Version = $Version.TrimStart('v')
if (-not $Changelog) { $Changelog = Join-Path (Split-Path -Parent $PSScriptRoot) 'CHANGELOG.md' }
$lines = [System.IO.File]::ReadAllLines((Resolve-Path -LiteralPath $Changelog).Path)

$start = -1
$end = $lines.Count
$heading = '^##\s+\[' + [regex]::Escape($Version) + '\]'
for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($start -lt 0) {
        if ($lines[$i] -match $heading) { $start = $i + 1 }
    } elseif ($lines[$i] -match '^##\s+\[' -or $lines[$i] -match '^\[[^\]]+\]:\s') {
        $end = $i
        break
    }
}
if ($start -lt 0) {
    throw "release-notes.ps1: CHANGELOG.md has no section '## [$Version]'. Move the [Unreleased] entries to a dated version section before tagging."
}

$body = ($lines[$start..($end - 1)] -join "`n").Trim()
if (-not $body) { throw "release-notes.ps1: the section for $Version is empty" }
$body += "`n`n---`nSee NOTICE.md in the archive for trademark and licence notices. The binaries are not code-signed; verify the SHA-256 checksum before running them.`n"

if ($OutFile) {
    $dir = Split-Path -Parent ([System.IO.Path]::GetFullPath($OutFile))
    if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    [System.IO.File]::WriteAllText([System.IO.Path]::GetFullPath($OutFile), $body, [System.Text.UTF8Encoding]::new($false))
} else {
    $body
}
