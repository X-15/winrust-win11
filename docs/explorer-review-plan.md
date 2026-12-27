# Explorer 11 review follow-up

Work from [the layout review](https://github.com/HuhDept/WinRust/pull/3593#pullrequestreview-6519844351) and compare the shipped fork with upstream before changing either. Keep the two feature PRs closed while upstream focuses on fixes.

## Plan

1. Compare both PRs, the fork and upstream. Check startup thumbnail preferences, sorting and access to both PowerShell commands.
2. Fix grouped icon sorting while preserving selection. Keep the normal and elevated PowerShell commands reachable from narrow windows.
3. Keep the active query when editing search results. Clear the search cue and repaint when switching to the address field.
4. Check restored narrow windows and F11. Make drawing, hit testing and sizing agree at each supported scale.
5. Audit the new labels and existing sort translations across supported languages.
6. Add regression coverage, run Explorer Clippy and tests with isolated settings, check the module size policy and smoke-test the browser where possible. Leave the installed shell untouched.
7. Publish the tested changes on the fork. Submit small independent fixes only for defects verified on upstream main. Record evidence, remaining risks and links below.

## Results

All seven steps are complete on the fork. These changes apply to builds from source after v0.9.0-win11.1. The installer and the running shell have not been replaced.

| Review item | Outcome |
| --- | --- |
| Thumbnail preference | Verified that the fork already calls `icons_only::reload()` at startup. The omission was specific to the closed layout branch. |
| Sorting | The toolbar and folder menu now share one sort handler. It remembers the order and reloads with selected paths retained, rebuilding grouped icons. Streaming search results still sort in place. |
| PowerShell | The Terminal submenu in More offers both normal and elevated PowerShell in supported folders, including narrow windows. |
| Search and address entry | Reopening search selects the query and retains unfinished edits. Recent starts blank. Alt+D clears the search cue, hides the scope control during path editing and repaints the bar. |
| Narrow windows and fullscreen | Saved rectangles respect the same minimum as manual resizing. F11 skips caption painting and non-client handling. The fork always uses this layout, so there is no separate enable toggle to patch. |
| Languages | Checked sort commands, Details, toolbar tips and the PowerShell label. Added missing translations and preserved existing ones. |

### Verification

- The fork passed Clippy, 757 tests and the ADR line check. Six tests were ignored. The final fork run used one test thread.
- Hidden Windows browser checks used a separate profile with a 200 × 150 saved window. At 175% scaling it reopened at 770 × 490. A search for `report` retained its query, switching to the address field displayed the folder path, and F11 removed and restored the caption. Layout tests also cover 100%, 125%, 150% and 200%.
- Upstream [#3787](https://github.com/HuhDept/WinRust/pull/3787) addresses the shared edit control. [#3790](https://github.com/HuhDept/WinRust/pull/3790) fills toolbar translation gaps. Both start from upstream `cc0bb635`. Final isolated builds passed Clippy and 748 and 746 tests respectively, with six ignored each.
- Earlier parallel tests in a shared build directory intermittently exited with a Windows access violation. A shared build also reused a baseline test binary. The final upstream runs used a separate build directory and included the new tests. The cause of the earlier crash remains unknown.
- The automated checks cover sort choices and native grouped list rebuilding separately. A manual pass through grouped Downloads with multiple selections and a localized menu check are still useful. No elevated PowerShell session was launched during verification.
