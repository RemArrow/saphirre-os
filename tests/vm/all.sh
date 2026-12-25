#!/usr/bin/env bash
# Every VM test on the newest ISO, two machines at a time. Logs go to out/test-NAME.log.
#   tests/vm/all.sh [--bundles]     --bundles also downloads, installs and uses Gaming, Console mode and Development (several GB)
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
mkdir -p out; results="$(mktemp)"; trap 'rm -f "$results"' EXIT
t() { # NAME COMMAND...
  local n=$1 from=$SECONDS r=ok; shift
  "$@" > "out/test-$n.log" 2>&1 || r=FAIL
  # A few GB each. After a failure, somebody wants to look at it, and the others start from the one of uefi.
  [[ $r == FAIL || $n == uefi ]] || rm -f "out/vm-disks/$n.qcow2"
  printf '%-5s %-10s %4ss\n' $r "$n" $((SECONDS - from)) | tee -a "$results"
  [[ $r == ok ]]
}
# The power cut, sleep, room, stickless, update and bundle tests start from the disk that the uefi test leaves behind.
{ t uefi tests/vm/install_test.py uefi && { t powercut tests/vm/powercut_test.py; t sleep tests/vm/sleep_test.py; t room tests/vm/room_test.py; t stickless tests/vm/stickless_test.py; t update tests/vm/update_test.py; t bundles tests/vm/bundle_test.py
  [[ "${1:-}" != --bundles ]] || { t dev tests/vm/dev_test.py; t console tests/vm/console_test.py; }; }; } &
{ t gui tests/vm/gui_test.py "$@"; for n in encrypted bios alongside; do t $n tests/vm/install_test.py $n; done; } &
wait
! grep -q FAIL "$results"
