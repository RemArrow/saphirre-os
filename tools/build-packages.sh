#!/usr/bin/env bash
# Build Saphirre's own packages into the local repo at .build/repo.
#   tools/build-packages.sh [NAME...]      default: every package
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
names=("$@"); [[ ${#names[@]} -gt 0 ]] || names=($(ls "$ROOT/packages"))
mkdir -p "$WORK/repo"
msg "Compiling Rust"
"$ROOT/tools/cargo.sh" build --release --workspace
for n in "${names[@]}"; do
  [[ -f "$ROOT/packages/$n/PKGBUILD" ]] || { msg "Skipping $n: no PKGBUILD yet"; continue; }
  msg "Packaging $n"
  "$ROOT/tools/ns.sh" bash -euc '
    b=/tmp/build; mkdir -p $b/out; chown -R builder $b
    cd /src/packages/'"$n"'
    runuser -u builder -- env BUILDDIR=$b PKGDEST=$b/out SRCDEST=$b SRCPKGDEST=$b LOGDEST=$b PKGEXT=.pkg.tar.zst \
      makepkg --nodeps --force --noconfirm 2>&1 | grep -E "ERROR|WARNING|Finished" || true
    ls $b/out/*.pkg.tar.zst >/dev/null
    rm -f /work/repo/'"$n"'-[0-9]*.pkg.tar.zst
    cp $b/out/*.pkg.tar.zst /work/repo/
  '
done
"$ROOT/tools/ns.sh" bash -euc 'cd /work/repo; rm -f saphirre.*; repo-add -q saphirre.db.tar.gz *.pkg.tar.zst'
msg "Repo ready: $(ls "$WORK/repo"/*.pkg.tar.zst | wc -l) packages"
