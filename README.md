# Saphirre OS

An Arch-based desktop OS for development and gaming, built to be riced.

![The default desktop: an editor and a terminal over a cut sapphire](docs/pictures/saphirre.png)

| Emerald | Ruby | Saphirre Light |
| --- | --- | --- |
| ![A green look with a floating dock](docs/pictures/emerald.png) | ![A red look with the launcher open](docs/pictures/ruby.png) | ![A light look](docs/pictures/saphirre-light.png) |

**Status: early development.** The ISO boots, installs and updates in virtual machines. It has not been tried on real hardware yet, so don't install it on a machine you care about. [Download it](https://github.com/RemArrow/saphirre-os/releases/latest) to try in a virtual machine, or [build it](#build-it) yourself. The download gets updates from Arch, but not yet of Saphirre's own packages. [The guide](docs/guide/README.md) explains installing and using it. The desktop is Saphirre's own on KDE Plasma's engine. The window manager, Facet, is KDE's KWin being ported to Rust piece by piece; most of it is still C++.

## What works

- Saphirre's own launcher, task bar, window switcher, lock screen and log-out screen
- Rices: one file changes the colours, corners, window frames, panels, wallpaper, apps, terminal and editor together, and going back undoes exactly that. Switch, make and share them in the Rices window (Meta+Alt+R) or with `saphirre-rice`; see `docs/RICES.md`
- Pip, an optional pixel pet for the panel
- Live desktop with a graphical installer, on UEFI and older BIOS machines
- Erase a disk, use its unallocated space next to another system (UEFI only), or pick partitions yourself; optional disk encryption
- A snapshot before every package change. Pick one in the boot menu to start it, then run `sudo saphirre-snapshot restore ID` to keep it
- Updates that follow a tested date of the Arch archive: `sudo saphirre-update`
- Optional software sets for gaming and development: `saphirre-bundle list`
- Console mode: Steam on the whole screen for a controller, from the login screen or the desktop, and back without logging in again

Installing next to another system needs 30 GB that no partition uses yet. The installer explains how to make room, but does not shrink partitions itself. On a Linux system with btrfs, `tools/make-room.sh` can do it while the system runs. Make a backup first.
Secure Boot has to be off.

## Build it

Needs any Linux with `unshare`, `curl`, `zstd`, about 40 GB of disk space, and subuids for your user. No root.

```sh
tools/setup-builder.sh      # once: an Arch build environment in .build/
tools/facet.sh deps         # once: what Facet needs to compile
tools/build-packages.sh     # Saphirre's own packages. The first time compiles all of Facet, about an hour on a laptop
tools/repo.sh build         # sign them. Needs your own key, made once with "tools/repo.sh key". Without it, installed systems only get Arch's updates
tools/build-iso.sh          # out/saphirre-DATE-x86_64.iso   (--release: smaller, slower)
```

`tools/worktree.sh NAME` makes a second working copy that shares the build environment. How a release happens: [docs/RELEASING.md](docs/RELEASING.md).

## Test it

```sh
tools/check.sh                             # unit tests, lints, installer screens
tools/facet.sh test                        # KWin's own tests, unchanged
tests/facet/compare.sh                     # KWin's original code next to ours, on random input
tools/check-packages.sh                    # do all bundles and drivers resolve on the pinned date?
tools/preview.sh tests/shell/switch.sh     # the real desktop without a screen or a VM; pictures land in out/preview/
OUTPUTS=2 tools/preview.sh tests/shell/windows.sh   # Facet with real windows on two displays
BUNDLES=1 tools/preview.sh tests/shell/look.sh      # the same with every software set installed
tests/vm/all.sh                            # everything below, two machines at a time; --bundles for the last two
tests/vm/install_test.py uefi bios         # real installs in QEMU; also: encrypted alongside
tests/vm/update_test.py                    # update across several days, then go back
tests/vm/bundle_test.py                    # add and remove software sets, with and without a network
tests/vm/gui_test.py                       # install through the window with mouse and keyboard
tests/vm/powercut_test.py                  # cut the power at random moments; the boot menu must survive
tests/vm/sleep_test.py                     # fall asleep and wake up, also by closing the lid; brightness
tests/vm/room_test.py                      # make room on a full disk, with power cuts, and install next to that system
tests/vm/dev_test.py                       # Development: the first steps with every language and tool
tests/vm/console_test.py                   # Gaming and console mode: Steam's own window, changing over and back
```

The VM tests need KVM, QEMU, edk2-ovmf and about 4 GB of free memory each. Pictures land in `out/vm-shots/`.

## Where things are

- `docs/DESIGN.md`: what was decided and why; `docs/PORTING.md`: how a piece of KWin becomes Rust; `docs/LICENSES.md`
- `iso/`: package lists and the pinned Arch date; `channel/stable`: the date updates move to
- `facet/`: the window manager; `facet/rust` is what has been ported so far
- `packages/`: Saphirre's own packages; `saphirre-shell` is the desktop, `saphirre-rices` and `saphirre-pip` are optional
- `rices/`: the looks that come with the system
- `crates/`: Rust code (`system`: snapshots, boot menu, updates, bundles; `rice`: turns a rice into themes and switches; `rices-ui`: its window; `session`: the login session and console mode; `installer`; `installer-ui`; the others replace services of KDE, see `docs/PORTING.md`)
- `qml/`, `design/`: shared interface components, palette, logo, wallpapers, boot splash

[Helping](CONTRIBUTING.md) · [Security](SECURITY.md) · License: GPL-3.0-or-later, details in [docs/LICENSES.md](docs/LICENSES.md). Saphirre OS is not affiliated with Arch Linux or KDE.
