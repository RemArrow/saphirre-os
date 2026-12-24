# Task for Codex, round 3: dress the stand-in desktop

Until our own shell exists (step 2), Saphirre runs Plasma 6.8 with KWin. It currently looks like stock KDE. Make it look like Saphirre using only Plasma's normal theming, no patches. You own `design/`, `packages/saphirre-branding/` and a new `packages/saphirre-desktop-defaults/`. Touch nothing else.

`packages/saphirre-desktop-defaults/` (PKGBUILD, `source=()`, files through `$startdir`):
1. Colour schemes `SaphirreDark` and `SaphirreLight` (`/usr/share/color-schemes`), from `design/tokens.json`. Complete, including inactive, disabled, selection, header and window-manager colours.
2. A global theme `org.saphirre.desktop` (`/usr/share/plasma/look-and-feel`): `metadata.json`, `contents/defaults` (dark scheme, wallpaper `Saphirre`, Breeze widget style and decoration, Noto Sans, splash), a splash screen in the cut-gem style, and `contents/layouts/org.kde.plasma.desktop-layout.js`: bottom panel, NOT floating, launcher with the Saphirre symbolic icon on the left, icon tasks in the middle (Firefox, Dolphin, Konsole, Kate pinned), tray and clock on the right.
3. System-wide defaults in `/etc/xdg` so that a new user gets all this without doing anything (`kdeglobals`, `plasmarc`, `kwinrc`, `ksplashrc`, `konsolerc` and whatever else is really needed). Blur off. No KDE welcome window on first login. These files must not break when a user changes the settings.
4. A Konsole profile and colour scheme, a KTextEditor/Kate theme only if it is cheap to do well.
5. The login screen's and lock screen's wallpaper set to Saphirre.

Check it: `/usr/share` and `/etc/xdg` on this computer show the real Plasma 6.8 file formats (read only; do not change this computer's own settings). If you can start a nested or offscreen Plasma safely with a temporary HOME and XDG directories, do so and look at it; otherwise say what you could not check. Claude will take screenshots in the VM.

Finish with `docs/CODEX_NOTES3.md`. Do not commit to git.
