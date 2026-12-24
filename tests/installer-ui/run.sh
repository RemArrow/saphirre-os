#!/usr/bin/env bash
# Click through the installer without a screen or a disk. Pictures go to out/installer-ui.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; root="$(cd "$here/../.." && pwd)"
dir="$(mktemp -d)"; trap 'rm -rf "$dir"' EXIT
mkdir -p "$root/out/installer-ui"
# The same module layout the real program has, with the Rust type swapped out.
mod="$dir/Saphirre/Installer"; mkdir -p "$mod"
cp "$root"/crates/installer-ui/qml/*.qml "$here/Engine.qml" "$mod/"
{ echo "module Saphirre.Installer"; for f in "$mod"/*.qml; do n="$(basename "$f" .qml)"; echo "$n 1.0 $n.qml"; done; } > "$mod/qmldir"
sed "s|@SHOTS@|$root/out/installer-ui|" "$here/driver.qml" > "$dir/tst_driver.qml"
sed -i 's/^    property int step: 0/    readonly property alias engineForTests: backend\n&/' "$mod/Main.qml"
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_FORCE_STDERR_LOGGING=1 \
  /usr/lib/qt6/bin/qmltestrunner -input "$dir/tst_driver.qml" -import "$root/qml" -import "$dir"
