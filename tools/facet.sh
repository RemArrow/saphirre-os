#!/usr/bin/env bash
# Build and test Facet, our KWin, inside the build environment. Everything lands in .build/facet.
#   tools/facet.sh deps               once: install what it needs into the build environment
#   tools/facet.sh build [TARGET...]  default: everything, tests included
#   tools/facet.sh test               KWin's own tests. All of them pass with the unchanged KWin
#   tools/facet.sh test CTEST ARGS    for example: test -R region
#   tools/facet.sh run COMMAND...     anything else, in the build folder
#   tools/facet.sh stage              put the finished build into .build/facet-root, for the package
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
what="${1:-build}"; shift || true
inside() { "$ROOT/tools/ns.sh" bash -euc "$1" facet "${@:2}"; }
# Mounts a /dev without input devices and without the cards' display nodes into a folder: one test would plug
# a game controller into the real computer, and none has any business with its screens. Rendering nodes stay.
harmless_dev='harmless_dev() {
  rm -rf "$1/dri"
  for path in /dev/{null,zero,full,random,urandom,tty,ptmx,udmabuf,shm,pts} /dev/dri/renderD*; do
    [[ -e $path ]] || continue
    device=${path#/dev/}
    rm -rf "$1/$device"; mkdir -p "$(dirname "$1/$device")"
    if [[ -d /dev/$device ]]; then mkdir "$1/$device"; else touch "$1/$device"; fi
    mount --rbind "/dev/$device" "$1/$device"
  done
}'
# Runs the tests in needs-desktop, with the build from .build/facet in the system from the last image build.
desktop_tests() {
  local name=facet-tests-$$ failed=0
  mkdir -p "$WORK/preview/$name"
  inside "$harmless_dev"'
    D=/work/preview/$1 R=/work/preview/$1/root; mkdir -p $D/{upper,work,root}
    mount -t overlay -o userxattr,lowerdir=/work/core:/work/builder,upperdir=$D/upper,workdir=$D/work overlay $R
    mount -t proc proc $R/proc; mount --rbind /sys $R/sys
    mount -t tmpfs tmpfs $R/run; mount -t tmpfs -o mode=1777 tmpfs $R/tmp; mkdir -m1777 $R/tmp/.X11-unix
    harmless_dev $R/dev; ln -sf /proc/self/fd $R/dev/fd; [[ ! -e $R/dev/uinput && ! -e $R/dev/input ]] && ! compgen -G "$R/dev/dri/card*" > /dev/null
    mkdir -p $R/{src,work}; mount --rbind /src $R/src; mount --rbind /work $R/work
    chroot $R bash -euc "cd /work/facet; export XDG_RUNTIME_DIR=/run/user/0 HOME=/tmp/home QT_FORCE_STDERR_LOGGING=1
      export QT_QPA_PLATFORM=wayland-org.kde.kwin.qpa QML_IMPORT_PATH=/work/facet-root/usr/lib/qt6/qml
      mkdir -p -m700 /run/user/0 /tmp/home
      for test in \$(grep -v ^# /src/tests/facet/needs-desktop); do
        for attempt in 1 2 3; do timeout 90 dbus-run-session bin/\$test && continue 2; done
        echo FAILED: \$test
      done"' "$name" > "$WORK/facet-tests-desktop.log" 2>&1 || failed=1
  chmod -R u+rwX "$WORK/preview/$name"; rm -rf "${WORK:?}/preview/${name:?}"
  [[ $failed == 0 ]] && ! grep '^FAILED: ' "$WORK/facet-tests-desktop.log"
}
case $what in build|test|run|stage) one_at_a_time heavy ;; esac
case $what in
  deps)
    pacman_conf > "$WORK/pacman.conf"
    inside 'grep -vE "^\s*(#|$)" /src/iso/packages.facet | pacman --config /work/pacman.conf -Sy --noconfirm --needed -' ;;
  build)
    # Headers from packages are older than what was built with them, so ninja misses that they are new. Then everything
    # is built again, which the compiler cache makes short.
    built_with="$(inside 'pacman -Q' | sha256sum)"
    [[ "$(cat "$WORK/facet/built-with" 2>/dev/null)" == "$built_with" ]] || rm -rf "${WORK:?}/facet"
    mkdir -p "$WORK/facet" "$WORK/ccache"; echo "$built_with" > "$WORK/facet/built-with"
    # The same options as Arch's package, plus the tests, so that what we test is what we ship. One processor stays free,
    # and as much memory as spare_the_rest leaves to others.
    inside 'cd /work/facet; export CCACHE_DIR=/work/ccache CCACHE_MAXSIZE=4G CARGO_HOME=/work/cargo-home
      . /etc/makepkg.conf; export CFLAGS CXXFLAGS LDFLAGS
      [[ -f build.ninja ]] || cmake -G Ninja -S /src/facet -B . -DCMAKE_BUILD_TYPE=None \
        -DCMAKE_C_COMPILER_LAUNCHER=ccache -DCMAKE_CXX_COMPILER_LAUNCHER=ccache -DCMAKE_LINKER_TYPE=MOLD \
        -DCMAKE_INSTALL_PREFIX=/usr -DKDE_INSTALL_LIBEXECDIR=lib -DBUILD_TESTING=ON
      # Some files take 1.3 GB to compile.
      read -r _ memory _ < /proc/meminfo
      jobs=$(( memory * 4 / 13000000 )); (( jobs < $(nproc) )) || jobs=$(( $(nproc) - 1 )); (( jobs > 0 )) || jobs=1
      exec nice -n 10 ninja -j "$jobs" "$@"' "$@" ;;
  test)
    [[ -d "$WORK/facet-root" ]] || "$0" stage # some tests load files from where they get installed
    # Some tests change the files they read, others need an X server or start one of their own. Windows that fade away
    # are still there when the tests expect them to be gone, so the animations stay out.
    prepare="$harmless_dev"'
      cd /work/facet; export XDG_RUNTIME_DIR=/run/user/0 QT_FORCE_STDERR_LOGGING=1 DISPLAY=:99
      cp -a /work/facet-root/usr/share /tmp/share; rm -rf /tmp/share/kwin*/effects
      export XDG_DATA_DIRS=/tmp/share:/usr/share QML_IMPORT_PATH=/work/facet-root/usr/lib/qt6/qml
      mkdir -p -m700 $XDG_RUNTIME_DIR; mkdir -m1777 /tmp/.X11-unix
      cp -a /src/facet/autotests /tmp/autotests; mount --bind /tmp/autotests /src/facet/autotests
      mkdir /tmp/dev; harmless_dev /tmp/dev; mount --rbind /tmp/dev /dev; ln -s /proc/self/fd /dev/fd
      [[ ! -e /dev/uinput && ! -e /dev/input ]] && ! compgen -G "/dev/dri/card*" > /dev/null
      Xvfb :99 -screen 0 1280x1024x24 2> /dev/null &'
    # These want input devices, or a graphics card that is only pretend (vkms), and would try the real one without it.
    skip='^kwin-test(GameController|Drm|DrmLegacy|DrmNoModifiers|DrmNoRenderNodes)$'
    if [[ $# -gt 0 ]]; then inside "$prepare
      dbus-run-session ctest -E '$skip' --output-on-failure \"\$@\"" "$@"; exit; fi
    skip="$skip|^kwin-($(grep -v '^#' "$ROOT/tests/facet/needs-desktop" | paste -sd'|'))\$"
    # Many of these tests measure time. Those that fail while others run get two more chances on their own.
    # Repeating needs the same -E, because ctest only remembers their numbers.
    rm -f "$WORK"/facet-tests{,-again}.log
    inside "$prepare
      dbus-run-session ctest -E '$skip' -j \$(( \$(nproc) / 2 )) --timeout 90 --output-on-failure -O /work/facet-tests.log > /dev/null ||
        dbus-run-session ctest -E '$skip' --rerun-failed --repeat until-pass:2 --timeout 90 --output-on-failure -O /work/facet-tests-again.log > /dev/null" || true
    grep 'tests passed' "$WORK/facet-tests.log" || die "the tests did not run, see .build/facet-tests.log"
    # By name: each one that failed has to show up as passed in the second log.
    failed=$(sed -n '/^The following tests FAILED/,$s/^\s*[0-9]* - \([^ ]*\) .*/\1/p' "$WORK/facet-tests.log" | while read -r name; do
      grep -qsE "Test +#[0-9]+: $name \.* +Passed" "$WORK/facet-tests-again.log" && msg "$name needed another try" >&2 || echo "$name"
    done)
    [[ -z $failed ]] || die "these fail (.build/facet-tests-again.log): $(echo $failed)"
    if [[ -x "$WORK/core/usr/bin/kwin_wayland" ]]; then
      desktop_tests || die "tests that need the desktop fail (.build/facet-tests-desktop.log)"
      msg "All of KWin's tests pass"
    else
      msg "KWin's tests pass, except for those in tests/facet/needs-desktop: they need an image build first"
    fi ;;
  run)
    inside 'cd /work/facet; export XDG_RUNTIME_DIR=/run/user/0; mkdir -p -m700 $XDG_RUNTIME_DIR; exec "$@"' "$@" ;;
  stage)
    inside 'rm -rf /work/facet-root; DESTDIR=/work/facet-root cmake --install /work/facet --strip > /dev/null'
    # Effects by others are compiled against what gets installed, and these headers don't.
    ! grep -rl '#include "facet/' "$WORK/facet-root/usr/include" || die "installed headers must not need Facet's own" ;;
  *) die "unknown command $what" ;;
esac
