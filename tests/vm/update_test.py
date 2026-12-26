#!/usr/bin/env python3
"""Update an installed system to a newer tested date, then go back.

  tests/vm/update_test.py [DATE]

Starts from the system that was published last, if tools/advance.sh kept one and it is older than this image, and updates
it to the date of this image. Otherwise takes the disk left by "install_test.py uefi" and updates that to DATE, by default
the newest one that Arch has. Neither disk is changed. Downloads real updates.
"""
import io, os, shutil, subprocess, sys, tarfile, time
from datetime import date
from vm import ROOT, VM
from install_test import DISKS, SHOTS, boot_installed, check_system, say, vm_args

sys.path.insert(0, str(ROOT / "tools"))
import arch_snapshot as arch

IMAGE = (ROOT / "iso/snapshot").read_text().strip()
PUBLISHED = DISKS / "published.date"  # next to published.qcow2
if len(sys.argv) < 2 and PUBLISHED.exists() and PUBLISHED.read_text().strip() < IMAGE:
    BASE, OLD, NEW = "published", PUBLISHED.read_text().strip(), IMAGE
else:
    BASE, OLD = "uefi", IMAGE
    NEW = sys.argv[1] if len(sys.argv) > 1 else arch.stamp(arch.newest(arch.parse_date(OLD), date.today())[1])
DATE = "grep -o 'Snapshot: .*' /etc/pacman.d/saphirre-mirrorlist"


def channel(vm, text):
    """Pretend the update channel says this."""
    vm.run(f"""mkdir -p /run/ch; echo '{text}' > /run/ch/stable; echo http://127.0.0.1:8099/stable > /etc/saphirre/channel
        pgrep -f 'http.server 8099' >/dev/null || (setsid python3 -m http.server 8099 --bind 127.0.0.1 -d /run/ch >/dev/null 2>&1 </dev/null &)
        for i in $(seq 20); do curl -fs http://127.0.0.1:8099/stable >/dev/null && break; sleep 0.3; done""", 20)


def release(day):
    return "packages-" + day.replace("/", ".")


def releases():
    """Our own packages for both dates, signed with a key for this test. The newer ones contain a newer keyring package."""
    box = ROOT / ".build/test-updates"
    shutil.rmtree(box, ignore_errors=True)
    (box / "work").mkdir(parents=True)
    (box / "keyring").mkdir()
    main = ROOT / ".build/main"
    (box / "work/main").write_text(main.read_text() if main.exists() else str(ROOT / ".build"))
    shutil.copytree(ROOT / ".build/repo", box / "work/repo")
    env = os.environ | {"SAPHIRRE_WORK": str(box / "work"), "SAPHIRRE_KEYS": str(box / "keys"), "SAPHIRRE_KEYRING": str(box / "keyring"),
                        "SAPHIRRE_RELEASES": str(box / "served")}
    (box / "served").mkdir()
    repo = lambda *a: subprocess.run([ROOT / "tools/repo.sh", *a], env=env, check=True, stdout=subprocess.DEVNULL)
    repo("key")
    repo("build", OLD)
    old = next((box / "work/repo").glob("saphirre-keyring-*.zst"))
    with tarfile.open(old) as a, tarfile.open(old.with_name("saphirre-keyring-99-1-any.pkg.tar.zst"), "w:zst") as b:
        for member in a:
            data = a.extractfile(member).read() if member.isreg() else b""
            if member.name == ".PKGINFO":
                data = b"\n".join(b"pkgver = 99-1" if l.startswith(b"pkgver") else l for l in data.split(b"\n"))
            if member.name.endswith("saphirre-revoked"):
                data += b"\n"  # something has to be different
            member.size = len(data) if member.isreg() else 0
            b.addfile(member, io.BytesIO(data))
    old.unlink()
    repo("build", NEW)
    subprocess.run(["gpgconf", "--homedir", box / "keys", "--kill", "gpg-agent"])
    shutil.copy(box / "keyring/saphirre.gpg", box / "served/key")
    # A date that Arch's archive does not have.
    (box / "served/packages-2027.12.31").symlink_to(release(NEW))
    return box / "served"


