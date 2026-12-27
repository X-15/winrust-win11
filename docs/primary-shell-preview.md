# WinRust primary shell · trial and persistent sign-in

**Use a disposable Windows 11 Pro x64 VM with a checkpoint, a new standard local test account and a separate local administrator.** This is an unsigned development build. Keep it off an existing WinRust installation. Real sign-in and device compatibility still need verification. Policy restoration is manual.

The host runs the preview desktop and Topbar directly. It checks the owning process and responsiveness of both windows, opens This PC and allows two restarts per component before asking you to sign out. A hung window triggers the same escape prompt. Sign-out ends the trial. A ticket expires in one hour and is consumed before either component starts.

The pilot does not install a service, change folder associations, edit policy, terminate Microsoft Explorer, replay the user's startup entries or run the legacy overlay. It requests the Windows app runtime when the shell window is absent. Windows itself may still start programs. Windows virtual locations and third-party folders can still use Explorer.

## Recovery first

1. Confirm that you can sign in to the separate administrator account and revert the VM checkpoint. Keep a second copy of **WinRustRecovery.exe** outside the preview directory.
2. Before sign-in, cancel an armed trial with `.\PrimaryShell.ps1 -Cancel` as the test user. During the trial, save work and use Ctrl+Alt+Del to sign out. The next unarmed sign-in requests Windows Explorer.
3. If the desktop is blank, use Ctrl+Alt+Del, Task Manager, Run new task and open the recovery copy as the test user without elevation. It clears trial, pending and persistent state and requests Explorer when neither WinRust surface is present. If an existing desktop is still active, sign out. Recovery never force-closes processes.
4. **To permanently undo the test**, use the other administrator account to restore the test user's Custom User Interface policy to its original state, then sign in again and verify the Windows taskbar and folders. If recovery fails, restore the checkpoint. Keep the host installed until policy restoration is verified.

An unarmed host launching Windows is a fallback. It does not remove the policy. The legacy rs-shell disable command affects a different setting.

## Clean VM checklist

1. Extract the lab ZIP. Verify the four executables against SHA256SUMS.txt. As the VM administrator, place the files in the protected directory `C:\Program Files\WinRust Win11`. Keep the test account's access read-only there.
2. On the admin account, open the Group Policy Object Editor snap-in in MMC. Browse to **Users** and select **only the local test account**. Confirm that **User Configuration → Administrative Templates → System → Custom User Interface** is unconfigured. Stop if it is already managed. Never select the whole computer or all non-administrators.
3. Set that test account's [Custom User Interface](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-admx-winlogon#customshell) to the full executable path `C:\Program Files\WinRust Win11\WinRustShell.exe` with no arguments. Leave Microsoft's files and machine-wide settings intact.
4. Sign in once without a ticket. Confirm Windows Explorer is usable. If this fails, use recovery above and stop. In normal 64-bit PowerShell as the test user, run `.\PrimaryShell.ps1 -Json` from the directory. This inspects visible settings and tasks. A clean result still requires checking the effective policy and recovery account separately.
5. Only after those checks pass, run `.\PrimaryShell.ps1 -ArmOnce` and sign out. Sign in again within an hour. Expect a single desktop, a single taskbar and a responsive This PC window. Check Win+E, Start, Win+D, Settings, tray, previews and normal app permissions.
6. Leave the desktop and Topbar responsive for 30 seconds after This PC opens. Check that `.PrimaryShell.ps1 -Json` shows `TrialPassed`. Sign out and confirm that the next sign-in opens Windows Explorer.
7. From that Windows session, run `.PrimaryShell.ps1 -Enable -Json` as the same standard user. Check for `Persistent` set to true. This consumes the successful trial for this specific build. Sign in twice, waiting at least 30 seconds on each desktop. Persistent mode skips the automatic This PC window.
8. To return to Explorer, run `.PrimaryShell.ps1 -Cancel` or WinRustRecovery.exe and sign out. Verify the next Windows session, restore the original user policy and only then remove the files.

## Failure drills

- The host verifies all four executable hashes at startup. The manifest checks consistency only. Obtain the package from a trusted source.
- Each persistent sign-in moves the enabled file to `starting` before launching components. Thirty seconds of healthy operation moves it back. An interrupted startup leaves the next sign-in in Windows fallback. A detected failure after confirmation also revokes persistent mode. Run `-Cancel` to clear stale state before retrying a trial.
- Test missing components, failed startup, a hung taskbar and recovery on the checkpointed VM. If the policy target itself goes missing, its fallback code cannot run. Restore the policy from the separate administrator account or revert the VM.
- Existing installs can have conflicting rs-overlay, reshell and topbar tasks, ReplaceExplorer and a machine-wide AutoRestartShell override. The checker refuses promotion in that state. Keep existing tasks and system settings intact during VM tests.

## File manager regression checks

- On a fresh profile, check that This PC shows drive tiles. Switch to Details and reopen it to verify that the saved choice wins.
- Resize a folder window with Preview enabled. At intermediate widths the sidebar should narrow before Preview disappears. Drag the sidebar scroll thumb to the bottom and back. Verify that **Map network drive** is reachable and the current folder remains unchanged.
- In a ZIP with leading `./` entry names, check the top-level rows, a nested folder total, text and Markdown preview, and the total for a multi-selection. **Extract all** writes beside the archive into a new folder. Repeat it and check both copies.
- Copy and compress a test folder containing a nested directory junction. Check for a warning naming a skipped link. The destination should contain the ordinary files and exclude the linked tree.

## Build from the repository

Run `scripts\build-shell-preview.ps1`. The output is `target\WinRust-Shell-Lab.zip`. The regular WinRust installer does not install this pilot. The host contains the preview's session coordinator, so no additional rs-shell or ReShell task is required.
