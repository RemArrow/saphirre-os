#!/usr/bin/env python3
"""Add and remove software sets on an installed system: those that came with it, without a network, and one that is downloaded.

Uses the disk left by "install_test.py uefi", without changing it.
"""
import json, subprocess
from vm import VM
from install_test import DISKS, boot_installed, say, vm_args


def main():
    args = vm_args("uefi") | {"name": "bundles"}
    disk, efi_vars = DISKS / "bundles.qcow2", DISKS / "bundles-vars.fd"
    disk.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(args["disks"][0]), "-F", "qcow2", str(disk)], check=True)
    efi_vars.write_bytes(args["vars_file"].read_bytes())
    with VM(**(args | {"disks": [disk], "vars_file": efi_vars})) as vm:
        boot_installed(vm, "uefi")
        have = lambda: json.loads(vm.run("cat /etc/saphirre/bundles.json 2>/dev/null || echo {}"))
        there = lambda *names: [n for n in names if vm.run(f"pacman -Qq {n} >/dev/null 2>&1 && echo yes", check=False) == "yes"]
        assert there("saphirre-pip", "saphirre-rices", "openai-codex") == []

        # No network: what is here gets added, the rest fails cleanly, and only what worked is noted down.
        vm.run("nmcli networking off")
        out = vm.run("saphirre-bundle add --noconfirm pip 2>&1", 60)
        assert there("saphirre-pip") and have() == {"pip": ["saphirre-pip"]}, out
        assert "right-click the panel" in out, out
        say("bundles", "Pip added without a network")

        # The network is back: one that is here and one from Arch in a single call.
        vm.run("nmcli networking on; for i in $(seq 40); do curl -fsI https://archive.archlinux.org >/dev/null && break; sleep 1; done", 60)
        out = vm.run("saphirre-bundle add --noconfirm coding-agents rices 2>&1", 400)
        assert there("saphirre-rices", "openai-codex") == ["saphirre-rices", "openai-codex"], out
        assert set(have()) == {"pip", "rices", "coding-agents"} and "openai-codex" in have()["coding-agents"], have()
        say("bundles", "two sets added together, one of them downloaded")

        out = vm.run("saphirre-bundle remove --noconfirm pip coding-agents 2>&1", 90)
        assert there("saphirre-pip", "openai-codex", "saphirre-rices") == ["saphirre-rices"], out
        assert set(have()) == {"rices"}, have()
        assert vm.run("saphirre-bundle list | grep -c '^\\[x\\]'") == "1"
        say("bundles", "removed again, the third one stays")
    disk.unlink()
    say("bundles", "PASS")


if __name__ == "__main__":
    main()
