#!/usr/bin/env bash
# Build Saphirre's own packages into the local repo at .build/repo.
#   tools/build-packages.sh [NAME...]      default: every package
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
names=("$@"); [[ ${#names[@]} -gt 0 ]] || names=($(ls "$ROOT/packages"))
# Downloads stay, because a new Arch date builds everything again.
mkdir -p "$WORK/repo" "$WORK/sources"; chmod 1777 "$WORK/sources"
# Every commit makes the version go up. Software by others only changes with its own version and with the Arch it is built on.
DATE="${SNAPSHOT//\//}"
ours="$(git -C "$ROOT" rev-list --count HEAD).$DATE" theirs="1.$DATE"
msg "Compiling Rust"
"$ROOT/tools/cargo.sh" build --release --workspace
if [[ " ${names[*]} " == *" saphirre-facet "* ]]; then
  msg "Compiling Facet (the first time takes about an hour)"
  "$ROOT/tools/facet.sh" build > "$OUT/build-facet.log" 2>&1 || { grep -E "error|FAILED" "$OUT/build-facet.log" | head -20; die "Facet failed; full log in out/build-facet.log"; }
  "$ROOT/tools/facet.sh" stage
fi
for n in "${names[@]}"; do
  [[ -f "$ROOT/packages/$n/PKGBUILD" ]] || { msg "Skipping $n: no PKGBUILD yet"; continue; }
  v="$(SAPHIRRE_PKGREL="$theirs" bash -c '. "$1"; [[ ${#source[@]} -eq 0 ]] || echo "$pkgver-$pkgrel"' _ "$ROOT/packages/$n/PKGBUILD")"
  # A recipe can make more than one package.
  parts="$(bash -c '. "$1"; echo "${pkgname[@]}"' _ "$ROOT/packages/$n/PKGBUILD")"
  release="$ours"; [[ -z "$v" ]] || release="$theirs"
  if [[ -n "$v" ]] && compgen -G "$WORK/repo/${parts%% *}-$v-*.pkg.tar.zst" >/dev/null; then msg "Already have $n $v"; continue; fi
  msg "Packaging $n"
  "$ROOT/tools/ns.sh" bash -euc '
    b=/tmp/build; mkdir -p $b/out; chown -R builder $b
    cd /src/packages/'"$n"'
    runuser -u builder -- env SAPHIRRE_PKGREL='"$release"' HOME=$b CARGO_HOME=$b/cargo BUILDDIR=$b PKGDEST=$b/out SRCDEST=/work/sources SRCPKGDEST=$b LOGDEST=$b PKGEXT=.pkg.tar.zst \
      makepkg --nodeps --force --noconfirm 2>&1 | grep -E "ERROR|WARNING|Finished" || true
    ls $b/out/*.pkg.tar.zst >/dev/null
    for p in '"$parts"'; do rm -f /work/repo/$p-[0-9]*.pkg.tar.zst; done
    cp $b/out/*.pkg.tar.zst /work/repo/
  '
done
"$ROOT/tools/ns.sh" bash -euc 'cd /work/repo; rm -f saphirre.*; repo-add -q saphirre.db.tar.gz *.pkg.tar.zst'
msg "Repo ready: $(ls "$WORK/repo"/*.pkg.tar.zst | wc -l) packages"
