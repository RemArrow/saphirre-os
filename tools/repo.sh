#!/usr/bin/env bash
# The signed repository that installed systems get Saphirre's own packages from. One release per tested date, and
# published ones never change.
#   tools/repo.sh key               once: make the key that signs everything
#   tools/repo.sh build [STAMP]     sign the packages in .build/repo and put them into out/packages-STAMP. Default: the
#                                   date in iso/snapshot. Do this before tools/build-iso.sh: the image carries the list
#   tools/repo.sh current FOLDER    does a finished folder hold what is in .build/repo now? Names what it doesn't
#   tools/repo.sh check FOLDER      look at a finished folder the way pacman on someone's computer does
#   tools/repo.sh publish FOLDER [--yes]   show what would be uploaded to GitHub, and with --yes do it
# The private key stays in SAPHIRRE_KEYS, by default ~/.local/share/saphirre-keys. Whoever has it can put software on
# every computer that runs Saphirre. Without it, nobody gets updates any more: keep a copy somewhere else.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
KEYS="${SAPHIRRE_KEYS:-$HOME/.local/share/saphirre-keys}"
KEYRING="${SAPHIRRE_KEYRING:-$ROOT/packages/saphirre-keyring}"
RELEASES="${SAPHIRRE_RELEASES:-$OUT}" # tests use other folders for these three
# These are only for the image, not for installed systems.
only_image='^(saphirre-(live|installer)|.*-debug)$'
gpg() { command gpg --homedir "$KEYS" --batch --quiet "$@"; }
name_of() { sed -E 's/-[^-]+-[^-]+-[^-]+\.pkg\.tar\.zst$//' <<<"${1##*/}"; }
# What is inside, without the version and the time it was packed.
contents() {
  tar --zstd -xOf "$1" .PKGINFO | grep -vE '^(#|builddate|pkgver|size)'
  tar --zstd -tvf "$1" | awk '{print $1, $2, $6, $7, $8}' | grep -vE ' \.(PKGINFO|BUILDINFO|MTREE)'
  tar --zstd -xf "$1" --exclude='.PKGINFO' --exclude='.BUILDINFO' --exclude='.MTREE' --to-command='sha256sum'
}

