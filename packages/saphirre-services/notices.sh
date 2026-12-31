#!/usr/bin/env bash
# Put our server for notifications and jobs into DEST, in front of the two inside plasmashell.
#   notices.sh DEST [FOLDER WITH THE PROGRAMS]
# Not part of install.sh yet: plasmashell has to start with a small library of ours for it (see docs/PORTING.md).
# Without these files, or if plasmashell starts without the library, everything is as KDE has made it.
set -euo pipefail
dest="$1" programs="${2:-/work/target/release}"
install -Dm755 "$programs/saphirre-notices" "$dest/usr/lib/saphirre/notices"
install -Dm755 "$programs/libsaphirre_panel_names.so" "$dest/usr/lib/saphirre/libsaphirre_panel_names.so"
units="$dest/usr/lib/systemd/user" bus="$dest/usr/local/share/dbus-1/services"
mkdir -p "$units/plasma-plasmashell.service.d" "$bus"
cat > "$units/saphirre-notices.service" <<'U'
[Unit]
Description=Notifications and jobs of all programs
PartOf=graphical-session.target

[Service]
Type=dbus
BusName=org.freedesktop.Notifications
ExecStart=/usr/lib/saphirre/notices
Slice=session.slice
Restart=on-failure
RestartSec=1
U
# Whoever says something before the panel is there only starts ours. KDE's file lets programs wait for the panel.
for name in org.freedesktop.Notifications org.kde.{JobViewServer,kuiserver}; do
  printf '[D-BUS Service]\nName=%s\nExec=/usr/lib/saphirre/notices\nSystemdService=saphirre-notices.service\n' $name > "$bus/$name.service"
done
printf '[Unit]\nWants=saphirre-notices.service\nAfter=saphirre-notices.service\n\n[Service]\nEnvironment=LD_PRELOAD=/usr/lib/saphirre/libsaphirre_panel_names.so\n' > "$units/plasma-plasmashell.service.d/saphirre-notices.conf"
