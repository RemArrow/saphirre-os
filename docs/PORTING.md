# Porting a piece of KWin to Rust

`facet/` is KWin 6.8.4. We replace its C++ with Rust in place, one piece at a time. After every piece it is still a complete, working window manager, and KWin's own C++ tests still pass without a change. Read "How Facet is put together" in `docs/DESIGN.md` first.

## What a piece is
Code that decides or computes something: layouts, rules, state machines, parsing, matching, colour and geometry maths. Not worth porting now: code that only passes things between Qt, Wayland, X11 and OpenGL objects.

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

Also different on purpose: nothing stays held down because of a remote or fake input or a capture of the input. A program that gets another device lets go of what it held on the old one. A symbol that is on no key doesn't leave Shift down. When a capture ends, the other computer lets go of everything, and what was pressed before it is let go here as well. Recordings show no rests of a mouse pointer that has left, and take any rate that a program names. A brightness that no display can have is not learned. `tests/facet/{remote,cast,displays}.cpp` name each mistake.

Whoever asks the compositor for something gets an answer: a colour that can't be read is an error, and if two programs ask about a window at the same time, each gets its own answer. With KWin's, one waits for good. A program that wants a picture of the active window from a window of its own gets the one that was active before, unless it says `hide-caller-windows` false, like in the other pictures. KWin's takes the picture of the question itself. `tests/shell/helpers.sh` and `tests/shell/questions.sh` try the last two. A list of windows that knows an older version of the protocol only hears what is in that version. When a window answers how large it should be, that is about the question that it names and those before it, also when their numbers start again at 0, and a number that nobody has asked with is about none. `facet/autotests/integration/window_repairs_test.cpp` tries both.
The same holds for controllers and rebound buttons. What went down goes up again when a game opens the controller, when it's unplugged, when the settings change or the plugin ends, on the key where it was pressed. Two controllers can hold the same key, and a cross that jumps from left to right holds one key. A program can't get a screenshot of a part that doesn't fit into the numbers, or one that never arrived. Night Light forgets a preview that has ended, takes small changes as well, and is there when the change is over. The magnifier keeps the pointer on the screen, whatever number the settings have and wherever it's pushed, measures time with a clock that nobody sets, and begins where somebody types if a key starts it. `tests/facet/{gamepad,rebinds,shot,night,zoom}.cpp` name each mistake.

Whatever a graphics driver refuses or forgets, the screen gets a picture again, with the settings that worked last. Different on purpose:
- Settings for displays are on trial until the modeset for them has worked, not only its test. Until then `kwinoutputconfig.json` keeps the old ones. If the driver refuses the modeset, the old ones come back, once. If it refuses those too, everything that is connected is set up again, as in KWin. Settings made while a screen is off to save power stay on trial until it's on.
- The file is replaced once the new one is complete. KWin's empties the old one first, and a full disk then costs all settings.
- A page flip that doesn't come for 12 seconds is given up, however much the pointer moves meanwhile, and also on cards without atomic modesetting. Three times in a row, a modeset of the whole card follows. After that the outputs are looked at again once, and each picture that gets lost is given up without a modeset. What a lost commit held is freed with the next picture.
- A headset only gets a CRTC once the modeset that moves the desktop away from it has worked. Until then every request is refused.
- Without atomic modesetting, a screen that the driver doesn't switch off, or doesn't switch back from HDR, is an error like any other. If the driver doesn't take back the old settings either, that is in the journal, its state is read again, and the next modeset is a real one.
- Timings in the file that don't fit into their numbers are left out. In KWin, 67456 pixels become 1920.
- A cursor without pixels, or one too large to draw, is as broken as a file that can't be read, so that the next theme gets its turn.
`tests/facet/{commits,crtcs,modeset,displays,theme}.cpp` name each mistake, and `facet/autotests/drm/mockDrmTest.cpp` has a card with such a driver.

And for the effects. A notification that slides and makes way at once gets all of the way painted again. The small pictures in the corner stay on the screen with the space between them. Window View forgets every edge of the old settings when they are read again. A width of the mouse marks that the settings don't offer becomes the nearest one they do, and a strength of the colour correction that is no number is taken as all of it. A touch that was cancelled leaves no finger behind, neither in the drawing nor on a dark screen. An endlessly slow animation is none. `tests/facet/{notices,aside,views,marks,sight}.cpp` compare with a patched original (`compare.sh`).

A page of System Settings changes what somebody has changed on it, and nothing else. A virtual desktop that another program creates meanwhile comes on the page as well; with KWin's it can take the place of another one, or be removed when somebody saves. What isn't a rule in the file of window rules stays there, and copies of a rule have everything that the rule has, also from a newer version. A list of screen edges is only written anew if one of its edges is for something else now, so other things in it stay, and so do edges that several things have. An effect that decides by itself whether it's on goes back to that with the defaults; KWin's can turn it off. `tests/facet/{desktopspage,rulepage,edgepage,effectpage}.cpp` name each mistake.

The locker of the screen isn't KWin's: it was KDE's library `libKScreenLocker`, and the comparison takes the original from `.build/kde-src`. `facet/rust/locker` decides, `facet/src/locker` talks to Qt, D-Bus, logind and the program with the password field. KDE's settings page, texts and program stay. Different on purpose:
- It starts `/usr/lib/saphirre/lock-window` if that is there. If it ends in the first five seconds or never shows a window, twice in a row, or fails four times in all, KDE's `kscreenlocker_greet` takes over until the next time somebody locks the screen. What goes between the two halves is the same as in KDE's, so each works with the other's.
- Only the exit code 0 opens the screen, or logind. KDE's library also opens it when it reads a line `Unlocked` on the program's output. Its own program doesn't write one: there it's a message for the journal. But whatever a PAM module prints comes out at the same place. Nobody notices a difference, because both programs end as soon as the theme calls `Qt.quit()`, after its animation.
- If the program can't be started, KDE's opens the screen. Ours tries again, and at last shows the text for emergencies.
- The computer sleeps once every screen that is on has shown a picture without the desktop, or after three seconds. KDE's library doesn't wait. A right password or `loginctl unlock-session` on the way to sleep doesn't open the screen any more.
- A program that shows no window for 30 seconds is started again, unless no screen is on. One that hangs is ended two seconds after `loginctl unlock-session`. With KDE's, nobody gets in then.
- Somebody who locks the screen again while it's about to open finds it locked. That holds for a password that was right a moment before, too: our lock window ends with a failure when the request comes after the yes, and the compositor starts a new one.
- Each try to start the lock window gets twice the time of the one before (30, 60, 120 and 240 seconds), and after the text that is shown when nothing can be started, waking up from sleep tries once more. A computer that is slow or out of memory for a moment doesn't shut its owner out for good.
- KDE's tells a program that has just started to lock at once with a signal that ends it, for example when the lid closes right after `loginctl lock-session`, and counts that as a crash. Ours waits for the window. With the text for emergencies on the screen, KDE's sends that signal to the compositor itself, which ends.
- When the power service or logind ends and starts again, locking after a while goes on, signals come once, and logind hears that the screen is locked.
- In front of dark screens, a key that only wakes them does nothing else: it changes no modifier, doesn't repeat, and no window, shortcut or input method hears of it or of its release (`keyboard_input.cpp`). A button of the mouse, of a pen or of a drawing tablet likewise, and the pen's tip; one that went down before the screens turned off is let go of for whoever heard of the press (`pointer_input.cpp`, `tablet_input.cpp`, `dpmsinputeventfilter.cpp`). On a dark lock screen, what types a letter or helps to (modifiers, dead keys, Compose) is part of the password, too. KWin's keeps the first letter, and the password is wrong. Space, Enter, Escape, the power button and everything else only wake. The compositor of the login screen does the same: it knows itself by the class of its session, `XDG_SESSION_CLASS=greeter`. The lock and login windows swallow the repeats of the key that woke them.
- While somebody types, the mouse doesn't take the keyboard to the lock window on another screen, because letters get lost on the way (`LockScreenFilter` in `input.cpp`). It does with the first move after a second without a key, and a click always does.

## Style
Like the code that is there: short, plain names, comments that say why. No abbreviations in comments, no em dashes. One struct or function per idea. Fewer lines are better than more.

# Porting one of KDE's background services

These are whole programs that others only reach over D-Bus, so they are replaced in one go. `crates/knighttimed` (day and night) is the small example, `crates/ksystemstats` (sensors) the big one. `crates/kactivitymanagerd` (activities and recently used files) keeps a database that KDE's programs read, too. `crates/xembedsniproxy` (tray icons of old programs) and `crates/gmenudbusmenuproxy` (menus of GTK programs for the global menu) talk to X11. `crates/polkit-agent` asks for passwords; its window is a program of its own, `crates/polkit-window`, that only runs while it is needed. `crates/ksmserver` lets programs save at a logout and brings them back after the next login; it speaks X11's session protocol by itself, without libICE and libSM. `crates/shutdown` ends the session in order; the bus starts it for that. `crates/kaccess` passes on the beeps of old programs. `crates/power-helper` is the part of KDE's power service that needs root's rights: brightness, the limit for charging, and what Linux has to know before it sleeps. Unlike KDE's, it notices when Linux refuses a value, and gets the two charge limits right in any order. `crates/root-helpers` stands in for the other helpers with root's rights; more about them is at the end. `crates/power` is the rest of that service: dimming, sleeping, the lid, the keys for brightness, warnings about the battery, and who may keep the computer awake. `crates/modules` stands in for KDE's `kded6`; more about it is at the end. What they share is in `crates/kde`: settings files, translations, file types, entries of the menu, colour schemes, notifications, watching files, the disks that UDisks2 knows, the clock, when it gets dark, and tools for tests.

## How
1. Read the service's source for the version we ship, its D-Bus description, and who calls it. The same name, paths, interfaces, types and signals have to come out.
2. Write `crates/NAME`, program `saphirre-NAME`. Texts come from KDE's own translation files with `saphirre-kde`'s `text`; we don't make new ones.
3. KDE's package stays installed: it has the translations, the D-Bus description and often helper programs. `packages/saphirre-services/install.sh` adds one line that makes KDE's unit start ours. Removing our package brings KDE's back.

## Things that go wrong
- Listen to signals with `service::listen`. Any program can send one to us alone, and zbus's own streams don't check who it was. If the rule names a service, `listen` does.
- zbus reads nothing more from the bus while 64 messages wait for somebody who listens, not even the answer that this somebody waits for. Use `service::listen`, `owners` and `flow`, which have room for all of them, and never a stream of zbus itself.
- Everything in one program shares one thread. Whatever can take long, like looking at a disk or saving settings (`Config::saved`), goes on another one.
- Something that is dropped halfway, because somebody gave up, must not leave anything open: a message, a session, a connection.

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

## In place of kded6
KDE's `kded6` is one program with 29 modules. `crates/modules` has the same names, paths and settings (`~/.config/kded5rc`), and System Settings lists and switches its modules like KDE's. Each module is one file:

