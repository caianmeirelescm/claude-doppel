# Shared guards of the Windows spike scripts. Dot-source it.
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

Add-Type -Namespace DoppelSpike -Name Native -MemberDefinition @'
[DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
public static extern int GetCurrentPackageFullName(ref int length, System.Text.StringBuilder name);
[DllImport("shell32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern IntPtr CommandLineToArgvW(string commandLine, out int count);
[DllImport("kernel32.dll")]
public static extern IntPtr LocalFree(IntPtr memory);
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

# The command line split by Windows' own rules, without the executable.
function Split-CommandLine([string]$CommandLine) {
    $count = 0
    $list = [DoppelSpike.Native]::CommandLineToArgvW($CommandLine, [ref]$count)
    if ($list -eq [IntPtr]::Zero) { throw 'CommandLineToArgvW failed.' }
    try {
        for ($i = 1; $i -lt $count; $i++) {
            [Runtime.InteropServices.Marshal]::PtrToStringUni(
                [Runtime.InteropServices.Marshal]::ReadIntPtr($list, $i * [IntPtr]::Size))
        }
    } finally { [void][DoppelSpike.Native]::LocalFree($list) }
}

# Whether this is a main process (no --type) whose whole data folder is $DataDir. Nothing after "--" is a switch, and
# the last --user-data-dir wins, as in Chromium.
function Test-SpikeCommandLine([string]$CommandLine, [string]$DataDir) {
    if (-not $CommandLine) { return $false }
    $found = $null
    foreach ($argument in @(Split-CommandLine $CommandLine)) {
        if ($argument -eq '--') { break }
        if ($argument -like '--type=*') { return $false }
        if ($argument -like '--user-data-dir=*') { $found = $argument.Substring('--user-data-dir='.Length) }
    }
    $null -ne $found -and $found.TrimEnd('\') -eq $DataDir.TrimEnd('\')
}

function Get-SpikeProcess([string]$DataDir) {
    @(Get-CimInstance Win32_Process -Filter "Name='claude.exe'" |
            Where-Object { Test-SpikeCommandLine $_.CommandLine $DataDir })
}

# Registry changes under HKCU that can be undone without touching what others wrote meanwhile.
# $Changes lists, in order, every key created and every value written. A -Shared value (the marker of a protocol) also
# serves whatever others put under its key: it is removed only when no subkey is left there.
function Set-OwnedValue($Changes, [string]$Path, [string]$Name, [string]$Value, [switch]$Shared) {
    $current = ''
    foreach ($part in $Path.Split('\')) {
        $current = if ($current) { "$current\$part" } else { $part }
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($current)
        if ($key) { $key.Dispose(); continue }
        [void]$Changes.Add(@{ Type = 'Key'; Path = $current })
        [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($current).Dispose()
    }
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($Path, $true)
    try {
        $existed = $key.GetValueNames() -contains $Name
        $change = @{ Type = 'Value'; Path = $Path; Name = $Name; Value = $Value; Existed = $existed; Shared = [bool]$Shared }
        if ($existed) {
            $change.Before = $key.GetValue($Name, $null, 'DoNotExpandEnvironmentNames')
            $change.Kind = $key.GetValueKind($Name)
        }
        [void]$Changes.Add($change)
        $key.SetValue($Name, $Value, 'String')
    } finally { $key.Dispose() }
}

# Newest first: our values while they are still ours, then the keys we created, only once empty.
function Undo-OwnedChange($Changes) {
    for ($i = $Changes.Count - 1; $i -ge 0; $i--) {
        $change = $Changes[$i]
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($change.Path, $change.Type -eq 'Value')
        if (-not $key) { continue }
        try {
            if ($change.Type -eq 'Key') {
                $empty = $key.SubKeyCount -eq 0 -and $key.ValueCount -eq 0
            } elseif ($key.GetValue($change.Name, $null, 'DoNotExpandEnvironmentNames') -cne $change.Value) {
                "left alone, not ours any more: $($change.Path) [$($change.Name)]"
            } elseif ($change.Shared -and $key.SubKeyCount -gt 0) {
                "left alone, in use by others: $($change.Path) [$($change.Name)]"
            } elseif ($change.Existed) {
                $key.SetValue($change.Name, $change.Before, $change.Kind)
            } else { $key.DeleteValue($change.Name, $false) }
        } finally { $key.Dispose() }
        if ($change.Type -eq 'Key') {
            # DeleteSubKey refuses a key that has subkeys.
            if ($empty) { [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKey($change.Path, $false) }
            else { "left alone, not empty: $($change.Path)" }
        }
    }
}

function Confirm-Spike([string]$What) {
    Write-Host $What
    if ((Read-Host 'Type YES to continue') -cne 'YES') { throw 'Cancelled.' }
}
