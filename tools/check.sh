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
  while read -r f; do bash -n "$f" || bad=1; done < <(git ls-files '*.sh' 'packages/*/PKGBUILD' ':!facet'; ls packages/*/files/usr/lib/initcpio/install/*)
  for f in packages/*/files/usr/lib/initcpio/hooks/*; do sh -n "$f" || bad=1; done
  while read -r f; do python3 -m json.tool "$f" >/dev/null || bad=1; done < <(git ls-files '*.json' ':!facet')
  return $bad
}
# Half the processors each, and their own folders, so that they don't wait for each other.
half=$(( ($(nproc) + 1) / 2 ))
start tests "$ROOT/tools/cargo.sh" test --workspace -j $half
TARGET=target-lint start clippy "$ROOT/tools/cargo.sh" clippy --workspace --all-targets -j $half -- -D warnings
# KWin's own tests take longer, see tools/facet.sh.
TARGET=target-facet start facet-tests "$ROOT/tools/cargo.sh" test --manifest-path facet/rust/Cargo.toml -j $half
TARGET=target-facet-lint start facet-clippy "$ROOT/tools/cargo.sh" clippy --manifest-path facet/rust/Cargo.toml --all-targets -j $half -- -D warnings
rices() { # Every rice we ship is valid and readable, and can be turned into themes.
  local r rice="$WORK/target/release/saphirre-rice" bad=0
  "$ROOT/tools/cargo.sh" build --release -p saphirre-rice || return 1
  for r in rices/*/; do "$rice" check "$r" || bad=1; done
  "$rice" build rices "$logs/built-rices" || bad=1
  return $bad
}
start rices rices
start scripts scripts
start installer-screens "$ROOT/tests/installer-ui/run.sh"
start repo "$ROOT/tests/repo.sh"
start docs python3 tests/docs.py
start texts python3 tests/texts.py
start advance python3 -B tests/advance.py
start design python3 design/tests/check_assets.py
failed=0
for n in "${!pids[@]}"; do
  if wait "${pids[$n]}"; then echo "ok    $n"; else echo "FAIL  $n"; tail -25 "$logs/$n"; failed=1; fi
done
exit $failed
