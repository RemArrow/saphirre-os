#!/usr/bin/env python3
"""Install through the real installer window with keyboard and mouse, then sign in to the desktop.

  tests/vm/gui_test.py [--bundles]     --bundles keeps Gaming and Dev ticked, which downloads several GB
"""
import sys, time
from PIL import Image
from vm import VM, latest_iso, new_disk
from install_test import DISKS, SHOTS, boot_live, say

NAME = "gui"
ACCENT, DANGER, W, H = (0x20, 0x61, 0xE8), (0xFF, 0x97, 0x9D), 1280, 800


def close_to(p, color, by=14):
    return all(abs(a - b) <= by for a, b in zip(p, color))


def find(picture, color):
    """Middle of the bottom right button with this colour, or None."""
    box, minimum = (900, 560, 1140, 745), 300 if color == ACCENT else 40  # the red one is only an outline
    img = Image.open(picture).convert("RGB")
    hits = [(x, y) for y in range(box[1], box[3], 2) for x in range(box[0], box[2], 2) if close_to(img.getpixel((x, y)), color)]
    if len(hits) < minimum:
        return None
    return sum(x for x, _ in hits) // len(hits), sum(y for _, y in hits) // len(hits)


class Gui:
    def __init__(self, vm):
        self.vm, self.n = vm, 0

    def shot(self, what):
        self.n += 1
        return self.vm.shot(SHOTS / f"{NAME}-{self.n:02}-{what}.png")

    def button(self, what, color=ACCENT, timeout=20):
        """Press the coloured button at the bottom right of the window, once it is there."""
        end = time.time() + timeout
        while time.time() < end:
            if at := find(self.vm.shot(SHOTS / f"{NAME}-look.png"), color):
                self.shot(what)
                self.vm.click(*at)
                self.vm.move(60, 400)  # off the button, which changes colour under the mouse
                time.sleep(1)
                return
            time.sleep(0.5)
        raise AssertionError(f"no button to press on: {what} ({self.shot('missing')})")


def main():
    bundles = "--bundles" in sys.argv
    DISKS.mkdir(exist_ok=True)
    disk, efi_vars = new_disk(DISKS / f"{NAME}.qcow2", "60G"), DISKS / f"{NAME}-vars.fd"
    efi_vars.unlink(missing_ok=True)
    args = dict(name=NAME, disks=[disk], vars_file=efi_vars)
    with VM(**args, iso=latest_iso()) as vm:
        boot_live(vm)
        gui = Gui(vm)
        gui.button("welcome", timeout=60)
        gui.button("disk")
        # No click needed: every page puts the keyboard on its first control.
        for text in ("Sam Example", None, None, "correct horse", "correct horse"):
            if text:
                vm.type(text)
            vm.key("tab")
        time.sleep(0.5)
        gui.button("account")
        gui.shot("bundles-before")
        if bundles:
            vm.key("tab"), vm.key("spc")  # console mode, underneath Gaming
            time.sleep(0.5)
        else:
            untick(gui)
        gui.button("software")
        gui.shot("confirm")
        vm.key("spc")
        time.sleep(0.5)
        gui.button("confirmed", DANGER)
        started = time.time()
        while time.time() - started < (1200 if bundles else 420):
            time.sleep(5)
            picture = vm.shot(SHOTS / f"{NAME}-look.png")
            assert Image.open(picture).convert("RGB").resize((1, 1)).getpixel((0, 0))[2] > 15, "the screen went dark during the install"
            if find(picture, ACCENT) or find(picture, DANGER):
                break
        gui.shot("finished")
        done = vm.run("ls /run/saphirre-target; findmnt /run/saphirre-target; journalctl -b --no-pager | grep -i 'saphirre-install.*error' | tail -3", check=False)
        say(NAME, f"installer stopped after {time.time() - started:.0f}s {done}")
        print(vm.run("""mount -o ro,subvol=@ $(blkid -t TYPE=btrfs -o device | head -1) /mnt && cat /mnt/etc/saphirre/bundles.json &&
            ls /mnt/usr/bin/saphirre-rices /mnt/usr/share/plasma/plasmoids; umount /mnt""", 30, check=False))
        if bundles:
            found = vm.run('''mount -o ro,subvol=@ $(blkid -t TYPE=btrfs -o device | head -1) /mnt && cd /mnt &&
                ls usr/bin/{steam,lutris,wine,rustup,podman,go,node,nvim,gamescope,steamos-session-select}; grep '"[a-z-]*": ' etc/saphirre/bundles.json; grep gamemode etc/group; ls var/lib/pacman/local | wc -l; cd /; umount /mnt''', 30)
            print(found)
            assert all(f'"{b}"' in found for b in ("gaming", "console", "dev", "rices")) and ":sam" in found
    with VM(**args) as vm:
        gui = Gui(vm)
        gui.n = 20
        time.sleep(3)
        gui.shot("boot-menu")
        time.sleep(7)
        gui.shot("splash")
        time.sleep(25)
        gui.shot("login")
        vm.type("correct horse\n")
        time.sleep(6)
        gui.shot("desktop-loading")
        time.sleep(24)
        gui.shot("desktop")
    say(NAME, "look at the pictures: out/vm-shots/gui-*.png")


def untick(gui):
    """Clears the two big bundles, keeps Rices and ticks Pip: those come with the system and need no internet."""
    for k in ("spc", "tab", "spc", "tab", "tab", "spc"):
        gui.vm.key(k)
    time.sleep(0.5)


if __name__ == "__main__":
    main()
