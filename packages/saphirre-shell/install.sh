#!/usr/bin/env bash
# Put the whole Saphirre desktop into DEST. Used by the package and by tools/preview.sh.
#   install.sh DEST [FOLDER WITH THE PROGRAMS]
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"; src="$here/../.."
dest="$1"; programs="${2:-$src/.build/target/release}"; rice="$programs/saphirre-rice"
share="$dest/usr/share"; qml="$dest/usr/lib/qt6/qml/Saphirre"
put() { # FROM TO: a folder's contents
  mkdir -p "$2"; cp -rT --no-preserve=ownership "$1" "$2"
}
install -Dm755 -t "$dest/usr/bin" "$programs"/saphirre-{rice,session}
install -Dm644 -t "$share/saphirre" "$here/session/plasma.desktop"
install -Dm644 -t "$share/libalpm/hooks" "$here/session/50-saphirre-session.hook"
# Our program keeps the compositor alive, in place of kwin_wayland_wrapper.
mkdir -p "$dest/usr/lib/systemd/user/plasma-"{kwin_wayland,startupsound}.service.d
printf '[Service]\nExecStart=\nExecStart=/usr/bin/saphirre-session sound\n' > "$dest/usr/lib/systemd/user/plasma-startupsound.service.d/saphirre.conf"
printf '[Service]\nExecStart=\nExecStart=/usr/bin/saphirre-session compositor --xwayland\n' > "$dest/usr/lib/systemd/user/plasma-kwin_wayland.service.d/saphirre.conf"
# Shows the login screen and opens sessions, in place of plasmalogin and its helper.
install -Dm755 "$programs/saphirre-login" "$dest/usr/lib/saphirre/login"
mkdir -p "$dest/usr/lib/systemd/system/plasmalogin.service.d"
printf '[Service]\nExecStart=\nExecStart=/usr/lib/saphirre/login\n' > "$dest/usr/lib/systemd/system/plasmalogin.service.d/saphirre.conf"
# The window of the login screen draws the wallpaper itself, so KDE's program for that has nothing to do.
install -Dm755 "$programs/saphirre-login-window" "$dest/usr/lib/saphirre/login-window"
mkdir -p "$dest/usr/lib/systemd/user/plasma-"{login,wallpaper}.service.d
printf '[Service]\nExecStart=\nExecStart=/usr/lib/saphirre/login-window\n' > "$dest/usr/lib/systemd/user/plasma-login.service.d/saphirre.conf"
printf '[Unit]\nConditionPathExists=!/usr/lib/saphirre/login-window\n' > "$dest/usr/lib/systemd/user/plasma-wallpaper.service.d/saphirre.conf"
# The lock screen, and the part of it that asks PAM. Our compositor starts it if it is there, in place of KDE's.
install -Dm755 "$programs/saphirre-lock-window" "$dest/usr/lib/saphirre/lock-window"
install -Dm755 "$programs/saphirre-lock-worker" "$dest/usr/lib/saphirre/lock-worker"
# Messages for these wait until they are there. The bus looks in /usr/local/share before /usr/share, where KDE's files are.
mkdir -p "$dest/usr/local/share/dbus-1/services"
for name in org.kde.KSplash org.freedesktop.Notifications; do
  printf '[D-BUS Service]\nName=%s\nExec=/usr/bin/saphirre-session wait %s\n' $name $name > "$dest/usr/local/share/dbus-1/services/$name.service"
done
put "$src/qml/Saphirre/Desktop" "$qml/Desktop"
put "$here/shell" "$share/plasma/shells/org.saphirre.desktop"
put "$here/switcher" "$share/kwin/tabbox/org.saphirre.switcher"
for a in "$here"/applets/*/; do put "$a" "$share/plasma/plasmoids/$(basename "$a")"; done
for r in "$src"/rices/*/; do put "$r" "$share/saphirre/rices/$(basename "$r")"; done
"$rice" build "$src/rices" "$share"
"$rice" defaults "$src/rices/saphirre" "$dest/etc/xdg"
put "$here/xdg" "$dest/etc/xdg"
install -Dm644 "$here/plasmalogin.conf" "$dest/usr/lib/plasmalogin/defaults.conf"
find "$share/plasma" "$share/saphirre/rices" "$share/kwin/tabbox/org.saphirre.switcher" "$dest/etc/xdg/menus/applications-merged" "$qml" \( -type d -exec chmod 755 {} + \) -o \( -type f -exec chmod 644 {} + \)
