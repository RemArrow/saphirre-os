# Saphirre OS design

Agreed 2026-12-23. Saphirre VROS (the headset project) is separate; nothing from it belongs here.

## Decisions
| Area | Decision |
|---|---|
| Audience | Public release; daily use, mainly development and gaming |
| Hardware | 64-bit PCs, Intel/AMD/NVIDIA, UEFI and legacy BIOS; touch and pen; reference machine is an Intel UHD 620 laptop |
| Base | Classic Arch, pacman, btrfs with a snapshot before each update, rollback from the boot menu |
| Updates | Every system is pinned to a dated Arch archive snapshot. The date moves weekly after automated tests pass, with a fast lane for security fixes. Move to our own mirror if there are real users |
| Boot | Limine; linux-zen, with linux-lts as backup |
| Compositor | **Facet** (`saphirre-facet`): KWin 6.8.4 ported to Rust in place, piece by piece. KWin's C++ tests stay unchanged as the check. Upstream frozen except security and serious fixes |
| Rust scope | Everything KDE makes (KWin, Plasma, Frameworks, core apps) ends up in Rust. Qt and QML stay |
| Shell | Own cut-gem desktop and rice system on the ported Plasma engine. Every visible part is QML |
| Windows | Floating, behaves like KDE |
| Layout | Bottom panel: launcher left, tasks middle, tray and clock right. A rice can move or replace anything |
| Rices | A folder. *Themes* are data only and always safe. *Full rices* may contain QML and show a warning before install |
| Look | Cut gem: near-black blue, one vivid sapphire accent, angled corners, solid surfaces. No blur by default |
| Installer | Own graphical installer, five screens: language and keyboard, disk, account, bundles, install. Manual partitioning behind Advanced. Encryption is a tick box. Secure Boot off for v1 |
| Bundles | Gaming and Dev, ticked by default. Claude Code and Codex are an unticked option in Dev |
| AI | None in the desktop, no AI bundle |
| Apps | Firefox, Dolphin, Konsole, Kate, Gwenview, Ark, Spectacle. Optional: rice switcher, Pip |
| Package tools | pacman, Flatpak, paru |
| Gaming | Optional console mode session that starts Steam directly |
| Privacy | No telemetry |
| License | GPL-3.0-or-later; keep KDE's copyright notices and credit them |

## Order
1. ISO that boots and installs in a VM, running the original KWin. Done 2026-12-23
2. Saphirre desktop: shell, rice system, default look, optional rice switcher and Pip. Done 2026-12-24
3. Facet: KWin replaced with Rust piece by piece. Ships since 2026-12-24 with the first thirteen pieces in Rust, about 3 % of the code; the rest follows next to the steps below
4. Gaming and Dev bundles, console mode
5. Install on the good PC, then public release. v1 = a week of coding and gaming without booting anything else; C++ may remain
6. Plasma, then Frameworks, then the apps, as normal updates

## Who does what
Codex: visual design, QML styling, icons, wallpapers, boot splash, docs, simpler tests. Claude: everything else. Each reviews the other's code. Nothing is merged until it boots in the VM.

## How the image is put together
- Built inside an unprivileged user namespace. No host root, no archiso.
- Two squashfs layers. `core.sfs` is exactly the system that gets installed. `live.sfs` adds only what the live session needs (installer, live user). The live boot stacks them with overlayfs; the installer unpacks `core.sfs` alone, so nothing from the live session leaks into an install and no network is needed for the core.
- Limine reads only FAT and ISO9660, so kernels live on the ESP. Snapshots keep the kernel they need there, stored once per unique file.
- Replacing a file by rename is not safe against power loss on FAT. Everything on the ESP that gets replaced goes through `replace_on_fat`, and the menu is kept in every place Limine looks. `tests/vm/powercut_test.py` checks this.
- During a restore the first menu entry starts the snapshot itself, because the system and its boot files don't match for a moment.
- A running snapshot refuses package changes and has `/boot` read-only: the kernels there belong to the installed system.

## How the desktop is put together
- The engine is Plasma's (panels, tray, notifications); every visible part is ours: `saphirre-shell` holds the shell package, the launcher and task bar, the window switcher, and the QML module `Saphirre.Desktop`.
- `saphirre-rice` turns one `rice.toml` into everything KDE and the apps read. Shapes and colours exist once, in the rice; nothing in QML has a colour of its own.
- Switching replaces the panels a rice placed and copies the settings of their widgets into new ones. Moving live widgets breaks their settings in Plasma 6.8, so that is never done.
- Undo compares three states of every settings file (before the switch, after it, now) and only takes back what the switch changed.
- The Rices window and Pip are optional packages. They lie on the installed system in `/usr/share/saphirre/packages`, so the installer and `saphirre-bundle` can add them without internet.
- `tools/preview.sh` runs the real compositor and desktop from the last image build without a screen, so desktop changes can be tried in seconds. The VM tests remain the final word.

## How Facet is put together
- `facet/` is KWin's source. The commit "Import KWin 6.8.4, unchanged" is the original, so `git diff` from there shows everything we changed. 6.8.2 was agreed; 6.8.4 is what the pinned Arch date ships, with two more rounds of fixes.
- `facet/rust` is a Cargo workspace without outside dependencies. The crates that decide something contain no unsafe code. `ffi` is the border: C functions, declared for C++ in `ffi/include/facet`. It becomes a static library inside `libkwin.so`, and inside `kwin_wayland` for the effects. Nobody else can call it.
- A piece is ported by moving its logic to Rust and leaving the C++ class as a thin shell with the same functions. Everything around it, and KWin's own tests, stay as they are.
- In Rust so far: regions, colors and brightness curves, turned displays, mouse pointer files, frame timing, gestures, window placement, snapping, which window is above which, keeping windows on screen, the pointer's barriers between displays, the default mode and scale of displays, the window parts that bending effects move, and the physics of wobbly windows. That replaces about 6,700 of KWin's 250,000 lines. The port goes on next to the later steps, piece by piece, and v1 will still contain C++.
- Every piece is checked in three ways: its own unit tests, KWin's unchanged tests (`tools/facet.sh test`; it leaves out five that want input devices or a pretend graphics card), and `tests/facet/compare.sh`, which runs the original C++ next to ours on random input. Where ours differs on purpose, the comparison says so at the top.
- Mistakes of KWin's found and fixed on the way: a slide whose client gives no offset used whatever was in memory, which could leave a popup stuck; a swipe that ends as a pinch is cancelled; a pinch that never moved no longer triggers something; barriers between displays forget old pressure; window rules that go in a circle no longer hang; displays with only interlaced modes no longer crash. Worth offering to KDE.
- The package is `saphirre-facet`. It replaces Arch's `kwin` and installs the same files, except for two private headers whose contents are Rust now.

## Open before the public release
- A signed package repository for Saphirre's own packages. Until then an installed system gets Arch updates, but not ours.
- Updates for the optional packages in `/usr/share/saphirre/packages` also need that repository.
- The update channel is a file in this repository, so `saphirre-update` can't reach it while the repository is private.
- Facet has to be rebuilt whenever the pinned Arch date moves to a new Qt or KDE Frameworks.
- Shrinking existing partitions from the installer. Alongside installs need unallocated space for now.
- Secure Boot.
