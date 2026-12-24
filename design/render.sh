#!/bin/sh
set -eu
cd "$(dirname "$0")"
export QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QML_DISABLE_DISK_CACHE=1
runner=${QML:-$(command -v qml6 || command -v qml || echo /usr/lib/qt6/bin/qml)}
for mode in dark light; do
    "$runner" -I "$PWD/../qml" gallery.qml -- --capture "--$mode" "$PWD/gallery-$mode.png"
done
