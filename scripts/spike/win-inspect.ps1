# Read-only facts: package, alias, icon assets and package identity of this terminal (S12, S13).
# Starts nothing and writes nothing outside PowerShell's own temporary files.
. (Join-Path $PSScriptRoot 'win-common.ps1')

$package = Get-ClaudePackage
$alias = Join-Path $env:LOCALAPPDATA "Microsoft\WindowsApps\$($package.PackageFamilyName)\claude-desktop.exe"
$own = Get-OwnPackage
Add-Type -AssemblyName System.Drawing
$icons = foreach ($name in 'Square44x44Logo.targetsize-256.png', 'Square310x310Logo.scale-400.png') {
    $path = Join-Path $package.InstallLocation "assets\$name"
    if (Test-Path -LiteralPath $path) {
        $image = [System.Drawing.Image]::FromFile($path)
        try { "$name $($image.Width)x$($image.Height)" } finally { $image.Dispose() }
    } else { "$name missing" }
}
$aliasState = try { [IO.File]::GetAttributes($alias).ToString() } catch { 'missing' }
$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
[pscustomobject]@{
    Windows       = [Environment]::OSVersion.Version.ToString()
    Family        = $package.PackageFamilyName
    Version       = $package.Version
    Architecture  = $package.Architecture
    Alias         = $aliasState
    Icons         = $icons -join '; '
    OwnPackage    = $(if ($own) { $own } else { 'none' })
    Virtualized   = Test-VirtualizedAppData
    Elevated      = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    CoworkService = $(Get-Service CoworkVMService -ErrorAction SilentlyContinue | ForEach-Object { $_.Status })
} | Format-List
