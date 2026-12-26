#!/usr/bin/env python3
"""Start the image from the disk of another Linux system, without a stick, and install Saphirre next to that system.

  tests/vm/stickless_test.py

Uses the disk left by "install_test.py uefi", without changing it. It plays the system that is there already: it gets
GRUB, set up as Manjaro does it, and the image lies in the home folder.
"""
import json, shutil, subprocess, tempfile, time
from pathlib import Path
from vm import VM, latest_iso
from install_test import DISKS, ROOT, SHOTS, USER, boot_installed, install, say, vm_args
from room_test import new_spare, table

TOOL = "bash /root/start-without-stick.sh"
FOLDER = f"/home/{USER}/Down.loads-1"


def refuses(vm, argument, why):
    before = vm.run("cat /boot/grub/custom.cfg; ls /boot/grub")
    out = vm.run(f"{TOOL} {argument} 2>&1; echo code $?", 60)
    assert why in out and "code 1" in out, f"{argument}: {out}"
    assert vm.run("cat /boot/grub/custom.cfg; ls /boot/grub") == before, f"{argument} changed something"


def give_it_grub(vm):
    """The start files lie on the big partition there, not on the one of the firmware."""
    # The one of this computer, if it has one: people start the image with such an older or newer GRUB, too.
    version = subprocess.run(["pacman", "-Q", "grub"], capture_output=True, text=True).stdout.split()[1:]
    here = Path(f"/var/cache/pacman/pkg/grub-{version[0]}-x86_64.pkg.tar.zst") if version else None
    if here and here.exists():
        with tempfile.TemporaryDirectory() as folder:
            shutil.copy(here, f"{folder}/grub.pkg.tar.zst")
            vm.run(f"curl -fsSo /root/grub.pkg.tar.zst {vm.serve(folder)}/grub.pkg.tar.zst")
        vm.run("pacman -U --noconfirm /root/grub.pkg.tar.zst", 120)
    else:
        vm.run("pacman -Sy --noconfirm --needed grub", 300)
    vm.run("""kernel=$(find /boot -name 'vmlinuz*' | head -1); start=$(find /boot -name 'initramfs*' ! -name '*fallback*' | head -1); mkdir /tmp/start
        cp "$kernel" /tmp/start/vmlinuz-linux; cp "$start" /tmp/start/initramfs-linux.img; umount /boot; mkdir -p /efi; mount /dev/vda2 /efi || mount /dev/vda1 /efi
        cp /tmp/start/* /boot/; sed -i 's/^GRUB_TIMEOUT_STYLE=.*/GRUB_TIMEOUT_STYLE=hidden/; s/^GRUB_TIMEOUT=.*/GRUB_TIMEOUT=5/; s/^GRUB_CMDLINE_LINUX=.*/GRUB_CMDLINE_LINUX="console=ttyS0,115200"/' /etc/default/grub""", 60)
    vm.run("grub-install --target=x86_64-efi --efi-directory=/efi --bootloader-id=other 2>&1 && grub-mkconfig -o /boot/grub/grub.cfg 2>&1", 120)


def choose(vm, name, up):
    """Pick an entry, counted from the end of GRUB's menu."""
    time.sleep(6)
    vm.shot(SHOTS / f"{vm.name}-{name}-menu.png")
    vm.key("end")
    for _ in range(up):
        vm.key("up")
    vm.key("ret")


def live(vm):
    vm.wait(r"root@saphirre[^\n]*[#$] ?$", 150)
    vm.shell_ready()


def written(vm):
    return int(vm.run("awk '{print $7}' /sys/block/vda/stat"))


