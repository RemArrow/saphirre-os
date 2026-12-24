"""Check generated colours and the references shared by Plasma and the apps."""
from configparser import ConfigParser
import json
from pathlib import Path
import sys


def ini(path):
    data = ConfigParser()
    data.optionxform = str
    with path.open() as stream:
        data.read_file(stream)
    return data


def luminance(rgb):
    channels = [int(n) / 255 for n in rgb.split(",")]
    assert len(channels) == 3 and all(0 <= n <= 1 for n in channels)
    linear = [n / 12.92 if n <= .04045 else ((n + .055) / 1.055) ** 2.4 for n in channels]
    return sum(n * weight for n, weight in zip(linear, (.2126, .7152, .0722)))


root = Path(__file__).parent
out = Path(sys.argv[1])
system = ini(out / "kdeglobals")
theme = root / system["KDE"]["LookAndFeelPackage"]
assert json.loads((theme / "metadata.json").read_text())["KPlugin"]["Id"] == theme.name
defaults = ini(theme / "contents/defaults")
for group in defaults.sections():
    if group == "Wallpaper":
        continue
    file, section = group.split("][")
    settings = system if file == "kdeglobals" else ini(root / "xdg" / file)
    assert defaults[group].items() <= settings[section].items(), group

for mode in ("Dark", "Light"):
    scheme = out / f"Saphirre{mode}.colors"
    palette = ini(scheme)
    editor = json.loads(scheme.with_suffix(".theme").read_text())
    assert palette["General"]["ColorScheme"] == scheme.stem
    assert palette["General"]["Name"] == editor["metadata"]["name"]
    for name in ("Button", "Complementary", "Header", "Header][Inactive",
                 "Selection", "Tooltip", "View", "Window"):
        group = palette["Colors:" + name]
        if mode == "Dark":
            assert group.items() == system[group.name].items()
        for key, value in group.items():
            if key.startswith("Foreground"):
                for fill in ("BackgroundNormal", "BackgroundAlternate"):
                    low, high = sorted((luminance(value), luminance(group[fill])))
                    assert (high + .05) / (low + .05) >= 4.5, (scheme, name, key, fill)

profile = ini(root / ini(root / "xdg/konsolerc")["Desktop Entry"]["DefaultProfile"])
terminal = ini(out / (profile["Appearance"]["ColorScheme"] + ".colorscheme"))
for role in ["Background", "Foreground"] + [f"Color{i}" for i in range(8)]:
    for suffix in ("", "Faint", "Intense"):
        luminance(terminal[role + suffix]["Color"])
