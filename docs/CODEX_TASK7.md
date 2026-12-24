# Task 7: Pip for everyone

Pip is a pixel critter that lives in a Plasma panel. The original is in a private project next to this one, `../panelpet` (read `README.md` first). It is one person's private version: **read it, never change it**. Make a clean public version here.

Put it in `packages/saphirre-pip/`: `PKGBUILD` (arch `any`, version 1.0, `source=()`, files through `$startdir`, depends `plasma-workspace libplasma ksystemstats libksysguard kirigami saphirre-shell`), `install.sh DEST` (used by the PKGBUILD and by `tools/preview.sh`; see `packages/saphirre-shell/install.sh`) and the widget as `org.saphirre.pip/`. Touch nothing else.

**Must be gone, with all code, settings, menu entries, texts and drawings that only served it:**
- Jarvis, `watch.py`, `cmd.json`, `ask.py`, research, the paper, and anything else that runs an AI
- visits, guests, letters, rivalry, pranks, adventures and gifts between two computers, `ssh`, `profile.py`, `guest.py`, `visit.py`, `backup.py`
- weather and anything else that uses the network
- downloads watching, photos, and every other use of the `executable` data engine: the public Pip starts no programs and reads no files
- names, places, host names, sensor ids of one laptop, and jokes that only make sense to its owner

**Stays:** everything Pip does alone or with the mouse. Moods from CPU, heat, fan and battery; sleep; petting, feeding, candy, ball, flips, dance; music; hats and costumes; seasons and holidays (tree and snow without gift swapping); levels, personality, home, garden (rain is gone, so watering is by click), fishing, collection, diary, night visitor, dragon (the egg can come from fishing or the garden now), house, focus timer.

**Must work on any computer.** Find sensors instead of naming them: use `cpu/all/usage`, `cpu/all/averageTemperature` or `maximumTemperature`, a battery and a fan if there are any (look at what `org.kde.ksysguard.sensors` offers, e.g. `SensorTreeModel`), and simply have no such mood when there are none. Works in panels at the top, bottom and side, from 24 to 160 px, and when there is little room. Pauses drawing when hidden and does no work worth mentioning while asleep: under 1 % CPU.

Default colours come from `Saphirre.Desktop`'s `Rice` (accent for the accessories), body colour stays a setting. Id `org.saphirre.pip`, name "Pip", GPL-3.0-or-later, author "Saphirre OS". Settings the user can see: name, body colour, look (pup or cat), room, seasons, music.

Split the 1600-line `Pet.qml` if that makes it easier to follow. Test by loading it offscreen with stand-ins for Plasma's parts if the preview does not start in your sandbox. Finish with `grep -rniE "jarvis|claude|ssh|weather|host|executable|remero|thinkpad|laptop" packages/saphirre-pip`, which must find nothing that belongs to the removed parts.

Report to `out/codex7-report.md`, at most 40 lines: what you kept, what you dropped, what you tested, what is still open.
