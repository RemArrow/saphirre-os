#!/usr/bin/env bash
# Run a command as "root" inside the Arch build environment, without host root.
#   tools/ns.sh COMMAND [ARGS...]
# The project is mounted at /src, the package cache at /var/cache/pacman/pkg.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
[[ -x "$BUILDER/usr/bin/pacman" ]] || die "no build environment yet; run tools/setup-builder.sh"
export BUILDER ROOT WORK CACHE
exec unshare --map-auto --map-root-user --mount --pid --fork --kill-child bash -euc '
  mount --bind "$BUILDER" "$BUILDER"
  mount -t proc proc "$BUILDER/proc"
  mount --rbind /sys "$BUILDER/sys"
  mount --rbind /dev "$BUILDER/dev"
  mount -t tmpfs -o mode=1777 tmpfs "$BUILDER/tmp"
  mount -t tmpfs tmpfs "$BUILDER/run"
  mkdir -p "$BUILDER/src" "$BUILDER/work"
  mount --rbind "$ROOT" "$BUILDER/src"
  mount --rbind "$WORK" "$BUILDER/work"
  mount --bind "$CACHE/pkg" "$BUILDER/var/cache/pacman/pkg"
  mount --bind /etc/resolv.conf "$BUILDER/etc/resolv.conf"
  exec env -i ${STYLE:+STYLE="$STYLE"} ${OUTPUTS:+OUTPUTS="$OUTPUTS"} ${REVERSE:+REVERSE="$REVERSE"} ${LIMIT:+LIMIT="$LIMIT"} ${SOFTWARE:+SOFTWARE="$SOFTWARE"} HOME=/root TERM="${TERM:-dumb}" LANG=C.UTF-8 PATH=/usr/bin SAPHIRRE_WORK=/work \
    chroot "$BUILDER" "$@"
' ns "$@"