| Module | File | What it does |
|---|---|---|
| appmenu | `menus.rs` | menus of programs for title bars and panels |
| audioshortcutsservice | `volume.rs`, `buttons.rs` | keys for volume and microphone |
| baloosearchmodule, filenamesearchmodule | `search.rs`, `names.rs` | folders that are searches |
| bluedevil | `bluetooth.rs`, `received.rs` | pairing, and files that come over Bluetooth |
| desktopnotifier | `desktop.rs` | changes in the desktop's folder |
| device_automounter, soliduiserver | `automount.rs`, `unlock.rs`, `disks.rs` | opens disks by itself, and asks for their passwords |
| devicenotifications | `plugs.rs`, `usb.rs`, `screens.rs` | what was plugged in or out |
| donationmessage | `donation.rs` | KDE's yearly wish for a donation |
| freespacenotifier | `space.rs` | a disk is almost full |
| geotimezoned, ktimezoned | `geo.rs`, `zone.rs` | the time zone, also by where the computer is |
| gtkconfig | `gtk.rs` | fonts, colours and title bars for GTK programs |
| kded_bolt | `thunderbolt.rs` | new Thunderbolt devices |
| lookandfeelautoswitcher | `looks.rs` | one look by day and another by night |
| mprisservice | `media.rs` | keys for music and films |
| networkmanagement | `networks.rs`, `secrets.rs`, `passwords.rs`, `vpn.rs`, `modems.rs`, `phones.rs` | messages about networks, and passwords for them |
| oom_notifier | `memory.rs` | memory ran out |
| plasma_accentcolor_service | `accent.rs` | the accent colour that comes from the wallpaper |
| plasma_session_shortcuts | `session.rs` | keys for logging out |
| printmanager | `printers.rs`, `ipp.rs` | new printers and what is printed |
| remotenotifier, trashdirnotify, smbwatcher | `folders.rs`, `shares.rs` | changes in network folders, in the trash and on Windows shares |
| screenreader | `reader.rs` | switches Orca on and off |
| statusnotifierwatcher | `tray.rs` | the list of tray icons |
| wpad_detector | `proxy.rs` | a slow search for a proxy |

- `host.rs` starts and stops modules. `gate.rs` holds a call for a module that doesn't run until it does: some only start when a program needs them. Each module gets its calls in the order in which they came. `fresh.rs` keeps KDE's list of programs fresh, see "The last session, old settings and the list of programs".
- Modules of other packages, like Plasma Vault's, are written for Qt. `guests.rs` starts `crates/guests` for them, a small program in C++ that loads them, and everybody still finds them at `org.kde.kded6`. It only runs if there are any. If one of them crashes, ours go on. A package that comes or goes is noticed at once.
- `kded_accounts` is KDE's own and counts as one of those. It does nothing with the accounts that KDE has, so it's only loaded when a package adds an account with files.
- Windows are programs of their own that only run while they are open: `crates/ask-window` for passwords, `crates/space-window` for the settings of the disk warning, `crates/menu-window` for menus from a title bar. That one stays five minutes after the last menu.
- For folders on Windows shares it starts KDE's `smbnotifier`, because Samba's library blocks a whole program. `plasma-apply-lookandfeel` applies the looks.

