# Sourced from compare.sh and requests.sh, which adds `more` files and `protocols`. Whole files of the Wayland side run
# here, once as they were in KWin and once as they are now, with the real libwayland and a client that sends random
# requests. What isn't asked for anything is not linked: calling it anyway ends the program.
git -C "$ROOT" archive "$original:facet/src" wayland utils effect opengl | tar -x -C "$out/original"
# Here the original runs in a circle or uses what is gone, see wayland.cpp.
command cp -f "$ours"/wayland/transaction.{cpp,h} "$out/original/wayland"
sed -n '/^void SurfaceInterfacePrivate::removeChild/,/^}/p' "$ours/wayland/surface.cpp" > "$out/remove.inc"
sed -i -e "/^void SurfaceInterfacePrivate::removeChild/r $out/remove.inc" -e '/^void SurfaceInterfacePrivate::removeChild/,/^}/d' "$out/original/wayland/surface.cpp"
sed -i '/^void XdgToplevelInterfacePrivate::xdg_toplevel_set_parent/,/^}/{/if (parentXdgToplevel == parent) {/,/^    }/d}' "$out/original/wayland/xdgshell.cpp"
sed -i -e 's/disconnect(d->currentSelection, nullptr, this, nullptr);/disconnect(d->selectionGone);/' \
  -e 's/disconnect(d->currentPrimarySelection, nullptr, this, nullptr);/disconnect(d->primaryGone);/' \
  -e '/^void SeatInterface::setSelection/,/^}/s/ connect(selection, / d->selectionGone = connect(selection, /' \
  -e '/^void SeatInterface::setPrimarySelection/,/^}/s/ connect(selection, / d->primaryGone = connect(selection, /' "$out/original/wayland/seat.cpp"
sed -i '/AbstractDataSource \*currentSelection = nullptr;/a QMetaObject::Connection selectionGone, primaryGone;' "$out/original/wayland/seat_p.h"
sed -i '/^void SeatInterfacePrivate::update\(Primary\)\?Selection(/,/^{$/s/^{$/{\n    if (serial > UInt32Serial(display->serial())) {\n        serial = display->serial();\n    }/' "$out/original/wayland/seat.cpp"
[[ $(grep -c 'serial = display->serial();' "$out/original/wayland/seat.cpp") == 2 ]] || die "the original's clipboard is not what it was"
mkdir -p "$out"/{wayland,old/wayland,new/wayland}
# Surfaces that don't belong together are applied in the order of their addresses. Here it is that of their numbers, on
# both sides, or nothing could be compared.
for side in old new; do
  from="$ours"; [[ $side == new ]] || from="$out/original"
  sed 's/mainSurface(\([ab]\)\.surface)/(mainSurface(\1.surface) ? mainSurface(\1.surface)->id() : 0)/g' "$from/wayland/transaction.cpp" > "$out/$side/wayland/transaction.cpp"
done
files="core/rect core/region core/colorspace core/graphicsbuffer utils/filedescriptor
  wayland/display wayland/clientconnection wayland/compositor_interface wayland/region wayland/surface wayland/subcompositor
  wayland/transaction wayland/viewporter_interface
  utils/gravity utils/ramfile wayland/xdgshell wayland/xxpip_v1 wayland/seat wayland/pointer wayland/keyboard wayland/touch wayland/relativepointer_v1
  wayland/pointergestures_v1 wayland/textinput_v2 wayland/textinput_v3 wayland/abstract_data_source wayland/abstract_drop_handler
  wayland/datasource wayland/dataoffer wayland/datadevice wayland/datadevicemanager ${more:-}"
for side in old new; do
  from="$ours"; [[ $side == new ]] || from="$out/original"
  sed -n '/^OutputTransform::Kind OutputTransform::kind/,/^LogicalOutput::LogicalOutput/{/^LogicalOutput/!p}' "$from/core/output.cpp" > "$out/$side/output.inc"
  { [[ $side == new ]] || echo '#define KWin Original'
    printf '#include "%s.h"\n' "$name" wayland-start
    # This one belongs to no namespace, so once is enough.
    for file in $files $([[ $side == old ]] || echo utils/executable_path_proc); do
      # Names that several files have, each for itself
      for own in s_version convertContentHint convertContentPurpose; do printf '#undef %s\n#define %s %s_%s\n' $own $own $own "${file//\//_}"; done
      printf '#include "%s.cpp"\n' "$file"
      # Without what moc writes, the class would have no table of its functions. Most files bring it themselves.
      ! grep -q Q_OBJECT "$from/$file.h" 2>/dev/null || grep -qE '^#include ".*moc' "$from/$file.cpp" || printf '#include "moc_%s.cpp"\n' "$(basename "$file")"
    done
    echo "#include \"$name-side.h\""; } > "$out/side-$side.cpp"
