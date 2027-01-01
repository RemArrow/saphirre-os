# Rices

A rice is a folder. `saphirre-rice` turns it into everything KDE reads: colour scheme, Plasma style, window frames, app widget style, terminal and editor colours, and a normal KDE global theme, so it also shows up in System Settings.

```
my-rice/
  rice.toml        required
  wallpaper.png    or .jpg, .webp, .svg; required if rice.toml names it
  preview.png      optional, 16:9
  widgets/ID/      full rices only: Plasma widgets (QML)
  shell/           full rices only: replaces files of the Saphirre shell package
```

The easy way to make one is **Make your own** in the Rices window: pick a colour and a few shapes, and the rest is worked out so that text stays readable. Everything in this file can then be changed by hand in `~/.local/share/saphirre/rices/`.

The folder name is the rice's id: lowercase letters, digits and dashes.

## Two kinds
- **Theme** (`kind = "theme"`): data only. It cannot run anything, so installing one is always safe. Its panels may only use the widgets in the list below. A theme with `widgets/`, `shell/` or any other unknown file is refused.
- **Full** (`kind = "full"`): may contain QML, which can do anything the user can do. Installing and applying one asks first, and names the folders with code.

## rice.toml
```toml
format = 1
kind = "theme"
name = "Saphirre"
author = "Saphirre OS"
description = "One sentence."
license = "GPL-3.0-or-later"     # covers the pictures too
mode = "dark"                    # dark | light

[colors]                         # all thirteen, #rrggbb
base = "#080f1d"                 # behind text areas, the darkest (light: page) colour
surface = "#101b2e"              # windows, panel, popups
raised = "#1a2940"               # title bars, buttons, headers
line = "#405370"                 # borders
text = "#f4f8ff"
muted = "#b0bfd6"                # secondary text
accent = "#2061e8"               # selection, main button
accent-text = "#ffffff"
focus = "#85baff"                # keyboard focus, links
selected = "#142e55"             # quiet selection
danger = "#ff979d"
warning = "#ffca75"
ok = "#67dfb5"

[shape]
corner = "cut"                   # cut | round | square
size = 8                         # 0-20, for windows and popups; small controls use half
border = 1                       # 0-3

[fonts]
ui = "Noto Sans"
mono = "Noto Sans Mono"
size = 11                        # 7-18

[icons]
theme = "breeze-dark"
cursor = "breeze_cursors"
cursor-size = 24

[wallpaper]
file = "wallpaper.png"           # a file in this folder, or: installed = "Saphirre"

[window]
title-height = 32                # 20-56
title-align = "center"           # left | center | right
buttons-left = ["menu"]          # menu, pin, above, below, shade, help, minimize, maximize, close
buttons-right = ["minimize", "maximize", "close"]

[motion]
speed = 1.0                      # 0 = no animations, 2 = twice as fast

[[panel]]                        # optional; leave out to keep the user's panels
edge = "bottom"                  # bottom | top | left | right
size = 44                        # 24-160
floating = false
length = "fill"                  # fill | fit
align = "center"                 # start | center | end, when length = "fit"
hide = "never"                   # never | auto | dodge
start = ["launcher"]             # left or top
middle = ["tasks"]
end = ["pip", "tray", "clock"]   # right or bottom; Pip only shows up if he is installed
```

Everything except `format`, `kind`, `name`, `mode` and `[colors]` can be left out; the values above are the defaults, except that light rices default to the `breeze` icons and that `[[panel]]` is optional. Up to four panels. This also goes for `start`, `middle` and `end`: a panel without one of them gets the usual widgets there, so write `start = []` for none. A wallpaper is either a file or an installed one, not both.

Text on every background it is used on needs a contrast of at least 4.5. `saphirre-rice check` tests this for all colour pairs and says which one is too low.

## Widgets a theme may place
`launcher`, `tasks`, `tray`, `clock`, `desktops`, `spacer`, `line`, `media`, `trash`, `show-desktop`, `windows` (a list of open windows), `menu` (the app's menu bar), `pip` (the panel pet, if installed).

## For people writing QML
Never write a colour or a corner size in a file. Take colours from `Kirigami.Theme`, shapes from `KSvg.FrameSvgItem` (`dialogs/background`, `widgets/button`, `widgets/viewitem`, `widgets/lineedit`, ...) and the rest from the singleton in `import Saphirre.Desktop`:

| `Rice.` | |
|---|---|
| `corner` | `"cut"`, `"round"` or `"square"` |
| `size`, `sizeSmall` | corner size for windows and popups, and for small controls |
| `border` | border width |
| `base`, `surface`, `raised`, `line`, `text`, `muted`, `accent`, `accentText`, `focusColor`, `selected`, `danger`, `warning`, `ok` | the rice's colours |
| `fast`, `slow` | animation times in ms, already scaled by the user's animation speed |

`Facet { }` in the same module is a filled shape with the rice's corners: `color`, `borderColor`, `borderWidth`, `size`, and `cuts` (which corners: `Facet.TopLeft | Facet.BottomRight`, default all).
All of it changes live when the rice changes.

## Switching
```sh
saphirre-rice list                 # * is the one in use
saphirre-rice apply onyx           # --keep-panels leaves the panels alone
saphirre-rice wallpaper            # only the next wallpaper; also from ~/Pictures/Wallpapers
saphirre-rice back                 # undo the last switch; again to redo it
saphirre-rice new mine             # a copy of the one in use, to change by hand
saphirre-rice check FOLDER         # mistakes and text that is hard to read
saphirre-rice export mine          # one .rice file to share
saphirre-rice install FILE         # --allow-code for a full rice
```
In the Rices window: Meta+Alt+R opens it, Meta+Alt+W or Meta+Alt+N switches to the next rice, Meta+Alt+B goes back.

Tick **Keep my panels** in the gallery or use `saphirre-rice apply onyx --keep-panels` to try a look without changing your panel layout.
Widgets of a full rice stay as long as a panel or the desktop has them, or going back would bring them back; a rice whose widget is in use that way can't be deleted.
The checkbox only affects switches from the gallery. **Save and use** applies the layout you designed.

When a rice brings its own panels, the new ones take over what you did to the old ones: pinned apps, settings of each widget, hidden tray icons, shortcuts and widgets you added. Panels you added yourself stay. A second screen that had a copy of the panel gets one again.

Going back only takes back what the switch changed. Settings you changed since then stay.
