#!/usr/bin/env python3
"""Fall asleep and wake up, the way laptops do all day: from the menu, by closing the lid, and in both kinds of sleep.
And set the brightness.

  tests/vm/sleep_test.py [--keep]     --keep leaves the disk for another look (out/vm-disks/sleep.qcow2)

Uses the disk left by "install_test.py uefi", without changing it. Afterwards the lock screen has to be there, the
password has to open it, and windows, network and everything else have to go on as if nothing had happened.
"""
import shlex, subprocess, sys, tempfile, time
from pathlib import Path
from PIL import Image, ImageChops, ImageStat
from vm import Timeout, VM
from install_test import DISKS, PASSWORD, SHOTS, USER, boot_installed, say, vm_args

NAME = "sleep"
TYPED = f"/home/{USER}/typed"
HERE = Path(__file__).resolve().parent


def brightness(picture):
    return ImageStat.Stat(Image.open(picture).convert("L")).mean[0]


def difference(a, b):
    """How much of the screen looks different, without the bar with the clock."""
    a, b = (Image.open(p).convert("L").crop((0, 0, 1280, 720)) for p in (a, b))
    changed = ImageChops.difference(a, b).point(lambda v: 255 if v > 24 else 0)
    return ImageStat.Stat(changed).mean[0] / 255


