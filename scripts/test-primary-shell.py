"""Verify the lab archive and script using synthetic Windows inputs only."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import zipfile

root = Path(__file__).resolve().parents[1]
src = root / 'target/primary-preview'


def fixture(source):
    # Keep the ticket, readiness, manifest and result handling from the actual
    # packaged script. Replace only the environment, registry and task sources.
    ps = source[:source.index('$identity=')] + r'''
$elevated=$false
$ticketRoot=Join-Path $PSScriptRoot 'ticket'
$ticket=Join-Path $ticketRoot 'trial.once'
$dir=Join-Path $PSScriptRoot 'kit'
function Get-ScheduledTask {
    if (Test-Path "$PSScriptRoot\conflict") { [pscustomobject]@{TaskName='rs-overlay';State='Ready'} }
}
function Get-Process {
    param($Name)
    [pscustomobject]@{ProcessName='explorer';SessionId=[Diagnostics.Process]::GetCurrentProcess().SessionId}
}
''' + source[source.index('$passed='):source.index('$dir=')] + source[source.index('$hostPath='):]
    ps = ps[:ps.index('$users=')] + r'''
$users='user'
$machine='machine'
$sid='lab'
function Read-PreviewValue($base,$key,$name) {
    if ($name -eq 'USERPROFILE') {return 'lab'}
    if ($key -like '*Policies\System' -and $name -eq 'Shell'){
        if (Test-Path "$PSScriptRoot\other") {return 'unrelated.exe'}
        return $hostPath
    }
    if ($base -eq 'machine' -and $name -eq 'Shell'){return 'explorer.exe'}
    return $null
}
''' + ps[ps.index('$wl='):]
    if 'LocalApplicationData' in ps or 'RegistryKey' in ps or ps.count('$ticketRoot=') != 1:
        raise ValueError('Production environment was not isolated')
    return ps


def main():
    with zipfile.ZipFile(root / 'target/WinRust-Shell-Lab.zip') as archive:
        assert archive.testzip() is None
        sums = archive.read('SHA256SUMS.txt').decode('ascii').splitlines()
        assert len(sums) == 10 and len(archive.namelist()) == 11
        for line in sums:
            digest, name = line.split('  ', 1)
            assert Path(name).name == name
            data = archive.read(name)
            assert data == (src / name).read_bytes() and hashlib.sha256(data).hexdigest() == digest, name
        assert archive.read('PrimaryShell.ps1') == (root / 'scripts/PrimaryShell.ps1').read_bytes()
    with tempfile.TemporaryDirectory(dir=root / 'target') as tmp:
        lab = Path(tmp)
        kit = lab / 'kit'
        kit.mkdir()
        # Never execute any WinRust application here.
        for name in ['WinRustShell.exe', 'WinRustRecovery.exe', 'rust-explorer.exe', 'topbar.exe', 'SHA256SUMS.txt']:
            (kit / name).write_bytes((src / name).read_bytes())
        ps = lab / 'fixture.ps1'
        ps.write_text(fixture((src / 'PrimaryShell.ps1').read_text(encoding='utf-8-sig')), encoding='utf-8-sig')
        env = {k: v for k, v in os.environ.items() if k.upper() != 'PSMODULEPATH'}
        exe = Path(os.environ['SystemRoot']) / 'System32/WindowsPowerShell/v1.0/powershell.exe'

        def run(*args, code=0):
            cmd = [str(exe), '-NoProfile', '-NonInteractive', '-File', str(ps), '-Json', *args]
            r = subprocess.run(cmd, capture_output=True, timeout=15, env=env)
            assert r.returncode == code, (r.returncode, r.stdout, r.stderr)
            state = json.loads(r.stdout)
            assert not state['PolicyChanged']
            return state

        assert run()['ReadyForLabTrial']
        assert 'trial-required' in run('-Enable', code=2)['Blockers']
        assert run('-ArmOnce')['TicketPresent']
        assert (lab / 'ticket/trial.once').read_bytes() == b'winrust-preview-v1'
        assert 'ticket-exists' in run('-ArmOnce', code=2)['Blockers']
        assert not run('-Cancel')['TicketPresent']
        assert not run('-Cancel')['TicketPresent']
        receipt = lab / 'ticket/passed'
        receipt.write_bytes(b'old build')
        assert 'trial-build-mismatch' in run('-Enable', code=2)['Blockers']
        receipt.write_bytes((kit / 'SHA256SUMS.txt').read_bytes())
        assert run()['TrialPassed']
        assert run('-Enable')['Persistent']
        assert 'already-enabled' in run('-ArmOnce', code=2)['Blockers']
        (lab / 'ticket/enabled').rename(lab / 'ticket/starting')
        assert 'unconfirmed-start' in run('-ArmOnce', code=2)['Blockers']
        run('-Cancel')
        assert run()['ReadyForLabTrial']
        (lab / 'conflict').touch()
        assert 'task-rs-overlay' in run('-ArmOnce', code=2)['Blockers']
        (lab / 'other').touch()
        assert 'custom-shell-other' in run('-ArmOnce', code=2)['Blockers']
        (kit / 'topbar.exe').write_bytes(b'test')
        assert 'checksum-topbar.exe' in run()['Blockers']
        assert not (lab / 'ticket/trial.once').exists()
    print('Archive and isolated readiness tests passed')


if __name__ == '__main__':
    main()
