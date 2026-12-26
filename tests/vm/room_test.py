#!/usr/bin/env python3
"""Make room on a disk that one Linux system fills, and install Saphirre next to it.

  tests/vm/room_test.py [CUTS]     default 60 power cuts while the disk is changed

Uses the disk left by "install_test.py uefi", without changing it. It plays the system that is there already:
its partition is made as big as the disk, like on a computer that only has that system. The tool then has to
give 40 GiB back while the system runs, take them again, and give them back once more. All the time the disk is
frozen at random moments. Each of these disks must be whole: a power cut does no harm, whenever it happens.
"""
import collections, concurrent.futures, multiprocessing, random, re, subprocess, sys, time
from vm import VM, latest_iso
from install_test import DISKS, ROOT, boot_installed, boot_live, install, say, vm_args

CUTS = int(sys.argv[1]) if len(sys.argv) > 1 else 60
SIZE, ROOM = 84, 40
TOOL = "bash /root/make-room.sh"


def table(vm):
    """Partitions as {number: (start, size, type, uuid)} in sectors."""
    dump = vm.run("sfdisk --dump /dev/vda")
    return {int(n): (int(a), int(b), t, u) for n, a, b, t, u in re.findall(r"/dev/vda(\d+) : start=\s*(\d+), size=\s*(\d+), type=([\w-]+), uuid=([\w-]+)", dump)}


def healthy(vm):
    vm.run("sha256sum --quiet -c /root/sums && btrfs scrub start -B / > /dev/null && btrfs device stats -c / > /dev/null", 200)


def refuses(vm, arguments, why, tool=TOOL):
    before = table(vm), vm.run("btrfs filesystem show --raw / | grep devid | cut -d' ' -f1-6")
    out = vm.run(f"{tool} {arguments} 2>&1; echo code $?", 60)
    assert why in out and "code 1" in out, f"{arguments}: {out}"
    assert (table(vm), vm.run("btrfs filesystem show --raw / | grep devid | cut -d' ' -f1-6")) == before, f"{arguments} changed something"


def look_at(some):
    """Frozen disks: the partition table is whole, the file system fits, and nothing in it is damaged. Returns what is
    wrong, and how far each was."""
    bad, stages = [], collections.Counter()
    name = f"room-look-{some[0].stem}"
    # Each builds on the one before it, so none of them may be written to.
    copies = [image.with_name(f"room-look-{image.name}") for image in some]
    for copy, image in zip(copies, some):
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(image), "-F", "qcow2", str(copy)], check=True)
    with VM(name=name, disks=copies, iso=latest_iso()) as vm:
        boot_live(vm)
        for i, image in enumerate(some):
            d = f"/dev/vd{chr(97 + i)}"
            out = vm.run(f"""( set -e; sfdisk --verify {d} 2>&1 | grep -q 'No errors detected'; test $(sfdisk --dump {d} | grep -c '^/dev') = 3
                part=$(blockdev --getsize64 {d}3); fs=$(btrfs inspect-internal dump-super {d}3 | awk '$1 == "dev_item.total_bytes" {{print $2}}'); test $fs -le $part
                btrfs check --readonly {d}3; mount -o ro,subvol=@ {d}3 /mnt; cd /mnt/root; sha256sum --quiet -c <(sed 's|/root/|/mnt/root/|' sums)
                cd /; umount /mnt; btrfs device scan --forget {d}3; echo GOOD $((part >> 30)) $((fs >> 30)) ) 2>&1 | tail -6""", 200, check=False)
            good = re.search(r"GOOD (\d+) (\d+)$", out)
            if good:
                part, fs = map(int, good.groups())
                stages["as before" if fs > SIZE - 5 else "small partition" if part < SIZE - 5 else "in between"] += 1
            else:
                bad.append(f"{image.name}: {out}")
    for copy in copies:
        copy.unlink()
    return bad, stages