done
echo "protocols='${protocols:-}' libraries='${libraries:-}'" > "$out/prepare.sh"
cat >> "$out/prepare.sh" <<'P'
# These are too many to compile them all at once.
eval "one_$(declare -f start)"
start() { while (($(jobs -rp | wc -l) >= 4)); do sleep 0.1; done; one_start "$@"; }
flags+=" -I./wayland $(printf -- "-I%s " /usr/include/qt6/QtCore/6*/QtCore)"
[[ -z $libraries ]] || flags+=" $(printf -- "-I/usr/include/KF6/%s " $libraries)"
g++ $flags /src/facet/src/wayland/tools/qtwaylandscanner.cpp -o scanner $(pkg-config --libs Qt6Core)
for protocol in $(grep -rhoE 'qwayland-server-[a-z0-9-]+' /src/facet/src/wayland/*.{h,cpp} | sort -u | sed 's/qwayland-server-//'); do
  xml=$(find /src/facet/src/wayland/protocols /usr/share/{wayland,wayland-protocols,plasma-wayland-protocols} -name "$protocol.xml" | head -1)
  ./scanner server-header "$xml" --basename="$protocol" > "wayland/qwayland-server-$protocol.h"
  wayland-scanner server-header "$xml" "wayland/wayland-$protocol-server-protocol.h"
  ./scanner server-code "$xml" --basename="$protocol" > "wayland/qwayland-server-$protocol.cpp"
  wayland-scanner private-code "$xml" "wayland/$protocol.c"
done
for protocol in wayland viewporter xdg-shell xx-pip-v1 {relative-pointer,pointer-gestures}-unstable-v1 text-input-unstable-v{2,3} $protocols; do start "wayland/$protocol.c"; start "wayland/qwayland-server-$protocol.cpp"; done
for side in old new; do
  from=/src/facet/src; [[ $side == new ]] || from=original
  # There is a wayland/output.h and a core/output.h, and what moc makes of the first one is looked for in wayland.
  for header in "$from"/wayland/*.h; do
    ! grep -q Q_OBJECT "$header" || /usr/lib/qt6/moc -i "$header" -o "$side/wayland/moc_$(basename "$header" .h).cpp"
  done
  command cp -f "$side"/wayland/moc_*.cpp "$side"
  for header in "$from"/core/{graphicsbuffer,output,syncobjtimeline,renderbackend,backendoutput,outputbackend,renderloop,inputdevice}.h; do
    ! grep -q Q_OBJECT "$header" || /usr/lib/qt6/moc -i "$header" -o "$side/moc_$(basename "$header" .h).cpp"
  done
  for source in $(grep -lE '^#include ".*\.moc"' "$from"/wayland/*.cpp); do
    /usr/lib/qt6/moc -i "$source" -o "$side/wayland/$(basename "$source" .cpp).moc"; command cp -f "$side/wayland/$(basename "$source" .cpp).moc" "$side"
  done
  # Not both at once, each takes more than two gigabytes.
  [[ $side == old ]] || wait "${jobs[-1]}"
  start -iquote "$side" $([[ $side == new ]] || echo -iquote original) "side-$side.cpp"
done
libs="$(pkg-config --libs wayland-server libsystemd libdrm)"
[[ -z $libraries ]] || libs+=" -lKF6ConfigCore -lKF6I18n -lKF6CoreAddons $(pkg-config --libs libdisplay-info libxcvt)"
# Whatever is missing leads to one place.
finish() {
  { printf '.text\n'
    g++ part*.o /work/target-facet/release/libfacet.a $(pkg-config --libs Qt6Gui Qt6Qml) $libs -Wl,--no-demangle,--warn-unresolved-symbols -o /dev/null 2>&1 |
      grep -oE "undefined reference to .[A-Za-z0-9_]+" | sed 's/.*to .//' | sort -u | sed 's/.*/.globl &\n&:/'
    printf 'jmp missing\n.section .note.GNU-stack,"",@progbits\n'; } > missing.s
  g++ -c missing.s -o part-missing.o
}
P