def main():
    args = vm_args("uefi") | {"name": NAME}
    disk, efi_vars = DISKS / f"{NAME}.qcow2", DISKS / f"{NAME}-vars.fd"
    disk.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(args["disks"][0]), "-F", "qcow2", str(disk)], check=True)
    efi_vars.write_bytes(args["vars_file"].read_bytes())
    tools = Path(tempfile.mkdtemp(prefix="saphirre-laptop-"))
    subprocess.run(["gcc", "-O2", "-Wall", "-static", "-o", str(tools / "laptop"), str(HERE / "laptop.c")], check=True)
    with VM(**(args | {"disks": [disk], "vars_file": efi_vars}), sleep=True) as vm:
        boot_installed(vm, "uefi")
        shot = lambda what: vm.shot(SHOTS / f"{NAME}-{what}.png")
        user = lambda command, timeout=20, check=True: vm.run(
            f"runuser -u {USER} -- env XDG_RUNTIME_DIR=/run/user/$(id -u {USER}) DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u {USER})/bus bash -c {shlex.quote(command)}", timeout, check)

        def until(what, command, timeout=40):
            end = time.time() + timeout
            while vm.run(command, check=False) != "yes":
                if time.time() > end:
                    shot("failure")
                    print(vm.run("journalctl -b --no-pager -n 60", 30, check=False))
                    raise AssertionError(f"waited {timeout}s for: {what}")
                time.sleep(0.5)

        # Virtual machines don't sleep by themselves, and their display counts as one outside of the laptop.
        vm.run(f"""install -d -o {USER} -g {USER} /home/{USER}/.config
printf '[AC][SuspendAndShutdown]\\nLidAction=1\\nInhibitLidActionWhenExternalMonitorPresent=false\\n' > /home/{USER}/.config/powerdevilrc
chown {USER}: /home/{USER}/.config/powerdevilrc
curl -fsSo /run/laptop {vm.serve(tools)}/laptop; chmod 755 /run/laptop; modprobe -a uinput uleds
systemd-run --quiet --unit=laptop /run/laptop; sleep 1; systemctl restart upower""")
        has_lid = "busctl get-property org.freedesktop.UPower /org/freedesktop/UPower org.freedesktop.UPower LidIsPresent"
        assert vm.run(has_lid) == "b true", "nobody sees the lid"

        until("the login screen", "pgrep -f saphirre/[l]ogin-window >/dev/null && echo yes", 60)
        time.sleep(8)
        vm.type(PASSWORD + "\n")
        until("the desktop", "pgrep -x plasmashell >/dev/null && echo yes", 60)
        time.sleep(12)
        user(f"systemd-run --user --quiet --collect --unit=typed konsole -e bash -c 'while read -r line; do echo \"$line\" >> {TYPED}; done'")
        time.sleep(5)
        vm.type("before\n")
        until("the window to hear the keyboard", f"grep -qx before {TYPED} && echo yes")
        before = shot("1-before")
        programs = "for p in kwin_wayland plasmashell konsole pipewire wireplumber modules; do echo $p $(pgrep -x $p | head -1); done"
        running = vm.run(programs)
        assert all(len(line.split()) == 2 for line in running.splitlines()), running
        # Sound has to go on while the computer is busy.
        assert vm.run("ps -L -o cls= -p $(pgrep -x pipewire | head -1) | grep -c 'FF\\|RR'") != "0", "sound has no priority"
        # As KDE's power service does it: through polkit to our helper, which root starts and which may do nothing else.
        words = "0 0 0 1 0 0 0 20 " + " ".join(f"0 {ord(c)}" for c in "brightness") + " 0 0 0 2 0 0 0 0 120"
        user("systemd-run --user --quiet --wait --collect busctl call org.kde.powerdevil.backlighthelper / org.kde.kf6auth performAction 'saya{sv}aya{sh}' "
             f"org.kde.powerdevil.backlighthelper.setbrightness 0 0 {len(words.split())} {words} 0")
        lamp = vm.run("cat /sys/class/leds/lcd-backlight/brightness; readlink /proc/$(systemctl show -P MainPID saphirre-power@backlighthelper)/exe", check=False)
        if lamp.split() != ["120", "/usr/lib/saphirre/power-helper"]:
            print(vm.run("journalctl -b --no-pager -n 60", 30, check=False))
            raise AssertionError(f"the brightness and who set it: {lamp}")
        kinds = vm.run("cat /sys/power/mem_sleep").replace("[", "").replace("]", "").split()
        assert {"s2idle", "deep"} <= set(kinds), kinds
        slept = 0

        def answers():
            """The serial port loses letters while the computer wakes up."""
            for attempt in range(40):
                vm.send("\x03\n")
                time.sleep(0.5)
                vm.buffer = ""
                vm.send(f"echo awa''ke-{attempt}\n")
                try:
                    vm.wait(f"awake-{attempt}\n", 1.5)
                    return
                except Timeout:
                    pass
            shot("failure")
            raise AssertionError("it doesn't wake up")

        def helped():
            return int(vm.run("journalctl -b -o cat -u saphirre-power@wakeupsourcehelper | grep -c ^Started || true"))

        def sleep(what, kind, start, wake=lambda: None):
            nonlocal slept
            starts = helped()
            word = what.replace(" ", "")  # no hyphen: on a German keyboard it is elsewhere
            vm.run(f"echo {kind} > /sys/power/mem_sleep")
            vm.send(f"{start}\n")
            if kind == "deep":
                end = time.time() + 30
                while vm.qmp("query-status")["status"] != "suspended":
                    if time.time() > end:
                        shot("failure")
                        print(vm.run("journalctl -b --no-pager -n 60", 30, check=False))
                        raise AssertionError(f"{what}: it doesn't fall asleep")
                    time.sleep(0.2)
                time.sleep(2)
                vm.qmp("system_wakeup")
            else:
                # From outside, light sleep looks like any other pause. The power button ends it.
                time.sleep(10)
                vm.qmp("system_powerdown")
            woken = time.time()
            answers()
            wake()
            slept += 1
            until(f"{what}: the computer to wake up", f"[ $(cat /sys/power/suspend_stats/success) = {slept} ] && echo yes", 60)
            until(f"{what}: the lock screen", "pgrep -f '[k]screenlocker_greet|saphirre/[l]ock-window' >/dev/null && echo yes")
            print(f"{what}: lock screen after {time.time() - woken:.0f} s")
            time.sleep(5)
            vm.move(300 + slept, 300)  # shows where the password goes
            time.sleep(2)
            locked = shot(f"{word}-2-locked")
            if brightness(locked) < 3:
                print(vm.run("journalctl -b --no-pager -n 80 -o short-monotonic", 30, check=False))
                raise AssertionError(f"{what}: the screen stays dark")
            assert difference(before, locked) > 0.02, f"{what}: the desktop is there without a password"
            vm.type(PASSWORD + "\n")
            until(f"{what}: the password to open it", "pgrep -f '[k]screenlocker_greet|saphirre/[l]ock-window' >/dev/null || echo yes")
            time.sleep(3)
            vm.type(f"{word}\n")
            until(f"{what}: the window to hear the keyboard", f"grep -qx {word} {TYPED} && echo yes")
            vm.run(f": > {TYPED}")
            after = shot(f"{word}-3-after")
            assert vm.run(programs) == running, f"{what}: something started again: {vm.run(programs)} instead of {running}"
            changed = difference(before, after)
            assert changed < 0.05, f"{what}: {changed:.0%} of the screen looks different"
            until(f"{what}: the network", "[ \"$(nmcli -t -f CONNECTIVITY general)\" != none ] && ip -4 addr show scope global | grep -q inet && echo yes")
            # KDE's power service only has a part in it if the lid closes: systemctl goes straight to systemd.
            starts = helped() - starts
            assert starts == what.startswith("lid"), f"{what}: KDE's power service started our helper {starts} times"
            say(NAME, f"ok: {what}")

        sleep("deep", "deep", "systemctl suspend")
        sleep("light", "s2idle", "systemctl suspend")
        sleep("lid", "deep", "systemctl kill -s USR1 laptop", lambda: vm.run("systemctl kill -s USR2 laptop", 60))
        sleep("lid light", "s2idle", "systemctl kill -s USR1 laptop", lambda: vm.run("systemctl kill -s USR2 laptop", 60))
        for again in range(3):
            sleep(f"again {again + 1}", "deep", "systemctl suspend")
        failed = vm.run("systemctl --failed --no-legend --plain | awk '{print $1}'; coredumpctl --no-legend 2>/dev/null | tail -5", check=False)
        assert not failed, failed
        print(vm.run("journalctl -b -p warning --no-pager -o cat | sort | uniq -c | sort -rn | head -25", 30, check=False))
        vm.run("sync")
    if "--keep" not in sys.argv:
        disk.unlink()
    say(NAME, "PASS")


if __name__ == "__main__":
    main()
