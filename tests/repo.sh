#!/usr/bin/env bash
# The repository for our own packages from end to end, with a key and packages that only live for this test. No network.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
main="$PWD/.build"; [[ ! -f .build/main ]] || main="$(<.build/main)"
box="$PWD/.build/test-repo"; rm -rf "$PWD/.build/test-repo"; mkdir -p "$box"/{work/repo,keyring,releases,bin}
echo "$main" > "$box/work/main"
export SAPHIRRE_WORK="$box/work" SAPHIRRE_KEYS="$box/keys" SAPHIRRE_KEYRING="$box/keyring" SAPHIRRE_RELEASES="$box/releases"
# Uploads end here.
printf '#!/bin/sh\necho "$@" >> "%s"\n' "$box/uploads" > "$box/bin/gh"; chmod +x "$box/bin/gh"; export PATH="$box/bin:$PATH"
trap 'gpgconf --homedir "$SAPHIRRE_KEYS" --kill gpg-agent 2>/dev/null || true' EXIT
failed=0
ok() { echo "ok: $1"; }
bad() { echo "FAILED: $1"; failed=1; }
works() { local what="$1"; shift; "$@" > "$box/log" 2>&1 && ok "$what" || { bad "$what"; tail -15 "$box/log"; }; }
refused() { local what="$1"; shift; "$@" > "$box/log" 2>&1 && bad "$what" || ok "$what"; }
package() { # NAME VERSION CONTENTS
  local d="$box/make"; rm -rf "$box/make"; mkdir -p "$d/usr/share/$1"; echo "$3" > "$d/usr/share/$1/file"
  printf '%s\n' "pkgname = $1" "pkgbase = $1" "pkgver = $2" "pkgdesc = test" "builddate = $RANDOM" "size = 10" "arch = any" > "$d/.PKGINFO"
  rm -f "$box/work/repo/$1"-*; tar --zstd -C "$d" --owner=0 --group=0 --mtime=@0 -cf "$box/work/repo/$1-$2-any.pkg.tar.zst" .PKGINFO usr
}
copy() { rm -rf "$box/copy"; cp -r "$box/releases/packages-2026.12.16" "$box/copy"; }

works "make a key" tools/repo.sh key
[[ -s "$box/keyring/saphirre.gpg" && -s "$box/keyring/saphirre-trusted" && -n "$(ls "$box/keys/openpgp-revocs.d")" ]] && ok "public half and the certificate to call it back" || bad "public half and the certificate to call it back"
refused "never write over a key" tools/repo.sh key
package saphirre-one 1-5 a; package saphirre-two 1-5 b; package saphirre-live 1-5 c
works "build a release" tools/repo.sh build 2026/12/16
first="$box/releases/packages-2026.12.16"
[[ ! -e "$first/saphirre-live-1-5-any.pkg.tar.zst" ]] && ok "leave out what only the image needs" || bad "leave out what only the image needs"
works "pacman takes it" tools/repo.sh check "$first"
works "build it again before it is published" tools/repo.sh build 2026/12/16

copy; echo x >> "$box/copy/saphirre-one-1-5-any.pkg.tar.zst"; refused "refuse a changed package" tools/repo.sh check "$box/copy"
copy; rm "$box/copy/saphirre.db.sig"; refused "refuse a list without a signature" tools/repo.sh check "$box/copy"
copy; echo x >> "$box/copy/saphirre.db"; refused "refuse a changed list" tools/repo.sh check "$box/copy"
SAPHIRRE_KEYS="$box/keys2" SAPHIRRE_KEYRING="$box" tools/repo.sh key > /dev/null 2>&1
copy; rm "$box/copy/saphirre.db.sig"; gpg --homedir "$box/keys2" --batch --quiet --detach-sign --no-armor "$box/copy/saphirre.db"
refused "refuse somebody else's signature" tools/repo.sh check "$box/copy"
gpgconf --homedir "$box/keys2" --kill gpg-agent

package saphirre-one 1-6 a; package saphirre-two 1-6 changed
works "build the next release" tools/repo.sh build 2026/12/23
ls "$box/releases/packages-2026.12.23" | grep -c '^saphirre-one-1-5.*\|^saphirre-two-1-6' | grep -qx 4 && ok "keep what did not change, take what did" || bad "keep what did not change, take what did"
works "pacman takes that, too" tools/repo.sh check "$box/releases/packages-2026.12.23"
works "a folder with everything is current, also with an older version of what did not change" tools/repo.sh current "$box/releases/packages-2026.12.23"
package saphirre-two 1-6 "changed again"
refused "notice a folder that is older than the packages" tools/repo.sh current "$box/releases/packages-2026.12.23"
refused "a change needs a new version" tools/repo.sh build 2026/12/30

works "show what would be uploaded" tools/repo.sh publish "$first"
[[ ! -e "$box/uploads" ]] && ok "upload nothing without --yes" || bad "upload nothing without --yes"
works "upload" tools/repo.sh publish "$first" --yes
grep -q "^release create packages-2026.12.16 .*saphirre.db.sig" "$box/uploads" && ok "all files go up" || bad "all files go up"
refused "never change what is published" tools/repo.sh build 2026/12/16
exit $failed
