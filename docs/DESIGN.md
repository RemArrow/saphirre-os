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
3. Facet: KWin replaced with Rust piece by piece. Ships since 2026-12-24; the rest follows next to the steps below, about 11 % of KWin's lines are gone so far, most of what decides something
4. Gaming and Dev bundles, console mode, signed updates of our own packages, guide. Done 2026-12-24
5. Install on the reference laptop, then public release. Other machines follow. v1 = a week of coding and gaming without booting anything else; C++ may remain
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
- In Rust so far: regions, colours, brightness curves, the whole colour pipeline and which part of the graphics card does which step of it, turned displays, mouse pointer files, frame timing, gestures, window placement, snapping, which window is above which, which window gets the keyboard, the order of Alt+Tab, virtual desktops and the way between them, the layout of the overview, tiles, popups, panels and the on-screen keyboard, keeping windows on screen, moving and resizing them with the pointer, screen edges and hot corners, the pointer's barriers between displays, the settings of every display that was ever connected and the file for them, the symbols of all keys, the tree of everything on the screen, what of it is drawn again and what gets a layer of its own on the graphics card, shadows, borders, blur, which graphics card and driver this is, bounce, slow, sticky and mouse keys, the window parts that bending effects move, the physics of wobbly windows, the time of every animation, springs, what an animated window looks like in between, the way between virtual desktops and of notifications, all effects that come with KWin as far as they calculate something, the times and colours of Night Light, and how big windows may be, what X11 programs get when they ask for a size or a place, maximizing and tiling by shortcut, and when the screen locks and what opens it again (KDE's library for that is no longer linked), which screens there are and what they are called, the room beside panels, switching windows by direction, window shortcuts, the window switcher's list and keys, when a screen edge is ready, what input does (which window gets it, what clicks and wheels do to windows, swipes, and where the pointer may go), and what people want for certain windows (which rule fits, which one wins and when it ends), what the names of mouse commands mean and which layer a window is in, and what a Wayland surface, window or popup is like after a commit, which button press belongs to whom and what a drag comes to, when the on-screen keyboard comes up and how much room it takes, when the laptop counts as a tablet, when nobody is using it, and what is decided about the windows of X11 programs (what a new window gets, which requests are granted, who belongs to whom), what an input device is with its settings and its screen, everything that is decided between X and Wayland programs (selections, drag and drop, restarting Xwayland), and what the graphics driver is told (which screen gets which CRTC and planes, which modes are offered, when a commit is sent), and what goes on which layer of a display, what to try when it refuses and how bright the next frame is, saved tile layouts, the keys and wheel of the window switcher, the settings of window frames, and what scripts get (which ones run, their window lists, thumbnails and animations), which window is on top, who gets the keyboard next, how a new window is placed, what a Wayland window may do and which protocols a program sees, what a screen recording offers and sends, remote input and input capture, the table of pixel formats, the choice of the renderer and the raw parts of colour profiles, Night Light, the magnifier, the slide between desktops, rebound buttons, game controllers as input and the geometry of screenshots, and what programs may ask of the clipboard, text input, screens, pointer locks, panels and pictures. Facet reads EDIDs itself, without libdisplay-info, and Rust also decides how pictures get from one graphics card to another. What a click does to a window, what a screen edge is for, who decides the pointer's look and what an X11 window's mapping change means are decided there too. The bridge between X and Wayland programs for the clipboard and for dragging is decided in Rust as well; unlike KWin's, it ends drags whose window or program vanishes and holds at most 16 MB for an X window that takes nothing. What Facet concludes from an OpenGL or EGL driver, how shaders, vertex buffers, textures and dmabufs are laid out, and how gesture-driven effects and their views change state is decided in Rust too; the paint chains and the animation queue are still C++. What a script may ask for is decided in Rust as well: menus end after 50 levels or 10,000 entries, and windows, tiles and desktops that have gone are refused. When the driver refuses a picture it had accepted in a test, or never says that it is on the screen, Facet does a modeset of the whole card, at most three times in a row, and a failed or merely tested configuration never replaces the last one that worked. The settings pages for windows (rules, frames, edges, desktops, effects) take their tables and decisions from `facet/rust/pages`, which uses the compositor's own rules, and saving never drops an entry that a page doesn't understand. Whatever a program says about a window, surface or screen that is already gone is ignored, and programs in a sandbox can neither change the screens nor turn them off. Across the border, Rust never reads what C++ may not have set: what Rust only writes is `Out<T>`, and numbers from settings, files or scripts cross as numbers, and Rust gives every unknown one a meaning. Where KWin gives up it now recovers: input retries every second after a failed resume, a picture the card refused is repeated with a modeset up to three times, modes without size or rate are never offered, and there is no X display without a complete lock file and secret. The programs around the compositor (what keeps it alive, the question for a program that doesn't answer, how to undo a missing border, `kwindowprop`) are ours under KWin's names. That has brought the C++ in `facet/src` from KWin's 256,000 lines down to 228,100 (the calls across the border included), with 37,000 lines of Rust and 6,600 of headers for the border, as of 2026-12-28. The port goes on next to the later steps, piece by piece, and v1 will still contain C++. The helpers that work with root's rights for the system monitor, the login screen's page and the font page are ours (`crates/root-helpers`): they do only what those pages offer, touch people's files only with those people's rights, and never look into a font as root. What is in people's files is read by `search extractor`: a front that never looks into a file, a reader of ours without any rights for the plain formats, and KDE's extractor in a Landlock and seccomp cell for everything that needs large libraries. The compositor's effects for notifications, overview and window view, windows that step back, window search, dwell clicking, dark screens, mouse mark and colour blindness decide in Rust, and a button that goes up is let go of even when a dark screen swallows the event. Notifications and jobs have a Rust server (crates/notices) that matches KDE's in the comparisons and feeds Plasma's own popups through a small preload library; it is not switched on until the plasmashell start has been tried on a running system.
- Headers that effects are compiled against keep their classes exactly as they are, so effects made for Arch's KWin work with ours.
- Every piece is checked in three ways: its own unit tests, KWin's unchanged tests (`tools/facet.sh test`; it leaves out five that want input devices or a pretend graphics card), and `tests/facet/compare.sh`, which runs the original C++ next to ours on random input. Where ours differs on purpose, the comparison says so at the top.
- Mistakes of KWin's found and fixed on the way: a slide whose client gives no offset used whatever was in memory, which could leave a popup stuck; a swipe that ends as a pinch is cancelled; a pinch that never moved no longer triggers something; barriers between displays forget old pressure; window rules that go in a circle no longer hang; displays with only interlaced modes no longer crash; a change in only a part of a window frame's side is drawn in the right place; a graphics driver that says less about itself than expected no longer makes it read past the end; video colors a hair below black stay black; windows that grow evenly or turn are redrawn completely; the magic lamp no longer throws corners to the side behind a panel; the magnifier no longer jumps when it closes and stops just short of the end; neither do tiles whose smallest size is more than half the screen; window rules against stealing the focus also count for new windows; the shortcut that activates, raises and resizes a window without limits really has none; a script that cancels animations while others end no longer upsets them; the shadow of an animated window and the overshoot of elastic ones are redrawn too; a tablet pen at full pressure no longer hangs Mouse Click; Mouse Mark redraws where its strokes are; windows whose parent is their own child no longer hang; blur without a size no longer divides by zero; when the lid closes, the other displays move to where the laptop's own one was; a new display no longer lands on top of a known one. Worth offering to KDE. Display settings are saved only after the real modeset has worked; if the driver refuses it, or a page flip is lost, the last working settings and a picture come back. Windows that share a surface apply their geometry in a fixed order.
- The package is `saphirre-facet`. It replaces Arch's `kwin` and installs the same files, except for two private headers whose contents are Rust now.

## How updates work
- One line in `channel/stable` is the date everybody follows, for example `2026/12/16`. `saphirre-update` reads it from GitHub, saves a snapshot, points pacman at Arch's archive of that day and at our release `packages-2026.12.16`, and updates. If that fails, both point at the old day again. `-2` after a date means that only our own packages changed.
- Our packages are signed with one key, made on the maintainer's computer and never uploaded. Its public half is the package `saphirre-keyring`. pacman takes nothing of ours without that signature.
- The compositor is built for one version of Qt, so a new date is refused while our packages for it can't be reached. Without a new date, Arch's packages still update.
- pacman refuses to install anything while it misses one of its lists. The image therefore ships all of them, ours signed, and adding a bundle right after the installation needs no refresh.
- `tools/advance.sh` moves the date: it builds everything for the new day and runs every check, and publishes only after a person has looked at the pictures. `docs/RELEASING.md` has the steps.

## How the bundles and console mode work
- A bundle is a list of packages, installed by the installer or later by `saphirre-bundle`. The installer also adds the driver that the graphics card needs.
- Console mode is a second session for the login screen: gamescope runs Steam's controller interface alone on the screen. `saphirre-session` switches between it and the desktop, and Steam's own "Switch to Desktop" calls the same command.
- When console mode ends within a minute twice in a row, the session gives up on it and shows the desktop with a message.

## What the installer leaves alone
It uses free space or a whole disk, and does not shrink partitions. We tried: when `ntfsresize` was interrupted at a random moment, half of the Windows partitions could not be opened any more without a repair from Windows, and it can't handle BitLocker at all. The installer explains how to make room with Windows' own tool, which can do both.

btrfs is different: it moves everything out of the way before it gets smaller, and it can do that while it is in use. `tools/make-room.sh` uses this for a Linux system that fills its disk, and `tests/vm/room_test.py` cuts the power while it works.

## When something goes wrong
`saphirre-report` writes a file into the home folder: hardware, versions, failed services, crashes and warnings, and the last messages before the previous shutdown. `crates/system/src/report.rs` takes out names, addresses, serial numbers and names of files. It is never sent, because there is no telemetry; people attach it to an issue themselves.

## Open before the public release
- The repository has to be public. Until then `saphirre-update` reaches neither the channel nor our packages.
- The first `packages-DATE` release, and an image next to it.
- A week on the laptop (step 5).

## Later
- Secure Boot.
- Our own mirror instead of Arch's archive, if there are real users.
