#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
id=org.saphirre.pip
dest="${1:?usage: install.sh DEST}/usr/share/plasma/plasmoids/$id"
cd "$here/$id"
for file in metadata.json contents/config/* contents/ui/*; do
  install -Dm644 "$file" "$dest/$file"
done
