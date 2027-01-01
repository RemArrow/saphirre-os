#!/usr/bin/env bash
# One of KDE's background services next to ours: tests/services/compare.sh NAME [TEST]
# Both run inside the finished system, on private buses, with the same files, time zones and clock.
# QUICK=1 leaves out what makes the programs small and fast, and most of the time it takes to build them.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/../../tools/common.sh"
name="${1:?which service?}"; shift
one_at_a_time light
[[ -z "${QUICK:-}" ]] || export TARGET=target-quick
[[ $name != portal ]] || "$ROOT/tools/cargo.sh" build --release --offline --quiet -p saphirre-portal-window
[[ $name != polkit-agent ]] || "$ROOT/tools/cargo.sh" build --release --offline --quiet -p saphirre-polkit-window
[[ $name != lock-window ]] || "$ROOT/tools/cargo.sh" build --release --offline --quiet -p saphirre-lock-worker
[[ $name != kiod ]] || "$ROOT/tools/cargo.sh" build --release --offline --quiet -p saphirre-guests
[[ $name != modules ]] || "$ROOT/tools/cargo.sh" build --release --offline --quiet -p saphirre-menu-window -p saphirre-guests -p saphirre-program-cache -p saphirre-settings-update
[[ $name != notices ]] || "$ROOT/tools/cargo.sh" build --release --offline --quiet -p saphirre-panel-names
[[ $name != facet-w* && $name != kwindowprop ]] || "$ROOT/tests/services/kwin-helpers.sh"
# This builds the program, too.
"$ROOT/tools/cargo.sh" test --release --offline --quiet --no-run -p "saphirre-$name" --test compare --features saphirre-kde/testing
test="$(find "$WORK/${TARGET:-target}/release" -name 'compare-*' -path "*/saphirre-$name/*" -type f -perm -u+x -printf '%T@ %P\n' | sort -n | tail -1 | cut -d' ' -f2)"
exec "$ROOT/tests/services/inside.sh" "/work/target/release/$test" --ignored --nocapture "$@"
