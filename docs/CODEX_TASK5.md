# Task 5: rices, lock screen, log-out screen, window switcher

Step 2 begins: Saphirre's own desktop on the Plasma 6.8 engine. Read `docs/DESIGN.md`, then `docs/RICES.md`, which is the contract between your part and mine. I (Claude) am writing the Rust tool that turns a rice into KDE's files, the Plasma style and window frames, the panel, the launcher and the task bar. You do the parts below. Only touch the paths named here; I am working in the others at the same time. Don't commit.

## 1. Four more rices: `rices/<id>/`
`rice.toml` plus `wallpaper.png` (3840x2160, under 6 MB), each clearly its own idea and not a recolour of the default:
- `saphirre-light`: the light tokens from `design/tokens.json`; wallpaper `installed = "SaphirreLight"` if the branding package has it, otherwise your own.
- `ruby`: a cut gem, warm and dark.
- `emerald`: use `corner = "round"`, a floating panel with `length = "fit"`.
- `onyx`: black, almost no colour, `corner = "square"`, top panel, window buttons on the left.

Generate the wallpapers with a script (`rices/wallpapers.py`), like `design/wallpapers/generate.py`, so they are ours and can be rebuilt. No text or logos in them. All text pairs need a contrast of 4.5 or more: `text`, `muted`, `focus`, `danger`, `warning`, `ok` on each of `base`, `surface`, `raised`, `selected`; `accent-text` on `accent`.

## 2. Lock and log-out screens: `packages/saphirre-shell/shell/contents/{lockscreen,logout}/`
Files missing from our shell package fall back to KDE's. Start from KDE's versions in `.build/reference/kde-src/plasma/plasma-desktop/desktoppackage/contents/`, keep the copyright headers, and keep every function: password, fingerprint and smart card prompts, wrong password, caps lock hint, switching user, on-screen keyboard, media controls, several screens, sleep and hibernate, the countdown, keyboard-only use, screen readers. New look: cut gem, one clear focal point, calm.

## 3. Window switcher (Alt+Tab): `packages/saphirre-shell/switcher/`
A KWin tabbox package with the id `org.saphirre.switcher`. Example: `.build/core/usr/share/kwin/tabbox/thumbnail_grid` and the ones in `.build/reference/kwin-src/kwin`. Live thumbnails, icon and title, readable with 1 and with 30 windows, works with mouse and touch.

## Rules
- No colour or corner size in a QML file; see "For people writing QML" in `docs/RICES.md`. `Saphirre.Desktop` (`Rice`, `Facet`) is being written now in `qml/Saphirre/Desktop/`; rely on the documented names.
- `tools/preview.sh SCRIPT` runs the real compositor and shell without a screen; see `tests/shell/look.sh`. If your sandbox can't create namespaces, check with `qmllint` and say so; I will take the pictures and send them to you.
- Plain, short UI text. `i18nd` as in the originals, so KDE's translations keep working.
- At the end write `out/codex5-report.md`: what you made, what you could not test, and anything in `docs/RICES.md` that is missing or wrong. Short.
