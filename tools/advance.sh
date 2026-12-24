#!/usr/bin/env bash
# Move Saphirre to a newer day of Arch, if everything still works there. See docs/RELEASING.md.
#   tools/advance.sh --dry-run     what would change, and what would be done
#   tools/advance.sh --security    only: does an update for a security problem wait for us?
#   tools/advance.sh [--to DATE]   do it: build and test everything, takes hours. Changes nothing for anyone yet
#   tools/advance.sh --publish [DATE-2]   put the result online, so that every system gets it. With DATE-2: only new
#                                  packages of ours, for the date that systems already have
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
exec python3 -Bu tools/advance.py "$@"
