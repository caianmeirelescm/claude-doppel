# S9: does a per-user claude:// command beat the MSIX handler? Uses a harmless, non-login link.
# Seen from outside the package, HKCU\Software\Classes\claude may lack its command: the one Claude rewrites lives in
# the package's virtual registry. The test adds what is missing and afterwards undoes only its own values, while they
# are still ours, and the keys it created, once empty. The protocol marker stays if another handler took over.
. (Join-Path $PSScriptRoot 'win-common.ps1')
Assert-OutsidePackage
$root = 'Software\Classes\claude'
$marker = Join-Path $env:TEMP ('doppel-spike-' + [guid]::NewGuid() + '.txt')
# The command ignores the link, so nothing from it is stored.
$ours = "`"$env:SystemRoot\System32\cmd.exe`" /d /c echo hit> `"$marker`""

Confirm-Spike 'Temporarily set the per-user claude:// command'
$changes = New-Object System.Collections.ArrayList
try {
    if (-not (Test-Path "HKCU:\$root")) {
        Set-OwnedValue $changes $root '' 'URL:claude' -Shared
        Set-OwnedValue $changes $root 'URL Protocol' '' -Shared
    }
    Set-OwnedValue $changes "$root\shell\open\command" '' $ours
    Start-Process 'claude://doppel-spike'
    Start-Sleep -Seconds 5
    "our handler won: $(Test-Path -LiteralPath $marker)"
} finally {
    Undo-OwnedChange $changes
    Remove-Item -LiteralPath $marker -ErrorAction SilentlyContinue
}
