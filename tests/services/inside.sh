#!/usr/bin/env bash
# Run a command inside the finished system without starting it: tests/services/inside.sh COMMAND [ARGS...]
# The project is at /src, .build at /work, tests/services/clock.c at /tmp/clock.so. Changes are thrown away.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/../../tools/common.sh"
[[ -x "$WORK/core/usr/bin/kwin_wayland" || -x "$MAIN/core/usr/bin/kwin_wayland" ]] || die "build the ISO first"
name="services-$$"
trap 'chmod -R u+rwX "$WORK/preview/$name" 2>/dev/null; rm -rf "${WORK:?}/preview/${name:?}"' EXIT
mkdir -p "$WORK/preview/$name"
"$ROOT/tools/ns.sh" bash -euc '
  D=/work/preview/$1 R=/work/preview/$1/root; shift; mkdir -p $D/{upper,work,root}
  mount -t overlay -o userxattr,lowerdir=/work/core,upperdir=$D/upper,workdir=$D/work overlay $R
  mount -t proc proc $R/proc; mount --rbind /sys $R/sys; mount --rbind /dev $R/dev
  # Nothing in here may switch off the radios of this computer.
  [[ ! -e $R/dev/rfkill ]] || mount --bind /dev/null $R/dev/rfkill
  mount -t tmpfs tmpfs $R/run; mount -t tmpfs -o mode=1777 tmpfs $R/tmp
  mkdir -p $R/src $R/work; mount --rbind /src $R/src; mount --rbind /work $R/work
  [[ -z "${TARGET:-}" ]] || mount --bind /work/$TARGET $R/work/target
  # An X server that nobody sees, for the programs that need one. Two that make this folder at the same time would fail.
  cp -a /usr/bin/Xvfb $R/usr/bin/; mkdir -m1777 $R/tmp/.X11-unix
  gcc -O2 -Wall -Wextra -shared -fPIC -o $R/tmp/clock.so /src/tests/services/clock.c
  exec chroot $R env -i HOME=/root USER=root PATH=/usr/bin LANG=C.UTF-8 XDG_RUNTIME_DIR=/tmp QT_FORCE_STDERR_LOGGING=1 ${SEED:+SEED="$SEED"} "$@"' inside "$name" "$@"