class Freezer:
    """Keeps the disk as it is at random moments, as if the power had gone."""

    def __init__(self, vm, disk):
        self.vm, self.current, self.frozen = vm, disk, []

    def during(self, arguments, limit):
        self.vm.run(f"rm -f /root/log; ({TOOL} {arguments} > /root/log 2>&1; echo code $? >> /root/log) &")
        end, asked = time.time() + 400, False
        # The shell also says something when the tool is done, so this looks for the whole line.
        while not re.search(r"^code \d+$", log := self.vm.run("cat /root/log 2>/dev/null", check=False), re.M):
            assert time.time() < end, log
            if not asked and "make-room" in self.vm.run("systemd-inhibit --list --no-pager", check=False):
                asked = True
            if "--do" in arguments and "Making the file system smaller" not in log:
                continue  # it only reads
            # Two in a row, because the partition changes within a moment.
            for _ in range(2):
                if len(self.frozen) < limit:
                    after = DISKS / f"room-{len(self.frozen) + 1}.qcow2"
                    self.vm.qmp("blockdev-snapshot-sync", device="d0", **{"snapshot-file": str(after), "format": "qcow2"})
                    self.frozen.append(self.current)
                    self.current = after
                    time.sleep(random.uniform(0, 0.12))
        assert re.search("^code 0$", log, re.M), log
        # Taking the room back is over too quickly to see it.
        assert asked or "--undo" in arguments, "the computer could go to sleep meanwhile"
        return log


