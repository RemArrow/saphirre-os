# Use the desktop

## Find your way around

| Keys | What they do |
|---|---|
| Meta (the Windows key) | Open the launcher: type to find apps, files and settings |
| Meta+1 to Meta+9 | Go to an app in the task bar |
| Alt+Tab | Switch windows |
| Meta+W | See all windows |
| Meta+E | Open your files |
| Print | Take a picture of the screen |
| Meta+L | Lock the screen |

Right-click an app in the launcher and choose **Pin** to keep it at the top. Right-click the panel to change it. Everything
else is in **System Settings**. Wi-Fi, Bluetooth and sound are at the right end of the panel.

## Printers, fingerprints, Wi-Fi and docks

- **Printers** in your network and on USB show up by themselves when you print, if they are from the last ten years or so. For older ones open **System Settings > Printers**. Some need a driver: `sudo pacman -S gutenprint` or `hplip`.
- **Fingerprint**: **System Settings > Users > Configure Fingerprint Authentication**. It unlocks the screen; the login screen and `sudo` still ask for the password.
- **Wi-Fi is slow or misses networks**: each country has its own rules for it. The installer sets yours if your time zone and language make it clear. `grep ^WIRELESS /etc/conf.d/wireless-regdom` shows it. If nothing comes or you have moved, open that file with `sudo nano`, take the `#` away in front of the country you are in, put one in front of any other, and restart.
- **Thunderbolt docks** ask once whether you trust them.
- **Updates for the computer's own firmware**: `sudo pacman -S fwupd`, then `fwupdmgr update`.

## Get software

Open Konsole, the terminal.

```sh
pacman -Ss drawing            # search
sudo pacman -S krita          # install
sudo pacman -Rs krita         # remove
```

Before every change the system saves itself, so you can [go back](updates.md).

- **Flatpak** has apps that Arch doesn't: `flatpak install flathub com.spotify.Client`. More on [flathub.org](https://flathub.org).
- **The AUR** has recipes written by anyone: `paru -S NAME`. Read what it shows you, nobody checks them.
- **Sets** of software from the installer: `saphirre-bundle list`, then for example `sudo saphirre-bundle add gaming`.
  `sudo saphirre-bundle remove gaming` takes away what the set brought, except what something else still needs.

## Change the look

A rice changes everything at once: colours, window shapes, panels, wallpaper, apps, terminal and editor.

| Keys | What they do |
|---|---|
| Meta+Alt+R | Open the Rices window |
| Meta+Alt+W or Meta+Alt+N | Next rice |
| Meta+Alt+B | Back to the look before |

Open **Rices** and pick a look. To leave your panels and widgets in place, tick **Keep my panels** before you pick one.
It stays ticked until you untick it or close the window.

**Make your own** starts from one colour. Use **Share** on a rice of your own to save a copy as a `.rice` file.
Open it on another computer with **Add from file…**.
Going back only takes back what the switch changed; what you set yourself stays. Some rices contain programs. Saphirre says so before it uses one; only
agree if you trust who made it. [How a rice is made](../RICES.md)

Pip, a pixel pet for the panel, is optional: `sudo saphirre-bundle add pip`.
