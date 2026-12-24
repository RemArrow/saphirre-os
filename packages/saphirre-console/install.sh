#!/usr/bin/env bash
# Put console mode into DEST. Used by the package and by tools/preview.sh.
#   install.sh DEST
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"; dest="$1"
install -Dm644 -t "$dest/usr/share/wayland-sessions" "$here/saphirre-console.desktop"
# Named after the window that asks, so that it gets the right icon. Qt puts the ".qml" there.
install -Dm644 -t "$dest/usr/share/applications" "$here/org.saphirre.console.qml.desktop"
install -Dm644 -t "$dest/usr/share/saphirre/console" "$here/Ask.qml"
install -Dm755 -t "$dest/usr/bin" "$here"/bin/*
# Steam looks for some of them here.
mkdir -p "$dest/usr/bin/steamos-polkit-helpers"
for f in steamos-update steamos-select-branch jupiter-biosupdate; do ln -sfn "../$f" "$dest/usr/bin/steamos-polkit-helpers/$f"; done