def main():
    args = vm_args("uefi") | {"name": "stickless"}
    disk, efi_vars = DISKS / "stickless.qcow2", DISKS / "stickless-vars.fd"
    disk.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(args["disks"][0]), "-F", "qcow2", str(disk), "80G"], check=True)
    efi_vars.write_bytes(args["vars_file"].read_bytes())
    args |= {"disks": [disk], "vars_file": efi_vars}
    iso = latest_iso()
    with VM(**args) as vm:
        boot_installed(vm, "uefi")
        vm.run("sfdisk -q --relocate gpt-bak-std --no-reread --force /dev/vda")
        give_it_grub(vm)
        tools, out = vm.serve(ROOT / "tools"), vm.serve(iso.parent)
        vm.run(f"curl -fsSo /root/start-without-stick.sh {tools}/start-without-stick.sh; mkdir -p {FOLDER} '{FOLDER}/a b'")
        vm.run(f"cd {FOLDER} && curl -fsSO {out}/{iso.name} && curl -fsSO {out}/{iso.name}.sha256 && sync", 200)
        vm.run("echo '# mine' > /boot/grub/custom.cfg; sha256sum /boot/grub/grub.cfg /boot/grub/grubenv > /root/sums")
        image = f"{FOLDER}/{iso.name}"
        refuses(vm, "/nowhere.iso", "there is no")
        refuses(vm, "/etc/fstab", "not an image")
        refuses(vm, f"{image} --do", "which image")
        vm.run(f"cp --reflink=always {image}* '{FOLDER}/a b/'")
        refuses(vm, f"'{FOLDER}/a b/{iso.name}'", "unusual letters")
        vm.run(f"printf x | dd of='{FOLDER}/a b/{iso.name}' bs=1 seek=1000000000 conv=notrunc status=none")
        refuses(vm, f"'{FOLDER}/a b/{iso.name}'", "damaged")
        vm.run(f"rm -r '{FOLDER}/a b'")
        vm.run(f"{TOOL} {image}", 60)
        first = vm.run("cat /boot/grub/custom.cfg")
        vm.run(f"{TOOL} {image}", 60)
        assert vm.run("cat /boot/grub/custom.cfg") == first and first.startswith("# mine\n") and first.count("menuentry") == 2, first
        vm.run(f"{TOOL} --undo")
        assert vm.run("cat /boot/grub/custom.cfg") == "# mine"
        vm.run(f"printf '# mine' > /boot/grub/custom.cfg; {TOOL} {image}", 60)
        assert vm.run("cat /boot/grub/custom.cfg") == first
        vm.run("sed -i '/^# Saphirre.*end$/d' /boot/grub/custom.cfg; echo '# theirs' >> /boot/grub/custom.cfg")
        refuses(vm, image, "somebody has changed")
        refuses(vm, "--undo", "somebody has changed")
        assert vm.run("tail -1 /boot/grub/custom.cfg") == "# theirs"
        vm.run(f"rm /boot/grub/custom.cfg; {TOOL} {image}; {TOOL} --undo; test ! -e /boot/grub/custom.cfg; {TOOL} {image}; sha256sum --quiet -c /root/sums", 90)
        assert vm.run("ls /boot/grub | grep custom") == "custom.cfg"
        # For this test: messages, and a root shell on the serial port.
        vm.run("sed -i 's/quiet splash/console=tty0 console=ttyS0,115200 systemd.set_credential=agetty.autologin:root/' /boot/grub/custom.cfg; sync")
        parts = table(vm)
        say("stickless", "the entry is there")

    # Too little memory for the image: it stays on the disk, which nobody may change then.
    with VM(**args | {"memory": 3072}) as vm:
        choose(vm, "small", 1)
        live(vm)
        assert vm.run("findmnt -no OPTIONS /run/saphirre/disk").startswith("ro,")
        probe = json.loads(vm.fetch("saphirre-install probe"))
        assert next(d for d in probe["disks"] if d["path"] == "/dev/vda")["blocked"] == "This disk is in use", probe["disks"]
        assert written(vm) == 0, "something was written to the disk"
        say("stickless", "ok: started from the disk")

    with VM(**args | {"disks": [disk, new_spare()], "memory": 6400}) as vm:
        choose(vm, "large", 1)
        live(vm)
        assert vm.run("findmnt /run/saphirre/disk", check=False) == "" and written(vm) == 0
        vm.run("""for _ in $(seq 60); do pgrep -x plasmashell > /dev/null && break; sleep 1; done; sleep 12; pgrep -x plasmashell""", 90)
        vm.shot(SHOTS / "stickless-desktop.png")
        assert written(vm) == 0, "something was written to the disk"
        say("stickless", "ok: started from memory, " + vm.run("awk '$1 == \"MemAvailable:\" {print int($2 / 1024)}' /proc/meminfo") + " MB free")
        install(vm, "alongside", [])
        after = table(vm)
        assert {n: p for n, p in after.items() if n in parts} == parts and len(after) == len(parts) + 3, (parts, after)
    with VM(**args) as vm:
        boot_installed(vm, "alongside")
        assert vm.run("findmnt -no SOURCE --nofsroot /") == f"/dev/vda{max(after)}"
        old = max(parts)
        vm.run(f"mount -o ro,subvol=@ /dev/vda{old} /mnt && sed 's|/boot|/mnt/boot|' /mnt/root/sums | sha256sum --quiet -c && umount /mnt")
        say("stickless", "ok: Saphirre is installed next to the other system")
    for p in DISKS.glob("stickless*"):
        p.unlink()
    (DISKS / "room-spare.qcow2").unlink(missing_ok=True)
    say("stickless", "PASS")


if __name__ == "__main__":
    main()
