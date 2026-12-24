#!/usr/bin/env bash
# Does NVIDIA's driver compile for every kernel we ship, on the pinned date? Takes a few minutes.
# Works on a throwaway copy of the core system. Run it whenever iso/snapshot changes.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
[[ -d "$WORK/core/usr/lib/modules" ]] || die "build the ISO first"
log="$OUT/check-nvidia.log"
"$ROOT/tools/ns.sh" bash -euc '
  D=/work/nvidia-check; R=$D/root
  mkdir -p $D/{upper,work,root}
  mount -t overlay -o userxattr,lowerdir=/work/core,upperdir=$D/upper,workdir=$D/work overlay $R
  mount -t proc proc $R/proc; mount --rbind /sys $R/sys; mount --rbind /dev $R/dev
  mount -t tmpfs tmpfs $R/run; mount -t tmpfs -o mode=1777 tmpfs $R/tmp
  # The same list as driver_packages() in crates/system/src/bundle.rs.
  mapfile -t l < <(grep -o "vec!\[\"nvidia[^]]*" /src/crates/system/src/bundle.rs | grep -o "\"[^\"]*\"" | tr -d "\"")
  # Signed with our key, which the build environment does not know.
  rm -f $R/var/lib/pacman/sync/saphirre.*
  pacman -r $R --config /work/pacman-iso.conf --cachedir /var/cache/pacman/pkg --gpgdir /etc/pacman.d/gnupg -Sy --noconfirm --needed "${l[@]}"
  bad=0
  for k in $R/usr/lib/modules/*/pkgbase; do
    v=${k%/pkgbase}; v=${v##*/}
    n=$(ls $R/usr/lib/modules/$v/updates/dkms/nvidia*.ko* 2>/dev/null | wc -l)
    [[ $n -ge 4 ]] && echo "ok    $(<$k) $v: $n modules" || { echo "FAIL  $(<$k) $v: $n modules"; tail -30 $R/var/lib/dkms/nvidia/*/build/make.log 2>/dev/null; bad=1; }
  done
  exit $bad' > "$log" 2>&1 && r=0 || r=1
# From outside, where nothing is mounted in it any more.
"$ROOT/tools/ns.sh" rm -rf /work/nvidia-check
grep -E '^(ok|FAIL) ' "$log" || tail -20 "$log"
exit $r
