# S1, S2, S4, S6: start Claude on a throwaway profile and report where its files land.
# Run from an Explorer-started terminal. The official app may stay open.
param(
    [Parameter(Mandatory)][ValidateSet('Alias', 'Direct')][string]$Via,
    [Parameter(Mandatory)][ValidateSet('ClaudeData', 'Roaming')][string]$Root,
    [switch]$PreCreate
)
. (Join-Path $PSScriptRoot 'win-common.ps1')
Assert-OutsidePackage
$package = Get-ClaudePackage
$dataDir = Get-SpikeDir $Root
if (@(Get-SpikeProcess $dataDir).Count) { throw 'The spike profile is already open.' }
$exe = if ($Via -eq 'Alias') {
    Join-Path $env:LOCALAPPDATA "Microsoft\WindowsApps\$($package.PackageFamilyName)\claude-desktop.exe"
} else { Join-Path $package.InstallLocation 'app\Claude.exe' }

Confirm-Spike "Start $exe on $dataDir"
if ($PreCreate) { New-Item -ItemType Directory -Force $dataDir | Out-Null }
# Through a hidden console: Claude attaches to its parent's, and Ctrl+C in this terminal would end it.
Start-Process -FilePath "$env:SystemRoot\System32\cmd.exe" -WindowStyle Hidden -ArgumentList "/d /c start `"`" `"$exe`" `"--user-data-dir=$dataDir`""
Start-Sleep -Seconds 20

$cache = Join-Path $env:LOCALAPPDATA "Packages\$($package.PackageFamilyName)\LocalCache"
$physical = if ($Root -eq 'ClaudeData') { Join-Path $cache 'Local\Claude-Data\Doppel-spike' }
else { Join-Path $cache 'Roaming\Doppel-spike' }
"main processes: $(@(Get-SpikeProcess $dataDir).Count)"
foreach ($dir in $dataDir, $physical) {
    "entries=$(@(Get-ChildItem -LiteralPath $dir -Force -ErrorAction SilentlyContinue).Count) $dir"
    $lock = Join-Path $dir 'lockfile'
    if (-not (Test-Path -LiteralPath $lock)) { '  lockfile absent'; continue }
    try {
        [IO.File]::Open($lock, 'Open', 'ReadWrite', 'None').Dispose()
        '  lockfile free'
    } catch [IO.IOException] { '  lockfile in use' }
}

# S4: only lines about the spike profile, or rejected names.
$log = Join-Path $env:ProgramData 'Claude\Logs\cowork-service.log'
if (Test-Path -LiteralPath $log) {
    Select-String -LiteralPath $log -Pattern 'Doppel-spike', 'invalid userData' |
        Select-Object -Last 5 | ForEach-Object { $_.Line -replace 'S-1-[\d-]+', '<sid>' }
}
