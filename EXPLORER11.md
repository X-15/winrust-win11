# Explorer 11 for WinRust

This fork extends [WinRust](https://github.com/HuhDept/WinRust) with a Windows 11 style file manager. The release badges and installer links in the original WinRust documentation point to the upstream edition. Get the [Windows x64 installer from this fork](https://github.com/X-15/winrust-win11/releases/latest) or build this checkout.

## Install or update

Save work and close file manager windows before running the unsigned installer. Choose **File manager** alone to keep your Windows desktop, or **Explorer replacement** with Topbar for the standard WinRust desktop. Review the selected components before confirming. The upstream update channel remains active and can replace this build.

The [primary shell preview](docs/primary-shell-preview.md) is a separate download for isolated testing. The installer does not configure Custom User Interface policy or upgrade a primary-shell test installation. Restore the original policy and startup configuration before switching from the preview to the regular installer.

## Run beside the installed shell

On Windows with Rust and the MSVC build tools, run these commands from the repository root in PowerShell.

```powershell
.\scripts\build-explorer11.ps1 -DesktopShortcut
.\Explorer11\Explorer11.exe --new-window
```

Omit `-DesktopShortcut` to skip creating a shortcut. This command builds only the browser. It leaves the desktop, default folder handler and Win+E settings alone.

## Use the file manager

* The tab strip shares the title bar with the window buttons. The address and search fields sit above the command bar.
* The navigation pane keeps drive capacity bars in reach while browsing. Very short panes scroll as one list.
* **Alt+P** toggles Preview on the right. **Alt+Shift+P** opens Details. Drag the divider to adjust the width.
* Preview supports folders, text, archives, pictures and PDF. Double-clicking an item in a folder preview reveals it in the main listing. The pane reads bounded excerpts for text, archives and large folders.
* HTML and Markdown use a sandboxed WebView2 document with scripts and external requests blocked. Office uses installed preview handlers and offers a reader for supported Open XML documents.
* Audio and video use a locally installed, matching architecture VLC 3 runtime. Playback starts on request. The player uses DirectSound and briefly primes the audio device. The browser does not install VLC or change its preferences.

## Folder totals

Explorer reads file sizes in the background without Everything, a separate indexing service or administrator access. The first count on large local drives can take several minutes. Totals count logical bytes. Junctions and other reparse points are skipped. Automatic traversal excludes network shares.

| Column marker | Meaning |
| --- | --- |
| ↻ | Count in progress |
| ≈ | Last known value while a fresh count runs |
| ≥ | Only part of the tree was readable |
| — | The folder could not be counted |

On fixed local disks Explorer monitors changes in the open tree. It delays repeated automatic counts of expensive folders by up to five minutes. **F5** requests a fresh count and preserves the selection. The folder menu has an **Auto-calculate folder sizes** switch.

Up to 2,048 last-known values are saved in `%LOCALAPPDATA%\Explorer11\folder-sizes-v1.bin` as numeric keys, timestamps and byte counts. The browser ignores entries older than seven days at startup. Browser preferences live in `%APPDATA%\Explorer11`. Some folder choices and pins are shared with WinRust.

## Build the integrated plugin

```powershell
cargo build --locked --release -p rust-explorer
cargo clippy --locked -p rust-explorer --all-targets -- -D warnings
cargo test --locked -p rust-explorer
```

The default build creates `target\release\rust-explorer.exe` with the WinRust window identity that topbar expects. The separate browser uses `--no-default-features --features explorer11`. Building either target does not install it. A WinRust update can replace a locally installed build. Keep the original binary available for rollback.

WinRust's original MIT and Apache 2.0 licenses are included in this repository.
