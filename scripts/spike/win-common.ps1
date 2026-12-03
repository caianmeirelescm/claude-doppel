# Shared guards of the Windows spike scripts. Dot-source it.
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

Add-Type -Namespace DoppelSpike -Name Native -MemberDefinition @'
[DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
public static extern int GetCurrentPackageFullName(ref int length, System.Text.StringBuilder name);
'@

# $null when this process has no package identity.
function Get-OwnPackage {
    $length = 0
    $code = [DoppelSpike.Native]::GetCurrentPackageFullName([ref]$length, $null)
    if ($code -eq 15700) { return $null } # APPMODEL_ERROR_NO_PACKAGE
    if ($code -ne 122) { throw "GetCurrentPackageFullName failed: $code" } # ERROR_INSUFFICIENT_BUFFER
    $name = New-Object System.Text.StringBuilder $length
    $code = [DoppelSpike.Native]::GetCurrentPackageFullName([ref]$length, $name)
    if ($code -ne 0) { throw "GetCurrentPackageFullName failed: $code" }
    $name.ToString()
}

# Whether this process sees a package's private copy in place of the real AppData. A child of Claude Desktop does,
# even though it has no package identity, so the identity alone proves nothing.
function Test-VirtualizedAppData {
    foreach ($cache in Get-ChildItem -Path (Join-Path $env:LOCALAPPDATA 'Packages\*Claude*_*\LocalCache\Roaming') -Directory -Force -ErrorAction SilentlyContinue | ForEach-Object { $_.GetDirectories() }) {
        $seen = Join-Path $env:APPDATA $cache.Name
        if (-not (Test-Path -LiteralPath $seen)) { continue }
        # The same file ID at both paths: one folder, seen through the redirection.
        $ids = foreach ($path in $seen, $cache.FullName) {
            $out = fsutil.exe file queryfileid $path
            if ($LASTEXITCODE -ne 0) { throw "Cannot read the file ID of $path" }
            [regex]::Match("$out", '0x[0-9a-fA-F]+').Value
        }
        if ($ids[0] -and $ids[0] -eq $ids[1]) { return $true }
    }
    $false
}

function Assert-OutsidePackage {
    $package = Get-OwnPackage
    if ($package) { throw "This terminal runs inside $package. Open one from Explorer." }
    if (Test-VirtualizedAppData) { throw 'This terminal sees a virtualized AppData. Open one from Explorer.' }
}

function Get-ClaudePackage {
    $packages = @(Get-AppxPackage | Where-Object {
            $_.PackageFamilyName -in 'Claude_pzs8sxrjxfjjc', 'AnthropicPBC.Claude_fnn82j28hfe8t'
        })
    if ($packages.Count -ne 1) { throw "Expected exactly one Claude package, found $($packages.Count)." }
    $packages[0]
}

# Where the throwaway profile lives. No other folder is ever used.
function Get-SpikeDir([ValidateSet('ClaudeData', 'Roaming')][string]$Root) {
    if ($Root -eq 'ClaudeData') { Join-Path $env:LOCALAPPDATA 'Claude-Data\Doppel-spike' }
    else { Join-Path $env:APPDATA 'Doppel-spike' }
}

# Main processes (no --type=) started with exactly this data folder.
function Get-SpikeProcess([string]$DataDir) {
    $pattern = '--user-data-dir="?' + [regex]::Escape($DataDir) + '("|\s|$)'
    @(Get-CimInstance Win32_Process -Filter "Name='claude.exe'" | Where-Object {
            $_.CommandLine -and $_.CommandLine -notmatch '--type=' -and $_.CommandLine -match $pattern
        })
}

function Confirm-Spike([string]$What) {
    Write-Host $What
    if ((Read-Host 'Type YES to continue') -cne 'YES') { throw 'Cancelled.' }
}
