#!/usr/bin/env bash
# Create the rootless Arch build environment in .build/builder.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
TAR=archlinux-bootstrap-2026.12.01-x86_64.tar.zst
SUM=9aae9261f3cbbbec396f73ca0173834f0f451e33679ad753f1a80a0dec7eeb0c
mkdir -p "$WORK/dl"
[[ -f "$WORK/dl/$TAR" ]] || curl -fL -o "$WORK/dl/$TAR" "https://geo.mirror.pkgbuild.com/iso/2026.12.01/$TAR"
echo "$SUM  $WORK/dl/$TAR" | sha256sum -c --quiet || die "checksum mismatch on $TAR"
if [[ ! -x "$BUILDER/usr/bin/pacman" ]]; then
  msg "Unpacking Arch"
  mkdir -p "$BUILDER"
  unshare --map-auto --map-root-user tar -C "$BUILDER" --strip-components=1 --numeric-owner -xf "$WORK/dl/$TAR"
fi
pacman_conf > "$WORK/pacman.conf"
msg "Updating to snapshot $SNAPSHOT"
"$ROOT/tools/ns.sh" bash -euc '
  [[ -d /etc/pacman.d/gnupg/private-keys-v1.d ]] || pacman-key --init
  pacman-key --populate archlinux >/dev/null 2>&1
  pacman --config /work/pacman.conf -Syy --noconfirm
  pacman --config /work/pacman.conf -Suu --noconfirm --needed '"$(grep -vE '^\s*(#|$)' "$ROOT/iso/packages.builder" | tr '\n' ' ')"'
  id builder >/dev/null 2>&1 || useradd -m builder
'
msg "Build environment ready"
