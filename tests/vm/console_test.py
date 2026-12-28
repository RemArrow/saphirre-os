#!/usr/bin/env python3
"""Console mode for real: gamescope draws on the machine's display with borrowed graphics, Steam starts, and both ways of changing over work.

  tests/vm/console_test.py [--keep]     --keep leaves the disk for another look (out/vm-disks/console.qcow2)

Uses the disk left by "install_test.py uefi", without changing it. Downloads Steam itself (about 500 MB) from Valve
and signs in nowhere. Needs a graphics card with Vulkan on this computer.
"""
import shlex, subprocess, sys, time
from vm import ROOT, VM
from install_test import DISKS, PASSWORD, SHOTS, USER, boot_installed, say, vm_args

NAME = "console"


def main():
    args = vm_args("uefi") | {"name": NAME}
    disk, efi_vars = DISKS / f"{NAME}.qcow2", DISKS / f"{NAME}-vars.fd"
    disk.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(args["disks"][0]), "-F", "qcow2", str(disk)], check=True)
    efi_vars.write_bytes(args["vars_file"].read_bytes())
    with VM(**(args | {"disks": [disk], "vars_file": efi_vars}), memory=5120, vulkan=True) as vm:
        boot_installed(vm, "uefi")
        shot = lambda what: vm.shot(SHOTS / f"{NAME}-{what}.png")
        user = lambda command, timeout=20, check=True: vm.run(
            f"runuser -u {USER} -- env XDG_RUNTIME_DIR=/run/user/$(id -u {USER}) DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u {USER})/bus bash -c {shlex.quote(command)}", timeout, check)

        def until(what, command, timeout=60):
            end = time.time() + timeout
            while vm.run(command, check=False) != "yes":
                if time.time() > end:
                    shot("failure")
                    print(vm.run(f"tail -c 2500 /home/{USER}/.local/state/saphirre/console.log; journalctl -b --no-pager -n 40", 30, check=False))
                    raise AssertionError(f"waited {timeout}s for: {what}")
                time.sleep(1)

        # Packages that this computer already has don't need the internet.
        vm.run(f"sed -i '1i CacheServer = {vm.serve(ROOT / '.build/cache/pkg')}' /etc/pacman.d/saphirre-mirrorlist")
        # Console mode as last built, instead of the one on the disk.
        newest = max((ROOT / ".build/repo").glob("saphirre-console-*.zst"), key=lambda p: p.stat().st_mtime)
        vm.run(f"cd /usr/share/saphirre/packages && curl -fsSO {vm.serve(newest.parent)}/{newest.name}")
        sets = ROOT / "packages/saphirre-base/files/usr/share/saphirre/bundles"
        for name in ("10-gaming.json", "11-console.json"):
            vm.run(f"curl -fsSo /usr/share/saphirre/bundles/{name} {vm.serve(sets)}/{name}")
        out = vm.run("saphirre-bundle add --noconfirm gaming console 2>&1", 900)
        vm.run("pacman -Qq saphirre-console steam gamescope lutris", check=True)
        assert USER in vm.run("getent group gamemode"), "not in the group that lets games ask for more speed"
        vm.run("pacman -S --noconfirm --needed vulkan-virtio lib32-vulkan-virtio 2>&1", 200)
        say(NAME, "Gaming and console mode installed")

        # This machine's driver can't hand OpenGL pictures to Vulkan, so OpenGL is made to use Vulkan. Real ones can.
        vm.run(f"install -d -o {USER} -g {USER} /home/{USER}/.config /home/{USER}/.config/saphirre; echo MESA_LOADER_DRIVER_OVERRIDE=zink > /home/{USER}/.config/saphirre/console.conf")

        # The same driver can't share semaphores with other programs, and damages its memory instead of saying so
        # (vn_GetSemaphoreFdKHR in Mesa 26.3). Real ones can. This keeps gamescope 3.17.4 from trying.
        off = "\\n".join(f"gamescope.convars.{name}.value = true" for name in ("drm_debug_disable_explicit_sync", "surface_update_force_only_current_surface"))
        vm.run(f"install -d /etc/gamescope/scripts; printf '{off}\\n' > /etc/gamescope/scripts/50-virtual-machine.lua")

        # The desktop first, from the login screen.
        until("the login screen", "pgrep -f saphirre/[l]ogin-window >/dev/null && echo yes")
        time.sleep(8)
        shot("1-login")
        vm.type(PASSWORD + "\n")
        until("the desktop", "pgrep -x plasmashell >/dev/null && echo yes")
        time.sleep(12)
        shot("2-desktop")
        assert vm.run(f"pgrep -u {USER} -fxc '/usr/bin/saphirre-session desktop'") == "1"
        session = f"runuser -u {USER} -- env XDG_RUNTIME_DIR=/run/user/$(id -u {USER}) busctl --user"
        # What each program of the session needs: its share of everything, and what only it has. In MB
        each = 'for p in $(pgrep -u %s); do echo "$(awk \'/^Pss:/{a=$2} /^Private_Dirty/{b=$2} END{printf "%%6.1f %%6.1f", a/1024, b/1024}\' /proc/$p/smaps_rollup) $(cat /proc/$p/comm)"; done 2>/dev/null | sort -rn' % USER
        (SHOTS / f"{NAME}-memory.txt").write_text(vm.run(each, 60, check=False) + "\n")
        # Nothing of ours needs X11. With the first program that does, its helpers come.
        helpers = "/usr/lib/saphirre/(xembedsniproxy|gmenudbusmenuproxy|kaccess)|/usr/bin/xsettingsd"
        assert vm.run(f"pgrep -x Xwayland || pgrep -f '^({helpers})' || true") == "", "Xwayland or its helpers run for nothing"
        user("systemd-run --user --quiet --wait --collect xprop -root")
        until("the helpers for X11", f"[ $(pgrep -u {USER} -cf '^({helpers})') = 4 ] && echo yes")
        # KDE's background services that we have written anew answer in its place.
        for name, path, program in (
            ("org.kde.NightTime", "/org/kde/NightTime/Manager", "/usr/lib/saphirre/knighttimed"),
            ("org.kde.ksystemstats1", "/org/kde/ksystemstats1", "/usr/lib/saphirre/ksystemstats"),
            ("org.kde.ActivityManager", "/ActivityManager/Activities", "/usr/lib/saphirre/kactivitymanagerd"),
            ("org.kde.xembedsniproxy", "/", "/usr/lib/saphirre/xembedsniproxy"),
            ("org.kde.gmenudbusmenuproxy", "/", "/usr/lib/saphirre/gmenudbusmenuproxy"),
            ("org.kde.polkit-kde-authentication-agent-1", "/", "/usr/lib/saphirre/polkit-agent"),
            ("org.kde.ksmserver", "/KSMServer", "/usr/lib/saphirre/ksmserver"),
            ("org.kde.kaccess", "/", "/usr/lib/saphirre/kaccess"),
            ("org.kde.Shutdown", "/Shutdown", "/usr/lib/saphirre/shutdown"),  # started by this call
            # The bus starts these four with this call, too.
            ("org.kde.kpasswdserver6", "/modules/kpasswdserver", "/usr/lib/saphirre/kiod"),
            ("org.kde.kssld6", "/modules/kssld", "/usr/lib/saphirre/kiod"),
            ("org.kde.kioexecd6", "/modules/kioexecd", "/usr/lib/saphirre/kiod"),
            ("org.kde.kmtpd5", "/modules/kmtpd", "/usr/lib/saphirre/guests"),
            ("org.kde.kded6", "/kded", "/usr/lib/saphirre/modules"),
            ("org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher", "/usr/lib/saphirre/modules"),
            ("org.kde.kwalletd6", "/modules/kwalletd6", "/usr/lib/saphirre/wallet"),
            ("org.freedesktop.secrets", "/org/freedesktop/secrets", "/usr/lib/saphirre/wallet"),
            ("org.kde.baloo", "/", "/usr/lib/saphirre/search"),
            ("org.kde.krunner", "/App", "/usr/lib/saphirre/krunner"),
            ("org.kde.KWinWrapper", "/", "/usr/bin/kwin_wayland_wrapper"),
            ("org.freedesktop.impl.portal.desktop.saphirre", "/org/freedesktop/portal/desktop", "/usr/lib/saphirre/portal"),
        ):
            vm.run(f"{session} call {name} {path} org.freedesktop.DBus.Peer Ping")
            pid = vm.run(f"{session} status {name} | sed -n 's/^PID=//p'")
            assert vm.run(f"readlink /proc/{pid}/exe") == program, f"another program answers for {name}"
        # The system's bus starts these as root, each with a unit that leaves it little else.
        for name in ("org.kde.ksysguard.processlisthelper", "org.kde.kcontrol.kcmplasmalogin", "org.kde.fontinst"):
            vm.run(f"busctl --system call {name} / org.freedesktop.DBus.Peer Ping")
            pid = vm.run(f"busctl --system status {name} | sed -n 's/^PID=//p'")
            assert vm.run(f"readlink /proc/{pid}/exe") == "/usr/lib/saphirre/root-helpers", f"another program answers for {name}"
        assert "cap_perfmon=ep" in vm.run("getcap /usr/lib/saphirre/gpu-counters"), "nobody can read the counters of Intel's cards"
        # The splash screen ends when everybody has said that they are ready, and otherwise only after half a minute.
        # systemd forgets a unit's times soon after its end, but the journal has them.
        lines = vm.run("LC_ALL=C journalctl -b --no-pager -o short-monotonic USER_UNIT=plasma-ksplash.service | grep -E ' (Starting|Finished) '").splitlines()
        assert len(lines) == 2, f"the splash screen didn't start and end once: {lines}"
        started, ended = (float(line.strip("[ ").split("]")[0]) for line in lines)
        assert 0 < ended - started < 25, f"the splash screen was there for {ended - started} seconds: {lines}"
        say(NAME, f"the splash screen was there for {ended - started:.1f} seconds")
        # The compositor tells our portal which windows there are, and KDE's portal only runs for a window of its own.
        windows = vm.run(f"{session} call org.freedesktop.impl.portal.desktop.saphirre /org/freedesktop/portal/desktop org.freedesktop.impl.portal.Background GetAppState")
        assert windows.startswith("a{sv}"), windows
        vm.run(f"{session} get-property org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop org.freedesktop.portal.FileChooser version")
        assert vm.run("pgrep -f ^/usr/lib/xdg-desktop-portal-kde || true") == "", "KDE's portal runs for nothing"
        assert vm.run("pgrep -f ^/usr/lib/xdg-desktop-portal-gtk || true") == "", "GTK's portal runs for nothing"
        loaded = vm.run(f"{session} call org.kde.kded6 /kded org.kde.kded6 loadedModules")
        missing = [m for m in ("appmenu", "audioshortcutsservice", "bluedevil", "gtkconfig", "ktimezoned", "networkmanagement", "statusnotifierwatcher") if f'"{m}"' not in loaded]
        assert not missing, f"{missing} don't run: {loaded}"
        assert vm.run("pgrep -x kded6 || true") == "", "KDE's daemon runs, too"
        # If it ends unexpectedly, it has to come back, and the tray with it.
        old = vm.run("pgrep -f ^/usr/lib/saphirre/modules")
        vm.run(f"kill -s KILL {old}")
        tray = f"{session} status org.kde.StatusNotifierWatcher 2>/dev/null | sed -n 's/^PID=//p'"
        until("the tray after a crash", f"p=$({tray}); [ -n \"$p\" ] && [ $p != {old} ] && readlink /proc/$p/exe | grep -qx /usr/lib/saphirre/modules && echo yes")
        vm.run(f"{session} call org.kde.StatusNotifierWatcher /StatusNotifierWatcher org.freedesktop.DBus.Peer Ping")
        # The login has made a wallet and opened it. Nobody has to think of a password for it.
        wallet = f"{session} call org.kde.kwalletd6 /modules/kwalletd6 org.kde.KWallet"
        assert vm.run(f"{wallet} networkWallet") == 's "kdewallet"', "no wallet"
        locked = "org.freedesktop.secrets /org/freedesktop/secrets/collection/kdewallet org.freedesktop.Secret.Collection Locked"
        assert vm.run(f"{session} get-property {locked}") == "b false", "the wallet is locked"
        assert "--pam-login" in vm.run("tr '\\0' ' ' < /proc/$(pgrep -f ^/usr/lib/saphirre/wallet)/cmdline"), "the login hasn't started the wallet"
        assert vm.run("pgrep -x 'ksecretd|kwalletd6' || true") == "", "KDE's wallet runs, too"
        assert vm.run("pgrep startplasma || true") == "", "KDE's programs start the desktop, too"
        # Programs stay when the compositor crashes, and find the next one. The panel doesn't want to, and systemd starts it again.
        user("systemd-run --user --quiet --collect --unit=stays konsole")
        until("a window", "pgrep -x konsole >/dev/null && echo yes")
        time.sleep(3)
        stays, panel = vm.run("pgrep -x konsole"), vm.run("pgrep -x plasmashell")
        old = vm.run("pgrep -x kwin_wayland")
        vm.run(f"kill -s KILL {old}")
        until("the next compositor", f"p=$(pgrep -x kwin_wayland); [ -n \"$p\" ] && [ $p != {old} ] && echo yes")
        until("the next panel", f"p=$(pgrep -x plasmashell); [ -n \"$p\" ] && [ $p != {panel} ] && echo yes")
        time.sleep(8)
        shot("2-after-a-crash")
        assert vm.run("pgrep -x konsole", check=False) == stays, "programs are gone after a crash of the compositor"
        user("systemctl --user stop stays")
        say(NAME, "ok: the desktop survives a crash of the compositor")
        # What needs an administrator asks for the password, in a window that gets the keyboard. The first one is wrong.
        user("systemd-run --user --quiet --collect bash -c 'pkexec id -un > /tmp/asked 2>&1'")
        until("the window for the password", "pgrep -f ^/usr/lib/saphirre/polkit-window >/dev/null && echo yes")
        time.sleep(4)
        vm.type("no" + PASSWORD + "\n")
        time.sleep(5)
        shot("2-password")
        vm.type(PASSWORD + "\n")
        until("an administrator", "[ \"$(cat /tmp/asked)\" = root ] && echo yes", 20)
        until("no window any more", "pgrep -f ^/usr/lib/saphirre/polkit-window >/dev/null || echo yes")
        say(NAME, "ok: asking for the password")
        # Programs that take part in the session are there again after the next login. That needs X11's protocol.
        user("systemd-run --user --quiet --collect env QT_QPA_PLATFORM=xcb dolphin")
        server = f"{session} call org.kde.ksmserver /KSMServer org.kde.KSMServerInterface"
        until("Dolphin to join the session", f"{server} saveCurrentSession >/dev/null; grep -q '^program.*dolphin' /home/{USER}/.config/ksmserverrc && echo yes")

        # What people do before Steam: Windows programs, and the tools that make games faster.
        vm.run("modprobe ntsync")  # loaded at every start from now on
        games = {
            "Windows programs": ("wine cmd /c ver 2>/dev/null", "Microsoft Windows"),
            "Windows programs made with .NET": ("ls /usr/share/wine/mono /usr/share/wine/gecko", "wine-mono"),
            "quick waiting for Windows games": ("test -w /dev/ntsync && echo yes", "yes"),
            "game mode": ("gamemoderun sleep 4 & sleep 2; gamemoded -s", "is active"),
            "performance display": ("mangohud --version", "0."),
            "Lutris": ("lutris --version", "lutris-"),
            "Proton outside of Steam": ("command -v umu-run && umu-run --help >/dev/null && echo starts", "starts"),
            "32-bit graphics drivers": ("ls /usr/lib32/libvulkan_{radeon,intel,nouveau}.so | wc -l", "3"),
        }
        for what, (command, want) in games.items():
            out = user(f"systemd-run --user --quiet --collect --wait --pipe bash -c \"{command}\"", 240, check=False)
            assert want in out, f"{what}: {out}"
            say(NAME, f"ok: {what}")

        # Over to console mode through the window that asks.
        user("systemd-run --user --quiet --collect saphirre-session ask")
        time.sleep(4)
        shot("3-question")
        vm.key("ret")
        until("the desktop to close", "pgrep -x plasmashell >/dev/null || echo yes")
        until("gamescope", "pgrep -x 'gamescope(-wl)?' >/dev/null && echo yes")
        assert "KDE_FULL_SESSION" not in vm.run(f"{session.replace('busctl', 'systemctl')} show-environment"), "the desktop's variables stay"
        say(NAME, "changed over to console mode, without logging in again")
        until("Steam's window", "pgrep -f steamwebhelper >/dev/null && echo yes", 600)
        time.sleep(45)
        shot("4-steam")
        if vm.run("pgrep -x 'gamescope(-wl)?' >/dev/null && echo yes", check=False) != "yes":
            print(vm.run(f"tail -c 2500 /home/{USER}/.local/state/saphirre/console.log; coredumpctl --no-pager list; coredumpctl --no-pager info -1 | head -n 40", 60, check=False))
            raise AssertionError("console mode ended by itself")
        print(vm.run(f"grep -aiE 'error|warn|selecting|mode' /home/{USER}/.local/state/saphirre/console.log | head -30", check=False))

        # Steam's "Switch to Desktop".
        user("steamos-session-select plasma", 60)
        until("Steam to close", "pgrep -x 'gamescope(-wl)?' >/dev/null || echo yes", 60)
        until("the desktop again", "pgrep -x plasmashell >/dev/null && echo yes")
        time.sleep(12)
        shot("5-desktop-again")
        assert vm.run(f"loginctl list-sessions --no-legend | grep -c ' {USER} .*seat0'") == "1", "logged in a second time"
        units = session.replace("busctl", "systemctl")
        until("Dolphin again", f"{units} list-units --no-legend 'app-org.kde.dolphin@*' | grep -q running && echo yes")
        say(NAME, "back on the desktop")

        # Without the graphics driver console mode can't work. People must not end up in front of a black screen.
        vm.run("mkdir /root/icd; mv /usr/share/vulkan/icd.d/virtio* /root/icd/")
        # Giving up can take less than a second, so a look now and then could miss the time without a desktop.
        before = vm.run("pgrep -x plasmashell")
        user("saphirre-session switch console")
        until("the desktop to close again", f"[[ $(pgrep -x plasmashell) != {shlex.quote(before)} ]] && echo yes")
        until("the desktop after giving up", "pgrep -x plasmashell >/dev/null && echo yes", 90)
        time.sleep(14)
        shot("6-gave-up")
        say(NAME, "broken console mode ends on the desktop")
        user("busctl --user call org.kde.Shutdown /Shutdown org.kde.Shutdown logout")
        until("the login screen after logging out", "pgrep -f saphirre/[l]ogin-window >/dev/null && echo yes")
        failed = vm.run("systemctl --failed --no-legend --plain | awk '{print $1}'; coredumpctl --no-legend 2>/dev/null | tail -5", check=False)
        say(NAME, f"left over: {failed or 'nothing failed'}")
        vm.run("sync")
    if "--keep" not in sys.argv:
        disk.unlink()
    say(NAME, "PASS")


if __name__ == "__main__":
    main()
