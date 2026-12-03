# Tests of win-common.ps1: no Claude, no claude:// key. The registry cases use one throwaway key of their own.
. (Join-Path $PSScriptRoot 'win-common.ps1')
$script:failed = 0
function Assert-Equal($Expected, $Actual, [string]$What) {
    if ($Expected -cne $Actual) { $script:failed++; "FAIL $What (expected '$Expected', got '$Actual')" } else { "ok   $What" }
}

$dir = 'C:\Profiles\Doppel-spike'
$cases = @(
    @($true, "claude.exe --user-data-dir=$dir"),
    @($true, "claude.exe `"--user-data-dir=$dir`""),
    @($true, "claude.exe --user-data-dir=`"$dir`" --flag"),
    @($true, "claude.exe `"--user-data-dir=$dir\\`""),
    @($true, "claude.exe --user-data-dir=C:\Other --user-data-dir=$dir"),
    @($false, "claude.exe `"--user-data-dir=$dir backup`""),
    @($false, "claude.exe --user-data-dir=`"$dir backup`""),
    @($false, "claude.exe --user-data-dir=${dir}2"),
    @($false, "claude.exe -- --user-data-dir=$dir"),
    @($false, "claude.exe --type=renderer --user-data-dir=$dir"),
    @($false, "claude.exe --user-data-dir=$dir --user-data-dir=C:\Other"),
    @($false, "claude.exe --note=`"x --user-data-dir=$dir`""),
    @($false, 'claude.exe'),
    @($false, '')
)
foreach ($case in $cases) { Assert-Equal $case[0] (Test-SpikeCommandLine $case[1] $dir) "[$($case[1])]" }

$name = 'DoppelSpikeTest-' + [guid]::NewGuid()
$base = "Software\$name"
$command = "$base\claude\shell\open\command"
try {
    # Everything ours: nothing stays.
    $changes = New-Object System.Collections.ArrayList
    Set-OwnedValue $changes "$base\claude" 'URL Protocol' '' -Shared
    Set-OwnedValue $changes $command '' 'ours'
    Undo-OwnedChange $changes | Out-Null
    Assert-Equal $false (Test-Path "HKCU:\$base") 'removes all that it created'

    # A sibling verb and a value added by others survive, and so do their parent keys and the protocol marker.
    $changes = New-Object System.Collections.ArrayList
    Set-OwnedValue $changes "$base\claude" 'URL Protocol' '' -Shared
    Set-OwnedValue $changes $command '' 'ours'
    New-Item "HKCU:\$base\claude\shell\edit" | Out-Null
    Set-ItemProperty "HKCU:\$base\claude" -Name theirs -Value 1
    Undo-OwnedChange $changes | Out-Null
    Assert-Equal $true (Test-Path "HKCU:\$base\claude\shell\edit") 'keeps a sibling verb'
    Assert-Equal $false (Test-Path "HKCU:\$base\claude\shell\open") 'prunes its own empty branch'
    Assert-Equal 'theirs,URL Protocol' (((Get-Item "HKCU:\$base\claude").GetValueNames() | Sort-Object) -join ',') 'keeps their value and the marker'
    Remove-Item -LiteralPath "HKCU:\$base" -Recurse

    # With only a value of others and no verb, the marker serves nobody.
    $changes = New-Object System.Collections.ArrayList
    Set-OwnedValue $changes "$base\claude" 'URL Protocol' '' -Shared
    Set-OwnedValue $changes $command '' 'ours'
    Set-ItemProperty "HKCU:\$base\claude" -Name theirs -Value 1
    Undo-OwnedChange $changes | Out-Null
    Assert-Equal 'theirs' ((Get-Item "HKCU:\$base\claude").GetValueNames() -join ',') 'keeps only their value'
    Remove-Item -LiteralPath "HKCU:\$base" -Recurse

    # The root was absent and another handler registers itself meanwhile, with the same marker.
    $changes = New-Object System.Collections.ArrayList
    Set-OwnedValue $changes "$base\claude" '' 'URL:claude' -Shared
    Set-OwnedValue $changes "$base\claude" 'URL Protocol' '' -Shared
    Set-OwnedValue $changes $command '' 'ours'
    Set-ItemProperty "HKCU:\$base\claude" -Name 'URL Protocol' -Value ''
    Set-ItemProperty "HKCU:\$command" -Name '(default)' -Value 'theirs'
    Undo-OwnedChange $changes | Out-Null
    Assert-Equal 'theirs' (Get-Item "HKCU:\$command").GetValue('') 'keeps the handler that took over'
    $key = Get-Item "HKCU:\$base\claude"
    Assert-Equal $true ($key.GetValueNames() -contains 'URL Protocol') 'keeps its protocol marker'
    Assert-Equal 'URL:claude' $key.GetValue('') 'keeps its protocol name'
    Remove-Item -LiteralPath "HKCU:\$base" -Recurse

    # Our command goes even when others added something under its key.
    $changes = New-Object System.Collections.ArrayList
    Set-OwnedValue $changes $command '' 'ours'
    New-Item "HKCU:\$command\theirs" | Out-Null
    Undo-OwnedChange $changes | Out-Null
    Assert-Equal $false ((Get-Item "HKCU:\$command").GetValueNames() -contains '') 'never leaves our command behind'
    Remove-Item -LiteralPath "HKCU:\$base" -Recurse

    # An existing command comes back with its kind; one replaced by others is left alone.
    New-Item "HKCU:\$command" -Force | Out-Null
    Set-ItemProperty "HKCU:\$command" -Name '(default)' -Value '%TEMP%\old' -Type ExpandString
    $changes = New-Object System.Collections.ArrayList
    Set-OwnedValue $changes $command '' 'ours'
    Undo-OwnedChange $changes | Out-Null
    $key = Get-Item "HKCU:\$command"
    Assert-Equal '%TEMP%\old' $key.GetValue('', $null, 'DoNotExpandEnvironmentNames') 'restores the command'
    Assert-Equal 'ExpandString' "$($key.GetValueKind(''))" 'restores its kind'
    $changes = New-Object System.Collections.ArrayList
    Set-OwnedValue $changes $command '' 'ours'
    Set-ItemProperty "HKCU:\$command" -Name '(default)' -Value 'theirs'
    Undo-OwnedChange $changes | Out-Null
    Assert-Equal 'theirs' (Get-Item "HKCU:\$command").GetValue('') 'leaves a command replaced by others'
} finally {
    # Only the key with the GUID this run made up.
    if (Test-Path "HKCU:\$base") { Remove-Item -LiteralPath "HKCU:\$base" -Recurse }
}
"failed: $script:failed"
exit [int]($script:failed -gt 0)
