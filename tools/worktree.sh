#!/usr/bin/env bash
# A second working copy that shares the build environment and the compiler's cache with this one.
#   tools/worktree.sh NAME       makes .build/trees/NAME on the branch work/NAME
#   tools/worktree.sh -d NAME    removes it again; the branch stays
# Everything in it works as usual: tools/cargo.sh, tools/facet.sh, tests/facet/compare.sh.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
[[ "$MAIN" == "$WORK" ]] || die "run this in the first working copy"
if [[ "${1:-}" == -d ]]; then
  tree="$WORK/trees/${2:?which one?}"
  [[ -z "$(git -C "$tree" status --porcelain)" ]] || die "$2 has changes that are not committed"
  "$ROOT/tools/ns.sh" rm -rf "/work/trees/$2/.build" "/work/trees/$2/out"
  exec git -C "$ROOT" worktree remove "$tree"
fi
tree="$WORK/trees/${1:?a name is needed}"
git -C "$ROOT" worktree add -q -b "work/$1" "$tree"
mkdir -p "$tree/.build" "$tree/out"
echo "$WORK" > "$tree/.build/main"
# Start from what is already compiled. The files keep their dates, so that only changes are compiled again.
for d in facet crates; do rm -rf "${tree:?}/$d"; cp -a --reflink=auto "$ROOT/$d" "$tree/$d"; done
for d in facet facet-root target-facet target-facet-lint target target-lint; do [[ ! -d "$WORK/$d" ]] || cp -a --reflink=auto "$WORK/$d" "$tree/.build/$d"; done
git -C "$tree" checkout -q -- facet crates; git -C "$tree" clean -fdq facet crates; git -C "$tree" status --short
echo "$tree"