what="${1:-}"; shift || true
case $what in
  key)
    [[ ! -e "$KEYS" ]] || die "$KEYS already exists"
    mkdir -p -m700 "$KEYS"
    gpg --pinentry-mode loopback --passphrase '' --quick-generate-key 'Saphirre OS packages' ed25519 sign never
    id=$(gpg --list-keys --with-colons | awk -F: '$1 == "fpr" { print $10; exit }')
    gpg --export "$id" > "$KEYRING/saphirre.gpg"
    echo "$id:4:" > "$KEYRING/saphirre-trusted"
    : > "$KEYRING/saphirre-revoked"
    msg "Key $id is in $KEYS"
    msg "Copy that folder to a safe place now. openpgp-revocs.d in it holds the certificate that calls the key back; keep one copy of it apart from the key." ;;
  build)
    stamp="${1:-$SNAPSHOT}"; [[ $stamp =~ ^[0-9]{4}/[0-9]{2}/[0-9]{2}(-[0-9]+)?$ ]] || die "not a date: $stamp"
    [[ -d "$KEYS" ]] || die "no key; run tools/repo.sh key"
    folder="$RELEASES/packages-${stamp//\//.}"
    [[ ! -e "$folder/.published" ]] || die "$folder is published and must not change; use a stamp like $SNAPSHOT-2"
    rm -rf "$folder"
    # The release before this one, to leave alone what did not change: nobody has to download that again.
    before="$(ls -d "$RELEASES"/packages-* 2>/dev/null | sort -V | tail -1 || true)"
    unfinished="$folder.new"; rm -rf "$unfinished"; mkdir -p "$unfinished"
    for file in "$WORK"/repo/*.pkg.tar.zst; do
      name=$(name_of "$file")
      [[ ! $name =~ $only_image ]] || continue
      old=$(ls "$before/$name"-[0-9]*.pkg.tar.zst 2>/dev/null | head -1 || true)
      if [[ -n $old && "$(contents "$old")" == "$(contents "$file")" ]]; then
        cp "$old" "$old.sig" "$unfinished"
        continue
      fi
      if [[ -n $old && "$("$ROOT/tools/ns.sh" vercmp "$(basename "${file%-*}")" "$(basename "${old%-*}")")" -le 0 ]]; then
        die "$name changed, but its version did not go up. Commit first, then run tools/build-packages.sh $name"
      fi
      cp "$file" "$unfinished"
      gpg --detach-sign --no-armor "$unfinished/${file##*/}"
      msg "New: ${file##*/}"
    done
    "$ROOT/tools/ns.sh" bash -euc 'cd "/src/$1"; repo-add -q --include-sigs saphirre.db.tar.gz ./*.pkg.tar.zst
      # GitHub has no links.
      for list in db files; do rm saphirre.$list; mv saphirre.$list.tar.gz saphirre.$list; done' _ "$(realpath --relative-to="$ROOT" "$unfinished")"
    for list in db files; do gpg --detach-sign --no-armor "$unfinished/saphirre.$list"; done
    mv "$unfinished" "$folder"
    msg "$(ls "$folder"/*.zst | wc -l) packages, $(du -sh "$folder" | cut -f1): $folder" ;;
  current)
    folder="$(realpath "${1:?which folder?}")"; missing=()
    for file in "$WORK"/repo/*.pkg.tar.zst; do
      name=$(name_of "$file")
      [[ ! $name =~ $only_image ]] || continue
      # An older version is fine if nothing in it changed, see build.
      old=$(ls "$folder/$name"-[0-9]*.pkg.tar.zst 2>/dev/null | head -1 || true)
      [[ -n $old ]] && { cmp -s "$old" "$file" || [[ "$(contents "$old")" == "$(contents "$file")" ]]; } || missing+=("$name")
    done
    [[ ${#missing[@]} -eq 0 ]] || die "$(basename "$folder") is older than the packages in .build/repo: ${missing[*]}" ;;
  check)
    folder="$(realpath "${1:?which folder?}")"
    rm -rf "$WORK/check-keyring"; mkdir -p "$WORK/check-keyring"; cp "$KEYRING"/saphirre{.gpg,-trusted,-revoked} "$WORK/check-keyring"
    "$ROOT/tools/ns.sh" bash -euc '
      mkdir -p /tmp/{served,ring,root/var/lib/pacman,cache}; mount --bind "/src/$1" /tmp/served
      # A new list of trusted keys, as on a new computer.
      pacman-key --gpgdir /tmp/ring --init > /dev/null 2>&1
      pacman-key --gpgdir /tmp/ring --populate-from /work/check-keyring --populate saphirre > /dev/null 2>&1
      printf "%s\n" "[options]" "Architecture = x86_64" "SigLevel = Required DatabaseOptional" "GPGDir = /tmp/ring" "DownloadUser = root" \
        "[saphirre]" "SigLevel = Required TrustedOnly" "Server = file:///tmp/served" > /tmp/pacman.conf
      cd /tmp/served
      for file in *.pkg.tar.zst; do echo "${file%-*}"; done | sort > /tmp/want
      ours="pacman --config /tmp/pacman.conf --root /tmp/root --cachedir /tmp/cache --disable-sandbox --noconfirm"
      $ours -Sy
      $ours -Sl saphirre | awk "{print \$2 \"-\" \$3}" | sort | diff /tmp/want -
      # Everything gets downloaded and its signature looked at; nothing gets installed.
      $ours -Swdd $(ls *.pkg.tar.zst | sed -E "s/-[^-]+-[^-]+-[^-]+$//")
    ' _ "$(realpath --relative-to="$ROOT" "$folder")" || die "pacman would refuse this folder"
    msg "pacman takes all of $(basename "$folder")" ;;
  publish)
    folder="$(realpath "${1:?which folder?}")"; tag="$(basename "$folder")"
    [[ $tag =~ ^packages-[0-9]{4}\.[0-9]{2}\.[0-9]{2}(-[0-9]+)?$ ]] || die "not a finished folder: $folder"
    "$0" check "$folder"
    msg "Release $tag, $(ls "$folder" | wc -l) files, $(du -sh "$folder" | cut -f1):"; ls "$folder"
    [[ "${2:-}" == --yes ]] || { msg "Nothing was uploaded. Add --yes to do it"; exit 0; }
    touch "$folder/.published" # before, because a part of it may get there even if this fails
    gh release create "$tag" "$folder"/* --title "Packages for ${tag#packages-}" --latest=false --target "$(git -C "$ROOT" rev-parse HEAD)" \
      --notes "Saphirre's own packages, built and tested with Arch Linux of ${tag#packages-}. Installed systems fetch them with saphirre-update." ;;
  *) sed -n '2,/^set/{/^set/!s/^# \{0,1\}//p}' "$0"; exit 1 ;;
esac
