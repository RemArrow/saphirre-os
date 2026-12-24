#!/usr/bin/env python3
"""Boot the live system, wait for the desktop, run commands and take a picture.

  tests/vm/live.py NAME [COMMAND...]     picture: out/vm-shots/NAME.png
"""
import sys, time
from vm import VM, latest_iso, new_disk
from install_test import DISKS, SHOTS, boot_live

name = sys.argv[1]
DISKS.mkdir(exist_ok=True)
with VM(name, [new_disk(DISKS / f"{name}.qcow2")], iso=latest_iso()) as vm:
    boot_live(vm)
    for _ in range(20):
        if vm.run("pgrep -x plasmashell", check=False):
            break
        time.sleep(1)
    time.sleep(14)
    for c in sys.argv[2:]:
        print(f"$ {c}\n{vm.run(c, 40, check=False)}\n")
    print(vm.shot(SHOTS / f"{name}.png"))
