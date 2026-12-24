# Plasma 6.8 desktop defaults

Build `saphirre-branding` 1.0-2 first, then `saphirre-desktop-defaults` 1.0-1. Include both in the VM before creating the test user's first Plasma session. The package recipes use the repository layout through `$startdir`. No image manifests or host settings changed.

## What ships

- The branding package gives the installed symbolic icon KDE's current text color. The standalone SVG remains unchanged. The old fixed dark fill almost disappeared on the panel.
- The defaults package generates Saphirre Dark and Light, matching KTextEditor themes, and a dark Konsole profile and palette from `design/tokens.json`. Both editor themes are available for selection. The package leaves Kate's own theme preference alone.
- `org.saphirre.desktop` selects Saphirre Dark, Breeze, Noto Sans, the Saphirre wallpaper and a stage-driven gem splash. Two flexible spacers flank the icon tasks. The layout runs on initial setup or an explicit layout reset.
- The XDG files provide overridable defaults. The dark color groups are also in `kdeglobals` because some KDE clients read the groups directly. KWin blur is off. KDED skips the Welcome Center launcher, including update launches, while the app remains available manually.
- The lock screen uses `kscreenlockerrc`. The login screen targets the installed Plasma Login Manager. Its [distribution defaults file](https://github.com/KDE/plasma-login-manager/blob/master/README.md#configuration) is `/usr/lib/plasmalogin/defaults.conf`. Local settings in `/etc/plasmalogin.conf` can override it.

## Checks on Plasma 6.8.2

- Built the defaults archive with `makepkg --nodeps` and inspected its contents and backup entries. The package's `check()` passed, including foreground contrast of at least 4.5 to 1 on normal and alternate fills. The design asset tests passed. The local system lacks Dolphin, Konsole and Kate. Tested the changed branding icon installation separately because the full branding build also reads the out-of-scope QML directory.
- Used Bubblewrap with read-only system files, staged packages, a temporary home and private XDG paths. KDE discovered and applied the global theme. Qt and KColorScheme reported the expected fonts, colors and inactive and disabled states. Switched to Saphirre Light, Breeze Dark and back. Inspected the symbolic icon in both palettes. KSyntaxHighlighting rendered Python with both themes.
- The splash passed qmllint and ksplashqml test mode. Inspected the splash and the lock screen offscreen. The image plugin resolved Saphirre even with only the global theme setting. The login wallpaper process loaded the correct 3840×2160 image URL. The software renderer could not display the final greeter shader.
- The sandbox denied the private D-Bus socket and the approval request failed. Offscreen plasmashell exited without a session bus. The layout ran in Qt's JavaScript engine with stand-ins for the panel and two desktops. This checked the widget order, pins and properties only.

## VM follow-up

1. Capture the login background, splash and fresh desktop. Check that Welcome Center stays closed and KWin blur is off.
2. Check the non-floating bottom panel, S launcher, centered Firefox, Dolphin, Konsole and Kate pins, tray and clock. Launch all four and check the Konsole default profile.
3. Lock and unlock. Change the wallpaper, scheme and panel, then sign out and back in to confirm the changes persist.
