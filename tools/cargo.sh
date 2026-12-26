#!/usr/bin/env bash
# cargo, inside the build environment, so binaries link against the pinned Arch libraries.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
a_place_to_compile
mkdir -p "$WORK/cargo-home" "$WORK/${TARGET:-target}"
quick=; [[ "${TARGET:-}" != target-quick ]] || quick="CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_OPT_LEVEL=1 CARGO_PROFILE_RELEASE_CODEGEN_UNITS=64 CARGO_PROFILE_RELEASE_INCREMENTAL=true"
exec "$ROOT/tools/ns.sh" bash -euc 'cd /src; export '"$quick"'; export CARGO_HOME=/work/cargo-home CARGO_TARGET_DIR=/work/'"${TARGET:-target}"' CARGO_TERM_COLOR=never; exec cargo "$@"' cargo "$@"
