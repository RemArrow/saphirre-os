# Task for Codex, round 2: review Claude's system code

Review only, change nothing. Read docs/DESIGN.md for intent, then review:
- `crates/system/` (boot menu, snapshots, rollback, updates, bundles)
- `crates/installer/` (partitioning, encryption, install)
- `packages/saphirre-base/files/`, `packages/saphirre-live/files/` (initramfs hooks, pacman hooks)

Look for, in this order: data loss (wrong disk or partition, a restore that can leave no bootable system, a snapshot that can't boot), a system that won't start after a normal update, security problems (secrets exposed, injection, permissions left open on the installed system), and logic errors. Check claims against the real tools' behaviour where you can (sfdisk, btrfs, mkinitcpio, Limine 12, pacman hooks, cryptsetup).

For each finding give: file and line, what goes wrong, the exact situation that triggers it, how sure you are, and the smallest fix. Rank by severity. No style comments, no praise. If something looks wrong but you checked it and it is fine, leave it out.
