# Shared settings for the build scripts. Sourced, not run.
[[ -n "${BASH_VERSION:-}" ]] || { echo "source this from bash" >&2; return 1; }
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="${SAPHIRRE_WORK:-$ROOT/.build}"
OUT="$ROOT/out"
SNAPSHOT="$(tr -d '[:space:]' < "$ROOT/iso/snapshot")"
BUILDER="$WORK/builder"
CACHE="$WORK/cache"
mkdir -p "$WORK" "$OUT" "$CACHE/pkg"

msg() { printf '\e[1;34m==>\e[0m %s\n' "$*"; }
die() { printf '\e[1;31merror:\e[0m %s\n' "$*" >&2; exit 1; }

# pacman_conf [EXTRA] > file
# Package lists come only from the dated archive, so versions stay pinned.
# CacheServer is used for package files only: normal mirrors first, to keep load
# off Arch's archive.
pacman_conf() {
  local repo
  cat <<C
[options]
Architecture = x86_64
ParallelDownloads = 8
SigLevel = Required DatabaseOptional
LocalFileSigLevel = Optional
DisableDownloadTimeout
C
  [[ -n "${1:-}" ]] && printf '%s\n' "$1"
  for repo in core extra multilib; do
    printf '\n[%s]\n' "$repo"
    printf 'CacheServer = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n'
    printf 'CacheServer = https://fastly.mirror.pkgbuild.com/$repo/os/$arch\n'
    printf 'Server = https://archive.archlinux.org/repos/%s/$repo/os/$arch\n' "$SNAPSHOT"
  done
}
