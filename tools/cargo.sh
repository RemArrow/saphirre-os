#!/usr/bin/env bash
# cargo, inside the build environment, so binaries link against the pinned Arch libraries.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
mkdir -p "$WORK/cargo-home" "$WORK/${TARGET:-target}"
exec "$ROOT/tools/ns.sh" bash -euc 'cd /src; export CARGO_HOME=/work/cargo-home CARGO_TARGET_DIR=/work/'"${TARGET:-target}"' CARGO_TERM_COLOR=never; exec cargo "$@"' cargo "$@"
