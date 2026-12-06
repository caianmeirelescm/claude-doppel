# Installs "Doppel for Claude" for Windows from the latest GitHub release, for the current user (no administrator).
#
#   irm https://raw.githubusercontent.com/caianmeirelescm/claude-doppel/main/install.ps1 | iex
#
# What it does:
#   1. Looks up the latest release (or the one in DOPPEL_VERSION) on GitHub.
#   2. Downloads the installer of this PC's architecture and SHA256SUMS.txt into a temporary folder.
#   3. Verifies the SHA-256 checksum. Any mismatch stops (nothing is installed).
#   4. Refuses to continue while another run of this script is active or the app is open (it never closes anything).
#   5. Runs the installer silently. Your instances and their data are not part of the app and stay as they are.
#
# The installer is not signed yet: the checksum only protects against a corrupt or truncated download (it comes from
# the same release). Read this script before you run it. Run it in a terminal you opened yourself: inside Claude,
# Windows redirects what is written to AppData.
#
# Environment variables (all optional):
#   DOPPEL_VERSION      Version to install, for example v0.2.0 (default: the latest stable release).
#   DOPPEL_INSTALL_DIR  Folder to install into (default: the one of the installer).
#   DOPPEL_RELEASE_DIR  For testing only: a local folder with the installer and SHA256SUMS.txt.

# In a function, so that a failure is an error and never closes the terminal this was piped into.
function Install-DoppelForClaude {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    Set-StrictMode -Version 2.0
    $repo = 'caianmeirelescm/claude-doppel'

    if ([Environment]::OSVersion.Platform -ne 'Win32NT') { throw 'This script is for Windows. On macOS use install.sh.' }
    if ([Environment]::OSVersion.Version.Build -lt 22000) { throw 'Doppel for Claude needs Windows 11.' }

    # The machine's architecture, also from an emulated PowerShell.
    $machine = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment').PROCESSOR_ARCHITECTURE
    switch ($machine) {
        'AMD64' { $arch = 'x64' }
        'ARM64' { $arch = 'arm64' }
        default { throw "There is no build for this architecture ($machine)." }
    }

    $mutex = New-Object System.Threading.Mutex($false, 'Local\Doppel.Install')
    $owned = $false
    $temp = $null
    try {
        try { $owned = $mutex.WaitOne(0) } catch [System.Threading.AbandonedMutexException] { $owned = $true }
        if (-not $owned) { throw 'Another installation is running. Wait for it and try again. Nothing was changed.' }

        $temp = Join-Path ([IO.Path]::GetTempPath()) ('doppel-install-' + [Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $temp | Out-Null
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

        $local = $env:DOPPEL_RELEASE_DIR
        $tag = $env:DOPPEL_VERSION
        if ($tag) {
            if (-not $tag.StartsWith('v')) { $tag = "v$tag" }
        } elseif ($local) {
            throw 'DOPPEL_RELEASE_DIR needs DOPPEL_VERSION.'
        } else {
            Write-Host 'Looking up the latest release...'
            $tag = (Invoke-RestMethod -UseBasicParsing "https://api.github.com/repos/$repo/releases/latest").tag_name
        }
        if ($tag -notmatch '^v[0-9]+\.[0-9]+\.[0-9]+([.+-][0-9A-Za-z.+-]*)?$') { throw "Not a valid version tag: $tag" }
        $version = $tag.Substring(1)

        $asset = "Doppel-for-Claude_${version}_${arch}-setup.exe"
        foreach ($name in $asset, 'SHA256SUMS.txt') {
            $to = Join-Path $temp $name
            if ($local) {
                $from = Join-Path $local $name
                if (-not (Test-Path -LiteralPath $from -PathType Leaf)) { throw "Missing $from" }
                Copy-Item -LiteralPath $from -Destination $to
            } else {
                Write-Host "Downloading $name..."
                $url = "https://github.com/$repo/releases/download/$tag/$name"
                try { Invoke-WebRequest -UseBasicParsing $url -OutFile $to } catch {
                    throw "Could not download $url. Does the release $tag have this file? ($($_.Exception.Message))"
                }
            }
        }

        Write-Host 'Verifying the SHA-256 checksum...'
        $found = @()
        foreach ($line in Get-Content -LiteralPath (Join-Path $temp 'SHA256SUMS.txt')) {
            $parts = $line.Trim() -split '\s+', 2
            if ($parts.Count -eq 2 -and $parts[1].TrimStart('*') -eq $asset) { $found += $parts[0] }
        }
        if ($found.Count -ne 1) { throw "SHA256SUMS.txt must list $asset exactly once. Nothing was installed." }
        if ($found[0] -notmatch '^[0-9a-fA-F]{64}$') { throw "SHA256SUMS.txt has a malformed entry for $asset. Nothing was installed." }
        $setup = Join-Path $temp $asset
        if ((Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash -ne $found[0]) {
            throw "The checksum of $asset does not match. The download is corrupt or was modified. Nothing was installed."
        }
        Write-Host 'Checksum OK.'

        # The launchers of open instances are another program and may keep running.
        if (Get-Process -Name 'doppel-app' -ErrorAction SilentlyContinue) {
            throw 'Doppel for Claude is open. Close it and run this again. Nothing was changed.'
        }

        Write-Host "Installing Doppel for Claude $version..."
        $arguments = '/S'
        # NSIS: the folder comes last and is never quoted.
        if ($env:DOPPEL_INSTALL_DIR) { $arguments += " /D=$($env:DOPPEL_INSTALL_DIR)" }
        $process = Start-Process -FilePath $setup -ArgumentList $arguments -Wait -PassThru
        if ($process.ExitCode -ne 0) { throw "The installer failed (exit code $($process.ExitCode))." }

        Write-Host ''
        Write-Host "Installed Doppel for Claude $version. Open it from the Start menu."
        Write-Host 'It needs the official Claude Desktop app: https://claude.ai/download'
    } finally {
        if ($temp -and (Test-Path -LiteralPath $temp)) {
            Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
        }
        if ($owned) { $mutex.ReleaseMutex() }
        $mutex.Dispose()
    }
}

Install-DoppelForClaude
