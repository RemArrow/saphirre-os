# Saphirre OS

An Arch-based desktop OS for development and gaming, built to be riced.

**Status: early development.** The ISO boots, installs and updates in virtual machines. It has not been tried on real hardware yet, so don't install it on a machine you care about. The desktop is Saphirre's own on KDE Plasma's engine. The window manager, Facet, is KDE's KWin being ported to Rust piece by piece; most of it is still C++.

## What works

- Saphirre's own launcher, task bar, window switcher, lock screen and log-out screen
- Rices: one file changes the colours, corners, window frames, panels, wallpaper, apps, terminal and editor together, and going back undoes exactly that. Switch, make and share them in the Rices window (Meta+Alt+R) or with `saphirre-rice`; see `docs/RICES.md`
- Pip, an optional pixel pet for the panel
- Live desktop with a graphical installer, on UEFI and older BIOS machines
- Erase a disk, use its unallocated space next to another system (UEFI only), or pick partitions yourself; optional disk encryption
- A snapshot before every package change. Pick one in the boot menu to start it, then run `sudo saphirre-snapshot restore ID` to keep it
- Updates that follow a tested date of the Arch archive: `sudo saphirre-update`
- Optional software sets: `saphirre-bundle list`

Installing next to another system needs 30 GB that no partition uses yet. The installer does not shrink partitions; do that first, for example in Windows' Disk Management.
Secure Boot has to be off.

## Build it

Needs any Linux with `unshare`, `curl`, `zstd`, about 40 GB of disk space, and subuids for your user. No root.

```sh
tools/setup-builder.sh      # once: an Arch build environment in .build/
tools/facet.sh deps         # once: what Facet needs to compile
tools/build-packages.sh     # Saphirre's own packages. The first time compiles all of Facet, about an hour on a laptop
tools/build-iso.sh          # out/saphirre-DATE-x86_64.iso   (--release: smaller, slower)
```

## Test it

```sh
tools/check.sh                             # unit tests, lints, installer screens
tools/facet.sh test                        # KWin's own tests, unchanged
tests/facet/compare.sh                     # KWin's original code next to ours, on random input
tools/check-packages.sh                    # do all bundles and drivers resolve on the pinned date?
tools/preview.sh tests/shell/switch.sh     # the real desktop without a screen or a VM; pictures land in out/preview/
OUTPUTS=2 tools/preview.sh tests/shell/windows.sh   # Facet with real windows on two displays
tests/vm/all.sh                            # everything below, two machines at a time
tests/vm/install_test.py uefi bios         # real installs in QEMU; also: encrypted alongside
tests/vm/update_test.py                    # update across several days, then go back
tests/vm/bundle_test.py                    # add and remove software sets, with and without a network
tests/vm/gui_test.py                       # install through the window with mouse and keyboard
tests/vm/powercut_test.py                  # cut the power at random moments; the boot menu must survive
```

The VM tests need KVM, QEMU, edk2-ovmf and about 4 GB of free memory each. Pictures land in `out/vm-shots/`.

## Where things are

- `docs/DESIGN.md`: what was decided and why
- `iso/`: package lists and the pinned Arch date; `channel/stable`: the date updates move to
- `facet/`: the window manager; `facet/rust` is what has been ported so far
- `packages/`: Saphirre's own packages; `saphirre-shell` is the desktop, `saphirre-rices` and `saphirre-pip` are optional
- `rices/`: the looks that come with the system
- `crates/`: Rust code (`system`: snapshots, boot menu, updates, bundles; `rice`: turns a rice into themes and switches; `rices-ui`: its window; `installer`; `installer-ui`)
- `qml/`, `design/`: shared interface components, palette, logo, wallpapers, boot splash

License: GPL-3.0-or-later. Saphirre OS is not affiliated with Arch Linux or KDE.
