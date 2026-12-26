# Porting a piece of KWin to Rust

`facet/` is KWin 6.8.4. We replace its C++ with Rust in place, one piece at a time. After every piece it is still a complete, working window manager, and KWin's own C++ tests still pass without a change. Read "How Facet is put together" in `docs/DESIGN.md` first.

## What a piece is
Code that decides or computes something: layouts, rules, state machines, parsing, matching, colour and geometry maths. Not worth porting now: code that only passes things between Qt, Wayland, X11 and OpenGL objects.

Different on purpose in `crates/modules`:
- The warning about a full disk also comes when the disk was full before the login.
- A look that doesn't exist changes nothing, while KDE's puts Breeze in its place. When somebody switches the change between day and night off, nothing changes later because it was waiting for a quiet moment.
- Title bars of GTK programs get the buttons of any theme for title bars, also of those that came with the system, and their pictures for inactive windows. KDE's only finds themes among the user's files. While it draws Breeze's buttons, it changes the user's settings for animations, and puts them back; ours draws them without KDE's library. Without a colour scheme, title bars aren't black on black.
- GTK gets words for fonts that it understands ("Semi-Bold" instead of "Demi Bold", which became a part of the family's name), and GNOME's own numbers for the style of toolbars.
- A folder that isn't on a disk of this computer is watched as long as any window shows it. KDE's stops when the first one is closed. If there are too many, the others get their turn later. KDE's notices nothing any more after somebody has looked at a printer of another computer.
- Asks about Thunderbolt devices that were there before the login, and only starts bolt on computers that need it. When a device goes, only the messages about it go, and nobody is asked about 0 devices. The device that is nearer to the computer is always authorized first.
- Says that looking for a proxy is slow only when it is, and once. KDE's never finds its helper program, so it says that every time.
- Files of GTK that are links stay links, nobody sees half of a file, and files that wouldn't change aren't written. Lines that somebody has commented out stay as they are.
- `gtkconfig` is there and compared, but not switched on: System Settings only shows its page for GTK themes if `kded6` says that it runs this module. That comes with our own `kded6`.

## How
1. Read the original, its callers and its tests. Write down for yourself what it does in odd cases (empty lists, zero sizes, NaN, negative numbers, rounding, order of equal items).
2. Put the logic into a crate in `facet/rust`, without unsafe code (`#![forbid(unsafe_code)]`), without outside crates and without knowing Qt. Plain data in, plain data out. State that belongs to the logic can live in a Rust struct.
3. Keep the C++ class with the same functions as a thin shell. It gathers the data, calls Rust, and does what comes back. Delete the C++ that Rust replaces; don't leave it behind a switch.
4. The border is `facet/rust/ffi`: C functions in `src/NAME.rs`, declared for C++ in `include/facet/NAME.h`. Both must say the same. Types that cross are `#[repr(C)]` or opaque boxes with a `_free` function. Nothing may panic across the border: the release profile aborts.
5. Headers that other people's effects are compiled against get installed. They must not include `facet/...`. If one has to hold Rust state, use an opaque pointer. Don't change the layout or the functions of exported classes.
6. Keep the copyright lines of the code you translate, and add ours, as in `facet/rust/placement/src/lib.rs`.

## Checks, all of them
- Unit tests in the crate, for normal and odd cases.
- A comparison: `tests/facet/NAME.cpp` runs KWin's original code and ours on the same random input and counts differences. `tests/facet/compare.sh` cuts the original functions out of git; add your piece to `pieces` and to its `case`. The original has to come from git, never from a copy you typed. Look at `snapping.cpp`, `stacking.cpp` and `gestures.cpp`. Cover the odd cases on purpose, and make sure the comparison can fail: change something in the Rust code for a moment and see it reported.
- KWin's own tests: `tools/facet.sh build`, then `tools/facet.sh test -R 'names that fit'`. Never change a test of KWin's.
- `tools/cargo.sh clippy --manifest-path facet/rust/Cargo.toml --all-targets -- -D warnings`
- Speed: the comparison prints both. Being up to twice as slow is fine where it takes nanoseconds. It is not fine in something that runs for every frame and every window.

## Faithful
Same results as the original, bit for bit, also where the original is odd. If you find a real mistake in KWin (a crash, a hang, uninitialised memory), fix it in ours, say so at the top of the comparison, and report it. Don't "improve" anything else.

Different on purpose: window rules that remember something write it down. KWin's keep it in memory, and it's gone after the logout. Rules about tearing and about hiding from recordings survive when another part of the same rule is used up. The numbers in `org.kde.KWin.Session` are the ones that the session manager sends.

## Style
Like the code that is there: short, plain names, comments that say why. No abbreviations in comments, no em dashes. One struct or function per idea. Fewer lines are better than more.

# Porting one of KDE's background services

These are whole programs that others only reach over D-Bus, so they are replaced in one go. `crates/knighttimed` (day and night) is the small example, `crates/ksystemstats` (sensors) the big one. `crates/kactivitymanagerd` (activities and recently used files) keeps a database that KDE's programs read, too. `crates/xembedsniproxy` (tray icons of old programs) and `crates/gmenudbusmenuproxy` (menus of GTK programs for the global menu) talk to X11. `crates/polkit-agent` asks for passwords; its window is a program of its own, `crates/polkit-window`, that only runs while it is needed. `crates/ksmserver` lets programs save at a logout and brings them back after the next login; it speaks X11's session protocol by itself, without libICE and libSM. `crates/shutdown` ends the session in order; the bus starts it for that. `crates/kaccess` passes on the beeps of old programs. `crates/power-helper` is the part of KDE's power service that needs root's rights: brightness, the limit for charging, and what Linux has to know before it sleeps. Unlike KDE's, it notices when Linux refuses a value, and gets the two charge limits right in any order. `crates/power` is the rest of that service: dimming, sleeping, the lid, the keys for brightness, warnings about the battery, and who may keep the computer awake. `crates/modules` is one program for what KDE has in modules of its `kded6`, one file each: the list of tray icons, the time zone, the keys for media and for logging out, changes in the trash and in network folders, notices when memory ran out or a disk is almost full, the menus of programs for title bars and panels, the accent colour that comes from the wallpaper, one look by day and another by night, fonts and colours for GTK programs, folders that are searches or on other computers, new Thunderbolt devices, a slow search for a proxy, and KDE's yearly wish for a donation. For each folder of another computer it starts KDE's `smbnotifier`, because Samba's library blocks a whole program. KDE's `plasma-apply-lookandfeel` still applies the looks. The settings for the disk warning are a window of their own, `crates/space-window`. The menus that open from a title bar are drawn by `crates/menu-window`, which starts with the first one and ends after five minutes without any. `packages/saphirre-services/system.kdeglobals` tells `kded6` to leave them out, and our program to run them: whoever sets `autoload=true` for one of them in `~/.config/kded5rc` gets KDE's back. What they share is in `crates/kde`: settings files, translations, file types, entries of the menu, colour schemes, notifications, watching files, the disks that UDisks2 knows, the clock, when it gets dark, and tools for tests.

## How
1. Read the service's source for the version we ship, its D-Bus description, and who calls it. The same name, paths, interfaces, types and signals have to come out.
2. Write `crates/NAME`, program `saphirre-NAME`. Texts come from KDE's own translation files with `saphirre-kde`'s `text`; we don't make new ones.
3. KDE's package stays installed: it has the translations, the D-Bus description and often helper programs. `packages/saphirre-services/install.sh` adds one line that makes KDE's unit start ours. Removing our package brings KDE's back.

## Checks, all of them
- Unit tests, clippy, and `tests/services/compare.sh NAME`. It starts KDE's program and ours in the finished system on private buses and compares every answer and signal. `saphirre-kde`'s `testing` has a bus, a clock, and pretend versions of services like NetworkManager, UDisks2 and UPower that can be filled at random. Its pretend computers live in `/run`, not in `/tmp`: some services ignore what is there, and then a comparison agrees about nothing.
- What takes hours in real life can run faster: with `SPEED=60` in its environment, `tests/services/clock.c` makes a minute pass in a second for both programs.
- Every difference on purpose is in the comparison, in a function like `known` or `excused`, with the reason. Everything else is a mistake of ours.
- Plant mistakes and see that the comparison finds them.
- Memory and time: ours has to need less.
- `tests/vm/console_test.py` checks after a login that ours answers. Add the name there.

Being faithful means what programs and people see. Leaving out a mistake of KDE's is fine if nobody can depend on it, for example a value from memory that was never set.

## The power service is different on purpose
It is not switched on yet: `packages/saphirre-services/install.sh` leaves it out until an image with KDE's has run on a real laptop. It needs about 6 MB instead of 48. `crates/power` does these things unlike KDE's PowerDevil:
- The keyboard's light stays dark if a timer or the network woke the computer.
- Warnings about the battery of a pen come, too.
- A brightness from the settings wins over the one from before the screen went dark, if the cord was plugged in or pulled out meanwhile.
- After dimming, a screen gets back the brightness it had. KDE's mixes up percents and steps there.
- While somebody else uses the computer, ours doesn't wait for idle time at all.
- Refusing a program that wants to keep the computer awake doesn't forget who it was.
- An activity that keeps the computer awake goes on doing so when the cord is pulled out, or when somebody changes to another one that does. KDE's lets go for five seconds.
- Holding a key repeats only for brightness. A keyboard brightness over the highest one is the highest one.
- It warns about an almost empty battery when somebody pulls out the cord or takes out a second battery, not only when the percentage falls. As long as nobody knows how full a battery is, nothing happens because of it, and an empty place for one doesn't count as a battery.
- Before it lets the computer sleep by itself, it looks once more whether the lid is still closed and nobody is there.
- When UPower, logind or the service for performance starts again, it asks all of them anew.
- Settings of Plasma 5 aren't converted.
- Its D-Bus description names the types that are really sent.
- The command for the end of a power profile is over before the one for the next begins, unless it takes longer than half a second. KDE's starts both without waiting. The one for the end doesn't run at a logout.
- It talks to screens on a cable (DDC/CI) by itself, without the library of ddcutil, and only over wires of graphics cards. `POWERDEVIL_NO_DDCUTIL=1` switches that off, as with KDE's. The tests use a pretend screen: try it with a real one after a change.
