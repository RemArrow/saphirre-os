#!/usr/bin/env bash
# Would every bundle and graphics driver install on top of the core system, on the pinned date?
# Asks pacman against a copy of the core's package database. Downloads only package lists.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
[[ -d "$WORK/core/var/lib/pacman/local" ]] || die "build the ISO first"
"$ROOT/tools/ns.sh" bash -euc '
  d=$(mktemp -d); trap "rm -rf $d" EXIT
  mkdir -p $d/var/lib/pacman; cp -r /work/core/var/lib/pacman/local $d/var/lib/pacman/
  p="pacman -r $d --config /work/pacman-iso.conf --gpgdir /etc/pacman.d/gnupg"
  $p -Sy >/dev/null
  bad=0
  try() { # NAME PACKAGE...
    local n=$1; shift
    if out=$($p -S --print --print-format %n --noconfirm --needed "$@" 2>&1); then echo "ok    $n: $(wc -l <<<"$out") packages"; else echo "FAIL  $n"; echo "$out" | tail -12; bad=1; fi
  }
  all=()
  for f in /src/packages/saphirre-base/files/usr/share/saphirre/bundles/*.json; do
    mapfile -t l < <(python3 -c "import json,sys; print(*json.load(open(sys.argv[1]))[\"packages\"], sep=\"\n\")" $f)
    all+=("${l[@]}"); try "$(basename $f .json)" "${l[@]}"
  done
  # The same list as driver_packages() in crates/system/src/bundle.rs.
  mapfile -t l < <(grep -o "vec!\[\"nvidia[^]]*" /src/crates/system/src/bundle.rs | grep -o "\"[^\"]*\"" | tr -d "\"")
  [[ ${#l[@]} -gt 3 ]] || { echo "FAIL  no NVIDIA list found"; bad=1; }
  all+=("${l[@]}"); try "nvidia driver" "${l[@]}"
  try "everything together" "${all[@]}"
  exit $bad'
