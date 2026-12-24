"""Check generated palette contrast, PNG sizes and the path-only logo files."""
import json
from pathlib import Path
from struct import unpack
from xml.etree import ElementTree

root = Path(__file__).resolve().parents[1]
tokens = json.loads((root / "tokens.json").read_text())


def luminance(color):
    def linear(component):
        s = component / 255
        return s / 12.92 if s <= 0.04045 else ((s + 0.055) / 1.055) ** 2.4
    return sum(linear(c) * w for c, w in zip(color, (0.2126, 0.7152, 0.0722)))


def ratio(foreground, background):
    a, b = sorted(map(luminance, [foreground, background]))
    return (b + 0.05) / (a + 0.05)


for mode in ("dark", "light"):
    colors = {name: bytes.fromhex(value[1:]) for name, value in tokens[mode].items()}
    pairs = [(ink, fill) for ink in ("text", "muted", "focus", "ok", "danger", "warning")
             for fill in ("base", "surface", "raised", "selected")]
    # The pressed state uses Qt.darker(selected, 1.1). White on the
    # primary button gains contrast when hover or press darkens the fill.
    colors["pressed"] = bytes(round(v / 1.1) for v in colors["selected"])
    pairs += [(ink, "pressed") for ink in ("text", "muted", "focus", "danger")]
    pairs += [("accentText", "accent")]
    scores = [(ratio(colors[a], colors[b]), a, b) for a, b in pairs]
    minimum, ink, fill = min(scores)
    print(f"{mode} minimum text contrast {minimum:.2f}:1 ({ink} on {fill})")
    assert minimum >= 4.5

for name in ("dark", "light", "strata", "background"):
    boot = name == "background"
    path = root / ("limine" if boot else "wallpapers") / f"{name}.png"
    with path.open("rb") as stream:
        assert stream.read(8) == b"\x89PNG\r\n\x1a\n"
        stream.seek(16)
        assert unpack(">II", stream.read(8)) == ((1920, 1080) if boot else (3840, 2160))
    assert path.stat().st_size < 6_000_000

for suffix in ("", "-wordmark", "-symbolic"):
    svg = ElementTree.parse(root / "logo" / f"saphirre{suffix}.svg").getroot()
    assert len(svg) and all(node.tag.endswith("}path") for node in svg)
    if suffix == "-symbolic":
        assert len({node.attrib["fill"] for node in svg}) == 1
