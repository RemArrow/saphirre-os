# Helping with Saphirre OS

You don't have to write code. Trying the image on real computers and [saying what happened](https://github.com/RemArrow/saphirre-os/issues/new/choose),
making rices, and making the guide in `docs/guide` clearer help just as much.

## Code

1. Set up the build as in the [README](README.md). Everything runs without root and leaves your system alone.
2. For anything bigger than a small fix, open an issue first, so that nobody works for nothing.
   [docs/DESIGN.md](docs/DESIGN.md) says what was decided and why.
3. `tools/check.sh` has to pass. If you touch the installer, snapshots, updates or the start menu, also run the test in `tests/vm` that
   covers it. Say in the pull request what you ran.

To port a piece of KWin to Rust, read [docs/PORTING.md](docs/PORTING.md). To make a rice, read [docs/RICES.md](docs/RICES.md).

## What we care about

- Plain words, in the interface and in the code. Say what happens, not how clever it is.
- Little code. Use what Arch and KDE have before writing something of our own.
- Nothing may leave a computer that doesn't start, whenever the power goes out.
- No telemetry, and no AI in the desktop. Code written with the help of AI is welcome if you understand it and have tested it.

Contributions are under GPL-3.0-or-later like the rest, or under the licence that a file already names. Keep the copyright notices
of KDE's authors.
