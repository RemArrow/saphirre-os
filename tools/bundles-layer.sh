#!/usr/bin/env bash
# Install every software set on top of the core system, as a layer for tools/preview.sh.
#   tools/bundles-layer.sh        then: BUNDLES=1 tools/preview.sh SCRIPT
# Does nothing if the layer already fits the core system and the sets. Needs about 6 GB.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
[[ -f "$WORK/core.key" ]] || die "build the ISO first"
sets=("$ROOT"/packages/saphirre-base/files/usr/share/saphirre/bundles/*.json)
key="$(cat "$WORK/core.key" "${sets[@]}" | sha256sum | cut -c1-20)"
[[ "$(cat "$WORK/bundles.key" 2>/dev/null)" != "$key" ]] || exit 0
rm -f "$WORK/bundles.key"
msg "Installing every software set (log: out/build-bundles.log)"
"$ROOT/tools/ns.sh" bash -euc '
  B=/work/bundles; R=$B/root; chmod -R u+rwX $B 2>/dev/null || true; rm -rf $B; mkdir -p $B/{upper,work,root}
  mount -t overlay -o userxattr,lowerdir=/work/core,upperdir=$B/upper,workdir=$B/work overlay $R
  mount -t proc proc $R/proc; mount --rbind /sys $R/sys; mount --rbind /dev $R/dev
  mount -t tmpfs tmpfs $R/run; mount -t tmpfs -o mode=1777 tmpfs $R/tmp
  # Ours come from the local package folder, the rest from Arch.
  names=$(python3 -c "
import json,sys
print(*dict.fromkeys(p for f in sys.argv[1:] for p in json.load(open(f))[\"packages\"]), sep=\"\n\")" /src/packages/saphirre-base/files/usr/share/saphirre/bundles/*.json)
  mapfile -t names <<< "$names"
  # Signed with our key, which the build environment does not know.
  rm -f $R/var/lib/pacman/sync/saphirre.*
  pacman -r $R --config /work/pacman-iso.conf --cachedir /var/cache/pacman/pkg --gpgdir /etc/pacman.d/gnupg -Sy --noconfirm --needed "${names[@]}"
' > "$OUT/build-bundles.log" 2>&1 || { tail -20 "$OUT/build-bundles.log"; die "the software sets did not install"; }
echo "$key" > "$WORK/bundles.key"
