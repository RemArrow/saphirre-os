#!/usr/bin/env bash
# Run the real compositor and desktop without a screen or a VM, and take pictures.
#   tools/preview.sh SCRIPT [ARGS...]     SCRIPT runs inside the session (see tests/shell/)
# Uses the core system from the last image build with the current shell files on top.
# Pictures and logs go to out/preview. Nothing outside .build and out is touched.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
[[ -x "$WORK/core/usr/bin/kwin_wayland" ]] || die "build the ISO first"
# Old programs with new files around them give puzzling results.
bin="$WORK/target/release"; oldest="$(ls -t "$bin"/saphirre-{rice,rices} 2>/dev/null | tail -1)"
if [[ ! -x "$bin/saphirre-rice" || ! -x "$bin/saphirre-rices" || -n "$(find "$ROOT/crates/rice" "$ROOT/crates/rices-ui" "$ROOT/qml" -type f -newer "$oldest" -print -quit)" ]]; then
  "$ROOT/tools/cargo.sh" build --release -p saphirre-rice -p saphirre-rices
  touch "$bin"/saphirre-{rice,rices}
fi
script="$(realpath --relative-to="$ROOT" "${1:?which script?}")"; shift
name="$(basename "$script")-$$"
mkdir -p "$OUT/preview" "$WORK/preview/$name"
trap 'chmod -R u+rwX "$WORK/preview/$name" 2>/dev/null; rm -rf "${WORK:?}/preview/${name:?}"' EXIT
SIZE="${SIZE:-1600x900}" "$ROOT/tools/ns.sh" bash -euc '
  name=$1 size=$2 script=$3; shift 3
  D=/work/preview/$name; R=$D/root; mkdir -p $D/{upper,work,root}
  mount -t overlay -o userxattr,lowerdir=/work/core,upperdir=$D/upper,workdir=$D/work overlay $R
  mount -t proc proc $R/proc; mount --rbind /sys $R/sys; mount --rbind /dev $R/dev
  mount -t tmpfs tmpfs $R/run; mount -t tmpfs -o mode=1777 tmpfs $R/tmp
  mkdir -p $R/src; mount --rbind /src $R/src
  shopt -s nullglob; for i in /src/packages/*/install.sh; do bash "$i" $R; done
  chroot $R bash /src/tests/shell/session.sh "$size" "$script" "$@"
' preview "$name" "${SIZE:-1600x900}" "$script" "$@"
