#!/usr/bin/env bash
# Put our versions of KDE's background services into DEST. Used by the package and by tools/preview.sh.
#   install.sh DEST [FOLDER WITH THE PROGRAMS]
# KDE's stay installed and untouched. Its units start ours instead, until this package is removed.
set -euo pipefail
dest="$1" programs="${2:-/work/target/release}"
for name in gmenudbusmenuproxy kactivitymanagerd knighttimed ksystemstats polkit-agent xembedsniproxy; do
  install -Dm755 "$programs/saphirre-$name" "$dest/usr/lib/saphirre/$name"
  mkdir -p "$dest/usr/lib/systemd/user/plasma-$name.service.d"
  printf '[Service]\nExecStart=\nExecStart=/usr/lib/saphirre/%s\n' "$name" > "$dest/usr/lib/systemd/user/plasma-$name.service.d/saphirre.conf"
done
# Only runs while somebody is asked for a password.
install -Dm755 "$programs/saphirre-polkit-window" "$dest/usr/lib/saphirre/polkit-window"
