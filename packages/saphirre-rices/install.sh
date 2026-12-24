#!/usr/bin/env bash
# Put the rices window into DEST. Used by the package and by tools/preview.sh.
#   install.sh DEST [SAPHIRRE-RICES]
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
dest="$1"; program="${2:-$here/../../.build/target/release/saphirre-rices}"
install -Dm755 "$program" "$dest/usr/bin/saphirre-rices"
for d in applications kglobalaccel; do install -Dm644 "$here/org.saphirre.rices.desktop" "$dest/usr/share/$d/org.saphirre.rices.desktop"; done
