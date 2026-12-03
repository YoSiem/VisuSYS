<#
.SYNOPSIS
    Fails when files that are (or would be) tracked by git contain personal data
    or local machine details.

.DESCRIPTION
    Scans every file git would track (`git ls-files --cached --others
    --exclude-standard`; falls back to a directory walk without git) for:

      user-path    Windows profile paths such as C:\Users\<name> (also with
                   doubled backslashes or forward slashes) and /home/<name>
      scratch-path absolute temp / scratch / agent workspace paths
      email        e-mail addresses
      unc-path     \\machine\share paths
      local-name   the current user name, machine name, user domain and git
                   user.email of the machine running the check
      term         extra private terms (customer or project names) passed with
                   -Terms or the VISUSYS_HYGIENE_TERMS environment variable
                   (semicolon-separated). Keep those terms out of the repository:
                   set them locally or as a CI secret.

    Every file is searched as UTF-8 text. Files that contain NUL bytes are also
    searched as Latin-1 (raw bytes) and as UTF-16LE at both byte alignments;
    UTF-16 files with a BOM are decoded as UTF-16. *.gz files are decompressed
    first. Text findings are reported as file:line, binary ones as file@0xOFFSET.

    Suppress false positives in scripts/hygiene-allow.txt (see that file).

.PARAMETER Root
    Repository root. Defaults to the parent of this script's directory.

.PARAMETER AllowList
    Allow-list file. Defaults to scripts/hygiene-allow.txt below Root.

.PARAMETER Terms
    Additional private terms to search for (case-insensitive, literal).

