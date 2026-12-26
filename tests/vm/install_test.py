#!/usr/bin/env python3
"""Install Saphirre in a VM and check the result.

  tests/vm/install_test.py [--installed] SCENARIO...     scenarios: uefi bios encrypted alongside

--installed skips the installation and goes on with the disk from the last run.
"""
import json, re, sys, time, traceback
from pathlib import Path
from PIL import Image
from vm import OUT, ROOT, VM, Timeout, latest_iso, new_disk

USER, PASSWORD, DISK_PASSWORD = "sam", "correct horse", "battery staple"
UEFI_ENTRY = r"efibootmgr | grep -c '^Boot.*Saphirre OS'"
OUR_KEY = (ROOT / "packages/saphirre-keyring/saphirre-trusted").read_text().split(":")[0]
SHOTS = OUT / "vm-shots"
DISKS = OUT / "vm-disks"


def say(name, text):
    print(f"[{time.strftime('%H:%M:%S')}] {name}: {text}", flush=True)


def wait_for_menu(vm, name="menu"):
    """Until the boot menu is on the screen. On a busy computer that can take a while, and it only stays for seconds."""
    end = time.time() + 60
    while True:
        picture = Image.open(vm.shot(SHOTS / f"{vm.name}-{name}.png")).convert("RGB")
        width, height = picture.size
        corners = picture.getpixel((2, 2)), picture.getpixel((width - 3, height - 3))
        if all(abs(a - b) < 4 for corner, ours in zip(corners, ((10, 21, 42), (10, 20, 39))) for a, b in zip(corner, ours)):
            # The picture comes first and the entries on top of it.
            if sum(picture.crop((0, height // 4, width, height * 3 // 4)).convert("L").histogram()[230:]) > 200:
                return
        assert time.time() < end, "the boot menu doesn't come"
        time.sleep(0.2)


def boot_live(vm):
    """Pick 'show messages' in the boot menu, which also turns on the serial console."""
    wait_for_menu(vm, "0-menu")
    vm.key("down"), vm.key("down"), vm.key("ret")
    vm.wait(r"root@saphirre[^\n]*[#$] ?$", 90)
    vm.shell_ready()


def make_windows_like(vm):
    """A disk that already has another system and free space after it."""
    # Stops at the first step that fails. What is on the big partition doesn't matter, only that it stays.
    vm.run("""( set -e
        printf 'label: gpt\\nsize=100MiB,type=U\\nsize=4GiB,type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7\\n' | sfdisk -q /dev/vda
        udevadm settle; mkfs.fat -F32 -n OTHER /dev/vda1 >/dev/null; head -c 64M /dev/urandom > /dev/vda2
        mkdir -p /tmp/w; mount -t vfat /dev/vda1 /tmp/w; mkdir -p /tmp/w/EFI/Microsoft/Boot
        cp /usr/share/limine/BOOTX64.EFI /tmp/w/EFI/Microsoft/Boot/bootmgfw.efi
        printf 'interface_branding: PRETEND WINDOWS\\n/Pretend Windows\\n    protocol: efi\\n    path: boot():/none\\n' > /tmp/w/EFI/Microsoft/Boot/limine.conf
        umount /tmp/w; efibootmgr -q --create --disk /dev/vda --part 1 --label 'Windows Boot Manager' --loader '\\EFI\\Microsoft\\Boot\\bootmgfw.efi' )""", 60)
    return vm.run("sha256sum < /dev/vda2; sha256sum < /dev/vda1", 60)


def install(vm, scenario, bundles):
    # Whether this driver is there already depends on what was plugged in. Installing has to work without.
    vm.run("modprobe -r vfat; ! grep -w vfat /proc/filesystems")
    probe = json.loads(vm.fetch("saphirre-install probe"))
    disk = next(d for d in probe["disks"] if d["path"] == "/dev/vda")
    assert not any("usb" in d["model"].lower() or d["path"] == "/dev/sda" for d in probe["disks"]), "the live stick is offered as a target"
    assert disk["blocked"] == "", disk
    assert len(probe["layouts"]) > 50 and len(probe["locales"]) > 100 and len(probe["timezones"]) > 200
    config = {
        "disk": "/dev/vda", "disk_id": disk["id"], "mode": "alongside" if scenario == "alongside" else "erase",
        "locale": "de_DE.UTF-8", "layout": "de", "variant": "", "timezone": "Europe/Berlin",
        "full_name": "Sam Example", "username": USER, "password": PASSWORD, "hostname": "facet",
        "bundles": bundles, "extra_cmdline": "console=tty0 console=ttyS0,115200 plymouth.ignore-serial-consoles",
    }
    if scenario == "encrypted":
        config["encryption"] = DISK_PASSWORD
    # The wrong disk ID must stop the install before anything is written.
    wrong = json.dumps(config | {"disk_id": "other"})
    before = vm.run("sfdisk --dump /dev/vda 2>/dev/null | sha256sum")
    out = vm.run(f"saphirre-install run <<'J'\n{wrong}\nJ", 30, check=False)
    assert "not the disk you picked" in out, out
    assert vm.run("sfdisk --dump /dev/vda 2>/dev/null | sha256sum") == before
    # Neither may a disk that is in use.
    vm.run("""printf 'size=1GiB\\n' | sfdisk -q /dev/vdb; udevadm settle; mkfs.ext4 -q /dev/vdb1; mkdir -p /tmp/busy; mount /dev/vdb1 /tmp/busy""")
    busy = next(d for d in json.loads(vm.fetch("saphirre-install probe"))["disks"] if d["path"] == "/dev/vdb")
    assert busy["blocked"] == "This disk is in use", busy
    out = vm.run(f"saphirre-install run <<'J'\n{json.dumps(config | {'disk': '/dev/vdb', 'disk_id': busy['id']})}\nJ", 30, check=False)
    assert "in use" in out and vm.run("ls /tmp/busy") == "lost+found", out
    started = time.time()
    out = vm.run(f"saphirre-install run <<'J'\n{json.dumps(config)}\nJ", 1500 if bundles else 420, check=False)
    events = [json.loads(l) for l in out.splitlines() if l.startswith("{")]
    assert events and events[-1]["type"] == "done", "\n".join(out.splitlines()[-15:])
    for e in events:
        if e["type"] == "warning":
            say(vm.name, "warning: " + e["text"])
    if bundles:
        assert not any(e["type"] == "warning" for e in events), "bundles did not install"
    assert vm.run("findmnt /run/saphirre-target", check=False) == "", "target still mounted"
    say(vm.name, f"installed in {time.time() - started:.0f}s")


def boot_picture(vm):
    """How much is written in the two lines below the logo, the question and the answer. None if something else is on the
    screen, for example the boot menu."""
    picture = Image.open(vm.shot(SHOTS / f"{vm.name}-2-password.png")).convert("RGB")
    width, height = picture.size
    corners = [picture.getpixel((x, y)) for x in (2, width - 3) for y in (2, height - 3)]
    if any(abs(a - b) > 4 for corner in corners for a, b in zip(corner, (8, 15, 29))):  # design/plymouth
        return None
    lines = [(height // 2 + 22, height // 2 + 39), (height // 2 + 56, height // 2 + 82)]
    return [sum(picture.crop((0, top, width, bottom)).convert("L").histogram()[150:]) for top, bottom in lines]


def unlock_disk(vm):
    end = time.time() + 90
    while not (before := boot_picture(vm)) or before[0] < 40:
        assert time.time() < end, "nobody asks for the password"
        time.sleep(1)
    # The keys someone with a German keyboard would press: Y and Z trade places.
    # This only works if the chosen layout is active this early.
    vm.type(DISK_PASSWORD.translate(str.maketrans("yz", "zy")))
    time.sleep(1)
    after = boot_picture(vm)
    assert after and after[1] > before[1] + 40, f"typing the password shows nothing: {before} {after}"
    vm.type("\n")


def boot_installed(vm, scenario, menu=()):
    if menu:
        wait_for_menu(vm)
        vm.key(*menu[0])
        for k in menu[1:]:
            vm.key(*k)
    if scenario == "encrypted":
        unlock_disk(vm)
    vm.wait(r"facet login: ?$", 120)
    vm.send(USER + "\n")
    vm.wait(r"(Password|Passwort): ?$", 15)
    vm.send(PASSWORD + "\n")
    vm.wait(r"\$ ?$", 20)
    vm.shell_ready()
    vm.send("sudo -k; sudo -S -p sudo-pw bash\n")
    vm.wait("sudo-pw", 10)
    vm.send(PASSWORD + "\n")
    time.sleep(0.5)
    vm.shell_ready()
    assert vm.run("id -u") == "0"


def check_system(vm, scenario):
    checks = {
        "name": ("grep -c '^ID=saphirre$' /etc/os-release", "1"),
        "root is btrfs @": ("findmnt -no FSROOT /", "/@"),
        "home is separate": ("findmnt -no FSROOT /home", "/@home"),
        "language": ("cat /etc/locale.conf", "LANG=de_DE.UTF-8"),
        "keymap": ("grep KEYMAP /etc/vconsole.conf", "KEYMAP=de-latin1" ),
        "time zone": ("readlink /etc/localtime", "../usr/share/zoneinfo/Europe/Berlin"),
        "no live user": ("getent passwd live | wc -l", "0"),
        "no installer": ("ls /usr/bin/saphirre-install* 2>/dev/null | wc -l", "0"),
        "no passwordless sudo": ("ls /etc/sudoers.d", "10-wheel"),
        "root is locked": ("passwd -S root | cut -d' ' -f2", "L"),
        "both kernels": ("ls /boot/vmlinuz-* | xargs -n1 basename | tr '\\n' ' '", "vmlinuz-linux-lts vmlinuz-linux-zen"),
        "running zen": ("uname -r | grep -c zen", "1"),
        "zram": ("swapon --noheadings --show=NAME", "/dev/zram0"),
        "desktop": ("systemctl is-active plasmalogin", "active"),
        "compositor": ("pacman -Qqo /usr/bin/kwin_wayland 2> /dev/null; getcap /usr/bin/kwin_wayland | cut -d' ' -f2", "saphirre-facet\ncap_sys_nice=ep"),
        "package files intact": ("pacman -Qkq 2>/dev/null | head -5", ""),
        "microcode in the boot image": ("for i in /boot/initramfs-*.img; do grep -acE 'kernel/x86/microcode/(GenuineIntel|AuthenticAMD).bin' $i | sed 's/[1-9][0-9]*/yes/'; done | sort -u", "yes"),
        "snapshots are private": ("stat -c %a /.snapshots; findmnt -no OPTIONS /.snapshots | grep -c nosuid,nodev,noexec", "700\n1"),
        "own boot entry": (UEFI_ENTRY if scenario != "bios" else "echo 1", "1"),
        "our key": (f"LC_ALL=C pacman-key --list-keys {OUR_KEY} 2>/dev/null | grep -c '\\[ *full *\\]'", "1"),
        # Eleven parts, and neither the account nor the computer by name.
        "report": (f"runuser -l {USER} -c saphirre-report > /dev/null; f=/home/{USER}/saphirre-report.txt; grep -c '^== \\|^Saphirre 20' $f; grep -ciw 'sam\\|example\\|facet' $f; rm $f", "12\n0"),
        # Docker and others start after this.
        "network at startup": ("timeout 50 systemctl start network-online.target; systemctl is-active network-online.target", "active"),
        "keyring": ("pacman-key --list-keys 2>/dev/null | grep -c archlinux.org | awk '{print ($1 > 10)}'", "1"),
    }
    if scenario == "bios":
        checks["extras without a network"] = ("pacman -Qq saphirre-rices saphirre-pip 2>/dev/null | wc -l; grep -c saphirre-pip /etc/saphirre/bundles.json", "2\n1")
    if scenario == "encrypted":
        checks["encrypted"] = ("lsblk -no TYPE $(findmnt -no SOURCE --nofsroot /)", "crypt")
    bad = []
    for what, (cmd, want) in checks.items():
        got = vm.run(cmd, 60, check=False)
        if what == "keymap":
            ok = got.startswith("KEYMAP=de")
        else:
            ok = got == want
        if not ok:
            bad.append(f"{what}: wanted {want!r}, got {got!r}")
    failed = vm.run("systemctl --failed --no-legend --plain | awk '{print $1}'")
    if failed:
        bad.append(f"failed services: {failed}\n" + vm.run(f"journalctl -b --no-pager -n 15 -u {failed.split()[0]}", check=False))
    for b in bad:
        say(vm.name, "PROBLEM " + b)
    return bad


def snapshot_round_trip(vm_args, vm, scenario):
    """Install a package, break the system, start the automatic snapshot from the boot menu, restore it."""
    vm.run("echo before > /etc/marker; saphirre-snapshot create by hand", 90)
    vm.run("pacman -Q tree && pacman -R --noconfirm tree", 60, check=False)
    out = vm.run("pacman -S --noconfirm tree", 180)
    number = re.search(r"Saved snapshot (\d+)", out)[1]
    listed = vm.run("saphirre-snapshot list")
    assert "by hand" in listed and "before package changes" in listed, listed
    vm.run("which tree; echo after > /etc/marker; rm /usr/bin/kwin_wayland; sync")
    vm.close()
    # Menu: Saphirre OS, backup kernel, Snapshots (folded). Open it and take the newest.
    vm = VM(**vm_args)
    boot_installed(vm, scenario, menu=[("down",), ("down",), ("ret",), ("down",), ("ret",)])
    assert f"saphirre.snapshot={number}" in vm.run("cat /proc/cmdline"), "did not start the newest snapshot"
    assert vm.run("cat /etc/marker") == "before"
    vm.run("test -x /usr/bin/kwin_wayland; test ! -e /usr/bin/tree; touch /etc/can-write")
    # Nothing in here may touch the installed system's boot files.
    refused = vm.run("pacman -S --noconfirm tree 2>&1; touch /boot/x 2>&1", 60, check=False)
    assert "running a snapshot" in refused and vm.run("ls /boot/x /usr/bin/tree 2>/dev/null", check=False) == "", refused
    out = vm.run(f"saphirre-snapshot restore {number}", 120)
    say(vm.name, out.splitlines()[-1])
    # The desktop side has to work in a snapshot too, on its throwaway overlay.
    vm.run("systemctl is-active plasmalogin && timeout 40 sh -c 'until pgrep -f [p]lasma-login-greeter; do sleep 1; done'", 45)
    time.sleep(6)
    vm.shot(SHOTS / f"{vm.name}-3-snapshot.png")
    vm.close()
    vm = VM(**vm_args)
    boot_installed(vm, scenario)
    assert "saphirre.snapshot=" not in vm.run("cat /proc/cmdline")
    assert vm.run("cat /etc/marker") == "before"
    vm.run("test -x /usr/bin/kwin_wayland; test ! -e /etc/can-write; test ! -e /usr/bin/tree")
    assert f"before going back to {number}" in vm.run("saphirre-snapshot list")
    # Not locked, and the boot files on /boot belong to this system again.
    vm.run("pacman -S --noconfirm tree", 180)
    vm.run("for i in /boot/vmlinuz-*; do p=${i##*/vmlinuz-}; m=$(grep -lx $p /usr/lib/modules/*/pkgbase); cmp $i ${m%pkgbase}vmlinuz || exit 1; done")
    return vm


def scenario(name, bundles=(), installed=False):
    if installed:
        return check_installed(name, vm_args(name))
    DISKS.mkdir(exist_ok=True)
    (OUT / f"vm-{name}.log").unlink(missing_ok=True)
    disk = new_disk(DISKS / f"{name}.qcow2")
    args = vm_args(name)
    args["vars_file"].unlink(missing_ok=True)
    spare = new_disk(DISKS / f"{name}-spare.qcow2", "32G")
    # One of them without a network: what comes with the system has to install all the same.
    offline = name == "bios"
    if offline:
        bundles = ("rices", "pip")
    with VM(**(args | {"disks": [disk, spare]}), iso=latest_iso(), net=not offline) as vm:
        boot_live(vm)
        say(name, "live system is up")
        others = make_windows_like(vm) if name == "alongside" else None
        install(vm, name, list(bundles))
        if others:
            assert vm.run("sha256sum < /dev/vda2; sha256sum < /dev/vda1", 60) == others, "the other system's partitions changed"
            say(name, "the other system's partitions are untouched")
    check_installed(name, args)


def start_windows(args):
    """Pick the other system, the last entry in the menu. It is a stand-in that shows PRETEND WINDOWS."""
    VM.current.run("grep -A2 '^/Windows Boot Manager' /boot/EFI/saphirre/limine.conf; sync")
    VM.current.close()
    vm = VM(**args)
    wait_for_menu(vm)
    for k in ("up", "ret"):  # up from the first entry wraps around to the last
        vm.key(k)
    # The firmware says what it starts.
    vm.wait(r'starting Boot\w+ "Windows Boot Manager"', 45)
    say(vm.name, "the other system starts from the menu")


def vm_args(name):
    return dict(name=name, disks=[DISKS / f"{name}.qcow2"], uefi=name != "bios", vars_file=DISKS / f"{name}-vars.fd")


def check_printing(vm):
    """A printer in the network, made with the tool that CUPS brings along for this, has to work without being set up."""
    # CUPS calls everything that this computer announces "localhost", and the pretend printer only listens to its own name.
    # In brackets, or the shell says at some later moment that it has ended.
    vm.run("mkdir -p /tmp/paper; (ippeveprinter -n localhost -k -d /tmp/paper -f application/pdf,image/pwg-raster 'Office printer' > /tmp/printer.log 2>&1 &)")
    vm.run("for i in $(seq 40); do lpstat -e 2>/dev/null | grep -q Office_printer && break; sleep 0.5; done; lpstat -e | grep Office_printer", 30)
    vm.run(f"runuser -u {USER} -- sh -c 'echo Hello paper | lp -d Office_printer'; for i in $(seq 60); do ls /tmp/paper/*.* 2>/dev/null | grep -q . && break; sleep 0.5; done", 45)
    paper = vm.run("sleep 1; ls -s /tmp/paper; tail -3 /tmp/printer.log; kill $(pgrep -x ippeveprinter)", check=False)
    assert ".pdf" in paper or ".ras" in paper or ".pwg" in paper, "nothing was printed: " + paper
    say(vm.name, "printed on a printer in the network")


def check_names(vm):
    """Other computers in the network are found by name, and this one keeps its own."""
    ip = vm.run("ip -4 -o addr show scope global | awk '{ sub(/[/].*/, \"\", $4); print $4; exit }'")
    vm.run(f"(avahi-publish -a -R office-printer.local {ip} > /dev/null 2>&1 &)")
    found = vm.run("for i in $(seq 20); do getent ahostsv4 office-printer.local && break; sleep 0.5; done; kill $(pgrep -x avahi-publish)", 60, check=False)
    assert ip in found, "a name in the network leads nowhere: " + found
    # If something else answers for our name too, Avahi calls the computer facet-2.
    name = vm.run("busctl call org.freedesktop.Avahi / org.freedesktop.Avahi.Server GetHostName")
    assert name == 's "facet"', "the computer has another name in the network: " + name


def check_installed(name, args):
    vm = VM(**args)
    try:
        boot_installed(vm, name)
        say(name, "installed system is up")
        bad = check_system(vm, name)
        if name == "uefi":
            check_printing(vm)
            check_names(vm)
        time.sleep(8)
        vm.shot(SHOTS / f"{name}-2-login.png")
        vm = snapshot_round_trip(args, vm, name)
        say(name, "snapshot saved, booted and restored")
        # Cut the power the moment pacman is done: closing the VM writes nothing to disk.
        vm.run("pacman -R --noconfirm tree", 120)
        vm.close()
        vm = VM(**args)
        boot_installed(vm, name)
        say(name, "starts after a power cut")
        bad += check_system(vm, name)
        if name == "alongside":
            start_windows(args)
        assert not bad, "see the problems above"
    except BaseException:
        try:
            VM.current.shot(SHOTS / f"{name}-failure.png")
        except Exception:
            pass
        raise
    finally:
        VM.current.close()


if __name__ == "__main__":
    failed = []
    names = [a for a in sys.argv[1:] if a != "--installed"]
    for name in names or ["uefi", "bios", "encrypted", "alongside"]:
        try:
            scenario(name, installed="--installed" in sys.argv)
            say(name, "PASS")
        except Exception as e:
            failed.append(name)
            say(name, f"FAIL {type(e).__name__}: {e}")
            if not isinstance(e, (AssertionError, Timeout)):
                traceback.print_exc()
    sys.exit(bool(failed))
