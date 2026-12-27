#!/usr/bin/env bash
# KDE's versions of the programs that help the compositor, for comparisons: our package has ours in their places. They come
# from the commit that imported KWin, and land in .build/kwin-helpers/bin.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/../../tools/common.sh"
out="$WORK/kwin-helpers"
[[ ! -x "$out/bin/kwin_wayland_wrapper" || "$ROOT/tests/services/kwin-helpers/CMakeLists.txt" -nt "$out/bin/kwin_wayland_wrapper" ]] || exit 0
rm -rf "${out:?}"; mkdir -p "$out/source"
original=$(git -C "$ROOT" log --format=%h -1 --grep='^Import KWin ')
git -C "$ROOT" archive "$original:facet/src" helpers xwayland/lib | tar -x -C "$out/source"
cp "$ROOT/tests/services/kwin-helpers/CMakeLists.txt" "$out/source/"
# With the options that Arch's packages have
"$ROOT/tools/ns.sh" bash -euc '
  . /etc/makepkg.conf; export CFLAGS CXXFLAGS LDFLAGS
  cmake -G Ninja -S /work/kwin-helpers/source -B /work/kwin-helpers -DCMAKE_BUILD_TYPE=None -DCMAKE_INSTALL_PREFIX=/usr -DKDE_INSTALL_LIBEXECDIR=lib
  nice -n 10 ninja -C /work/kwin-helpers -j 3
  strip /work/kwin-helpers/bin/*' > "$WORK/kwin-helpers.log" 2>&1 || { tail -30 "$WORK/kwin-helpers.log"; die "KWin's helpers did not compile"; }
