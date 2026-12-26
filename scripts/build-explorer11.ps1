# Standalone browser. Leaves the registered file handler and desktop alone.
param([switch]$DesktopShortcut)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$out = Join-Path $root 'Explorer11'
$exe = Join-Path $out 'Explorer11.exe'
Push-Location $root
try {
    cargo build --locked --release --target-dir target -p rust-explorer --no-default-features --features explorer11
    if ($LASTEXITCODE) { throw 'Explorer 11 build failed' }
    New-Item -ItemType Directory -Force -Path $out | Out-Null
    Copy-Item -LiteralPath 'target\release\rust-explorer.exe' -Destination $exe -Force
    Copy-Item -LiteralPath 'LICENSE-APACHE','LICENSE-MIT' -Destination $out -Force
    if ($DesktopShortcut) {
        $desk = [Environment]::GetFolderPath('DesktopDirectory')
        $file = Join-Path $desk 'Explorer 11 (Custom).lnk'
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($file)
        if ((Test-Path -LiteralPath $file) -and $link.TargetPath -ne $exe) {
            throw "Another shortcut already uses $file"
        }
        $link.TargetPath = $exe
        $link.Arguments = '--new-window'
        $link.WorkingDirectory = $out
        $link.IconLocation = "$exe,0"
        $link.Description = 'Open the custom Explorer 11 file manager in a new window'
        $link.Save()
        Write-Output $file
    }
    Write-Output $exe
} finally {
    Pop-Location
}
