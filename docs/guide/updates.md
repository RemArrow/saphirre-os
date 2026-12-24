# Update, go back, and fix

## Update

```sh
sudo saphirre-update
```

Saphirre follows Arch a few days behind: everybody gets the state of one day, after it was installed and used in automatic
tests. `saphirre-update --check` only looks. Restart after an update of the kernel or the desktop.

`flatpak update` updates Flatpak apps, `paru -Sua` those from the AUR.

## Go back

The system saves a snapshot before every change to its packages, and keeps the newest six. Your files in `/home` are not in them.

1. Restart. In the start menu, open **Snapshots** and pick one from before the trouble began.
2. Look around. This is only a visit: changes to the system are gone after a restart.
3. To stay there, run `sudo saphirre-snapshot restore ID` with its number, and restart.

`saphirre-snapshot list` shows the numbers. `sudo saphirre-snapshot create "before I try something"` makes one that is never
deleted by itself.

## When it doesn't start

- **The screen stays black or the desktop doesn't come**: restart and pick **Saphirre OS (backup kernel)** in the start menu.
- **Still not**: start a snapshot, as above.
- **The start menu doesn't come**: open the boot menu of your computer (usually F12, F11 or F8) and pick **Saphirre OS**.
  Windows updates sometimes put Windows first; the firmware settings can change that back.
- **The desktop comes, but something is broken**: Ctrl+Alt+F3 gives you a terminal to log in to, Ctrl+Alt+F1 or F2 leads back.

## Get help

Report a problem in the [issues of the project](https://github.com/RemArrow/saphirre-os/issues). Say what you did, what you
expected, and what happened. Then add a report, which you make in a terminal:

```sh
saphirre-report
```

It writes `saphirre-report.txt` into your home folder: which hardware and versions you have, and what went wrong since the
start. Names, addresses and serial numbers are taken out, and nothing is sent anywhere. Still, read it before you attach it.
It also works on the stick, but copy the file to somewhere else there, or it is gone when you turn the computer off.