def main():
    args = vm_args("uefi") | {"name": "room"}
    for old in DISKS.glob("room-*.qcow2"):
        old.unlink()
    disk, efi_vars = DISKS / "room-0.qcow2", DISKS / "room-vars.fd"
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(args["disks"][0]), "-F", "qcow2", str(disk), f"{SIZE}G"], check=True)
    efi_vars.write_bytes(args["vars_file"].read_bytes())
    args |= {"disks": [disk], "vars_file": efi_vars}
    with VM(**args) as vm:
        boot_installed(vm, "uefi")
        vm.run(f"curl -fsSo /root/make-room.sh {vm.serve(ROOT / 'tools')}/make-room.sh")
        # The table's copy belongs at the end of the bigger disk. Then the partition gets all of it.
        vm.run("sfdisk -q --relocate gpt-bak-std --no-reread --force /dev/vda; for n in 1 2 3; do sfdisk -q --no-reread --no-tell-kernel --force --part-label /dev/vda $n 'Other system'; done")
        start = table(vm)
        vm.run(f"{TOOL} --undo", 60)
        full = table(vm)
        assert full[3][0] == start[3][0] and full[3][1] * 512 > (SIZE - 4) << 30, full
        refuses(vm, "--undo", "no unused space")
        # As if it had been interrupted before the partition's turn.
        size = "btrfs filesystem show --raw / | awk '$1 == \"devid\" {print $4}'"
        whole = vm.run(size)
        vm.run("btrfs filesystem resize 1:-2G /")
        assert vm.run(size) != whole and "fills /dev/vda3 again" in vm.run(f"{TOOL} --undo", 60) and vm.run(size) == whole
        # Linux hasn't heard of a change. Newer versions of udev notice it, and tell it.
        udev = "systemd-udevd.service systemd-udevd-control.socket systemd-udevd-kernel.socket systemd-udevd-varlink.socket"
        vm.run(f"udevadm settle; systemctl stop {udev}")
        change = "| sfdisk -q --no-reread --no-tell-kernel --force -N 3 /dev/vda"
        vm.run(f"echo ,{full[3][1] - 2 ** 21} {change}")
        refuses(vm, "--undo", "Restart the computer first")
        refuses(vm, f"{ROOM} --do", "Restart the computer first")
        vm.run(f"echo ,{full[3][1]} {change}")
        vm.run(f"systemctl start {udev}; udevadm settle")
        assert table(vm) == full
        refuses(vm, "20", "at least 30 GiB")
        refuses(vm, "70 --do", "should keep 15 GiB free")
        refuses(vm, "9000 --do", "is only")
        # Something in every part of the disk, with holes, and files that must stay as they are.
        vm.run("""cd /root; mkdir -p fill; for i in $(seq 90); do fallocate -l 512M fill/$i || break; done; sync
            for i in $(seq 12); do head -c 40M /dev/urandom > keep$i; sync; done
            for i in $(seq 90); do test $((i % 9)) = 0 || rm -f fill/$i; done
            sha256sum /root/keep* > sums; sync""", 300)
        say("room", "full disk: " + vm.run("df -h --output=size,used,avail / | tail -1").strip())
        out = vm.run(f"{TOOL} {ROOM}")
        assert "Nothing was changed" in out and table(vm) == full, out
        refuses(vm, f"{ROOM} --do", "already running", "flock /run/saphirre-make-room.lock " + TOOL)

        say("room", "making room, with power cuts")
        freezer = Freezer(vm, disk)
        assert "== Done." in freezer.during(f"{ROOM} --do", CUTS // 2)
        now = table(vm)
        assert {n: p for n, p in now.items() if n != 3} == {n: p for n, p in full.items() if n != 3}
        assert now[3][0] == full[3][0] and now[3][2:] == full[3][2:] and 0 <= full[3][1] - now[3][1] - ROOM * 2 ** 21 < 4096, (full, now)
        healthy(vm)
        refuses(vm, f"{ROOM} --do", "already 40 GiB")
        say("room", "40 GiB free, nothing damaged. Taking them back and giving them again")
        freezer.during("--undo", CUTS // 2 + CUTS // 6)
        assert table(vm) == full
        freezer.during(f"{ROOM} --do", CUTS)
        assert table(vm) == now
        healthy(vm)
        current, frozen = freezer.current, freezer.frozen
    args["disks"] = [current]
    with VM(**args) as vm:
        boot_installed(vm, "uefi")
        healthy(vm)
        say("room", "the system starts from the smaller partition")
    with VM(**(args | {"disks": [current, new_spare()]}), iso=latest_iso()) as vm:
        boot_live(vm)
        before = vm.run("sha256sum < /dev/vda2")
        install(vm, "alongside", [])
        after = table(vm)
        assert {n: after[n] for n in (1, 2, 3)} == now and len(after) == 6, after
        assert vm.run("sha256sum < /dev/vda2") == before, "the other system's boot partition changed"
        vm.run("mount -o ro,subvol=@ /dev/vda3 /mnt && sha256sum --quiet -c <(sed 's|/root/|/mnt/root/|' /mnt/root/sums) && umount /mnt", 60)
    with VM(**args) as vm:
        boot_installed(vm, "alongside")
        assert vm.run("findmnt -no SOURCE --nofsroot /") == "/dev/vda6"
        assert vm.run("btrfs device stats -c / > /dev/null; echo $?") == "0"
        say("room", "Saphirre starts next to it")
    say("room", f"looking at {len(frozen)} frozen disks")
    groups = [frozen[at:at + 10] for at in range(0, len(frozen), 10)]
    with concurrent.futures.ProcessPoolExecutor(2, mp_context=multiprocessing.get_context("spawn")) as pool:
        results = list(pool.map(look_at, groups))
    bad, stages = sum((b for b, _ in results), []), sum((s for _, s in results), collections.Counter())
    for b in bad:
        say("room", "PROBLEM " + b)
    if bad:
        raise SystemExit(f"FAIL: {len(bad)} of {len(frozen)} power cuts did damage")
    say("room", f"after the power cuts: {dict(stages)}")
    assert stages["in between"] >= CUTS // 6 and len(stages) == 3, "too few power cuts while something changed; run it again"
    for p in DISKS.glob("room-*"):
        p.unlink()
    say("room", f"PASS, {len(frozen)} power cuts")


def new_spare():
    spare = DISKS / "room-spare.qcow2"
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", str(spare), "32G"], check=True)
    return spare


if __name__ == "__main__":
    main()
