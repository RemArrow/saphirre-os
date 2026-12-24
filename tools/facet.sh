#!/usr/bin/env bash
# Build and test Facet, our KWin, inside the build environment. Everything lands in .build/facet.
#   tools/facet.sh deps               once: install what it needs into the build environment
#   tools/facet.sh build [TARGET...]  default: everything, tests included
#   tools/facet.sh test               KWin's own tests; fails if one fails that passes with the unchanged KWin
#   tools/facet.sh test CTEST ARGS    for example: test -R region
#   tools/facet.sh run COMMAND...     anything else, in the build folder
#   tools/facet.sh stage              put the finished build into .build/facet-root, for the package
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
what="${1:-build}"; shift || true
inside() { "$ROOT/tools/ns.sh" bash -euc "$1" facet "${@:2}"; }
case $what in
  deps)
    pacman_conf > "$WORK/pacman.conf"
    inside 'grep -vE "^\s*(#|$)" /src/iso/packages.facet | pacman --config /work/pacman.conf -Sy --noconfirm --needed -' ;;
  build)
    mkdir -p "$WORK/facet" "$WORK/ccache"
    # The same options as Arch's package, plus the tests, so that what we test is what we ship. One processor stays free.
    inside 'cd /work/facet; export CCACHE_DIR=/work/ccache CCACHE_MAXSIZE=4G CARGO_HOME=/work/cargo-home
      . /etc/makepkg.conf; export CFLAGS CXXFLAGS LDFLAGS
      [[ -f build.ninja ]] || cmake -G Ninja -S /src/facet -B . -DCMAKE_BUILD_TYPE=None \
        -DCMAKE_C_COMPILER_LAUNCHER=ccache -DCMAKE_CXX_COMPILER_LAUNCHER=ccache -DCMAKE_LINKER_TYPE=MOLD \
        -DCMAKE_INSTALL_PREFIX=/usr -DKDE_INSTALL_LIBEXECDIR=lib -DBUILD_TESTING=ON
      exec nice -n 10 ninja -j $(( $(nproc) > 1 ? $(nproc) - 1 : 1 )) "$@"' "$@" ;;
  test)
    [[ -d "$WORK/facet-root" ]] || "$0" stage # some tests load files from where they get installed
    # Some tests change the files they read, others need an X server or start one of their own. Windows that fade away
    # are still there when the tests expect them to be gone, so the animations stay out.
    prepare='cd /work/facet; export XDG_RUNTIME_DIR=/run/user/0 QT_FORCE_STDERR_LOGGING=1 DISPLAY=:99
      cp -a /work/facet-root/usr/share /tmp/share; rm -rf /tmp/share/kwin*/effects
      export XDG_DATA_DIRS=/tmp/share:/usr/share QML_IMPORT_PATH=/work/facet-root/usr/lib/qt6/qml
      mkdir -p -m700 $XDG_RUNTIME_DIR; mkdir -m1777 /tmp/.X11-unix
      cp -a /src/facet/autotests /tmp/autotests; mount --bind /tmp/autotests /src/facet/autotests
      # No input devices: one test would plug a game controller into the real computer.
      mkdir -p /tmp/dev
      for device in null zero full random urandom tty ptmx udmabuf dri shm pts; do
        [[ -e /dev/$device ]] || continue
        if [[ -d /dev/$device ]]; then mkdir /tmp/dev/$device; else touch /tmp/dev/$device; fi
        mount --rbind /dev/$device /tmp/dev/$device
      done
      mount --rbind /tmp/dev /dev; ln -s /proc/self/fd /dev/fd
      [[ ! -e /dev/uinput && ! -e /dev/input ]]
      Xvfb :99 -screen 0 1280x1024x24 2> /dev/null &'
    # These want input devices, or a graphics card that is only pretend (vkms), and would try the real one without it.
    skip='^kwin-test(GameController|Drm|DrmLegacy|DrmNoModifiers|DrmNoRenderNodes)$'
    if [[ $# -gt 0 ]]; then inside "$prepare
      dbus-run-session ctest -E '$skip' --output-on-failure \"\$@\"" "$@"; exit; fi
    # Many of these tests measure time. Those that fail while others run get two more chances on their own.
    rm -f "$WORK"/facet-tests{,-again}.log
    inside "$prepare
      dbus-run-session ctest -E '$skip' -j \$(( \$(nproc) / 2 )) --timeout 90 -O /work/facet-tests.log > /dev/null ||
        dbus-run-session ctest --rerun-failed --repeat until-pass:2 --timeout 90 --output-on-failure -O /work/facet-tests-again.log > /dev/null" || true
    grep 'tests passed' "$WORK/facet-tests.log" || die "the tests did not run, see .build/facet-tests.log"
    failed=$({ cat "$WORK/facet-tests-again.log" 2>/dev/null || true; } | sed -n '/^The following tests FAILED/,$s/^\s*[0-9]* - \([^ ]*\) .*/\1/p' | sort)
    new=$(comm -23 <(echo "$failed") <(grep -v '^#' "$ROOT/tests/facet/known-failures" | sort))
    [[ -z $new ]] || die "fails with Facet, but not with the unchanged KWin (.build/facet-tests-again.log): $(echo $new)"
    msg "Nothing fails that passes with the unchanged KWin" ;;
  run)
    inside 'cd /work/facet; export XDG_RUNTIME_DIR=/run/user/0; mkdir -p -m700 $XDG_RUNTIME_DIR; exec "$@"' "$@" ;;
  stage)
    inside 'rm -rf /work/facet-root; DESTDIR=/work/facet-root cmake --install /work/facet --strip > /dev/null' ;;
  *) die "unknown command $what" ;;
esac
