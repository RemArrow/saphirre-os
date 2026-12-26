#!/usr/bin/env bash
# Put our versions of KDE's background services into DEST. Used by the package and by tools/preview.sh.
#   install.sh DEST [FOLDER WITH THE PROGRAMS]
# KDE's stay installed and untouched. Its units start ours instead, until this package is removed.
set -euo pipefail
dest="$1" programs="${2:-/work/target/release}"
for name in gmenudbusmenuproxy kaccess kactivitymanagerd knighttimed ksmserver ksystemstats polkit-agent xembedsniproxy; do
  install -Dm755 "$programs/saphirre-$name" "$dest/usr/lib/saphirre/$name"
  mkdir -p "$dest/usr/lib/systemd/user/plasma-$name.service.d"
  printf '[Service]\nExecStart=\nExecStart=/usr/lib/saphirre/%s\n' "$name" > "$dest/usr/lib/systemd/user/plasma-$name.service.d/saphirre.conf"
done
# Only runs while somebody is asked for a password.
install -Dm755 "$programs/saphirre-polkit-window" "$dest/usr/lib/saphirre/polkit-window"
# Some of the modules in KDE's kded6. It leaves them out because of the second file.
install -Dm755 "$programs/saphirre-modules" "$dest/usr/lib/saphirre/modules"
install -Dm755 "$programs/saphirre-menu-window" "$dest/usr/lib/saphirre/menu-window"
install -Dm755 "$programs/saphirre-space-window" "$dest/usr/lib/saphirre/space-window"
install -Dm755 "$programs/saphirre-ask-window" "$dest/usr/lib/saphirre/ask-window"
here="$(dirname "${BASH_SOURCE[0]}")"
install -Dm644 "$here/saphirre-modules.service" "$dest/usr/lib/systemd/user/saphirre-modules.service"
mkdir -p "$dest/usr/lib/systemd/user/plasma-core.target.wants"
ln -sfn ../saphirre-modules.service "$dest/usr/lib/systemd/user/plasma-core.target.wants/saphirre-modules.service"
install -Dm644 "$here/system.kdeglobals" "$dest/etc/xdg/system.kdeglobals"
# The bus starts this one at a logout. It looks in /usr/local/share before /usr/share, where KDE's is.
install -Dm755 "$programs/saphirre-shutdown" "$dest/usr/lib/saphirre/shutdown"
mkdir -p "$dest/usr/local/share/dbus-1/services"
printf '[D-BUS Service]\nName=org.kde.Shutdown\nExec=/usr/lib/saphirre/shutdown\n' > "$dest/usr/local/share/dbus-1/services/org.kde.Shutdown.service"
# The system's bus starts these, as root. One program for all of KDE's power helpers.
install -Dm755 "$programs/saphirre-power-helper" "$dest/usr/lib/saphirre/power-helper"
install -Dm644 "$here/saphirre-power@.service" "$dest/usr/lib/systemd/system/saphirre-power@.service"
mkdir -p "$dest/usr/local/share/dbus-1/system-services"
for helper in backlighthelper chargethresholdhelper discretegpuhelper wakeupsourcehelper; do
  printf '[D-BUS Service]\nName=org.kde.powerdevil.%s\nExec=/usr/lib/saphirre/power-helper %s\nUser=root\nSystemdService=saphirre-power@%s.service\n' $helper $helper $helper \
    > "$dest/usr/local/share/dbus-1/system-services/org.kde.powerdevil.$helper.service"
done
