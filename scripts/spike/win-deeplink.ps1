# S9: does a per-user claude:// command beat the MSIX handler? Uses a harmless, non-login link.
# Seen from outside the package, HKCU\Software\Classes\claude may lack its command: the one Claude rewrites lives in
# the package's virtual registry. Then the test creates it and removes afterwards exactly what it created; otherwise it
# replaces the command and puts the previous one back. Either way only a value that is still ours is touched.
. (Join-Path $PSScriptRoot 'win-common.ps1')
Assert-OutsidePackage
$root = 'HKCU:\Software\Classes\claude'
$path = "$root\shell\open\command"
$marker = Join-Path $env:TEMP ('doppel-spike-' + [guid]::NewGuid() + '.txt')
# The command ignores the link, so nothing from it is stored.
$ours = "`"$env:SystemRoot\System32\cmd.exe`" /d /c echo hit> `"$marker`""

# The highest key we create, removed afterwards with what is under it. A claude key without "shell" (only its
# URL Protocol marker) gets just the shell subtree.
$created = if (-not (Test-Path $root)) { $root }
elseif (-not (Test-Path "$root\shell")) { "$root\shell" }
if (-not $created) {
    if (-not (Test-Path $path)) { throw 'A claude shell key exists without an open command; left alone.' }
    $key = Get-Item $path
    $before = $key.GetValue('', $null, 'DoNotExpandEnvironmentNames')
    $kind = $key.GetValueKind('')
}
"key to create: $(if ($created) { $created -replace '^HKCU:\\Software\\Classes\\', '' } else { 'none, replacing the command' })"

Confirm-Spike 'Temporarily set the per-user claude:// command'
try {
    if ($created) {
        New-Item -Path $path -Force | Out-Null
        if ($created -eq $root) {
            Set-ItemProperty -Path $root -Name '(default)' -Value 'URL:claude'
            Set-ItemProperty -Path $root -Name 'URL Protocol' -Value ''
        }
    }
    Set-ItemProperty -Path $path -Name '(default)' -Value $ours -Type String
    Start-Process 'claude://doppel-spike'
    Start-Sleep -Seconds 5
    "our handler won: $(Test-Path -LiteralPath $marker)"
} finally {
    $current = if (Test-Path $path) { (Get-Item $path).GetValue('') }
    if ($current -cne $ours) { 'the command is not ours any more; left alone' }
    elseif ($created) { Remove-Item -LiteralPath $created -Recurse; 'removed the key we created' }
    else { Set-ItemProperty -Path $path -Name '(default)' -Value $before -Type $kind; 'restored' }
    Remove-Item -LiteralPath $marker -ErrorAction SilentlyContinue
}
