#!/usr/bin/env bash
# Run a command as "root" inside the Arch build environment, without host root.
#   tools/ns.sh COMMAND [ARGS...]
# The project is mounted at /src, the package cache at /var/cache/pacman/pkg.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
[[ -x "$BUILDER/usr/bin/pacman" ]] || die "no build environment yet; run tools/setup-builder.sh"
spare_the_rest "$0" "$@"
# Programs that tests crash on purpose in here leave no core dumps with the computer's own collector: a limit of one
# byte is the kernel's sign for "none", also when dumps go to a program.
prlimit --pid $$ --core=1:1 2>/dev/null || true
# In a sandbox that forbids the helpers for more users there is only root. That is enough to compile and test.
users=--map-auto; unshare --map-auto --map-root-user true 2>/dev/null || users=
shared=; [[ "$MAIN" == "$WORK" ]] || shared="ccache core core.sfs cargo-home sources"
for d in $shared; do
  if [[ -d "$MAIN/$d" ]]; then mkdir -p "$WORK/$d"; elif [[ -f "$MAIN/$d" ]]; then touch "$WORK/$d"; else shared="${shared/$d/}"; fi
done
export BUILDER ROOT WORK CACHE MAIN shared
# shellcheck disable=SC2086
exec unshare $users --map-root-user --mount --pid --fork --kill-child bash -euc '
  mount --bind "$BUILDER" "$BUILDER"
  mount -t proc proc "$BUILDER/proc"
  mount --rbind /sys "$BUILDER/sys"
  mount --rbind /dev "$BUILDER/dev"
  mount -t tmpfs -o mode=1777 tmpfs "$BUILDER/tmp"
  mount -t tmpfs tmpfs "$BUILDER/run"
  mkdir -p "$BUILDER/src" "$BUILDER/work"
  mount --rbind "$ROOT" "$BUILDER/src"
  mount --rbind "$WORK" "$BUILDER/work"
  for d in $shared; do mount --rbind "$MAIN/$d" "$BUILDER/work/$d"; done
  mount --bind "$CACHE/pkg" "$BUILDER/var/cache/pacman/pkg"
  mount --bind /etc/resolv.conf "$BUILDER/etc/resolv.conf"
  exec env -i ${TARGET:+TARGET="$TARGET"} ${OWN_FACET:+OWN_FACET="$OWN_FACET"} ${STYLE:+STYLE="$STYLE"} ${OUTPUTS:+OUTPUTS="$OUTPUTS"} ${LOCKS:+LOCKS="$LOCKS"} ${LOGIN:+LOGIN="$LOGIN"} ${NO_SHELL:+NO_SHELL="$NO_SHELL"} ${REVERSE:+REVERSE="$REVERSE"} ${LIMIT:+LIMIT="$LIMIT"} ${SEED:+SEED="$SEED"} ${SOFTWARE:+SOFTWARE="$SOFTWARE"} HOME=/root TERM="${TERM:-dumb}" LANG=C.UTF-8 PATH=/usr/bin SAPHIRRE_WORK=/work \
    chroot "$BUILDER" "$@"
' ns "$@"
