#!/usr/bin/env bash
# Every check that needs no virtual machine, side by side.
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
cd "$ROOT"
logs="$(mktemp -d)"; trap 'rm -rf "$logs"' EXIT
declare -A pids
start() { local n=$1; shift; "$@" > "$logs/$n" 2>&1 & pids[$n]=$!; }
scripts() {
  local f bad=0
  while read -r f; do bash -n "$f" || bad=1; done < <(git ls-files '*.sh' 'packages/*/PKGBUILD'; ls packages/*/files/usr/lib/initcpio/install/*)
  for f in packages/*/files/usr/lib/initcpio/hooks/*; do sh -n "$f" || bad=1; done
  while read -r f; do python3 -m json.tool "$f" >/dev/null || bad=1; done < <(git ls-files '*.json')
  return $bad
}
rust() { "$ROOT/tools/cargo.sh" test --workspace && "$ROOT/tools/cargo.sh" clippy --workspace --all-targets -- -D warnings; }
start rust rust
rices() { # Every rice we ship is valid and readable, and can be turned into themes.
  local r rice="$WORK/target/release/saphirre-rice" bad=0
  "$ROOT/tools/cargo.sh" build --release -p saphirre-rice || return 1
  for r in rices/*/; do "$rice" check "$r" || bad=1; done
  "$rice" build rices "$logs/rices" || bad=1
  return $bad
}
start rices rices
start scripts scripts
start installer-screens "$ROOT/tests/installer-ui/run.sh"
start design python3 design/tests/check_assets.py
failed=0
for n in "${!pids[@]}"; do
  if wait "${pids[$n]}"; then echo "ok    $n"; else echo "FAIL  $n"; tail -25 "$logs/$n"; failed=1; fi
done
exit $failed
