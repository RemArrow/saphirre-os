# Releasing

Every Saphirre system follows one date. `channel/stable` names it, and `saphirre-update` moves to it: Arch's packages come
from the archive of that day, ours from the GitHub release `packages-DATE`. Nothing reaches anyone until that file is pushed.

## Every week

1. `tools/advance.sh --dry-run` shows what changes. Read the lines about Facet: if KDE has a newer KWin than ours, look
   through its fixes and take over the security ones.
2. `tools/advance.sh` moves `iso/snapshot` to the newest complete day of Arch, builds everything, and runs every check and
   every virtual machine. It takes hours and about 25 GB. It stops at the first failure and puts everything back.
3. Look at the pictures in `out/vm-shots`. The tests don't notice ugly.
4. `tools/advance.sh --publish` uploads our packages, checks that they can be downloaded, and moves `channel/stable`.

## In between

- **Security.** `tools/advance.sh --security` compares Arch's tracker with what we ship, and ends with exit code 10 when a
  fix for a serious problem waits for us. Then do the weekly steps now. Don't skip the tests, a system that doesn't start is
  worse than most holes.
- **Only something of ours changed.** Commit it, run `tools/build-packages.sh`, `tools/check.sh`, and the virtual machines
  that touch it. Then `tools/repo.sh build 2026/12/16-2` with the date that systems have now, and
  `tools/advance.sh --publish 2026/12/16-2`. Next time `-3`. Published releases never change.

## When a check fails

The report says which step, what that usually means, and shows the end of its log; all logs are in `out/advance`. Before you
build for the old date again, run `tools/setup-builder.sh`. Most failures come from Arch and are gone a few days later:
`tools/advance.sh --to DATE` picks a day in between. If it is ours, fix it, commit, start again.

## A bad date got out

Systems never move backwards by themselves.

1. `git revert` the commit that moved `channel/stable`, and push. Whoever has not updated yet stays where they are.
2. Whoever has updated picks the snapshot "before update to DATE" at the start and restores it. Say so where people look first.
3. Publish a fixed one, with a later date or the next number.

## A new image

`tools/build-iso.sh --release` builds it, and step 2 above already did. An image can only be given out after
`packages-DATE` for its date is online, or its first update finds nothing. Upload the ISO with its `.sha256` file.

## The key

`tools/repo.sh key` made it once, in `~/.local/share/saphirre-keys`. Its public half is in `packages/saphirre-keyring`.

- Keep a copy of the folder on something that is not connected to a computer. Without the key nobody gets updates any more.
- If someone else may have it: make a new key, put the old one's fingerprint into `saphirre-revoked`, and add the new one.
  Publish that as an update signed with the old key at once, and tell people.
