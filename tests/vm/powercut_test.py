#!/usr/bin/env python3
"""Cut the power at many random moments while the boot menu and snapshots change.

  tests/vm/powercut_test.py [--fresh] [CUTS [DISK]]     default 25 uefi
                                                        --fresh: with the tools as last compiled

Uses the disk left by "install_test.py uefi", without changing it. While the system keeps
making and deleting snapshots, the disk is frozen at random moments. Every frozen disk must
have a complete boot menu in the first place Limine looks, and every file the menu names.
"""
import os, random, re, struct, subprocess, sys, tempfile, time
from pathlib import Path
from vm import VM
from install_test import DISKS, boot_installed, say, vm_args

ARGS = [a for a in sys.argv[1:] if a != "--fresh"]
CUTS = int(ARGS[0]) if ARGS else 25
BASE = ARGS[1] if len(ARGS) > 1 else "uefi"
PLACES = ["EFI/saphirre/limine.conf", "limine/limine.conf", "limine.conf"]  # Limine's order


def esp_offset(raw):
    with open(raw, "rb") as f:
        f.seek(1024)
        for _ in range(16):
            entry = f.read(128)
            if entry[56:].decode("utf-16le").startswith("Saphirre boot"):
                return struct.unpack("<Q", entry[32:40])[0] * 512
    raise SystemExit("no Saphirre boot partition")


def look(image):
    """Read the boot partition of one frozen disk. Returns what is wrong, or ''."""
    env = os.environ | {"MTOOLS_SKIP_CHECK": "1"}
    with tempfile.TemporaryDirectory(prefix="saphirre-cut-") as t:
        raw = Path(t) / "raw"
        raw.touch()
        daemon = subprocess.Popen(["qemu-storage-daemon", "--blockdev", f"driver=file,node-name=f,filename={image},read-only=on",
                                   "--blockdev", "driver=qcow2,node-name=q,file=f,read-only=on",
                                   "--export", f"type=fuse,id=e,node-name=q,mountpoint={raw},writable=off,allow-other=off"])
        try:
            for _ in range(100):
                if raw.stat().st_size:
                    break
                time.sleep(0.05)
            drive = f"{raw}@@{esp_offset(raw)}"

            def read(path):
                r = subprocess.run(["mcopy", "-n", "-i", drive, f"::/{path}", "-"], capture_output=True, env=env)
                return None if b"not found" in r.stderr.lower() else (r.returncode, r.stdout, r.stderr)

            for place in PLACES:
                got = read(place)
                if got is None:
                    continue  # Limine goes on to the next one
                code, text, err = got
                if code or not text.startswith(b"# Generated") or b"\n/Saphirre OS\n" not in text or not text.endswith(b"\n\n"):
                    return f"{place} is damaged: {err.decode(errors='replace').strip()} {text[:80]!r}"
                for name in sorted(set(re.findall(r"path: boot\(\):/(\S+)", text.decode()))):
                    f = read(name)
                    if f is None or f[0] or len(f[1]) < 1_000_000:
                        return f"the menu names {name}, which is missing or damaged"
                return ""
            return "no boot menu at all"
        finally:
            daemon.terminate()
            daemon.wait()


def main():
    args = vm_args(BASE) | {"name": "powercut"}
    first, efi_vars = DISKS / "powercut-0.qcow2", DISKS / "powercut-vars.fd"
    for old in DISKS.glob("powercut-*.qcow2"):
        old.unlink()
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(args["disks"][0]), "-F", "qcow2", str(first)], check=True)
    efi_vars.write_bytes(args["vars_file"].read_bytes())
    frozen = []
    with VM(**(args | {"disks": [first], "vars_file": efi_vars})) as vm:
        boot_installed(vm, "uefi")
        if "--fresh" in sys.argv:
            vm.load_tools()
        vm.run("""cat > /run/busy.sh <<'S'
while :; do
  n=$(saphirre-snapshot create busy | grep -o '[0-9]*$'); echo 3 > /proc/sys/vm/drop_caches
  saphirre-boot; saphirre-snapshot delete $n; echo $n >> /run/busy.count
done
S
bash /run/busy.sh >/run/busy.log 2>&1 &""")
        current = first
        for i in range(1, CUTS + 1):
            time.sleep(random.uniform(0.3, 1.6))
            # The disk so far stays as it is this moment; new writes go to a new file.
            after = DISKS / f"powercut-{i}.qcow2"
            vm.qmp("blockdev-snapshot-sync", device="d0", **{"snapshot-file": str(after), "format": "qcow2"})
            frozen.append(current)
            current = after
        rounds = vm.run("wc -l < /run/busy.count; tail -3 /run/busy.log", check=False)
    say("powercut", f"{len(frozen)} power cuts during {rounds.splitlines()[0]} rounds")
    bad = [(p.name, problem) for p in frozen if (problem := look(p))]
    for name, problem in bad:
        say("powercut", f"PROBLEM {name}: {problem}")
    for p in DISKS.glob("powercut-*.qcow2"):
        p.unlink()
    if bad or int(rounds.splitlines()[0]) < 5:
        raise SystemExit(f"FAIL: {len(bad)} of {len(frozen)} would not start\n{rounds}")
    say("powercut", "PASS")


main()
