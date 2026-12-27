# Build the VM trial without installing anything or touching the stock payload.
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
$out=Join-Path $root 'target\primary-preview'
$package=Join-Path $root 'target\WinRust-Shell-Lab.zip'
$prior=$env:CARGO_ENCODED_RUSTFLAGS
Push-Location $root
try {
    if ($env:CARGO_BUILD_TARGET) {throw 'Build for the native Windows target.'}
    $env:CARGO_ENCODED_RUSTFLAGS=@('-C','target-feature=+crt-static',"--remap-path-prefix=$env:USERPROFILE=build","--remap-path-prefix=$root=WinRust") -join [char]31
    cargo build --release --locked --target-dir target\shell-build -p rs-shell -p rust-explorer -p topbar --bin WinRustShell --bin WinRustRecovery --bin topbar --bin rust-explorer
    if ($LASTEXITCODE) {throw 'Preview build failed'}
    New-Item -ItemType Directory -Force -Path $out | Out-Null
    $sources=@('WinRustShell.exe','WinRustRecovery.exe','rust-explorer.exe','topbar.exe') | ForEach-Object {"target\shell-build\release\$_"}
    $sources+=@('scripts\PrimaryShell.ps1','docs\primary-shell-preview.md','LICENSE-MIT','LICENSE-APACHE','plugins\topbar\LICENSE-UNICODE','plugins\topbar\src\status\system-icons-NOTICES.txt')
    $staged=foreach ($source in $sources) {
        $dest=Join-Path $out (Split-Path -Leaf $source)
        Copy-Item -LiteralPath $source -Destination $dest -Force
        $dest
    }
    $manifest=Join-Path $out 'SHA256SUMS.txt'
    $staged | ForEach-Object { (Get-FileHash -LiteralPath $_).Hash.ToLowerInvariant()+'  '+(Split-Path -Leaf $_) } |
        Set-Content -LiteralPath $manifest -Encoding Ascii
    Compress-Archive -LiteralPath ($staged + $manifest) -DestinationPath $package -Force
    Get-FileHash -LiteralPath $package
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS=$prior
    Pop-Location
}
