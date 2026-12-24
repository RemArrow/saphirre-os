"""Build Plasma, Konsole and KSyntaxHighlighting palettes from the design tokens."""
from configparser import ConfigParser
import json
from pathlib import Path
import sys


def rgb(color):
    return ",".join(map(str, bytes.fromhex(color[1:])))


def write_ini(path, sections, template=None):
    config = ConfigParser()
    config.optionxform = str
    if template:
        with template.open() as stream:
            config.read_file(stream)
    config.read_dict(sections)
    with path.open("w") as stream:
        config.write(stream, space_around_delimiters=False)


def plasma(tokens, mode):
    p = tokens[mode]

    def colors(normal, alternate, palette=p, foreground="text"):
        roles = {
            "BackgroundNormal": normal, "BackgroundAlternate": alternate,
            "DecorationFocus": "focus", "DecorationHover": "focus",
            "ForegroundNormal": foreground, "ForegroundInactive": "muted",
            "ForegroundActive": "focus", "ForegroundLink": "focus",
            "ForegroundVisited": "muted", "ForegroundNegative": "danger",
            "ForegroundNeutral": "warning", "ForegroundPositive": "ok",
        }
        return {key: rgb(palette[role]) for key, role in roles.items()}

    # Keep all semantic text legible against the saturated selection fill.
    selection = colors("accent", "accent")
    for role in selection:
        if role.startswith(("Foreground", "Decoration")):
            selection[role] = rgb(p["accentText"])

    return {
        "ColorEffects:Disabled": {
            "Color": rgb(p["line"]), "ColorEffect": 0, "ColorAmount": 0,
            "ContrastEffect": 1, "ContrastAmount": 0.55,
            "IntensityEffect": 0, "IntensityAmount": 0,
        },
        "ColorEffects:Inactive": {
            "Enable": "false", "ChangeSelectionColor": "true",
            "Color": rgb(p["muted"]), "ColorEffect": 0, "ColorAmount": 0,
            "ContrastEffect": 0, "ContrastAmount": 0,
            "IntensityEffect": 0, "IntensityAmount": 0,
        },
        "Colors:Button": colors("raised", "selected"),
        "Colors:Complementary": colors("surface", "raised", tokens["dark"]),
        "Colors:Header": colors("raised", "surface"),
        "Colors:Header][Inactive": colors("surface", "raised", foreground="muted"),
        "Colors:Selection": selection,
        "Colors:Tooltip": colors("raised", "surface"),
        "Colors:View": colors("base", "surface"),
        "Colors:Window": colors("surface", "raised"),
        "WM": {
            "activeBackground": rgb(p["raised"]), "activeBlend": rgb(p["text"]),
            "activeForeground": rgb(p["text"]), "inactiveBackground": rgb(p["surface"]),
            "inactiveBlend": rgb(p["muted"]), "inactiveForeground": rgb(p["muted"]),
        },
    }


def konsole(tokens):
    p = tokens["dark"]
    # Black, red, green, yellow, blue, magenta, cyan, white.
    ansi = [p["raised"], p["danger"], p["ok"], p["warning"],
            p["focus"], "#d9a8ff", tokens["gem"]["ice"], p["muted"]]
    palette = {"Background": p["base"], "Foreground": p["text"]}
    palette.update({f"Color{i}": value for i, value in enumerate(ansi)})
    sections = {"General": {"Description": "Saphirre", "Opacity": 1, "Blur": "false"}}
    for key, value in palette.items():
        for suffix, target, fraction in [("", value, 0), ("Intense", "#ffffff", .30),
                                         ("Faint", p["base"], .25)]:
            if key == "Background":
                fraction = 0
            channels = zip(bytes.fromhex(value[1:]), bytes.fromhex(target[1:]))
            color = ",".join(str(round(a + (b - a) * fraction)) for a, b in channels)
            sections[key + suffix] = {"Color": color}
    return sections


def editor(name, p):
    groups = {
        "text": "Normal Variable Operator Others",
        "focus": "Keyword ControlFlow Function BuiltIn Extension Import Preprocessor RegionMarker Information",
        "warning": "DecVal BaseN Float Constant SpecialChar SpecialString Warning",
        "ok": "Char String VerbatimString DataType Attribute",
        "muted": "Comment Documentation Annotation CommentVar",
        "danger": "Alert Error",
    }
    styles = {}
    for role, kinds in groups.items():
        for kind in kinds.split():
            styles[kind] = {"text-color": p[role], "selected-text-color": p["accentText"]}
    for kind in ("Keyword", "ControlFlow", "Alert"):
        styles[kind]["bold"] = True
    styles["Comment"]["italic"] = True
    styles["Error"]["underline"] = True

    editor_roles = {
        "base": "BackgroundColor",
        "surface": "IconBorder CurrentLine TemplateBackground",
        "raised": "CodeFolding TemplateReadOnlyPlaceholder",
        "selected": "BracketMatching TemplatePlaceholder TemplateFocusedPlaceholder",
        "accent": "TextSelection MarkBookmark",
        "line": "TabMarker IndentationLine WordWrapMarker Separator MarkBreakpointDisabled",
        "muted": "LineNumbers",
        "text": "CurrentLineNumber",
        "warning": "ModifiedLines MarkWarning MarkBreakpointReached",
        "danger": "SpellChecking MarkBreakpointActive MarkError",
        "ok": "SavedLines MarkExecution",
    }
    colors = {key: p[role] for role, keys in editor_roles.items() for key in keys.split()}
    # Translucent match markers preserve the underlying syntax colours.
    colors["SearchHighlight"] = "#55" + p["warning"][1:]
    colors["ReplaceHighlight"] = "#55" + p["ok"][1:]
    return {"metadata": {"name": name, "revision": 1, "license": "GPL-3.0-or-later"},
            "editor-colors": colors, "text-styles": styles, "custom-styles": {}}


if __name__ == "__main__":
    tokens = json.loads(Path(sys.argv[1]).read_text())
    out = Path(sys.argv[2])
    for mode in ("dark", "light"):
        scheme = "Saphirre" + mode.title()
        name = "Saphirre " + mode.title()
        groups = plasma(tokens, mode)
        if mode == "dark":
            # KColorScheme consumers can read the individual groups directly
            # from kdeglobals without consulting General/ColorScheme.
            write_ini(out / "kdeglobals", groups, Path(__file__).parent / "xdg/kdeglobals")
        groups["General"] = {"ColorScheme": scheme, "Name": name, "shadeSortColumn": "true"}
        groups["KDE"] = {"contrast": 4}
        write_ini(out / f"{scheme}.colors", groups)
        theme = editor(name, tokens[mode])
        (out / f"{scheme}.theme").write_text(json.dumps(theme, indent=4) + "\n")
    write_ini(out / "Saphirre.colorscheme", konsole(tokens))
