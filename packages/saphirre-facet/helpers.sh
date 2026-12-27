#!/usr/bin/env bash
# Put the programs that help the compositor into DEST, with the names that KWin's have. Used by the package and by
# tools/preview.sh. Another name than install.sh, because the preview takes out all files of a package that has one, and the
# compositor would be gone.
#   helpers.sh DEST [FOLDER WITH THE PROGRAMS]
set -euo pipefail
dest="$1"; programs="${2:-/work/target/release}"
# Starts the compositor, and starts it again after a crash.
install -Dm755 "$programs/saphirre-facet-wrapper" "$dest/usr/bin/kwin_wayland_wrapper"
# The windows that the compositor opens. It's one program, and does what its name says.
install -Dm755 "$programs/saphirre-facet-windows" "$dest/usr/lib/kwin_killer_helper"
ln -sf kwin_killer_helper "$dest/usr/lib/kwin_dialog_helper"
install -Dm755 "$programs/saphirre-kwindowprop" "$dest/usr/bin/kwindowprop"
