# Task 6: review the shell code

You reviewed the system code in step 1; do the same for step 2. Read, don't edit. `docs/RICES.md` and `docs/DESIGN.md` say what it is meant to do.

- `crates/rice/` (Rust): makes themes from `rice.toml`, switches between them, shares them as `.rice` files. A *theme* from a stranger must never be able to run code, write outside its own folders or damage settings. `back` must restore the look.
- `packages/saphirre-shell/applets/`, `qml/Saphirre/Desktop/`: launcher and task bar.
- `packages/saphirre-shell/{PKGBUILD,install.sh}`, `crates/rice/src/panels.js`.

The desktop is Plasma **6.8.4**; `.build/reference/kde-src` is newer (6.8.80). Installed files are in `.build/core/usr/share/plasma` and `.build/core/usr/lib/qt6/qml`. Check used names against those.

Look for real faults: wrong results, crashes, lost user settings, security holes, keyboard or screen-reader dead ends, things that break with a vertical panel, two screens, large fonts, right-to-left languages or no compositor effects. No style remarks. For each: file and line, what goes wrong and when, and the smallest fix. Most serious first. Say which ones you proved and which you only suspect.

Write it to `out/codex6-review.md`, at most 80 lines.
