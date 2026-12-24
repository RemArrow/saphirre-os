# Task for Codex, round 1: the Saphirre look

Read docs/DESIGN.md first. You own the visual identity. Claude is concurrently writing iso/, tools/, crates/ and every package except branding: **do not touch those**. You own exactly `design/`, `qml/Saphirre/Ui/` and `packages/saphirre-branding/`.

Direction: a cut gem. Near-black blue base, ONE vivid sapphire accent, angled (chamfered) corners, crisp facet edges, solid surfaces. No blur, no glassmorphism, no purple gradients, no glow everywhere. It must look designed, not like a generic dark theme. Text contrast at least 4.5:1. Must be smooth on an Intel UHD 620.

Deliver:
1. `design/tokens.json`: colours (dark and light), spacing, chamfer sizes, type scale, animation durations. The single source of truth: the QML and generated files read or are generated from it.
2. `design/logo/`: `saphirre.svg` (full colour), `saphirre-symbolic.svg` (one colour, legible at 16 px), `saphirre-wordmark.svg` (text converted to paths). Original artwork, a faceted gem; must not resemble the Arch, KDE, Ruby or Sketch logos.
3. `design/wallpapers/`: a deterministic Python generator (standard library, plus numpy if you need it) and three wallpapers, dark default, light, and one alternate, as 3840x2160 PNG under 6 MB each.
4. `design/limine/`: background image 1920x1080 and a `colors.conf` fragment with Limine's term_palette, term_foreground, term_background and interface_branding settings.
5. `design/plymouth/saphirre/`: script-based Plymouth theme: logo, progress, disk password prompt, messages. No fonts beyond what Plymouth provides.
6. `qml/Saphirre/Ui/`: a QML module (qmldir included, module name `Saphirre.Ui`), Qt 6.5+ and only QtQuick, QtQuick.Templates, QtQuick.Layouts, QtQuick.Shapes. Exact API, because the installer is written against it:
   - `Theme` (singleton): `dark: bool`, every token as a readonly property (`base`, `surface`, `raised`, `line`, `text`, `muted`, `accent`, `accentText`, `danger`, `warning`, `ok`, `space` as a number unit, `chamfer`, `fontFamily`, `sizeSmall`, `sizeBody`, `sizeTitle`, `sizeDisplay`, `fast`, `slow`)
   - `CutPanel` (chamfered container; `color`, `lineColor`, `chamfer`, default content)
   - `CutButton` (Templates.Button; `kind`: "primary" | "plain" | "danger")
   - `CutField` (Templates.TextField; `label`, `error`), `CutCheck`, `CutRadio`, `CutCombo`, `CutProgress` (`value` 0..1, `indeterminate`), `CutScroll`
   - `ChoiceCard` (selectable card; `title`, `detail`, `iconSource`, `checked`, `badge`)
   - `StepRail` (vertical step list; `steps`: string list, `current`: int)
   All need keyboard focus visuals, hover, pressed, disabled states, Accessible names, and touch targets of at least 44 px.
7. `design/gallery.qml`: shows every component in every state, and `design/render.sh`, which renders it dark and light to PNG with QT_QPA_PLATFORM=offscreen (software rendering is fine).
8. `packages/saphirre-branding/`: a PKGBUILD that installs the logo (hicolor), wallpapers (/usr/share/wallpapers/Saphirre*, in Plasma's wallpaper package layout), Plymouth theme, Limine files (/usr/share/saphirre/limine), tokens, and the QML module (/usr/lib/qt6/qml/Saphirre/Ui). `source=()` empty; copy from the repo through `$startdir/../..`. Do not run makepkg as root.

Look at your rendered PNGs and iterate until they are genuinely good. Every asset must be original. Finish with `docs/CODEX_NOTES1.md`: decisions, anything unfinished, how to render. Do not commit to git.
