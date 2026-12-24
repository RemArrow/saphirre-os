# Task 4: check the fixes for your review

You reviewed the system and installer code; your 20 findings are in `out/codex2-review.md`. They have been worked on in commits `0ac18af` and `4b088e2` and in uncommitted changes. Check that work. Do not change any repository files, and don't start virtual machines or builds: a test run is using this computer.

1. For each finding, say whether it is fixed, partly fixed or not fixed, with file and line. Look for ways the fix itself can go wrong: power loss between any two steps of `snapshot::restore`, `record` and `create`, a full boot partition, a second restore before restarting, updating while a snapshot is running.
2. New code you have not seen: `boot::other_systems` and the `efi_boot_entry` menu entries, `bundle::take_out`, `forget_package_lists`, `check_shared_esp`, the tmpfiles rule that removes pacman's lock at boot, `packages/paru`.
3. Anything else that could lose data or stop a computer from starting.

Two deliberate choices, not findings: manual mode refuses a boot partition that already holds our file names instead of using a separate folder, and keeping another system is refused without UEFI.

Report only problems you can explain with a concrete sequence of events, most serious first, each with the smallest fix. Say what you checked and what you could not. Keep it short.
