#!/usr/bin/env bash
# Start the real installer program without a screen. It passes if the window
# opens, loads the stand-in's data and is still running after a few seconds.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
"$root/tools/ns.sh" bash -c '
  printf "#!/bin/bash\ntouch /tmp/probed\ncat /src/tests/installer-ui/probe.json\n" > /tmp/engine; chmod +x /tmp/engine
  export QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QML_IMPORT_PATH=/src/qml SAPHIRRE_ENGINE=/tmp/engine QT_FORCE_STDERR_LOGGING=1
  timeout 4 /work/target/release/saphirre-installer-ui 2>/tmp/err; code=$?
  grep -vE "logo/saphirre.svg|portal|propagateSizeHints" /tmp/err
  [[ $code == 124 && -e /tmp/probed ]] && ! grep -qE "not a type|SyntaxError|TypeError|ReferenceError|Binding loop" /tmp/err || { echo "FAIL (exit $code)"; exit 1; }
  echo PASS'
