# Shared settings for the build scripts. Sourced, not run.
[[ -n "${BASH_VERSION:-}" ]] || { echo "source this from bash" >&2; return 1; }
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="${SAPHIRRE_WORK:-$ROOT/.build}"
OUT="$ROOT/out"
# A second working copy (see tools/worktree.sh) borrows the big folders of the first one.
MAIN="$WORK"; [[ ! -f "$WORK/main" ]] || MAIN="$(<"$WORK/main")"
SNAPSHOT="$(tr -d '[:space:]' < "$ROOT/iso/snapshot")"
BUILDER="$MAIN/builder"
CACHE="$MAIN/cache"
mkdir -p "$WORK" "$OUT" "$CACHE/pkg"

msg() { printf '\e[1;34m==>\e[0m %s\n' "$*"; }
# one_at_a_time heavy|light: waits until no other working copy does the same, so that the computer keeps enough memory.
one_at_a_time() {
  [[ -z "${SAPHIRRE_LOCKED:-}" && "$ROOT" != /src ]] || return 0
  [[ -e "$MAIN/$1.lock" ]] || touch "$MAIN/$1.lock"
  exec 9< "$MAIN/$1.lock"; flock -n 9 || { msg "Waiting for another build or test"; flock 9; }
  export SAPHIRRE_LOCKED=1
}
# Two working copies compile at the same time at most. More need more memory than there is, and then all of them stand still.
a_place_to_compile() {
  [[ -z "${SAPHIRRE_LOCKED:-}" && "$ROOT" != /src ]] || return 0
  local n
  while :; do
    for n in 1 2; do
      [[ -e "$MAIN/compile$n.lock" ]] || touch "$MAIN/compile$n.lock"
      exec 9< "$MAIN/compile$n.lock"
      if flock -n 9; then export SAPHIRRE_LOCKED=1; return; fi
    done
    sleep 1
  done
}
# spare_the_rest "$0" "$@": all builds together may take half of the memory, and if there is none left, they are the first to
# go. Without this, the kernel ends programs of whoever works on this computer.
spare_the_rest() {
  echo 1000 > /proc/self/oom_score_adj || true
  grep -q saphirre.slice /proc/self/cgroup && return
  systemctl --user set-property --runtime saphirre.slice MemoryMax="${SAPHIRRE_MEMORY:-50%}" 2>/dev/null || return 0
  exec systemd-run --user --scope --quiet --collect --expand-environment=no --slice=saphirre.slice "$@"
}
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
    printf 'Server = https://archive.archlinux.org/repos/%s/$repo/os/$arch\n' "$SNAPSHOT"
  done
}
