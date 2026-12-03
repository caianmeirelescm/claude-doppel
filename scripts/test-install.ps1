# Tests install.ps1 against a fake installer in temporary folders: no network, nothing is installed.
# Windows PowerShell 5.1:  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\test-install.ps1
$ErrorActionPreference = 'Stop'
$install = Join-Path (Split-Path -Parent $PSScriptRoot) 'install.ps1'
$work = Join-Path ([IO.Path]::GetTempPath()) ('doppel install test ' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
$failures = 0

function Check([string]$what, [bool]$good) {
    if ($good) { Write-Host "  ok   $what" } else { Write-Host "  FAIL $what"; $script:failures++ }
}

# The fake writes its arguments next to the marker it was told about, and ends with the code it was told.
$source = @'
public static class Setup {
    public static int Main(string[] args) {
        System.IO.File.WriteAllText(System.Environment.GetEnvironmentVariable("FAKE_SETUP_MARKER"), System.Environment.CommandLine);
        return int.Parse(System.Environment.GetEnvironmentVariable("FAKE_SETUP_CODE"));
    }
}
'@
$machine = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment').PROCESSOR_ARCHITECTURE
$arch = if ($machine -eq 'ARM64') { 'arm64' } else { 'x64' }
$asset = "Doppel-for-Claude_1.2.3_$arch-setup.exe"
$release = Join-Path $work 'release'
New-Item -ItemType Directory -Path $release | Out-Null
$setup = Join-Path $release $asset
$sums = Join-Path $release 'SHA256SUMS.txt'
$marker = Join-Path $work 'marker.txt'

# Runs install.ps1 in a process of its own; returns whether it succeeded.
function Run {
    if (Test-Path -LiteralPath $marker) { Remove-Item -LiteralPath $marker }
    $script = "try { . '$install' } catch { [Console]::Error.WriteLine(`$_); exit 1 }; exit 0"
    $old = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    powershell -NoProfile -ExecutionPolicy Bypass -Command $script *> (Join-Path $work 'log.txt')
    $ErrorActionPreference = $old
    return $LASTEXITCODE -eq 0
}

try {
    Add-Type -TypeDefinition $source -OutputAssembly $setup -OutputType ConsoleApplication
    $hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLower()
    $good = "$hash  $asset"
    $env:DOPPEL_RELEASE_DIR = $release
    $env:DOPPEL_VERSION = '1.2.3'
    $env:DOPPEL_INSTALL_DIR = Join-Path $work 'the app'
    $env:FAKE_SETUP_MARKER = $marker
    $env:FAKE_SETUP_CODE = '0'

    Write-Host 'install.ps1'
    Set-Content -LiteralPath $sums -Value @(('0' * 64 + '  other.exe'), $good)
    Check 'installs' (Run)
    $line = if (Test-Path -LiteralPath $marker) { (Get-Content -Raw -LiteralPath $marker).TrimEnd() } else { '' }
    Check 'runs silently, with the folder last and unquoted' ($line.EndsWith("/S /D=$($env:DOPPEL_INSTALL_DIR)"))

    $env:FAKE_SETUP_CODE = '2'
    Check 'a failed installer is an error' (-not (Run))
    $env:FAKE_SETUP_CODE = '0'

    foreach ($case in @(
            @('a wrong checksum', @(('0' * 64) + "  $asset")),
            @('a missing entry', @(('0' * 64) + '  other.exe')),
            @('a malformed entry', @("nothex  $asset")),
            @('a double entry', @($good, $good)))) {
        Set-Content -LiteralPath $sums -Value $case[1]
        Check "$($case[0]) is refused" (-not (Run))
        Check "$($case[0]): nothing ran" (-not (Test-Path -LiteralPath $marker))
    }

    Set-Content -LiteralPath $sums -Value $good
    foreach ($bad in 'v1', '1.2.3/../x', '9.9.9') {
        $env:DOPPEL_VERSION = $bad
        Check "version $bad is refused" (-not (Run))
        Check "version ${bad}: nothing ran" (-not (Test-Path -LiteralPath $marker))
    }
    $env:DOPPEL_VERSION = 'v1.2.3'

    $mutex = New-Object System.Threading.Mutex($true, 'Local\Doppel.Install')
    try {
        Check 'a second installation is refused' (-not (Run))
        Check 'second installation: nothing ran' (-not (Test-Path -LiteralPath $marker))
    } finally {
        $mutex.ReleaseMutex()
        $mutex.Dispose()
    }
    Check 'installs again afterwards' (Run)
    $left = @(Get-ChildItem -LiteralPath ([IO.Path]::GetTempPath()) -Filter 'doppel-install-*')
    Check 'no temporary folder is left' ($left.Count -eq 0)
} finally {
    foreach ($name in 'DOPPEL_RELEASE_DIR', 'DOPPEL_VERSION', 'DOPPEL_INSTALL_DIR', 'FAKE_SETUP_MARKER', 'FAKE_SETUP_CODE') {
        Remove-Item "Env:$name" -ErrorAction SilentlyContinue
    }
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
if ($failures -gt 0) { Write-Host "$failures checks failed."; exit 1 }
Write-Host 'All checks passed.'
