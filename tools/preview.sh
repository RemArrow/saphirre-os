#!/usr/bin/env bash
# Run the real compositor and desktop without a screen or a VM, and take pictures.
#   tools/preview.sh SCRIPT [ARGS...]     SCRIPT runs inside the session (see tests/shell/)
# Uses the core system from the last image build with the current shell files on top.
# OWN_FACET=1 takes the compositor from "tools/facet.sh stage" instead of the one in the last image.
# BUNDLES=1 adds every optional software set (Gaming, Development, ...).
# Pictures and logs go to out/preview. Nothing outside .build and out is touched.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
[[ -x "$MAIN/core/usr/bin/kwin_wayland" ]] || die "build the ISO first"
# Old programs with new files around them give puzzling results.
bin="$WORK/target/release"; programs=(ask-window facet-windows facet-wrapper gmenudbusmenuproxy guests kaccess kactivitymanagerd kiod knighttimed krunner ksmserver ksystemstats kwindowprop lock-window lock-worker login login-window logout-window menu-window modules open polkit-agent polkit-window portal portal-window power-helper root-helpers screen-tools screens-window search shutdown space-window splash tools wallet xembedsniproxy rice rices session)
oldest="$(ls -t "${programs[@]/#/$bin/saphirre-}" 2>/dev/null | tail -1 || true)"
if (($(ls "${programs[@]/#/$bin/saphirre-}" 2>/dev/null | wc -l) < ${#programs[@]})) || [[ -n "$(find "$ROOT/crates/kde" "$ROOT"/crates/{ask-window,facet-windows,facet-wrapper,gmenudbusmenuproxy,guests,kaccess,kactivitymanagerd,kiod,knighttimed,krunner,ksmserver,ksystemstats,kwindowprop,lock-window,lock-worker,login,login-window,logout-window,menu-window,modules,open,polkit-agent,polkit-window,portal,portal-window,power-helper,root-helpers,screen-tools,screens-window,search,shutdown,space-window,splash,tools,wallet,xembedsniproxy} "$ROOT/crates/rice" "$ROOT/crates/rices-ui" "$ROOT/crates/session" "$ROOT/qml" -type f -newer "$oldest" -print -quit)" ]]; then
  "$ROOT/tools/cargo.sh" build --release "${programs[@]/#/-psaphirre-}"
  touch "${programs[@]/#/$bin/saphirre-}"
fi
script="$(realpath --relative-to="$ROOT" "${1:?which script?}")"; shift
name="$(basename "$script")-$$"
mkdir -p "$OUT/preview" "$WORK/preview/$name"
lower=/work/core
if [[ -n "${BUNDLES:-}" ]]; then "$ROOT/tools/bundles-layer.sh"; lower=/work/bundles/upper:/work/core; fi
trap 'chmod -R u+rwX "$WORK/preview/$name" 2>/dev/null; rm -rf "${WORK:?}/preview/${name:?}"' EXIT
SIZE="${SIZE:-1600x900}" "$ROOT/tools/ns.sh" bash -euc '
  name=$1 size=$2 script=$3 lower=$4; shift 4
  D=/work/preview/$name; R=$D/root; mkdir -p $D/{upper,work,root}
  mount -t overlay -o userxattr,lowerdir=$lower,upperdir=$D/upper,workdir=$D/work overlay $R
  mount -t proc proc $R/proc; mount --rbind /sys $R/sys; mount --rbind /dev $R/dev
  # Nothing in here may switch off the radios of this computer.
  [[ ! -e $R/dev/rfkill ]] || mount --bind /dev/null $R/dev/rfkill
  mount -t tmpfs tmpfs $R/run; mount -t tmpfs -o mode=1777 tmpfs $R/tmp
  mkdir -p $R/src; mount --rbind /src $R/src
  shopt -s nullglob
  for i in /src/packages/*/install.sh; do
    # Files of the version in the last image go first, like in an update.
    one=${i%/install.sh}; one=${one##*/}
    for list in $R/var/lib/pacman/local/$one-[0-9]*/files; do sed -n "1d; /^\$/q; /[^\/]\$/p" "$list" | (cd $R; xargs -d "\n" rm -f); done
    bash "$i" $R
  done
  [[ -z "${OWN_FACET:-}" ]] || cp -a /work/facet-root/usr/. $R/usr/
  bash /src/packages/saphirre-facet/helpers.sh $R
  chroot $R bash /src/tests/shell/session.sh "$size" "$script" "$@"
' preview "$name" "${SIZE:-1600x900}" "$script" "$lower" "$@"