def main():
    if NEW == OLD:
        return say("update", f"SKIPPED: Arch has nothing newer than {OLD}, and no older system was published")
    say("update", f"from {OLD} ({BASE}) to {NEW}")
    args = vm_args(BASE) | {"name": "update"}
    disk, efi_vars = DISKS / "update.qcow2", DISKS / "update-vars.fd"
    disk.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(args["disks"][0]), "-F", "qcow2", str(disk)], check=True)
    efi_vars.write_bytes(args["vars_file"].read_bytes())
    args |= {"disks": [disk], "vars_file": efi_vars}

    vm = VM(**args)
    try:
        boot_installed(vm, "uefi")
        # A lock left by a power cut must be gone after a restart.
        vm.run("touch /var/lib/pacman/db.lck; sync")
        vm.close()
        vm = VM(**args)
        boot_installed(vm, "uefi")
        vm.run("test ! -e /var/lib/pacman/db.lck")
        channel(vm, "<html>not a date")
        assert "not a snapshot date" in vm.run("saphirre-update --check 2>&1", 30, check=False)
        channel(vm, "2026/12/01")
        assert "Up to date" in vm.run("saphirre-update --check"), "would have moved backwards"

        # Our own packages must come along, or there may be no desktop afterwards.
        ours = "cat /etc/pacman.d/saphirre-packages; pacman -Q saphirre-keyring"
        channel(vm, NEW)
        vm.run(f"sed -i 's|^Server.*|Server = http://127.0.0.1:9/{release(OLD)}|' /etc/pacman.d/saphirre-packages")
        out = vm.run("saphirre-update --noconfirm 2>&1", 60, check=False)
        assert "Nothing was changed" in out and vm.run(DATE) == f"Snapshot: {OLD}", out
        # Without a new date, the rest goes on without them.
        channel(vm, OLD)
        out = vm.run("LC_ALL=C saphirre-update --noconfirm 2>&1", 180, check=False)
        assert "Going on with the others" in out and "nothing to do" in out, out
        say(vm.name, "our own packages missing: no new date, but updates still work")
        served = vm.serve(releases())
        vm.run(f"sed -i 's|^Server.*|Server = {served}/{release(OLD)}|' /etc/pacman.d/saphirre-packages")
        out = vm.run("LC_ALL=C pacman -Sy 2>&1 </dev/null", 120, check=False)  # it asks whether to import the key
        assert "unknown trust" in out or "is unknown" in out or "invalid" in out or "could not be looked up" in out or "missing required" in out, "took packages with a foreign key: " + out
        # By its fingerprint: the image has our real key, which has the same name.
        vm.run(f"""curl -fsS {served}/key > /tmp/key && pacman-key --add /tmp/key &&
            pacman-key --lsign-key "$(gpg --show-keys --with-colons /tmp/key | awk -F: '/^fpr/ {{ print $10; exit }}')" """, 60)
        vm.run("pacman -Sy", 120)
        before_ours = vm.run(ours)

        # While pacman works, the desktop knows that this isn't the time to shut down, and why.
        # Without the width, it cuts off what it says.
        blockers = "LC_ALL=C COLUMNS=250 systemd-inhibit --list --no-pager"
        vm.run("mkdir -p /etc/pacman.d/hooks; printf '[Trigger]\\nOperation=Upgrade\\nType=Package\\nTarget=nano\\n[Action]\\nWhen=PreTransaction\\nExec=/usr/bin/sleep 6\\n' > /etc/pacman.d/hooks/10-wait.hook")
        vm.run("(pacman -S --noconfirm nano; echo over) >/tmp/nano.log 2>&1 &", 60)
        vm.run("for i in $(seq 300); do pgrep -fx '/usr/bin/sleep 6' >/dev/null && break; sleep 0.1; done; pgrep -fx '/usr/bin/sleep 6'", 60)
        busy = vm.run(blockers)
        assert "Packages are being installed" in busy, busy
        vm.run("for i in $(seq 300); do grep -q over /tmp/nano.log && break; sleep 0.1; done; sleep 1; rm /etc/pacman.d/hooks/10-wait.hook", 60)
        assert "Packages are being" not in vm.run(blockers), "still blocked"
        say(vm.name, "nobody shuts down while pacman works")

        # An update that can't finish must leave everything as it was.
        channel(vm, "2027/12/31")
        out = vm.run("saphirre-update --noconfirm 2>&1", 180, check=False)
        assert "the update did not finish" in out, out
        vm.run("test ! -e /var/lib/pacman/db.lck")
        assert vm.run(DATE) == f"Snapshot: {OLD}" and vm.run(ours) == before_ours
        vm.run("pacman -Si linux-zen >/dev/null && pacman -Sy", 120)  # the package lists are still there too
        say(vm.name, "a failed update changes nothing")

        channel(vm, NEW)
        assert f"{OLD} to {NEW}" in vm.run("saphirre-update --check")
        before, started = vm.run("pacman -Q linux-zen; pacman -Q | sha256sum"), time.time()
        out = vm.run("saphirre-update --noconfirm 2>&1", 1200, check=False)
        assert vm.run(DATE) == f"Snapshot: {NEW}", out[-2500:]
        assert "Up to date" in vm.run("saphirre-update --check")
        assert "saphirre-keyring 99-1" in vm.run(ours) and release(NEW) in vm.run(ours), vm.run(ours)
        assert out.count("Saved snapshot") == 1, "made more than one snapshot"
        changed = vm.run("pacman -Q | sha256sum") != before.splitlines()[1]
        assert changed, "nothing was updated"
        say(vm.name, f"updated in {time.time() - started:.0f}s; {before.splitlines()[0]} -> {vm.run('pacman -Q linux-zen')}")
        vm.run("sync")
        vm.close()

        vm = VM(**args)
        boot_installed(vm, "uefi")
        bad = check_system(vm, "uefi")
        say(vm.name, "the updated system starts, kernel " + vm.run("uname -r"))
        time.sleep(8)
        vm.shot(SHOTS / "update-1-login.png")
        vm.close()

        vm = VM(**args)
        boot_installed(vm, "uefi", menu=[("down",), ("down",), ("ret",), ("down",), ("ret",)])
        number = vm.run("grep -o 'saphirre.snapshot=[0-9]*' /proc/cmdline | cut -d= -f2")
        vm.run(f"saphirre-snapshot restore {number}", 120)
        vm.close()
        vm = VM(**args)
        boot_installed(vm, "uefi")
        assert vm.run("pacman -Q linux-zen; pacman -Q | sha256sum") == before, "the old packages are not back"
        assert vm.run(ours) == before_ours, "our own packages are not back"
        assert vm.run(DATE) == f"Snapshot: {OLD}", "went back, but still points at the newer date"
        bad += check_system(vm, "uefi")
        assert not bad, "see the problems above"
        say(vm.name, "PASS")
    finally:
        VM.current.close()


main()
