#!/usr/bin/env python3
"""The guide only promises what is there: links lead somewhere, and our commands, software sets, shortcuts and labels exist."""
import json, re, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
pages = [*ROOT.glob("*.md"), *(ROOT / "docs/guide").glob("*.md"), *(ROOT / "docs" / n for n in ("LICENSES.md", "RELEASING.md", "RICES.md", "PORTING.md"))]
guide = [p for p in pages if p.parent.name == "guide"]
files = subprocess.check_output(["git", "-C", ROOT, "ls-files", "crates", "packages", "qml", "tools"], text=True).split("\n")
source = {f: (ROOT / f).read_text(errors="replace") for f in files if f.endswith((".rs", ".qml", ".desktop", ".json", ".sh"))}
everything = "\n".join(source.values())
sets = {json.loads(t)["id"] for f, t in source.items() if "/bundles/" in f}
bad = []


def heading_ids(text):
    return {re.sub(r"[^\w\- ]", "", h.lower()).strip().replace(" ", "-") for h in re.findall(r"^#+ (.+)$", text, re.M)}


for page in pages:
    text, name = page.read_text(), page.relative_to(ROOT)
    for link in re.findall(r"\]\(([^)]+)\)", text):
        if re.match(r"https?://", link):
            continue
        path, _, part = link.partition("#")
        to = (page.parent / path).resolve() if path else page
        if not to.exists():
            bad.append(f"{name}: dead link {link}")
        elif part and part not in heading_ids(to.read_text()):
            bad.append(f"{name}: no heading for {link}")
    code = "\n".join(re.findall(r"`([^`\n]+)`", text) + re.findall(r"^```\w*\n(.*?)^```", text, re.M | re.S))
    for program, rest in re.findall(r"\b(saphirre-(?:rice|bundle|snapshot|update|report|session|boot))\b((?: +[\w./=-]+)*)", code):
        words, short = rest.split(), program.removeprefix("saphirre-")
        its = next((t for f, t in source.items() if f.endswith((f"bin/{program}.rs", f"crates/{short}/src/main.rs"))), "")
        if not its:
            bad.append(f"{name}: no program {program}")
        for word in words[:1]:
            if f'"{word}"' not in its:
                bad.append(f"{name}: {program} has no {word}")
        if program == "saphirre-bundle" and words[:1] in (["add"], ["remove"]):
            bad += [f"{name}: no software set {w}" for w in words[1:] if not w.startswith("-") and w != "NAME..." and w not in sets]
    for tool in re.findall(r"\b((?:tools|tests)/[\w/.-]+\.(?:sh|py))\b", text):
        if not (ROOT / tool).exists():
            bad.append(f"{name}: no {tool}")

for page in guide:
    text, name = page.read_text(), page.relative_to(ROOT)
    for keys in re.findall(r"Meta\+Alt\+\w", text):
        if not re.search(rf"X-KDE-Shortcuts=(?:.*,)?{re.escape(keys)}\b", everything):
            bad.append(f"{name}: nothing listens to {keys}")
# What people are told to click in the installer and in Rices has to be called that.
labels = re.findall(r"\*\*([^*]+)\*\*", (ROOT / "docs/guide/install.md").read_text().split("## 4.")[1])
labels += ["Keep my panels", "Make your own", "Add from file…", "Share", "Pin"]
for label in labels:
    if f'"{label}' not in everything:
        bad.append(f"the interface has no {label!r}")
print("\n".join(bad) or f"{len(pages)} pages fine")
sys.exit(bool(bad))