.PARAMETER NoLocalNames
    Do not search for the current user/machine name (used in CI, where they
    are the runner's names).

.EXAMPLE
    pwsh scripts/check-hygiene.ps1
.EXAMPLE
    $env:VISUSYS_HYGIENE_TERMS = 'AcmeCorp;Project Falcon'; ./scripts/check-hygiene.ps1
#>
[CmdletBinding()]
param(
    [string]$Root,
    [string]$AllowList,
    [string[]]$Terms = @(),
    [switch]$NoLocalNames
)

Set-StrictMode -Version 3.0
$ErrorActionPreference = 'Stop'

if (-not $Root) { $Root = Split-Path -Parent $PSScriptRoot }
$Root = (Resolve-Path -LiteralPath $Root).Path
if (-not $AllowList) { $AllowList = Join-Path $Root 'scripts/hygiene-allow.txt' }

# ---------------------------------------------------------------- rules -----
# Placeholder user names that are fine in docs and tests.
$placeholders = 'x|user|username|name|you|me|someone|public|default|all users|example|runneradmin|<[^>\\/]*>|%[^%\\/]+%|\{[^}\\/]*\}|\$\{?\w+\}?|\.\.\.|' + [char]0x2026
$sep = '(?:\\{1,2}|/)'

$rules = [System.Collections.Generic.List[object]]::new()
function Add-Rule([string]$Id, [string]$Pattern) {
    $rules.Add([pscustomobject]@{
        Id    = $Id
        Regex = [regex]::new($Pattern, 'IgnoreCase, CultureInvariant')
    })
}

Add-Rule 'user-path' ("(?<![A-Za-z0-9])[A-Z]:$sep(?:Users|Documents and Settings)$sep(?!(?:$placeholders)(?:\\|/|`"|'|``|\s|$))[^\\/\s`"'<>|*?:]+")
Add-Rule 'user-path' ("(?<![\w.~-])/(?:home|Users)/(?!(?:$placeholders|runner|shared)(?:/|`"|'|``|\s|$))[A-Za-z][\w.-]*")
Add-Rule 'scratch-path' ("scratch-workspaces|AppData$sep(?:Local|Roaming)$sep(?:Temp|Claude)\b|(?<![A-Za-z0-9])[A-Z]:$sep(?:Temp|tmp)$sep[\w.-]+")
Add-Rule 'email' '(?<![\w.%+-])[A-Za-z0-9][A-Za-z0-9._%+-]*@[A-Za-z0-9](?:[A-Za-z0-9-]*[A-Za-z0-9])?(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}\b'
Add-Rule 'unc-path' '(?<![\w\\:/"''`])\\\\(?![?.]\\)[A-Za-z][\w.-]{1,62}\\[\w$.-]+'

$localTerms = [System.Collections.Generic.List[string]]::new()
if (-not $NoLocalNames) {
    foreach ($v in @($env:USERNAME, $env:COMPUTERNAME, $env:USERDOMAIN)) {
        if ($v -and $v.Length -ge 3 -and $v -notmatch '^(?i:workgroup|user|admin|runner|runneradmin|builtin)$') {
            $localTerms.Add($v)
        }
    }
    try {
        $gitMail = (& git -C $Root config user.email 2>$null)
        if ($LASTEXITCODE -eq 0 -and $gitMail) { $localTerms.Add($gitMail.Trim()) }
    } catch { }
}
foreach ($t in ($localTerms | Sort-Object -Unique)) {
    Add-Rule 'local-name' ('(?<![A-Za-z0-9])' + [regex]::Escape($t) + '(?![A-Za-z0-9])')
}

$allTerms = @($Terms)
if ($env:VISUSYS_HYGIENE_TERMS) { $allTerms += $env:VISUSYS_HYGIENE_TERMS -split ';' }
foreach ($t in $allTerms) {
    $t = $t.Trim()
    if ($t) { Add-Rule 'term' ('(?<![A-Za-z0-9])' + [regex]::Escape($t) + '(?![A-Za-z0-9])') }
}

# ----------------------------------------------------------- allow-list -----
# Line format:   <regex>                    suppress matches of <regex> anywhere
#                <path-glob> :: <regex>     only in files matching <path-glob>
# The regex is matched against the matched text (case-insensitive).
$allow = [System.Collections.Generic.List[object]]::new()
if (Test-Path -LiteralPath $AllowList) {
    foreach ($line in [System.IO.File]::ReadAllLines($AllowList)) {
        $l = $line.Trim()
        if (-not $l -or $l.StartsWith('#')) { continue }
        $glob = '*'
        $pat = $l
        $i = $l.IndexOf(' :: ')
        if ($i -ge 0) { $glob = $l.Substring(0, $i).Trim(); $pat = $l.Substring($i + 4).Trim() }
        $allow.Add([pscustomobject]@{
            Glob  = $glob
            Regex = [regex]::new($pat, 'IgnoreCase, CultureInvariant')
        })
    }
}
function Test-Allowed([string]$Path, [string]$Text) {
    foreach ($a in $allow) {
        if (($Path -like $a.Glob) -and $a.Regex.IsMatch($Text)) { return $true }
    }
    return $false
}

# ---------------------------------------------------------------- files -----
function Get-CandidateFiles {
    $git = Get-Command git -ErrorAction SilentlyContinue
    if ($git -and (Test-Path -LiteralPath (Join-Path $Root '.git'))) {
        $out = & git -C $Root -c core.quotepath=off ls-files -z --cached --others --exclude-standard
        if ($LASTEXITCODE -ne 0) { throw 'git ls-files failed' }
        return @(($out -join "`n") -split "`0" | Where-Object { $_ } | Sort-Object -Unique)
    }
    Write-Warning 'git not available: scanning the directory tree (target/ and .git/ excluded)'
    $prefix = $Root.TrimEnd('\', '/').Length + 1
    return @(Get-ChildItem -LiteralPath $Root -Recurse -File -Force |
        Where-Object { $_.FullName -notmatch '[\\/](\.git|target)[\\/]' } |
        ForEach-Object { $_.FullName.Substring($prefix).Replace('\', '/') })
}

# ------------------------------------------------------------- scanning -----
$utf8 = [System.Text.UTF8Encoding]::new($false, $false)
$latin1 = [System.Text.Encoding]::GetEncoding(28591)
$utf16 = [System.Text.UnicodeEncoding]::new($false, $false, $false)
$findings = [System.Collections.Generic.List[object]]::new()

function Get-LineStarts([string]$Text) {
    $starts = [System.Collections.Generic.List[int]]::new()
    $starts.Add(0)
    $i = $Text.IndexOf("`n")
    while ($i -ge 0) { $starts.Add($i + 1); $i = $Text.IndexOf("`n", $i + 1) }
    return , $starts.ToArray()
}

function Search-View([string]$Path, [string]$Text, [string]$Kind, [int]$Scale, [int]$Shift) {
    # Kind: 'text' (report lines) or an encoding label (report byte offsets).
    $lineStarts = $null
    foreach ($r in $rules) {
        foreach ($m in $r.Regex.Matches($Text)) {
            $hit = $m.Value
            if (Test-Allowed $Path $hit) { continue }
            if ($Kind -eq 'text') {
                if ($null -eq $lineStarts) { $lineStarts = Get-LineStarts $Text }
                $idx = [Array]::BinarySearch($lineStarts, $m.Index)
                if ($idx -lt 0) { $idx = (-bnot $idx) - 1 }
                $where = "${Path}:$($idx + 1)"
            } else {
                $where = '{0}@0x{1:X} ({2})' -f $Path, ($m.Index * $Scale + $Shift), $Kind
            }
            $findings.Add([pscustomobject]@{ Where = $where; Rule = $r.Id; Text = $hit })
        }
    }
}

function Expand-Gzip([byte[]]$Bytes) {
    $in = [System.IO.MemoryStream]::new($Bytes)
    $gz = [System.IO.Compression.GZipStream]::new($in, [System.IO.Compression.CompressionMode]::Decompress)
    $out = [System.IO.MemoryStream]::new()
    try { $gz.CopyTo($out); return , $out.ToArray() } finally { $gz.Dispose(); $in.Dispose(); $out.Dispose() }
}

$files = Get-CandidateFiles
$scanned = 0
foreach ($rel in $files) {
    $full = Join-Path $Root $rel
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) { continue }   # deleted in work tree
    $bytes = [System.IO.File]::ReadAllBytes($full)
    $label = $rel
    if ($rel -match '\.gz$' -and $bytes.Length -ge 2 -and $bytes[0] -eq 0x1F -and $bytes[1] -eq 0x8B) {
        try { $bytes = Expand-Gzip $bytes; $label = "$rel (gunzipped)" }
        catch { Write-Warning "${rel}: cannot decompress: $_" }
    }
    $scanned++

    $bomUtf16 = $bytes.Length -ge 2 -and $bytes[0] -eq 0xFF -and $bytes[1] -eq 0xFE
    $hasNul = [Array]::IndexOf($bytes, [byte]0) -ge 0

    if ($bomUtf16) {
        Search-View $label $utf16.GetString($bytes, 2, $bytes.Length - 2) 'text' 1 0
        continue
    }
    Search-View $label $utf8.GetString($bytes) 'text' 1 0
    if ($hasNul) {
        Search-View $label $latin1.GetString($bytes) 'latin1' 1 0
        if ($bytes.Length -ge 2) {
            Search-View $label $utf16.GetString($bytes, 0, $bytes.Length - ($bytes.Length % 2)) 'utf16le' 2 0
            Search-View $label $utf16.GetString($bytes, 1, ($bytes.Length - 1) - (($bytes.Length - 1) % 2)) 'utf16le+1' 2 1
        }
    }
}

# Binary files are searched twice (UTF-8 and Latin-1) and report the same
# ASCII string twice; keep one finding per place, rule and text.
$unique = $findings | Sort-Object Where, Rule, Text -Unique

Write-Host "hygiene: scanned $scanned files, $($rules.Count) rules, $($allow.Count) allow-list entries"
if ($unique) {
    foreach ($f in $unique) {
        Write-Host ("{0}: [{1}] {2}" -f $f.Where, $f.Rule, $f.Text)
    }
    Write-Host "hygiene: $(@($unique).Count) finding(s). Remove the data, or add a justified entry to scripts/hygiene-allow.txt."
    if ($env:GITHUB_ACTIONS -eq 'true') {
        foreach ($f in $unique) { Write-Host "::error title=hygiene ($($f.Rule))::$($f.Where)" }
    }
    exit 1
}
Write-Host 'hygiene: clean'
exit 0
