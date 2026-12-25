# Play

If you left out Gaming in the installer: `sudo saphirre-bundle add gaming`.

- **Steam**: start it and log in. Windows games install and run like any other. If one offers no download, look under
  Settings, Compatibility. [ProtonDB](https://www.protondb.com) says how well a game runs. Some online games block Linux on purpose, see
  [areweanticheatyet.com](https://areweanticheatyet.com).
- **Epic, GOG and others**: use Lutris.
- **A single Windows program**: `wine setup.exe`, or `umu-run game.exe` to use Steam's Proton without Steam.
- **Controllers** work when you plug them in or pair them under Bluetooth.
- **Frames per second and temperatures**: in Steam, right-click the game, Properties, Launch options: `mangohud %command%`.
  With `gamemoderun mangohud %command%` the computer also stops saving power while you play.

## Console mode

Steam on the whole screen, made for a controller and a TV. Add it with `sudo saphirre-bundle add console`.

- From the desktop: open **Console Mode** in the launcher. It asks first, because all programs get closed.
- Back: in Steam's power menu, **Switch to Desktop**.
- To always start with it: pick **Console mode** in the list of sessions on the login screen. It stays picked.

If it can't start, you come back to the desktop with a message. If you ever only see a black screen, press Ctrl+Alt+F3, log
in with your name and password, and run `saphirre-session switch desktop`. Then press Ctrl+Alt+F1 or F2 to get to the desktop.

Settings go into `~/.config/saphirre/console.conf`, one per line:

```
GAMESCOPE_ARGS=--hdr-enabled -r 120
DXVK_HDR=1
```

## NVIDIA

The installer adds NVIDIA's driver: the current one for GeForce GTX 16, RTX 20 and newer, and the last one that knows them for GTX 745
to GTX 10. Even older cards use the free driver, which is slower in games. After you put in a new card: `sudo saphirre-bundle add --hardware`.