Different on purpose:
- The warning about a full disk also comes when the disk was full before the login.
- A look that doesn't exist changes nothing, while KDE's puts Breeze in its place. When somebody switches the change between day and night off, nothing changes later because it was waiting for a quiet moment.
- Title bars of GTK programs get the buttons of any theme for title bars, also of those that came with the system, and their pictures for inactive windows. KDE's only finds themes among the user's files. They are only written for GTK 3, because nothing reads them in GTK 4. While it draws Breeze's buttons, it changes the user's settings for animations, and puts them back; ours draws them without KDE's library. Without a colour scheme, title bars aren't black on black.
- GTK gets words for fonts that it understands ("Semi-Bold" instead of "Demi Bold", which became a part of the family's name), and GNOME's own numbers for the style of toolbars.
- A folder that isn't on a disk of this computer is watched as long as any window shows it. KDE's stops when the first one is closed. If there are too many, the others get their turn later. KDE's notices nothing any more after somebody has looked at a printer of another computer.
- Asks about Thunderbolt devices that were there before the login, and only starts bolt on computers that need it. When a device goes, only the messages about it go, and nobody is asked about 0 devices. The device that is nearer to the computer is always authorized first.
- Says that looking for a proxy is slow only when it is, and once. KDE's never finds its helper program, so it says that every time.
- Files of GTK that are links stay links, nobody sees half of a file, and files that wouldn't change aren't written. Lines that somebody has commented out stay as they are, and so does everything that isn't UTF-8.
- Networks: a network that wants somebody to log in always gets its button for that. KDE's leaves it out if there was a message about limited internet before. Reasons that are newer than KDE's list get a text instead of an empty message.
- Network passwords: whoever forgets a network also forgets its password, and NetworkManager hears that it's done. KDE's leaves some in the wallet and never answers. What isn't supposed to be saved isn't. What belongs in the wallet gets there also if other users may use the network, also for VPNs. A SIM's PIN and the password for its network don't replace each other. A wrong PIN asks again and says why; one may start with 0. OpenConnect's window is the one that comes with NetworkManager's own plugin.
- Only NetworkManager gets passwords from it. It is asked for exactly what NetworkManager needs, for example the PIN and not the password. A question that must not disturb anybody doesn't open the wallet. Networks with MACsec or MD5 can be asked about, too, and passwords that aren't text stay what they are.
- If the wallet doesn't take or forget a password, NetworkManager hears that. Passwords of a VPN with `%SEP%` in them are saved as `VpnSecretsJson`, and passwords that aren't text as `password-raw-base64`, because KDE's way of writing them can't be read again.
- An OpenVPN server that wants to know two things gets both, KDE's asks for the last one only. For a connection over the modem of a Bluetooth phone, people type in what the provider says. KDE's has a list of countries and providers.
- The button to log in to a network comes back when the panel or NetworkManager starts anew. A SIM card that takes longer than its modem is asked about as well.
- Each program has one session with the wallet. KDE's opens one for each question, and the service for the wallet keeps all of them.
- Bluetooth: a second file of the same name gets a number. KDE's loses it. A name from outside can't say where the file goes. When the other side gives up, the question closes. A folder of a phone that somebody has put among the places stays there, also when Bluetooth is switched off. The panel shows files that are on their way once, also if it starts anew in between. When BlueZ ends, its questions close. If it doesn't take us as the one who answers for the user, it is asked again.
- Disks: the volume inside an encrypted disk is opened once, not twice, also if that didn't work. When UDisks starts again, disks that come later are still opened. A password for a disk without a number of its own isn't saved, because nobody could find it again.
- Volume: holding the key for mute doesn't switch it on and off all the time, and a new microphone's volume is its own, not the last speaker's. Somebody who has muted all microphones stays muted when they plug in a headset; KDE's switches all of them on again. Pressing a key quickly several times counts each time, also before the sound server has answered. PipeWire forgets the second one of two quick changes, so ours looks what has become of them: after a tap on the key for talking, KDE's can leave the microphone on. If the sound server or the service for keys ends while somebody holds the key to talk, the microphone doesn't stay on.
- Printers: it asks the printing system again after a few seconds if that isn't there yet, and after the computer has slept. KDE's waits for almost an hour. If it isn't allowed to go on with a paused printer, it opens the printer's settings instead of asking for a password.
- The time zone by place: an answer that comes late doesn't count for the network that the computer is in now.
- New programs are noticed in folders inside `applications`, too, and at any time. KDE's doesn't look for 1.5 seconds after the last time.
- A module that was stopped gives back its names on the bus and its keys, and closes its connections. It can start again at once.
- A service that doesn't say what it has (UDisks, BlueZ and others) is asked again, after a second and then less and less often.
- When the compositor starts again, somebody still says which screens are plugged in or out. A message that is still open from the panel before isn't mixed up with one of the next panel.
- Which messages somebody wants to see and hear is looked up for each one, so a change in the settings counts at once.
- A long copy keeps the computer awake also after the power service has started again.
- Files that are links stay links, also if they lead to a file that doesn't exist yet. A folder with settings that is moved away and made anew is still watched.
- Settings are written by a thread of their own. KDE's stands still for as long as another program has the file.
- Programs may still say which windows they have (`registerWindowId`). None of our modules needs that, and those of other packages don't hear of it.

## Only with X11
Programs for X11 need helpers: for tray icons (`xembedsniproxy`), menus (`gmenudbusmenuproxy`), beeps (`kaccess`) and settings (`xsettingsd`). The compositor starts Xwayland for the first program that connects to it. In KDE's desktop the helpers do that at every login. Ours come with Xwayland: it runs `/etc/xdg/Xwayland-session.d/50-saphirre`, which starts `saphirre-x11.service`, and that starts them. Until then their units are skipped.

## In place of kiod6
KDE's `kiod6` helps programs with files in the network. The bus starts it when somebody needs it. `crates/kiod` does the same under the same names:

| Name | File | What it does |
|---|---|---|
| org.kde.kpasswdserver6 | `passwords.rs`, `cache.rs`, `address.rs` | asks for logins of servers, and remembers them for a while or in the wallet |
| org.kde.kssld6 | `rules.rs` | exceptions for servers whose certificate isn't right |
| org.kde.kioexecd6 | `uploads.rs` | brings a file back to its server when a program has changed the copy |

The fourth module, for Android phones, needs a library in C and stays KDE's. `crates/guests` runs it for the bus.

Different on purpose:
- Only the program that has asked gets a password. KDE's sends it to everybody on the session's bus, twice.
- Two questions about different servers can be open at once, also if one is still being answered. When the program that has asked ends, its question closes.
- A wrong password gets one window, with the reason in it. KDE's asks first whether to ask again.
- KDE's module for web pages and WebDAV first asks whether a password is known, also when the server has just refused the one that it got. Ours notices that and has the user asked again. With KDE's, a wrong password stays until the next login.
- After somebody has typed in another user than the one in the address, KDE's never answers for that address any more. Ours does.
- If a program wants the password of a certain user, that name stays in the window, and other logins in the wallet are there to pick. KDE's puts in the one that it knows.
- Without a wallet, it uses the name that a new one gets, so the first password that somebody wants to have remembered isn't lost.
- Text from a server is shown as text. Tags for bold print and the like are taken out, and nothing in it can become a link or a picture.
- `addAuthInfo` only writes to the wallet what the user wanted to have saved.
- Somebody who doesn't want to unlock the wallet is asked once. It's used again when it opens for another reason. KDE's leaves it alone until the next login. While the wallet waits for the user, everything else goes on.
- It says that it has found a login only if it has. KDE's also says so if the wallet just knows other users of that server.
- Its old functions with Qt's own data format are left out. KDE's library doesn't use them any more.
- Uploads: a program that writes a new file in place of the old one counts, too. There is one question once it has finished writing. The older file on the server is replaced, because that is what the user has said yes to. At the end only copies go away that KDE's `kioexec` has made and that have nothing new in them.

## In place of ksecretd and kwalletd6
The wallet keeps the passwords of all programs in encrypted files. KDE has two programs for it, and the second one only translates for the first. `crates/wallet` is one program under all of their names:

| Name | File | For whom |
|---|---|---|
| org.freedesktop.secrets | `secrets.rs`, `session.rs` | everything with libsecret or QtKeychain: browsers, git, mail, editors |
| org.kde.kwalletd6, org.kde.kwalletd5 | `kwallet.rs` | KDE's own programs |
| org.freedesktop.impl.portal.desktop.kwallet | `portal.rs` | a key for each Flatpak |

`file.rs` reads and writes the same files as KDE's, with a password or with a key of GPG, so people can go back at any time. KDE's checksum isn't quite SHA-1, and this is where that is written down. `safe.rs` knows what is in the wallets, `house.rs` asks the user and decides when something is written. The login starts it with the key (`packages/saphirre-services/pam`), and the bus does if somebody is faster. That one makes room as soon as the login's is there.

Different on purpose:
- What is new is in the file after half a second, and before the end of the session. KDE's waits for five seconds, and loses it when the session ends before that. Whatever is written is read again before it takes the place of the old file.
- If the disk is full, the old file stays whole, the user hears about it, and the wallet stays open until it is written.
- If somebody else has changed the file, for example a program that has it on several computers, the wallet shows what is in it now. Only what is in the files counts, not their times. If both have something new, the other one stays in a folder `NAME.DATE-TIME` next to it, with its salt and its notes, so it can still be opened. If the files are gone for a moment, what is new is written again.
- The wallet, its salt and the notes about its entries are three files. Whatever fails in between, no entry ever gets the notes of another one: first the notes of both go into the file, then the wallet, then the old notes leave. An entry's old name isn't used again before that.
- Another salt in the folder, or none at all, doesn't matter while the wallet is open: ours is written again. With KDE's, the password doesn't open the wallet any more after that.
- A new wallet never takes the place of a file that is there, also not of one that nobody can read.
- `CreateItem` only replaces an entry with the same words about it. With KDE's, git's password for one protocol replaces the one for another. KDE's own programs only know two words, a folder and a name; if only entries of other programs have these, they get the first one, and what else it says stays.
- Whatever isn't in the wallet and whatever isn't there at all are different errors. Reading with a handle that isn't valid is an error as well; KDE's gives out an empty password, and browsers make a new one then.
- A question that a program doesn't want to know any more goes away, and so does one of a program that has ended.
- The numbers of entries are never used again, also not for another wallet.
- The first wallet is the one that the login can open, also if a program calls it "Default keyring".
- An entry that says nothing about itself never replaces another one. With KDE's, it takes the place of the first one in the wallet.
- An entry in a wallet that is locked is an error. KDE's gives out an empty password, and some programs save that.
- Only the program that has opened a session or a question can use it. Both end with that program.
- A label that an entry has already doesn't change its name in the file. With KDE's, its own programs don't find it after that.
- One name is one entry. KDE's can have three of them: a password, bytes and a map. Labels that end like a number, such as `x__3_`, stay whole.
- `hasFolder` only knows whole names, and empty folders stay until the end. `entriesList` works with empty entries. `openAsync` also answers if the user doesn't want to. `close` with force locks the wallet, and programs hear about it.
- Signals come once, and a changed entry isn't called a new one.
- Nobody can read its memory, not even other programs of the same user, and it leaves nothing behind when it crashes.
- A wallet with a key of GPG waits until somebody needs it. KDE's tries it at the login, where nobody can be asked for the passphrase.
- Its messages are in the journal. The login closes the way that KDE's would say something on.

In `kwalletrc`, `Enabled` of `[KSecretD]` and `apiEnabled` of `[org.freedesktop.secrets]` work like with KDE's: somebody who wants another program for the passwords can have it. KDE's `kwalletd6` talks to that one then.

One program needs 1.6 MB instead of 16 MB for two, and a tenth of the time for writing and reading.

## In place of baloo_file
`crates/search` keeps the index of files that the launcher, Dolphin and `baloosearch6` search in. They read the file by themselves, so it is KDE's format to the last byte: twelve tables of LMDB, in `~/.local/share/baloo/index`. With 10,000 files it needs 9 MB after the login instead of 27, and two thirds of the time on the processor for the first look at them.

| File | What it does |
|---|---|
| `folders.rs`, `filters.rs` | which files belong into it, from `baloofilerc` |
| `disk.rs` | what a look from outside says about a file: name, kind, times, tags |
| `words.rs`, `letters.rs`, `thai.rs` | cuts texts into words the way that Qt and KDE do |
| `watch.rs`, `queue.rs` | hears from the kernel what happens, and collects it |
| `jobs.rs`, `index.rs`, `codec.rs`, `store.rs` | writes into the index |
| `reader.rs` | drives the program that looks into files, which is the next one |
| `extractor.rs`, `extractor/` | reads what is in files, in place of `baloo_file_extractor`: see below |
| `desk.rs`, `bus.rs`, `main.rs` | what comes next, and what others can ask |
| `query.rs`, `properties.rs`, `find.rs` | what somebody has typed, such as `type:Audio AND rating>=8`, and the files that fit |
| `launcher.rs` | gives them to the start menu, in place of KDE's `baloorunner` |
| `tools.rs`, `tools/` | the commands `baloosearch6`, `balooctl6` and `balooshow6` |

The start menu's part is a program of its own, `search launcher`. The index is written with the lowest priority, and nobody wants to wait for that while typing. It only reads the index, needs 6 MB instead of 13, answers in half a millisecond, and ends when nobody has searched for a minute. `same_finds` asks both the same 3000 random questions about a library of songs, pictures and texts; the answers are the same, with their order, icons and folders.

The commands are the same program under other names: links in `/usr/local/bin` lead to it, and it looks at the name that it's started with. So there is one that knows the index and what people can type, and no further one on the disk. They print what KDE's print to the last byte, in every language that KDE speaks, because scripts read that. Mistakes in the words stay as well, such as the end of a line that `balooctl6 purge` forgets. A call takes 6 to 13 ms instead of 19 to 83, and 6 to 7.5 MB instead of 17 to 25. `same_searches`, `same_controls`, `same_entries`, `same_config`, `same_switches` and `same_monitor` ask both the same.

`letters.rs` comes out of Qt's own table with `tools/letters.py`, because Qt's idea of words is a little different from Unicode's. When Qt gets a newer Unicode, the comparison finds what is different, and then the script has to run again.

Different on purpose:
- What isn't there any more also leaves the index if it went while nobody was watching. KDE's shows such files in searches forever. The same goes for filters and folders that are taken off the list.
- When a folder moves, everything that happens in the folders inside of it afterwards is found. KDE's goes on with the old names there.
- If more happens at once than the kernel can tell, we look at everything again. KDE's never hears of the rest.
- What takes the place of another file replaces it in the index, too, and a file that becomes empty loses its words.
- Names come first: new files are found at once, also while thousands of others are still being read.
- An encrypted folder or a USB stick that is opened inside of a watched folder stays out of the index, unless the folder is on the list.
- If the whole program that reads files crashes, it's tried again with fewer files, and one that crashes it alone never comes again until it changes. One that keeps it busy for five minutes counts as such. KDE's waits for it forever.
- If the reader can't open the index, that isn't the fault of the files, and they are tried again later.
- When somebody switches on that the contents are searched, those of old files are read as well.
- Many changes are written together. KDE's writes each removed file by itself and waits for the disk every time.
- When KDE adds names to its list of files that nobody wants, they count at once. KDE's adds them and then forgets them again.
- It hears from the compositor when nobody is at the computer. KDE has a program of its own for that, which runs all the time.
- Before a script or program runs from the start menu, both ask, and Enter alone means no. KDE's program needs a window of its own for that, ours shows the one for passwords with a third button.
- With two brackets that nobody has closed, KDE's looks for something else. Ours closes them at the end.
- A folder directly below `/`, such as `/opt`, is in the index if it's on the list. KDE's only has what is in it.
- `baloosearch6` always shows files of the same second in the same order. With KDE's, that is luck.
- `balooctl6 disable` and `monitor` leave a service alone that isn't running. KDE's start it by saying goodbye to it.
- If no service can start that would hear `balooctl6 suspend`, `resume` or `check`, ours also says why. KDE's only says that it's done.
- `balooctl6 index` lets the reader look into the files, so a broken one can't take it along. It leaves out texts of more than 10 MB, and knows a text that is called `.jpg` as a text, like the service. KDE's command goes by the name there. What is in a file that the index knows by name already gets into it, too; KDE's forgets that.
- `balooctl6 clear` takes a folder out with everything in it. KDE's leaves the files in it behind, without a place.
- `balooctl6 index` also looks again at a file that has changed since or that has another name now, and `clear` finds a file that is gone by its name alone. What both have to say comes after the work, so nobody waits for a slow reader. Names that aren't text are not mistaken for others.
- After `balooctl6 config rm excludeFilters`, what somebody has taken out stays out. The service only adds what is new in KDE's list to lists that are older, and so does `config` before it changes such a list.
- `balooctl6 config` keeps a folder on the list that is in another one of the list. KDE's forgets it with the next change, and when the other one goes, it's in the index. Two at the same time don't lose what the other one adds. What is locked says no, also to `enable` and `disable`.
- `balooctl6 indexSize` counts all of the file, also more than 4 GB, and `purge` says so if the service doesn't start again. KDE's waits forever. `purge` also waits for `balooctl6 index`, which would write into a file that is gone, and leaves the index alone if that takes longer than 30 seconds.
- Searches with more than a thousand brackets or changes between AND and OR find nothing. Dates before 1970 and after 2106 don't count as one of the days at the ends of what the index can write.
- `balooshow6` lists properties by their number, and `balooctl6 config` the kinds of files by name. With KDE's, the order is another one every time.
- As with KDE's, `balooctl6 config` only writes the settings. The service reads them when it starts.

## In place of baloo_file_extractor
This program opens every file that somebody has, also what strangers have sent. It is part of `crates/search`, because it needs the index, the words, the settings and the filters that are there, and one program on the disk is enough: the indexer starts itself once more as `search extractor`. The orders on its input, the answers on its output and the codes at its end are those of KDE's, so either program could take the place of the other.

Whoever reads a file may be taken over by it. So there are three of them, and the one that writes into the index never looks into a file:

| Process | What it does | What it can do |
|---|---|---|
| `search extractor` | hears the orders, opens the files, checks every answer, writes into the index | everything the user can |
| `search extractor inside` | says what kind a file is and reads it (`inside.rs`) | use the files that are handed to it, already open, and answer |
| KDE's `baloo_file_extractor` | reads what needs a large library, a few files at a time (`theirs.rs`) | read `/usr`, `/etc` and just these files, and write into a folder in `/run/user` that is deleted afterwards |

Neither of the lower two can open a socket, start a program, write a file of the user, look into another process or send it a signal (`sandbox.rs`). Landlock takes away the files, and seccomp the calls to the kernel. Our own reader may use 26 calls, none of which takes a name of a file, and it can't have memory for programs. KDE's program has to load its libraries, so it has a list of what is forbidden instead. Both rules stay until the process ends. There are two exceptions for starting programs, and only for KDE's: with documents of old versions of Office it may start `catdoc`, `xls2csv` and `catppt`, if somebody has installed them; and if somebody has installed more readers for KDE, it may start whatever is in `/usr`, because nobody knows what those need. All of these are in the same cell: no network, no files of the user but those of the round, and nothing to write but that folder. On a kernel without one of the two, the other one still holds, and without both the files are read all the same; the journal says what is missing. What KDE's program writes is an index of its own. The front hands it, open, to our reader, which goes through its pages by itself (`pages.rs`), because LMDB believes what is in its files.

| File | What it reads |
|---|---|
| `text.rs` | everything that is a text for the list of kinds: notes, source code, web pages, desktop files. UTF-8, and UTF-16 with a mark |
| `csv.rs`, `po.rs`, `postscript.rs` | tables, translations of programs, the comments at the beginning of PostScript |
| `xml.rs` | any other XML, and the reader that all documents below use |
| `documents.rs`, `zip.rs` | documents of LibreOffice and of Office since 2007, FictionBook, drawings in SVG, pictures of Krita |
| `png.rs` | the size of a picture and simple notes in it |
| `dates.rs`, `found.rs` | dates as Qt reads them; words, properties and their JSON as KDE writes them |

Ours only reads what is certainly in order, and stops as soon as something is odd. Then KDE's program reads the file in its cell. So whatever ours says is what KDE's would have said, and nobody has to copy how Qt deals with broken documents. KDE's reads by itself: PDF, music, films, photos, EPUB, MOBI, AppImages, documents of old versions of Office, texts in old encodings, and XML with entities of its own. Those need Poppler, TagLib, FFmpeg, Exiv2 and others, all large, and a cell holds them just as well. If somebody installs more readers for KDE, or some are missing, everything goes to KDE's program.

Every loop has an end: texts up to 32 MB, 8 million words, documents up to 64 MB and 128 MB for a part that is packed, 256 elements within each other, a million elements. Ours has 1 GB of memory and one minute of the processor for each file, KDE's 2 GB and one to five minutes, by the size of the file. A file that takes longer, or crashes its reader, is marked as failed, and the others go on.

`tests/compare/extractor.rs` gives both programs the same index and the same orders (`same_reader`), and compares everything they say and all twelve tables afterwards. `same_contents` does that with made-up documents of every kind, `damaged_files` with broken ones. In `locked_in`, the test takes over both readers with a debugger while they work, and tries 41 ways out. `other_kernels` takes Landlock and seccomp away, one at a time and both. `files_of_the_system` reads what is in the image, about 2300 files with 500 endings. `old_office` and `more_readers` make programs that KDE's starts for a file, because the image has none; both programs also try to get out of the cell. Each of these two tests has a `/usr` of its own, so that nobody else sees them.

All of this has a price, and it's in time. For 2000 texts, ours needs about a fifth more of the processor than KDE's; for 1000 documents, 2.6 seconds instead of 1.6, because each round with an odd one starts KDE's program in a cell; for photos, music and PDF two fifths more. At its most, it needs 29 MB instead of 32 to 47 with texts, 21 instead of 15 with documents, and 52 instead of 46 with photos and music. It runs with the lowest priority (`reading_cost`).

Different on purpose:
- Files that only KDE's program can read come last in a round of 40.
- A file that crashes its reader or never comes to an end is given up at once. KDE's program ends with it, and the indexer has to find out whose fault it was.
- KDE's guesses in which encoding a text is, even when it's good UTF-8 or has only plain letters. A note that just says `some words` is a handful of Chinese letters for it, so nobody finds it. That happens to about every fifth short note (`wrong_guesses`: 88 of 400). Ours reads all of those as UTF-8.
- A table with a quote that is never closed is read to its end. KDE's goes round in circles there.
- What isn't a text by its kind but has more than 32 MB of text in it is left out as too large, like texts of more than 10 MB.
- When somebody has taken all endings off the list of files that nobody wants, KDE's leaves out every file with a dot at the end of its name.
- KDE's makes a regular expression of that list. Ours knows `*`, `?` and `[a-z]`, and everything else is the letter that it is: `*.c++` doesn't leave out all files that end with `.c`.

## In front of xdg-desktop-portal-kde
Programs in a sandbox, such as Flatpaks, ask xdg-desktop-portal, and that asks a program of the desktop. KDE's one has windows for files, printers, screens to share and more. It starts with the session and stays, because xdg-desktop-portal wants to know its properties. `crates/portal` stands in front of it: it knows the properties and does the small things itself. KDE's program only starts for files, printers and control from afar, and for "Open with" in KDE's own programs, and ends five minutes after the last window. Ours needs 0.8 MB instead of 7 to 14, and is ready after 0.05 seconds instead of 0.2 to 0.5. After its first window KDE's keeps 26 MB; ours has 17 while a window is open, and then nothing of them.

| Part | Who | |
|---|---|---|
| Settings | `settings.rs` | light or dark, the accent colour, animations, `kdeglobals`, the keyboard on the screen, a folded screen |
| Settings, Lockdown | `gnome.rs` | the settings of GTK's programs, and what nobody may do: see where the computer is, for example |
| Inhibit | `inhibit.rs` | keeps the computer awake for a program, and says when the session is locked or about to end |
| Background | `background.rs`, `windows.rs` | which programs have windows, and which ones start with the session |
| Access, Account | `access.rs`, `account.rs` | questions of xdg-desktop-portal, such as the one for the camera; the name and the picture of whoever is here |
| AppChooser | `chooser.rs` | "Open with" for a file or an address |
| DynamicLauncher, Email | `launcher.rs`, `mail.rs` | a website in the start menu; a letter in the mail program |
| Screenshot | `screenshot.rs`, `camera.rs` | a picture of the screen, or the colour of one point |
| Usb, Wallpaper | `usb.rs`, `wallpaper.rs` | devices for a program; a picture for the desktop and the lock screen |
| GlobalShortcuts | `shortcuts.rs` | keys that work for a program while another window is in front |
| ScreenCast | `screencast.rs`, `recorder.rs`, `restore.rs`, `sign.rs` | screens, windows, areas and new screens that a program shows to others |
| everything else | `theirs.rs` | passes the calls on to KDE's program, and what that says back |

xdg-desktop-portal finds the programs for a desktop by name, and KDE's settings name `kde`. Our `packages/saphirre-services/portal/kde.portal` gets into `/usr/local/share`, which comes first, so that name means ours. Settings of our own wouldn't be enough: it reads KDE's as well, and asks everybody who is named in any of them for the settings of programs, which would start KDE's program at every login. Without our package, everything is KDE's again.

The settings of GTK's programs used to come from another program, xdg-desktop-portal-gtk, which started at every login only for that. It needed 20 MB and half a second of work. GLib's tool `gsettings` prints them all in 0.03 seconds; ours reads that when a program asks for the first time, and again when dconf says that something is new. Our `gtk.portal` in `/usr/local/share` leaves the two parts out, so nobody starts GTK's portal for them.

The questions have a window in a program of its own, `crates/portal-window`, which gets the texts in one line of JSON and answers with another one. If it ends without an answer, nobody has agreed. If the program that asks doesn't want to know any more, or xdg-desktop-portal ends, the window closes. Every question gets exactly one answer (`questions.rs`).

The compositor keeps the keys of programs, next to its own, and people can change them in the settings. A program may have what is there under its ID without a question; everything new needs one. The window reads the program's proposal itself, and asks the compositor who else has these keys.

The compositor makes recordings, and PipeWire carries them. Each session has a connection to the compositor of its own, and whatever ends the session ends that connection: the program, somebody's click on the sign in the panel, xdg-desktop-portal, or a crash of ours. The compositor then ends the recordings, in 7 to 60 milliseconds, so none can be forgotten. What somebody has agreed to comes back as data in KDE's format, so either portal can read what the other one has kept. The window has live pictures of everything that can be chosen, and needs 56 to 59 MB with them instead of 73 to 86. It's a new program each time, so it's there after 1 to 1.3 seconds, and KDE's after 0.8 to 1.5 when that is running already. The first one takes both 3 to 6 seconds. All this was on a busy computer. A recording needs half a megabyte. `same_recordings` asks both for the same 120 random things, with the data from before, and `recordings_end` tries every end that we know of. `tests/shell/recordings.sh` shows the windows side by side.

Control from afar is still KDE's, with the clipboard and the input for other computers that belong to it. Whoever has it can answer our questions with it, and open the lock screen if they know the password: `tests/shell/recordings.sh` does both. No window learns where a key comes from, only the compositor knows. Before this part can be ours, the compositor must keep such input away from the lock screen, our questions and the window for the administrator's password.

What passes through keeps its order, its files and its errors (`crates/kde/src/gate.rs`, which the modules use as well). KDE's program stays as long as there is a session with it: control from afar, for example, with the screens that belong to it. Since it isn't always there, ours says so if it crashes, and the program hears that this is over. If somebody closes a question right after asking it, KDE's program doesn't know it yet and its window would stay; ours tries again until it's gone.

Different on purpose:
- KDE's wakes xdg-desktop-portal up for ten seconds whenever another window becomes the active one. Ours only says something when a program in a sandbox opens its first window or closes its last one, and doesn't look at windows at all while there is no sandbox.
- If xdg-desktop-portal ends, the computer may sleep again. With KDE's, whatever a program asked for before that stays.
- If a program wants to stay when somebody asks whether the session can end, the others hear that it goes on. KDE's leaves them waiting. At the moment nobody asks, neither in KDE nor here.
- Programs in a sandbox have only one name in the list of programs with windows. KDE's adds the name of the window when it becomes active.
- Changes of light and dark or of the accent colour are only news if they are different from before.
- Every question says who asks: the name of the program from the start menu, in the user's language, and its ID below. Nothing that comes from a program is formatting. In KDE's, a program can write links, pictures and headings into the question.
- Enter only agrees if somebody has gone to the button, and the button works half a second after the window has come. KDE's takes the first Enter for a yes, also if somebody was typing.
- A program can have three questions at once. More of them wait.
- KDE's loads the wallpaper that a program wants from the internet to show it, before somebody agrees. Ours shows its address. Without an address it sets nothing; KDE's goes on.
- If nobody has answered xdg-desktop-portal's question, because the program went away, ours says that. KDE's says no, and xdg-desktop-portal remembers this for good.
- A program can take back its question for the name of the user, and a program without a name can ask it, too.
- "Open with" can't say yes without a program: KDE's has an OK button that sends an empty name. The button for more programs is only there if there is a store.
- "Edit Info…" for a new entry in the start menu is only there if something can be changed.
- Nobody can allow an empty list of devices, and a device without a name shows its number.
- Two pictures of the screen in the same second are two files. A colour can take longer than 25 seconds.
- A picture of the active window never shows the question about it (the compositor sees to that).
- A program hears its keys from the first time on. In KDE's, a new program only does after its next start.
- Only a person's no to keys is kept. With KDE's, nobody is asked again after the program has closed the question itself or crashed.
- Keys work until the last session of a program that wants them is over. With KDE's, the first one that ends takes them from all others.
- What somebody has deleted in the settings needs a question again. With KDE's, the program gets the keys back if it's still running.
- A program can't propose a letter, Enter or the arrow keys alone, nor keys that the compositor doesn't know. People can still choose them.
- What a program calls its keys stays as it is; KDE's takes each `&` away. Keys in several steps are named in full after a new start, too.
- The window says what is wrong with keys, below them. KDE's only shows a sign, and says it when the pointer is there.
- Keys that something else has can't be agreed to. KDE's shows its sign, but OK works, and then both have them.
- What a program leaves out for a while and wants again isn't asked about twice. KDE's asks, and doesn't care about the answer.
- If a program calls its keys something else, the settings show it at once, not only after its next start.
- Files for a letter can have `%`, `#` and `?` in their names. If the mail program can't be started, ours says so. KDE's says that all is well, or with Thunderbird nothing at all, for ever.
- A click on a screen or a window chooses it, and "Share" says yes, as does a double click. In KDE's, a single click is a yes, and "Share" is only there if several things can be chosen.
- The question whether a program may have the same again without asking is only there if it wants that. KDE's always asks, and the answer often counts for nothing.
- What somebody has agreed to comes again without a question only if it is exactly that: the same program, the same screens by maker and model, and each window with its title, unless there are more windows with that title than before. KDE's looks for similar titles and counts them, so it can record a window that nobody has agreed to; it takes another screen for the old one if it's in the same place, and forgets what is missing if there is an area or a window as well.
- The list of screens and windows follows what happens while the question is open. If something chosen is gone, it has to be chosen anew. The only thing there is chosen from the beginning, but never one that comes later, nor another screen with the same connection.
- The sign in the panel is there for as long as a program can see something. KDE's only shows it while the program looks. The name of the program isn't formatting in it.
- If the compositor can't record, a message says so. KDE's opens a window in front of everything.
- A session that a program has taken back while it was made is gone, and its name is free. Two sessions that begin at the same time never have virtual screens with the same name.

## In place of startplasma-wayland

`saphirre-session` starts the desktop itself (`crates/session/src/desktop.rs`): it collects the variables that all programs need, gives them to systemd and the bus, starts `plasma-workspace-wayland.target`, and waits until the compositor and the logout are both gone. Then it puts systemd's variables back as they were.

- **Variables** (`environment.rs`) don't become ours. Console mode, which can come next, starts as if there had been no desktop.
- **The theme** (`defaults.rs`) writes what it wants into `~/.config/kdedefaults`, which is in front of the system's settings. That happens only if the theme isn't the one from last time: after a change by hand in another program, an update that replaced it, or at night. The colours follow the file of the scheme, which has a checksum in the settings.
- KDE doesn't find colour schemes whose file has another name than it expects (`rice-onyx` would have to be in `RiceOnyx.colors`), so an update of them never arrives. Ours finds them.
- KDE waits for good if the desktop doesn't start; one has to know how to get to a console. Ours ends after a second, and the login screen is back.
- `systemdBoot=false` in `startkderc` still starts KDE's program. It's the only way without systemd, and good for comparing.

KDE's unit for the compositor starts `kwin_wayland_wrapper` as before. That is ours now, see "In place of KWin's helper programs". `saphirre-session sound` plays the sound at login if somebody wants one.

**The splash screen** (`crates/splash`) has windows, so it needs as much as KDE's. It must be called `ksplashqml`: the compositor lets a program with this name fade away at the end. It counts how many parts of the desktop have said that they are ready. The starter is one of them, long before the splash screen is there; for this, the bus starts `saphirre-session wait org.kde.KSplash`, and keeps the message until that has found the name. `tests/shell/splash.sh` compares the pictures with KDE's.

**The question before the end** (`crates/logout-window`) is in place of `ksmserver-logout-greeter`, again with KDE's name because of the compositor. What it looks like comes from the shell, and themes find the same names in it as before. One thing is new: if a program doesn't let the computer shut down, the question says which one and why, instead of ending the session for nothing. Pacman is such a program: `saphirre-snapshot`, which its hook calls before every change, blocks the shutdown until pacman has finished. `tests/shell/logout.sh` presses the same keys in both programs and compares the pictures and the calls; its login service is made up, so that nothing shuts down for real.

| | KDE's | ours |
|---|---|---|
| until the desktop is asked to start | 42 ms | 7 ms |
| memory of the starter | 3.9 MB | 0.6 MB |

The comparison (`tests/services/compare.sh session`) has a made-up systemd. It compares the calls, what was given to systemd and to the bus, what programs find that the bus starts, and every file in the settings: for each theme that we have, for random ones, by day and by night, with scripts, languages and old folders.

## In place of plasmalogin
`crates/login` shows the login screen and opens sessions. It runs as root on every computer, in place of `plasmalogin` and `plasmalogin-helper`. A drop-in for `plasmalogin.service` in `saphirre-shell` switches it on; KDE's settings, its PAM files and its protocol stay. It takes 0.6 MB instead of 5.7, and 4.6 instead of 7.3 for each session; from the password to the session it's 0.21 s instead of 0.28.

- **One program for each session.** PAM puts the program that calls it into the session, so there has to be another one for each. It's the same program again, called with `open`. It gets an order in JSON on its input, says what happens in the same way, and stays until the session has ended. It gives up root's rights only right before it starts the session's script.
- `pam.rs` has all calls to PAM, `terminal.rs` those for terminals. `words.rs` has what the login window and we say to each other: the format of Qt's data streams, at most 64 KiB, and gone from the memory once it's read.
- **Whoever has a session** goes back to it with their password, to where they left it.
- **`saphirre-session login`** (`crates/session/src/login.rs`) starts the login screen's compositor, window and wallpaper, in place of `startplasma-login-wayland`.

Different on purpose:
- The login screen comes back after every session. KDE's daemon takes an exit code of 1 for a wrong password, and then the screen stays black. The same happens there if the login screen itself fails, or its compositor crashes.
- An expired password is refused, with the reason. KDE's waits for the answer to a question that nobody sees.
- The reason why somebody can't log in stays on the screen: too many attempts, for example. KDE's writes "Login Failed" over it a moment later.
- A session that doesn't start says so on the next login screen.
- If the login screen crashes again and again, we wait a little longer each time. After five times, there is a text on the first terminal that says how to get to a console.
- After a restart of the service, nobody is logged in automatically who has logged out before. After a session of a few seconds, neither.
- When the service ends, it closes the sessions properly. KDE's kills its helper after five seconds, and PAM never hears about the end.
- Only the login screen's user can talk to us. KDE's sockets are in `/tmp`.
- Names of sessions with a path in them are refused, and names of seats with odd characters work.
- Sessions whose program isn't there (`TryExec`) or that are hidden don't appear, and commands may have quotes. KDE's scripts take them apart at every space.
- PAM knows the terminal and the user's groups from the beginning, and files that its modules leave open don't get into the session.
- When systemd's service for sessions starts again, the sessions stay. A shutdown that somebody cancels brings the login screen back.

**The window** (`crates/login-window`) is in place of `plasma-login-greeter` and `plasma-login-wallpaper`: one program for the password and the picture behind it. It looks like the lock screen, and both have the same card, people, tiles and button from `qml/Saphirre/Desktop`. It takes 65 MB of its own; KDE's two programs take 134 together. `facts.rs` finds the users, the sessions, and who was here last; KDE's settings for the login screen stay valid, with every wallpaper plugin. What is new:
- The card is there from the beginning, on the first screen. After a minute without a key, only the clock stays, and five minutes later the screens go dark.
- Whoever types wakes it up, and the first letter counts, also in front of dark screens.
- If a program doesn't let the computer shut down, it says which one and why.
- With the keyboard on the screen, the card moves up.
- The wallpaper can be any of KDE's plugins, but they run in the same program as the password. Only root chooses them.
- KDE reads `/etc/plasmalogin.conf.d` before its own defaults, which then win. Ours reads it after them.

`tests/shell/login.sh` presses keys in both windows, with a made-up service behind them. `LOGIN=1` gives it the compositor of the login screen. `tests/shell/lock.sh` shows the lock screen; look at it, too, after a change to the parts they share.

The comparison (`tests/services/compare.sh login`) has real users and passwords and a made-up logind. A script that says what it got takes the place of the login screen and of the sessions. Terminals and everything else are tested in the virtual machines, where every test begins with a login.

## In place of kscreenlocker_greet
`crates/lock-window` is the program of the lock screen. The compositor starts it, ours or KDE's: options, environment, signals, the line on its output and exit codes are the same. The look comes from the shell, and other people's lock screens for Plasma find the same names as before. KDE's package stays for its texts, its settings page and the rules for PAM.

| File | What it does |
|---|---|
| `main.rs` | options and signals. It is the only place that ends with 0, which means "unlocked" |
| `auth.rs` | which way to unlock is asked, and what its answers mean |
| `crates/lock-worker` | a process of its own for each question to PAM, without Qt. `crates/login/src/pam.rs` has the calls |
| `kde.cpp`, `types.h` | the windows, the wallpaper, and the names for QML |
| `Fallback.qml` | a plain lock screen, in case the theme doesn't load |

**Secrets.** Only the window and its worker have the two ends of their socket. KDE's has a D-Bus server for that, with an address. No other program of the user can look into either of them, and the worker dies with the window. It's opened once at the start, so an update can't put another one in its place while the screen is locked.

With our theme, the window needs 55 to 60 MB. KDE's needs 54 MB at best and 95 MB in other runs. Its two workers need 3.2 MB all the time, ours 1.2 MB while somebody is there. Both cover the screen after 0.3 to 1.2 seconds, depending on what else the computer does, and ours is a little earlier most of the time.

Different on purpose:
- Any exit of the program but the one after PAM's yes counts as locked, also if a library calls `exit(0)`.
- Whoever knows the password gets in, also after PAM has failed a few times without asking, or after the worker has crashed. KDE's gives up on the password then, until the next time the screen locks. Ours asks again after a second.
- A password that somebody has typed before PAM asks for it counts. KDE's loses it. Themes don't hear the question then, because it has its answer.
- A second request to lock ends what PAM is still thinking about, for example when the lid closes. With KDE's, the screen can open after that.
- If the way that somebody has chosen doesn't work, the password is back. Not every theme has a list to choose from.
- After a right password, the program ends after 1.5 seconds even if the theme forgets to. Without a question, for somebody who has no password, the theme's button decides, as with KDE's.
- Ctrl+F10 brings the plain lock screen, for a theme that loads and then doesn't work.
- A worker only runs while somebody is there, and there is a new one for each question to PAM. KDE's two are there from the beginning, and wait.
- Themes hear when the pause after a wrong password begins and ends (`inPasswordDelay`).
- A theme may answer or choose another way in the same moment in which it hears the question. KDE's loses such an answer, and crashes with the other.
- Each screen has its own `wallpaper`. With KDE's, all of them get the last one's.
- Our theme shows the card on the screen that has the keyboard as soon as somebody types, and Enter counts there if letters are in the field. With KDE's, letters only show the card on the screen with the mouse, and the first Enter on another one does nothing. The keyboard only goes to another screen when the mouse does or somebody touches it, because Qt loses letters on the way. The first move of the mouse doesn't hide the card.
- With our theme, PAM goes on when the card hides after Enter, because the mouse went to another screen or ten seconds are over. A yes opens the screen, and a no is there with the next card. Escape or a letter takes the password back, and the letter is the first one of the new password. With KDE's, hiding the card throws the password away, and letters after Enter do nothing. `tests/shell/locked.sh` tries all of this with one screen and with two.

The comparison (`tests/services/compare.sh lock-window`) has real users and passwords, and a theme that writes down what it hears. `own_random` does everything in any order and looks whether the screen opens. `tests/shell/lock.sh` presses the same keys in both programs and compares the pictures. `OUTPUTS=2` adds a second screen that goes away and comes back.

## Which screens to use
`crates/screens-window` is the panel that comes with the key for screens (or Meta+P), in place of KScreen's `kscreen_osd_service`. The bus starts it. `displays.rs` knows the screens, plans the change and sends it to the compositor with KDE's own protocol. `tests/shell/displays.sh` compares every choice with KDE's.

Different on purpose:
- With three screens or more, every choice works. KDE's does nothing then. The others keep their order next to each other.
- With only one screen, what needs another one is greyed out. That changes when somebody plugs one in while the panel is open.

## Screens from a terminal
`crates/screen-tools` is in place of `kscreen-doctor`, which scripts, programs and people call to see and change screens, and of `kscreen-console`, which says more to whoever looks for a mistake. The links are in `/usr/local/bin`, like those of our other small tools, and it looks at its name in the same way.

- `compositor.rs` speaks KDE's own protocols, with the Wayland library that `crates/screens-window` uses. It reads everything about the outputs and sends a change in one piece, in KDE's order: the compositor does all of it or nothing.
- `orders.rs` reads settings such as `output.eDP-1.scale.1.5`. `screens.rs` has the numbers that say which screen comes first. `show.rs` and `json.rs` print, `numbers.rs` reads and writes numbers like Qt.
- `console.rs` is `kscreen-console`, with what screens say about themselves (EDID).
- The options come from `crates/kde/src/options.rs`.

What is odd in KDE's `kscreen-doctor` stays, because scripts may count on it: the exit code is 0 also when a setting was wrong or the compositor refused, settings next to `-o` or `-j` do nothing, a brightness that isn't a number is 0, and `-o` shows the chosen lowest brightness 10000 times too small. The second number for red in `kscreen-console` lacks its two lowest bits.

Different on purpose:
- It gives up after 25 seconds without an answer, with exit code 1. KDE's waits for good, also after `--dpms` with a word that it doesn't know or on a system that can't do that.
- If nobody knows which output is active, nothing changes. KDE's does what came before `activeOutput` and leaves out the rest.
- A scale of `nan` or `inf` is wrong. KDE's sends a large negative number, and also for a brightness of more than 2147483647 nits.
- An output or a mode that went away in the meantime stops the whole change. KDE's sometimes hears it too late and changes the others. Settings that somebody else has changed in that moment stay.
- Without a compositor, it says so. KDE's crashes.
- It also says that the compositor refused if there's no reason. KDE's says nothing then.
- What is wrong is always on the error output. KDE's writes some of it to the journal when that isn't a terminal. Remarks for developers are left out.
- `kscreen-console` doesn't need the journal to be read: everything is on the usual output, also in a pipe. After a change, it says once that the priorities may be different, not once more each time, and shows the size of a screen that was turned on its side. The help is in English, where Qt translates its own part in KDE's.

`tests/services/compare.sh screen-tools` has both next to each other with a made-up compositor that writes down every request. `tests/shell/screen-tools.sh` does the same with the real one.

Reading the screens takes 2 ms and 4 MB with ours, 22 ms and 26 MB with KDE's.

## In place of krunner
`crates/krunner` is the search field that opens with Alt+Space or when somebody types on the desktop. What it finds still comes from KDE's runners, and the list with that from Milou. Only the program around them is ours. The bus starts it when somebody needs it for the first time, and then it stays.

- `words.rs` reads the options. A second start sends its words to the first one, so both read them there. `--author`, `--license`, `--desktopfile` and Qt's own options such as `-platform` and `-style` are unknown options here.
- A second start writes to the first one by its address on the bus, not by the name, and the activity service is asked only when it comes, not when it goes. KDE's can wait five minutes for itself when the first one leaves in that moment, and ours started the activity service again whenever it ended.
- `bus.rs` answers all calls, knows the settings and the activity, and makes sure that there is only one of us. Calls are done one after the other, and whoever asked gets the answer when the window has done it. Until there is a window, they wait.
- `talk.rs` is what the window knows. `qml/Main.qml` is the window: where it is, when it opens and when it closes. `qml/RunCommand.qml` is KDE's file with other names for the settings; compare it with KDE's after an update.
- `kde.h` has what has no interface for QML: Plasma's shared engine, the names of the runners, the selected text, the screen by its name, and the slide out of the edge.

Different on purpose:
- The window is always as wide as what is in it. KDE's only looks at that when the height changes, too. With a single runner, the button that keeps it open is cut off there, and without the help button there is a gap.
- `Pinned` is written at once. KDE's writes it when it ends properly, and forgets it if the session ends first.
- `-c` searches for the selected text once we have the keyboard. If somebody closes the window before that, it's forgotten. KDE's then searches for it the next time.
- A second start talks to the first one without starting Qt. If the first one says nothing, it gives up after half a minute, not after five.

It opens as fast as KDE's (about 50 ms for the first time, 6 after that), and a second start takes half as long. It takes about 3 MB more memory of its own, 75 instead of 72 in the comparison: that's the program's own code, much of it for the bus. KDE's uses Qt's, which has to be there for the runners anyway.

`tests/services/compare.sh krunner` has both next to each other on an X server that nobody sees, with a made-up runner that writes down what it is asked. After every step, the windows, the pictures, the searches and the history have to be the same. `tests/shell/krunner.sh` shows both in the compositor.

## In place of KDE's small tools
Scripts, other programs and the window for new themes call these by their names. `crates/tools` is one program for all of them: it looks at the name it is called by. Each alone would bring its own copy of the code for options, settings and the bus. The links are in `/usr/local/bin`, which comes before `/usr/bin`, where KDE's stay.

| Name | File | What it does |
|---|---|---|
| kreadconfig6, kwriteconfig6 | `settings.rs` | reads and writes settings files, and tells programs about it |
| plasma-apply-colorscheme, plasma-apply-cursortheme, plasma-apply-desktoptheme | `themes.rs` | lists themes and changes to one |
| plasma-apply-wallpaperimage | `themes.rs` | asks the desktop to show a picture |
| plasma-apply-lookandfeel | `looks.rs` | lists global themes and changes everything to one |
| kquitapp6 | `programs.rs` | asks a program to end |
| plasma_waitforname | `programs.rs` | waits until a program is on the bus, or gone |

`crates/kde/src/options.rs` reads options, complains and explains like Qt's QCommandLineParser. What the files mean is in `config.rs` next to it. All of our programs use both, so that it is the same everywhere. That includes what is odd in KDE's: a wrong escape sequence spoils the rest of its value, `[$i]` alone also moves the keys after it into a group without a name, and `Name[de]` becomes `Name[de_DE]` when a German program writes the file.

Different on purpose:
- Everybody hears about a change. KDE's `kwriteconfig6 --notify` often ends before the bus has read its message.
- `plasma-apply-colorscheme --accent-color` writes first and tells the programs then. With KDE's, they can still read the old colors.
- They say on the error output why a file was not written, and then they don't say that it worked and don't end well, so that scripts notice. Remarks for developers are left out, and so is the window that KDE's opens when the settings can't be written.
- A file with a hundred or more broken lines stays whole. KDE's stops reading there, and loses the rest when it writes.
- Carriage returns inside the first line of a file stay. KDE's loses them, only there.
- A group that the system locks isn't locked in the user's file as well, where nobody would unlock it.
- What is locked in a file stays, also if somebody locks it while a program waits to write it, and if a group has nothing else in it. KDE's writes the lock of a deleted key as `[$di]`, which it doesn't understand itself. Ours reads that, too, and writes `[$id]`.
- Names of groups that aren't text stay different, a mark for UTF-8 at the start of a file isn't a part of the first name, and a key that begins with `#` doesn't become a remark.
- A settings file of somebody else isn't emptied before the new text is there. A pipe or `/dev/null` in its place stays one.
- A color scheme without a file of its name changes nothing. KDE's takes all colors away, for example with `My` out of `My.Dark.colors`.
- `kquitapp6` speaks to the program that it has found, not to one that takes its name a moment later. `plasma_waitforname` doesn't wait forever if the time is no number, and without a bus it doesn't say that a program is gone.
- If the file is a link to one that isn't there yet, that one is made. KDE's writes nothing and doesn't say so.
- The help is in English like all that these tools say. In KDE's, Qt translates its own part of it. In lists of themes, letters like ä come where most languages have them, also in Swedish.
- The tools for themes don't need a screen. A path without a name in it, like `/`, and names that can't be on the bus get an answer. KDE's crash.

A call takes 3 to 6 ms instead of 15 to 78, those that talk to another program about 12 instead of 20 to 25. The memory is 3 to 5 MB instead of 14 to 29, and 0.2 to 0.4 MB of it their own instead of 1.3 to 3.7. All of them together are one file of 3 MB.

`tests/services/compare.sh tools` calls both with random options, files, languages and rights in the same folder, and compares the output, the exit code, every byte of the files afterwards and all that was said on the bus. It makes each case that differs as small as it can.

`plasma-apply-lookandfeel` is only the name: the work is in `crates/kde/src/look.rs`, and `saphirre-rice` calls that directly. A theme's values go into `kdedefaults`, and the user's own are taken away, so that they count.
- Apart from the theme's name, everything is written before the programs hear about it, in KDE's order. KDE's writes a file again for every value, and a program that reads one in between finds half a theme.
- A folder without a valid `metadata.json` and an empty name change nothing. KDE's changes to Breeze and remembers a theme that nobody finds later. A broken copy of Breeze in the user's folder makes KDE's crash with every theme.
- What the user had only goes when the theme's own value is written. The file `package`, which says whose values those are, comes last, so the next login repairs what is missing. If the theme's name can't be written, nothing changes, and two themes at the same time wait for each other.
- What is locked in the user's own files stays. KDE's takes it away.
- A wallpaper isn't a theme, and a name can't lead to another folder. The layout only comes from a theme that is installed.
- Themes with `Hidden` look like themselves, not like Breeze. Paths can lead over links and end with a slash, and a folder with the name of a theme where somebody stands doesn't matter.
- An accent color that can't be read counts as none. KDE's writes colors called `invalid` then. A lock on a group also holds for the groups inside it.
- Archives, `--author` and `--license` go to KDE's program in `/usr/bin`. The window for looks in the settings has KDE's library in it and stays KDE's.

A list takes 2 ms instead of 24, and a look 5 instead of 32 to 46. The memory is 6 MB instead of 34 to 44, and 0.8 of it its own instead of 4.4 to 5.5. The same comparison has made-up themes with parts missing, broken or odd. `tests/shell/lookandfeel.sh` changes a running desktop with both.

## In place of KWin's helper programs
KWin brings four small programs along. Ours have their names and their places, so the compositor, KDE's unit and KDE's own start find them as before. `packages/saphirre-facet/helpers.sh` installs them. Only the two `.desktop` files, which give the windows a name, still come from `facet/src/helpers`.

**What starts the compositor** is `crates/facet-wrapper`, as `kwin_wayland_wrapper`. If it's wrong, nobody has a desktop.
- `sockets.rs` opens the sockets for Wayland and X, with their locks, and writes the secret for X. They are ours, so programs that know how wait there for the next compositor after a crash.
- `files.rs` has the rules for those files of X. It's a copy of `facet/rust/bridge/src/files.rs`, word for word: the compositor opens the same files if it runs without this program.
- `keeper.rs` starts the compositor, and starts it again. It's a single thread that waits for the process, for SIGTERM and for SIGHUP, so none of them gets lost while it does something else.
- `main.rs` tells systemd, the bus and KDE's own start where the compositor is, and takes the name `org.kde.KWinWrapper` after that. The desktop waits for this name. It's in a thread of its own: a bus that hangs doesn't keep the compositor waiting.

Different on purpose:
- KDE's gives up after the eleventh crash of a session. Ours only counts those that come within ten minutes after a start, and says with its exit code that it has given up.
- After systemd has asked for another compositor once (SIGHUP), KDE's doesn't hear any more when one ends: the next crash leaves the sockets without a compositor. If there is no `kwin_wayland`, it waits for good.
- The locks go last. Another compositor that starts in this moment can't lose its new files to us.
- The next compositor only starts when the last one is gone. If not even SIGKILL ends it, because a driver hangs, ours waits, and still hears that the session should end. KDE's gives up on the next one and has none.
- Once somebody wants the session to end, no other compositor starts. KDE's starts one and ends it again.

**The windows** are `crates/facet-windows`, one program with two names: `kwin_killer_helper` asks what to do with a program that doesn't answer, and `kwin_dialog_helper` says how to get back a window that has lost its border or covers the screen. The compositor starts them for a window, and they stay above it. `killer.rs` ends programs, `undo.rs` has the other question, `kde.h` has what only KDE's libraries can do: the parent window, the keys, and the password for somebody else's program.

Different on purpose:
- A program that ends when it's told to is gone at once. KDE's always waits for four seconds, because only a parent can wait for a process the way it tries to.
- After that, KDE's sends the last signal to a number that may belong to another program by now. Ours holds on to the one that was there when the window opened.
- Windows without a title or without the name of a program can be ended, too.
- Under X, KDE's window goes away after "Wait Longer", but its program stays. The compositor thinks that the question is still there and never asks again.
- There are ten minutes for typing the password. KDE's gives up after 25 seconds.
- A program on another computer can only be ended with `xon`, which few people have. Without it, ours says so and stays. KDE's closes its window as if all were well.
- Unsaved data will be lost: KDE's window is sometimes too low for this sentence until somebody opens the details (in two of four previews). Ours always has the place for it.

Our windows end through Qt's loop, and under X they find their place above the middle of the other window themselves. With `std::process::exit` in the middle of a click, 7 of 36 ended with signal 11 on a busy computer.

`kwindowprop` (`crates/kwindowprop`) says what the compositor knows about the window that somebody clicks on. KDE's prints nothing for a window that is on more than one desktop.

| | KDE's | ours |
|---|---|---|
| until the compositor is started | 24 ms | 17 ms |
| memory of what starts it, all the time | 2.1 MB | 0.4 MB |
| until a question is there | 91 ms | 142 ms |
| memory of a question, while it's there | 12 MB | 18 MB |
| `kwindowprop` | 6 ms | 2 ms |

The memory is what no other program shares (`Anonymous`). The questions need more than KDE's because they are made of the same parts as our other windows, and look like them.

The originals aren't in our system any more. `tests/services/kwin-helpers.sh` makes them from the commit that imported KWin, and `tests/services/compare.sh` runs both: `facet-wrapper` with a made-up compositor that ends in all kinds of ways, hangs, and has programs connected while it starts again; `facet-windows` with programs that end, take their time, ignore the signal or belong to somebody else. It reads and presses the windows like a screen reader. `tests/shell/wrapper.sh` and `tests/shell/helpers.sh` do the same with the real compositor and take pictures.

KDE's `plasma-apply-lookandfeel` stays: nearly all of it is a library that the settings use, too.

## In place of KDE's tools that open and start things
`xdg-open`, scripts and other programs call these. `crates/open` is one program for all of them, like the small tools above, and it has its links in the same place.

| Name | File | What it does |
|---|---|---|
| kde-open, kioclient exec | `open.rs` | opens a file or link with the program that is meant for it; the second one also runs programs |
| kstart | `run.rs` | starts a program from the menu, or any other |
| plasma-open-settings | `run.rs` | opens a page of the settings |
| ktrash6 | `trash.rs` | empties the trash, or brings something back from there |
| kmimetypefinder | `kinds.rs` | says what kind of file something is |
| kioclient cat, ls, stat, mkdir, rm | `files.rs` | shows, lists and describes files, makes folders, and removes things |
| kdecp, kdemv, kioclient copy, move | `copy.rs` | copies and moves files and folders |
| kde-inhibit, kbroadcastnotification, kde-systemd-start-condition | `small.rs` | keeps the screen on while a command runs; tells all users something; asks a setting whether a service may start |
| kinfo | `small.rs` | says that the Info Center is missing, unless somebody has installed it |

What needs a window, the network or a decision is left to KDE's program of the same name in `/usr/bin`, which gets the same arguments. Each of ours finds that out before it does anything, so nothing happens twice. That is so for what else `kioclient` can do, addresses that are no files of this computer, `--interactive`, disks that can be taken out or are far away, a file system that has no files without names, a file that KDE would ask about before it runs it, a missing file, a kind of file without a program, programs in a terminal or as another user, lines in `Exec` that need a shell, files on other computers, X11, and a trash with links in the place of its folders.

- `address.rs` reads what somebody typed: a file, a link, or neither. `line.rs` makes the words to start from the line `Exec` in an entry.
- `start.rs` asks systemd to start a program as a service of its own, called as KDE calls it. A program that can be asked over the bus to show itself is asked. Only if systemd clearly says no is the program started in another way: without an answer it may run already, and that is an error.
- `recent.rs` writes the list of what was opened, which other programs share.
- `crates/kde/src/openers.rs` knows which program opens what, with all the lists of the user, the desktop and the system. `crates/kde/src/options.rs` reads options and explains them in the user's language, like Qt does.

How `copy.rs` keeps files safe:
- It looks at everything first: what is missing, what is in the way, and whether there is room. If something is wrong, nothing happens.
- A new file has no name until all of it is there. If the program ends before that, nobody finds half a file. Only `--overwrite` replaces anything, in one step. For a moment the new file is then called `.` and 16 digits and `.part`.
- What goes to another disk is deleted when everything has arrived and was written out, and only if nobody has changed it meanwhile.
- Whatever goes wrong while something moves, all of it is still in the old place or in the new one.

Different on purpose:
- `kstart --application` with a name that doesn't exist says so and ends. KDE's waits forever.
- Files in the trash called `.trashinfo`, `..trashinfo` or `...trashinfo` stand for nothing. With KDE's, emptying the trash then deletes the folder around it.
- Names in the trash that aren't text stay as they are. KDE's changes them on the way.
- Bringing back a file doesn't replace a link that leads nowhere.
- If a list of what was opened can't be read, it stays as it is. KDE's writes a new one with only one entry.
- What the beginning of that list says stays, such as names that other programs use in it. If something comes after its end, nobody touches it. KDE's writes a beginning of its own and leaves out the rest.
- That list is never longer than the settings say. KDE's stops looking after it once it is ten too long. And of two programs whose files have the same name in different folders, KDE's writes down the wrong one.
- A program that is asked over the bus to show itself gets the token that lets its window come to the front. KDE's sends an empty one.
- With `kde-inhibit`, the command can read what somebody types. KDE's lets it wait forever.
- When something in the trash can't be deleted, the complaint names the whole path.
- If a folder of the trash can't be read, `ktrash6 --empty` says so, deletes nothing that it knows nothing about, and doesn't call the trash empty. KDE's says that all is well.
- They say what went wrong on the error output, and leave out remarks for developers.
- `kioclient mkdir` makes folders that can be used. KDE's gives them rights that let nobody in, and then says that it couldn't make them.
- `kioclient cat` says so if the disk is full. KDE's says that all is well.
- Two things that would get the same new name are refused, and so are several things with one new name that isn't a folder. With KDE's, only the last one is left.
- A link never takes the place of the file that it leads to.
- Where something goes can be a new name without its whole path, as in `kdecp a.txt b`. KDE's takes that for a web address and fails. When it has to do the work, it gets the whole path.
- A folder with a slash after it, as the shell completes it, is the same folder. KDE's copies what is in it, and makes a folder with a strange name.
- If something in a folder can't be read, it is said. KDE's leaves it out and says that all is well. Then nothing of what was moved is deleted.
- Moved folders keep their rights and the exact time.

Opening a file takes 22 ms instead of 46 and 9 MB of memory instead of 39, starting a command 3 ms instead of 32, emptying the trash 2 ms instead of 36, and a message to all users 2 ms instead of 508, because KDE's waits half a second at the end. Moving a small file to another disk takes 3 ms instead of 43 and 6 MB instead of 35, listing a folder 1 ms instead of 51.

`tests/services/compare.sh open` calls both with random programs, lists, files and links in the same folder. A made-up systemd writes down what it is asked to start, and nothing is really started. The output, the exit code, every file afterwards and all that was said on both buses have to be the same. In the place of KDE's programs is a script there, so that the test also sees what ours leaves to them, and that nothing has happened before. One test does the same in a real compositor, with and without the token that lets a window come to the front.

## In place of KDE's helpers with root's rights
Some pages of the settings and the system monitor can't do everything with the rights of the one at the computer. They ask a program that the system's bus starts as root, and polkit asks for the password. Every program on the computer can call such a helper, so what it says counts as an attack until it has been checked. `crates/root-helpers` is one program for three of them, and a second, tiny one that has a single right and not root's.

| KDE's | File | What it does |
|---|---|---|
| ksysguardprocesslist_helper | `processes.rs` | ends, stops and slows down processes of other users |
| kcmplasmalogin_authhelper | `login.rs` | writes the settings of the login screen, and gives it wallpapers and the look of the desktop |
| fontinst_helper | `fonts.rs` | puts fonts into the system's folders, takes them out, hides them |
| ksystemstats_intel_helper, ksystemstats_xe_helper | `counters.rs` | reads how busy Intel's graphics cards are, for `crates/ksystemstats` |

- `host.rs` is what the helpers on the bus have in common. KDE's library calls them as before. First comes the check of all that was sent, then polkit's question, then the work. One thing at a time, and never for longer than two minutes.
- `files.rs` is for folders that somebody else can change at the same time. A folder is opened once and never through a link. Whatever happens in somebody's home happens with that person's rights only.
- What reads or writes a file of somebody else is a further program (`Errand`). A network disk can stop answering, people can have file systems of their own, and nobody can end a program that waits for one of those. KDE's helper for the login screen hangs for everybody then, until that disk answers or the computer is restarted.
- `packages/saphirre-services` has a unit for each of them that takes away what root could do otherwise. `counters` gets its right (`CAP_PERFMON`) from the package.
- KDE's `fontinst`, the program without rights that finds out what is a font, is still KDE's: it needs the C library fontconfig for everything it does.

Different on purpose, for all three on the bus:
- They only have polkit ask about their own actions. KDE's have it ask about anything, with root's rights and in the words of the program that calls.
- A process, a user or a file means the one from before the question. While somebody types a password, KDE's can end up with another one.
- Only the program that has asked hears what became of it. KDE's tell everybody, and KDE's library takes any end for its own.
- A failure is never number 0. KDE's library takes that for a success.
- If a program goes away while polkit asks, nothing happens.

Processes:
- Only signals and priorities that KDE's programs offer, at most 10,000 processes, and no signals for the first process. KDE's takes the number 4294967295 for "all".
- All of a wrong list is refused. KDE's does the first part of it.
- KDE's says that changing a priority has worked when it hasn't, and the other way round.

The login screen:
- Only settings that the page has, with values that it can have. KDE's writes any text into `/etc/plasmalogin.conf`: who gets in without a password, which program is the wallpaper of the screen where people type theirs.
- Files are replaced whole, and settings only change when all pictures are there.
- The login screen keeps its picture when something else on the page changes. KDE's empties it, because the page may not look into that home.
- Settings that the user no longer has go away there, too. KDE's deletes the wrong folder for that.

Fonts:
- Only files in `/usr/local/share/fonts` and `/usr/share/fonts`, and new ones only in the first. KDE's copies, moves, renames and deletes any file, for whoever has the password for fonts.
- Files of people are read and written with their rights. A font that leaves somebody's home is copied, so whoever still has it open can't change it afterwards.
- Nobody looks into fonts with root's rights. KDE's runs `fc-cache`. Without that, the first program that needs a new font reads it, with the rights of its user.
- The list of hidden fonts (`/etc/fonts/disabledfonts.xml`) is written at once, keeps those that were hidden before, and can have any letters. One file with several fonts of a family can be hidden.
- Hiding a font does as little as with KDE's: fontconfig 2.18 also reads files with a dot in front of their names. The page and its list still work.
- A helper file in fontconfig's folder (`00kde.conf`) and lists for X11's own fonts (`fonts.dir`) aren't written.

Counters:
- The right is only in use while the counters are opened, and gone before the first line. KDE's keep it until the end.
- The place of a card has to look like one. An engine that can't be read is left out. KDE's takes it for the first one.
- `crates/ksystemstats` stops reading a line that never ends.

The first answer after a start takes 4 ms instead of 23 (processes), 14 instead of 33 (login screen) and 27 instead of 56 (fonts). The memory of their own is 0.4 to 0.6 MB instead of 2.5 to 4.1. The counters take 7 ms instead of 11, and as much memory as KDE's. All end after ten seconds without work, as KDE's do.

How they are compared: `tests/services/compare.sh root-helpers`. Both helpers get folders of their own, a made-up polkit that says yes, no or nothing, and people who exist only there. KDE's page for the login screen, KDE's `fontinst` and KDE's library for processes call both, too. `tests/services/counters.c` is a made-up graphics card. `OURS=FOLDER` in front of the test program takes our programs from another folder, for planted mistakes.

## In front of the notifications in plasmashell
Every program that wants to say something calls `org.freedesktop.Notifications`, and a program that copies files shows how far it is through `org.kde.JobViewServer`. Both servers are inside KDE's plasmashell, next to the popups and the history. `crates/notices` takes their place. It isn't switched on yet: `packages/saphirre-services/notices.sh` puts it in, and `install.sh` leaves that out, because plasmashell has to start a little differently for it, and that start hasn't been tried with systemd on a running system yet. If it goes wrong, nobody takes notifications at all. `NO_SHELL=1 LIMIT=180 tools/preview.sh tests/shell/notices.sh` shows it with the real popups, but starts both by hand.

KDE's library has a way for others to watch notifications (`RegisterWatcher`), and ours has it, too. But nothing in plasmashell uses it: its lists only listen to the server in their own process. If somebody else has the name, KDE's server says that it's broken, the panel shows a crossed-out bell, and nobody can switch on "Do not disturb". So the panel can't be fed as a watcher without changing plasmashell. What works is this:

- Its two servers can be called under any name. `crates/panel-names` is a library of 100 lines that plasmashell loads before Qt (`LD_PRELOAD`). When plasmashell asks the bus for one of the three names, it gets `org.saphirre.panel.…` instead, and believes that all is well. The library takes itself out of the environment, so programs that plasmashell starts don't get it.
- Ours has the real names, and sends the panel everything once more under those others. What people click comes back as the panel's signals, and ours passes it on with the number that the program knows.
- The panel has to notice when a program ends: then the buttons go, and jobs have failed. So each program with buttons or a job has a connection of its own from ours to the panel, and that one closes when the program goes. A wish not to be disturbed has one, too.
- Ours chooses the numbers for the panel itself, so that a click can't arrive before anybody knows what it belongs to. The panel writes a line about each into the journal, that a program wants to replace something that isn't there.
- Somebody who starts plasmashell without the library loses nothing. It takes the names away from ours, as it does from everybody, and gives them back when it ends.

| File | |
|---|---|
| `main.rs` | waits for whatever comes next: calls, the panel, programs that leave, settings, time |
| `server.rs` | what happens with it, in the order in which it came |
| `notice.rs`, `job.rs` | one notification, and one job |
| `hint.rs` | what programs send along, read without trust in sizes and kinds |
| `markup.rs` | takes out of a text what isn't allowed in it |
| `programs.rs`, `sender.rs` | which program it is, what the menu says about it, and whether it's in a sandbox |
| `settings.rs` | `plasmanotifyrc`: who may pop up, who stays in the history, "Do not disturb" |
| `panel.rs` | the way to the panel and back |
| `ids.rs`, `limits.rs`, `interfaces.rs` | numbers, limits, and what can be called |

`org.saphirre.Notices1` at `/org/saphirre/Notices` says what is open, with the names that Plasma's lists have for everything, and whether it pops up and stays in the history. An applet of our own could be made from that alone. The tests use it.

What stays KDE's, inside plasmashell: the popups, the history and the badge with their sounds, "Do not disturb" when a window has the whole screen or a screen is shared, who has asked for it and why, the notifications of programs in a sandbox that come through the portal, messages to all users from the system's bus (`kbroadcastnotification`), and progress bars in the task bar, also those of programs that use Unity's signal for it. All of these read the lists in the same process, and are drawn by QML.

Limits that KDE's doesn't have (`limits.rs`):
- Texts: a title has 4 KiB, a text 16 KiB, names and labels 1 KiB each, and 20 buttons and 64 hints are enough. Longer ones are cut.
- One picture may have 4 MiB. All pictures that ours keeps together, or that wait for the panel, have 32 MiB; the oldest go first, or come without their picture.
- A program can have 200 notifications, and all together 1000. Then the oldest one of that program goes, and it hears that its time is over.
- A program can send 100 at once and 20 per second. After that it gets the error that KDE's has for programs that send the same twice.
- 50 jobs of one program and 200 in all, 20 wishes not to be disturbed and 200 in all, and 32 watchers.
- If the panel hangs, 2000 things can wait for it. Then nobody can send anything until it goes on.

Different on purpose:
- What isn't allowed in a text is taken out before anybody gets it. KDE's gives watchers the text as it came.
- A program in a sandbox can only close, replace or answer what is its own, can't watch others, and can't say that it is another program. If it tries to replace something of somebody else, its notification is a new one. With KDE's, everybody can do everything.
- A number that a program gives itself is never given to somebody else as long as it is in use, and after ours has started again, nobody gets one that another program may still have.
- Numbers of jobs begin with 1 000 001, because the panel has jobs with small numbers under the same path.
- An odd list of buttons is no list for watchers either.
- A program can end only one of its two wishes not to be disturbed, and the other one still ends with the program.
- If a program closes a notification and at once sends a new one with the same number, the new one stays.
- The clock can be set back without all similar notifications counting as repeated.
- If plasmashell crashes, what was open comes back, with buttons that work. Those whose time was over meanwhile don't pop up again, and their programs hear it.

Mistakes in KDE's (not reported yet):
- A program that has only changed a notification isn't watched. When it ends, the buttons stay there, and nobody is left who listens. Ours takes them out of its own list, but the popups are KDE's and keep them.
- A program that has two wishes not to be disturbed and ends one of them isn't watched any more. If it then crashes, nobody is disturbed until the session ends.
- A program can give its notification any number that isn't in use. Later somebody else gets the same one, and both hear what happens to it.
- Closing a notification that doesn't exist is answered with a signal that it has been closed.
- Further problems in KDE's matter for security and are left out here until KDE has heard of them.
- A notification that comes less than 50 ms after one with the same number was closed is lost.
- A notification that came while nobody wanted to be disturbed pops up afterwards, also if its program may never show popups. Ours says the same in its own list, because the popups are KDE's.
- After the clock was set back, every notification like the last one counts as repeated.

`tests/services/compare.sh notices` runs KDE's two servers, with the lists behind the popups and the history (`tests/services/notices.cpp`), next to ours, and lets made-up programs say the same random things to both: once with ours alone, and once with a panel of KDE behind ours. Every answer, signal and number, what a watcher is told, and every list have to be the same, apart from what stands at the top of `crates/notices/tests/compare.rs`. It also compares what is left of 20000 texts, and checks on ours alone what KDE's doesn't have: the limits, sandboxes, broken messages, and a restart of ours or of the panel. 25 mistakes planted in ours were all found.

Ours needs 0.5 MB of memory of its own instead of 5 at the start, and 0.9 MB instead of 8 after 90 notifications. A notification takes 1.1 to 1.4 ms instead of 4.4 to 4.6, and news from a job 0.8 to 1.6 ms instead of 1.0 to 2.1. KDE's is measured as the small program of the comparison, not as the whole plasmashell, and plasmashell keeps its lists all the same, so with both together nothing is saved. What is gained are the limits and the sandboxes.

## The last session, old settings and the list of programs
Three small programs that KDE starts at every login or logout. Nobody sees them, but a mistake in them loses settings or keeps somebody from logging in.

| KDE's | ours | What it does |
|---|---|---|
| plasma-fallback-session-save, plasma-fallback-session-restore | `crates/last-session` | writes down which programs have windows at the end of a session, and starts them again after the next login |
| kconf_update | `crates/settings-update` | changes the user's settings when a new version of a program calls them differently |
| kbuildsycoca6, `kded6 --check` | `crates/program-cache` | writes the file in which KDE's programs look up programs, menus and kinds of files |

**The last session.** `crates/shutdown` calls `last-session save` before it asks the session server to end, and systemd's unit for autostart calls `last-session restore`. This is for all programs that the session server doesn't know, which are nearly all on Wayland. The list is KDE's (`plasmasessionrestorestaterc`), so either can read what the other has written.
- `windows.rs` asks the compositor for its windows, without Qt. It tells this to everybody who isn't in a sandbox, so there is no entry in the menu for it.
- `save.rs` finds the entry in the menu that belongs to each window, by its name, its class, and the process that it belongs to.
- `restore.rs` starts them with `crates/open`, whose code for this is a library now. What that leaves to KDE's `kstart` is left to it here as well.
- KDE's `plasma-restoresession.service` calls the session server with `qdbus`, from Qt's tools for developers. Ours takes `busctl`.

Different on purpose:
- A window belongs to the entry that has its name, before others which say that such windows are theirs. KDE's writes down `org.kde.gwenview_importer` for a window of Gwenview, and so it doesn't come back.
- If several entries fit, it is always the first one that the menu shows. KDE's takes any of them. Two entries with the same name in different folders aren't mixed up.
- Names with `#`, `?` or `%` aren't lost, and nothing of the old list stays in the new one.
- What the session server starts is compared by its whole name. With KDE's, `k` doesn't come back if `gitk` is open.
- Autostart that somebody has turned off doesn't count. With KDE's, such a program never comes back.
- Nothing starts twice, and never more than 100 programs.
- A program whose entry is in a folder of the menu can be asked over the bus to show itself. KDE's puts the folder into the name that it asks for, and nobody has that one.
- A program that is only called `perl` makes KDE's end at once, and so nothing is saved. A wrong number or a `loginMode` that doesn't exist in the settings of the session server does the same to the other one. If the compositor says nothing, ours ends after 10 seconds, and the old list stays. KDE's waits, and the logout with it.

**Old settings.** Packages put lists (`*.upd`) into `/usr/share/kconf_update`, which say what has to run once for each user. `kconf_updaterc` says what has run. It has the options of KDE's: `--check`, `--testmode` and `--debug`, and files as arguments. Scripts get the same variables, folder and arguments.

Different on purpose:
- KDE's writes down that the last update of one file was also done for the next file. If that has one with the same name, it never runs.
- A script that reads something finds an end at once. With KDE's it waits for a minute, and then counts as not done.
- If a script hangs for a minute, everything that it has started ends with it. All of them together have 100 seconds, and what is left waits for the next login. With KDE's, ten that hang take ten minutes.
- Whatever isn't a file, or has more than a megabyte, is refused.

**The list of programs.** Every program of KDE's reads `~/.cache/ksycoca6_*` when it looks for a program, a menu or who opens what. The name has the language and a checksum of the folders in it. KDE's library writes this file itself if it finds that something has changed, so a mistake here would be in all programs. Therefore ours writes every byte as KDE's does.
- `menu.rs` puts the menu together from all files that take in each other, as freedesktop.org describes it. `xml.rs` reads them as Qt does: of a broken file, what comes before the mistake counts.
- `service.rs` reads entries, `cache.rs` finds out who opens what and writes everything, `dict.rs` makes the tables by name, which have checksums whose places depend on all names.
- `table.rs` has things in the order of Qt's tables. Any order is right, and with KDE's it is another one each time. In the test, KDE's program gets the same order by a small library, which also makes it notice when it uses something that it has deleted.
- `fresh.rs` finds out whether the file is still good, like KDE's library. `crates/modules` starts it with `--check` after the login. If something changes later, it starts it without.
- It never reads only what is new. That is quicker than KDE's when nothing is new, and it leaves nothing old in the file.
- A few things are left to KDE's program, which ours starts then: languages with more than one alphabet (`zh_Hant`), menus with rules of their own (`<!DOCTYPE Menu [`), in other letters than UTF-8 and Latin-1 or with odd names of elements, kinds of files for which nobody has called `update-mime-database`, `--author` and `--license`.

Different on purpose:
- KDE's keeps a program in the file after what its `TryExec` names has gone. Ours doesn't.
- A menu that takes in itself fills the memory with KDE's. So does a file in `applications-merged` that takes in one that isn't there: KDE's takes the usual menu in its place, and that takes in all of `applications-merged` again. Every program of KDE's hangs or crashes then as soon as it looks for something. Ours leaves out a file inside itself and takes no more than 500 files, and KDE's library is content with the result.
- If a menu and one inside it name the same old folder (`LegacyDir`), KDE's uses a menu that it has deleted already, and never ends. With ours, both have what is in the folder.
- After 8000 menus, 4000 of them for old folders, or 200 menus inside each other, ours takes no more. Two links to a folder above would never end. A name of a menu has 4096 bytes at most, with those of the menus around it, and all layouts together have eight megabytes. Ours has two gigabytes of address space and a minute of work, also for what it leaves to KDE's program, which has to end after a minute in any case: a small menu that shows all of 2000 programs 8000 times would make a file larger than that. Then ours ends, and the old file stays.
- `--menutest` also says where the file of each program is. KDE's looks for it in the wrong place, and says nothing there.
- Pipes, devices and entries of more than 4 megabytes count as broken files. If somebody else holds the lock, ours gives up after a minute, and what was there stays.

Writing down the last session takes 69 ms instead of 274, and starting it again 93 ms instead of 256, with 3 MB of its own instead of 5 or 6. Running what is new for the settings takes 2 ms instead of 27 and 0.2 MB instead of 1.3. Writing the list of the system's programs takes 180 ms instead of 236 (327 when KDE's finds nothing new), with 2 MB of its own instead of 4. These were measured while the computer was busy.

`tests/services/compare.sh last-session`, `settings-update` and `program-cache` run KDE's programs and ours in made-up homes with private buses. The output, the exit code, every file with its rights and all that was said have to be the same.
- For the last session, a made-up compositor has windows of real processes, and a made-up systemd writes down what it is asked to start. One test does it with real programs in the real compositor.
- For old settings there are random lists with scripts that fail, hang and read, and all lists of the system with random old settings of twelve programs.
- For the list of programs, every byte of the file is compared, except the time when it was written: with random entries, menus, kinds of files and lists of who opens what, many of them broken, with all programs of the system, and with every language that the system has a name for. Then a small program asks KDE's library about everything that is in our file. It has to say the same as with KDE's, and must not write a new one.
- `xml.rs` alone reads 40 000 short files with mistakes, and Qt has to find the same in them.
