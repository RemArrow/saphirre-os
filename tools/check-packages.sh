#!/usr/bin/env bash
# Would every bundle and graphics driver install on top of the core system, on the pinned date?
# Asks pacman against a copy of the core's package database. Downloads only package lists.
# And does everything of ours find the libraries it was built with in the core system? Is the login still what we know?
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
[[ -d "$MAIN/core/var/lib/pacman/local" ]] || die "build the ISO first"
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
  # The same lists as in driver_packages() in crates/system/src/bundle.rs. The first is for older cards.
  mapfile -t lists < <(grep -o "vec!\[\"nvidia[^]]*" /src/crates/system/src/bundle.rs)
  [[ ${#lists[@]} == 2 ]] || { echo "FAIL  not two NVIDIA lists"; bad=1; }
  for list in "${lists[@]}"; do mapfile -t l < <(grep -o "\"[^\"]*\"" <<<"$list" | tr -d "\""); try "$l" "${l[@]}"; done
  all+=("${l[@]}")
  try "everything together" "${all[@]}"

  ours=$(pacman -r /work/core -Qq | grep ^saphirre-)
  programs=$(pacman -r /work/core -Qlq $ours | grep -v "/$" | while read -r f; do [[ -L $f || "$(head -c4 "$f" 2>/dev/null | tr -d "\0")" != $'"'\\x7fELF'"' ]] || echo "${f#/work/core}"; done)
  missing=$(for f in $programs; do chroot /work/core ldd -r "$f" 2>&1 | grep -E "not found|undefined symbol" | sed "s|^\s*|$f: |"; done | sort -u)
  if [[ -n $programs && -z $missing ]]; then echo "ok    libraries: $(wc -l <<<"$programs") programs"; else echo "FAIL  libraries"; (grep "not found" <<<"$missing" || cat <<<"$missing") | head -20; bad=1; fi
  for f in plasmalogin plasmalogin-autologin; do
    if diff <(sed "s| kwalletd=/usr/lib/saphirre/wallet||" /work/core/etc/pam.d/$f) /work/core/usr/lib/pam.d/$f; then echo "ok    $f"; else echo "FAIL  KDE has changed $f, so ours in packages/saphirre-services/pam is old"; bad=1; fi
  done
  exit $bad'
