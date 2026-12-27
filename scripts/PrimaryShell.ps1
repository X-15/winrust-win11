# No parameters = read-only. This utility never writes policy or changes logon tasks.
[CmdletBinding(DefaultParameterSetName='Check')]
param(
    [Parameter(Mandatory,ParameterSetName='Arm')][switch]$ArmOnce,
    [Parameter(Mandatory,ParameterSetName='Enable')][switch]$Enable,
    [Parameter(Mandatory,ParameterSetName='Cancel')][switch]$Cancel,
    [switch]$Json
)
$ErrorActionPreference='Stop'
$identity=[Security.Principal.WindowsIdentity]::GetCurrent()
$principal=[Security.Principal.WindowsPrincipal]::new($identity)
$elevated=$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
$ticketRoot=Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'WinRust Win11'
$ticket=Join-Path $ticketRoot 'trial.once'
$passed=Join-Path $ticketRoot 'passed'
$enabled=Join-Path $ticketRoot 'enabled'
$starting=Join-Path $ticketRoot 'starting'
$dir=Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'WinRust Win11'
$hostPath=Join-Path $dir 'WinRustShell.exe'
$files=@('WinRustShell.exe','WinRustRecovery.exe','rust-explorer.exe','topbar.exe')

function Write-PreviewReport($obj) {
    if ($Json) { $obj | ConvertTo-Json -Depth 4 } else { $obj | Format-List }
}
function Assert-TicketLocation {
    if ($elevated -or -not [Environment]::Is64BitProcess) { throw 'Use normal 64-bit PowerShell as the test user.' }
    if (Test-Path -LiteralPath $ticketRoot) {
        if ((Get-Item -LiteralPath $ticketRoot -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unexpected ticket directory link.' }
    }
}
if ($Cancel) {
    Assert-TicketLocation
    foreach ($path in $ticket,$starting,$enabled,$passed) {
        if (Test-Path -LiteralPath $path) {
            $item=Get-Item -LiteralPath $path -Force
            if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unexpected ticket type.' }
            [IO.File]::Delete($path)
        }
    }
    Write-PreviewReport ([pscustomobject]@{Action='cancel'; TicketPresent=(Test-Path -LiteralPath $ticket); PolicyChanged=$false})
    return
}

$issues=[Collections.Generic.List[string]]::new()
$users=[Microsoft.Win32.RegistryKey]::OpenBaseKey('Users','Registry64')
$machine=[Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine','Registry64')
$sid=$identity.User.Value
function Read-PreviewValue($base,[string]$key,[string]$name) {
    $sub=$base.OpenSubKey($key,$false)
    if ($null -eq $sub) { return $null }
    try { return $sub.GetValue($name,$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) }
    finally { $sub.Dispose() }
}
$wl='Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
$pol=Read-PreviewValue $users "$sid\Software\Microsoft\Windows\CurrentVersion\Policies\System" 'Shell'
$owned=($pol -eq $hostPath -or $pol -eq ('"'+$hostPath+'"'))
$policy=if ($owned) {'preview'} elseif ($null -eq $pol) {'unset'} else {'other'}
if (-not $owned) { $issues.Add("custom-shell-$policy") }
if ($null -eq (Read-PreviewValue $users "$sid\Volatile Environment" 'USERPROFILE')) { $issues.Add('user-hive-unverified') }
if ($null -ne (Read-PreviewValue $users "$sid\$wl" 'Shell')) { $issues.Add('legacy-shell') }
if ((Read-PreviewValue $machine $wl 'Shell') -ne 'explorer.exe') { $issues.Add('machine-shell') }
if ($null -ne (Read-PreviewValue $machine 'SOFTWARE\Microsoft\PolicyManager\current\device\WindowsLogon' 'OverrideShellProgram')) { $issues.Add('device-shell-override') }
if ((Read-PreviewValue $users "$sid\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer" 'NoSetTaskbar')) { $issues.Add('taskbar-policy') }
foreach ($key in 'ReplaceExplorer','NativeDesktop') {
    if ((Read-PreviewValue $users "$sid\Software\rs-shell" $key)) { $issues.Add($key) }
}
$auto=Read-PreviewValue $machine $wl 'AutoRestartShell'
if ($null -ne $auto -and $auto -eq 0) { $issues.Add('machine-restart-disabled') }
if ($elevated) { $issues.Add('elevated') }
if (-not [Environment]::Is64BitProcess) { $issues.Add('requires-64-bit') }
if (-not (Test-Path -LiteralPath (Join-Path $env:SystemRoot 'explorer.exe') -PathType Leaf)) { $issues.Add('missing-windows-fallback') }
$names=@('rs-overlay','reshell','topbar')
try {
    $tasks=@(Get-ScheduledTask -ErrorAction Stop | Where-Object { $_.TaskName -in $names -and $_.State -ne 'Disabled' } | Select-Object -ExpandProperty TaskName)
    foreach ($name in $tasks) { $issues.Add("task-$name") }
} catch { $issues.Add('task-inventory-unavailable') }
foreach ($name in $names) {
    if (Read-PreviewValue $users "$sid\Software\Microsoft\Windows\CurrentVersion\Run" $name) { $issues.Add("run-$name") }
}
$session=[Diagnostics.Process]::GetCurrentProcess().SessionId
$running=@(Get-Process -Name 'rs-shell','topbar','reshell','rust-explorer','explorer','WinRustShell' -ErrorAction SilentlyContinue |
    Where-Object SessionId -eq $session | Select-Object -ExpandProperty ProcessName -Unique)
foreach ($name in $running) {
    if ($name -ne 'explorer') { $issues.Add("running-$name") }
}
if ('explorer' -notin $running) { $issues.Add('no-windows-session') }
if (Test-Path -LiteralPath $ticket) { $issues.Add('ticket-exists') }
if (Test-Path -LiteralPath $starting) { $issues.Add('unconfirmed-start') }
if (Test-Path -LiteralPath $enabled) { $issues.Add('already-enabled') }
if (!$Enable -and (Test-Path -LiteralPath $passed)) { $issues.Add('trial-passed') }
foreach ($name in $files) {
    if (-not (Test-Path -LiteralPath (Join-Path $dir $name) -PathType Leaf)) { $issues.Add("missing-$name") }
}
if (Test-Path -LiteralPath $dir) {
    foreach ($path in @($dir) + @(($files+'SHA256SUMS.txt') | ForEach-Object {Join-Path $dir $_})) {
        if ((Test-Path -LiteralPath $path) -and ((Get-Item -LiteralPath $path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) { $issues.Add('unexpected-link') }
    }
    if (!$issues.Contains('unexpected-link')) {
        $manifest=Join-Path $dir 'SHA256SUMS.txt'
        if (!(Test-Path -LiteralPath $manifest -PathType Leaf)) { $issues.Add('missing-checksums') }
        else {
            # Compare only the fixed executable list. The local manifest detects
            # accidental partial copies and does not authenticate the publisher.
            $sums=Get-Content -LiteralPath $manifest -Encoding Ascii
            foreach ($name in $files) {
                $path=Join-Path $dir $name
                if (!(Test-Path -LiteralPath $path -PathType Leaf)) { continue }
                $hash=[Security.Cryptography.SHA256]::Create()
                $inputFile=[IO.File]::OpenRead($path)
                try { $expected=[BitConverter]::ToString($hash.ComputeHash($inputFile)).Replace('-','')+'  '+$name }
                finally { $inputFile.Dispose(); $hash.Dispose() }
                if ($expected -notin $sums) { $issues.Add("checksum-$name") }
            }
        }
    }
}
$action='check'
if ($Enable) {
    Assert-TicketLocation
    if (!(Test-Path -LiteralPath $passed -PathType Leaf)) { $issues.Add('trial-required') }
    elseif (!$issues.Count) {
        $receipt=Get-Item -LiteralPath $passed -Force
        if (($receipt.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $receipt.Length -gt 65536 -or
            (Get-FileHash -LiteralPath $passed).Hash -ne (Get-FileHash -LiteralPath $manifest).Hash) {
            $issues.Add('trial-build-mismatch')
        } else {
            [IO.File]::Move($passed,$enabled)
            $action='enabled'
        }
    }
}
if ($ArmOnce -and !$issues.Count) {
    Assert-TicketLocation
    [void][IO.Directory]::CreateDirectory($ticketRoot)
    $stream=[IO.File]::Open($ticket,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try {
        $bytes=[Text.Encoding]::ASCII.GetBytes('winrust-preview-v1')
        $stream.Write($bytes,0,$bytes.Length)
        $stream.Flush($true)
    } finally { $stream.Dispose() }
    $action='armed-once'
}
Write-PreviewReport ([pscustomobject]@{
    Action=$action; Policy=$policy; AutoRestartShell=$auto; ActivePrograms=$running
    Blockers=$issues.ToArray(); ReadyForLabTrial=($issues.Count -eq 0 -and !$ArmOnce -and !$Enable)
    Persistent=(Test-Path -LiteralPath $enabled); TrialPassed=(Test-Path -LiteralPath $passed)
    TicketPresent=(Test-Path -LiteralPath $ticket); PolicyChanged=$false
})
if (($ArmOnce -or $Enable) -and $issues.Count) { exit 2 }
