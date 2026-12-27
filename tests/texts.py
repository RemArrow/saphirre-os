#!/usr/bin/env python3
"""Every text that our screens borrow from KDE has to be in KDE's translations, or people read English in the middle of
their own language. Needs a built core layer (tools/build-iso.sh); without one it does nothing."""
import re, struct, sys
from functools import cache
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOCALES = ROOT / ".build/core/usr/share/locale"
# A heading in the settings for keys. KDE has it in no language but English, too.
# And where somebody else is logged in, on the lock screen: KDE 6.8 ships those two in no language either.
KNOWN = {"Task Manager", "User logged in on console number\4TTY %1", "User logged in on console (X display number)\4on TTY %1 (Display %2)"}
STRING = r'"((?:[^"\\]|\\.)*)"'
CALL = re.compile(r"\b(i18nd|i18ndc|i18ndp|i18ndcp)\(\s*" + STRING + r"((?:\s*,\s*" + STRING + r")+)")


@cache
def catalog(name, language="de"):
    """The texts of one file, as KDE looks them up."""
    file = LOCALES / language / "LC_MESSAGES" / f"{name}.mo"
    if not file.exists():
        return None
    data = file.read_bytes()
    order = "<" if data[:4] == b"\xde\x12\x04\x95" else ">"
    count, start = struct.unpack(order + "II", data[8:16])
    found = set()
    for i in range(count):
        length, at = struct.unpack(order + "II", data[start + 8 * i:start + 8 * i + 8])
        found.add(data[at:at + length].split(b"\0")[0].decode())
    return found


def main():
    if not LOCALES.exists():
        return print("no built system to look at")
    bad = checked = 0
    for file in sorted(p for folder in ("packages", "qml") for p in (ROOT / folder).rglob("*.qml")):
        text = file.read_text()
        for call in CALL.finditer(text):
            kind, name = call[1], call[2]
            words = [w.encode().decode("unicode_escape").encode("latin-1", "ignore").decode("utf-8", "ignore") if "\\" in w else w for w in re.findall(STRING, call[3])]
            key = f"{words[0]}\4{words[1]}" if kind in ("i18ndc", "i18ndcp") else words[0]
            checked += 1
            known = catalog(name)
            if (known is None or key not in known) and key not in KNOWN:
                bad += 1
                where = f"{file.relative_to(ROOT)}:{text.count(chr(10), 0, call.start()) + 1}"
                other = [p.stem for p in sorted((LOCALES / "de/LC_MESSAGES").glob("plasma*.mo")) if key in catalog(p.stem)]
                print(f"{where}: {key!r} isn't in {name}" + (f", but in {', '.join(other[:3])}" if other else ""))
    print(f"{checked} texts, {bad} without a translation")
    return bad


if __name__ == "__main__":
    sys.exit(bool(main()))
