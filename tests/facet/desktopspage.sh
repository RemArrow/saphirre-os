# SPDX-FileCopyrightText: 2026 The Saphirre OS authors
# SPDX-License-Identifier: GPL-3.0-or-later
# Sourced by compare.sh. The model of virtual desktops, with a D-Bus that is made up. See desktopspage.cpp.
mkdir -p "$out"/{old,new}
for file in KLocalizedString QDBus{Argument,Connection,Message,MetaType,PendingCall,PendingCallWatcher,PendingReply,ServiceWatcher,Variant}; do echo '#include "desktopspage-world.h"' > "$out/$file"; done
git -C "$ROOT" archive "$original:facet/src/kcms/desktop" desktopsmodel.{h,cpp} | tar -x -C "$out/old"
command cp -f "$ours"/kcms/desktop/desktopsmodel.{h,cpp} "$out/new"
for side in old new; do sed 's/#include <QDBusArgument>/&\n#include <QMetaType>/' "$ours/virtualdesktopsdbustypes.h" > "$out/$side/virtualdesktopsdbustypes.h"; done
sed -i 's/QHash<QString, QString> m_/QMap<QString, QString> m_/' "$out/old/desktopsmodel.h"
sed -i -e 's/QHashIterator<QString, QString>/QMapIterator<QString, QString>/; s/QHash<QString, QString> newServerSideNames/QMap<QString, QString> newServerSideNames/' \
  -e 's/^    const int desktopIndex = m_serverSideDesktops.indexOf(id);$/&\n    if (desktopIndex < 0) {\n        return;\n    }/' -e 's/msg.arguments().at(0)/msg.arguments().value(0)/' "$out/old/desktopsmodel.cpp"
[[ $(grep -c 'QMap' "$out/old/desktopsmodel.h") == 2 && $(grep -c 'QMapIterator\|QMap<QString, QString> new\|if (desktopIndex < 0)\|value(0)' "$out/old/desktopsmodel.cpp") == 5 ]] || die "the original is not what it was"
for side in old new; do
  { [[ $side == new ]] || echo '#define KWin Original'
    printf '#include "desktopspage-world.h"\n#define private public\n#define protected public\n#include "desktopsmodel.cpp"\n#include "desktopspage-side.h"\n'; } > "$out/side-$side.cpp"
done
inside='
  for side in old new; do
    own=; [[ $side == new ]] || own=-DKWin=Original
    /usr/lib/qt6/moc $own $side/desktopsmodel.h -o $side/moc_desktopsmodel.cpp
    all=$flags flags="-I$side $flags"; start side-$side.cpp; flags=$all
  done
  /usr/lib/qt6/moc /src/tests/facet/desktopspage-world.h -o moc_world.cpp; start moc_world.cpp'
