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

Pending verification.
