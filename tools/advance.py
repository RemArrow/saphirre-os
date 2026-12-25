"""Move the pinned date of Arch forward. Started by tools/advance.sh, explained in docs/RELEASING.md."""

import argparse
import fcntl
import shutil
import subprocess
import sys
import time
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from urllib.request import urlopen

import arch_snapshot as arch

ROOT = Path(__file__).resolve().parents[1]
RELEASES = "https://github.com/RemArrow/saphirre-os/releases/download"


@dataclass
class Step:
    name: str
    command: list
    why: str  # what it means when this fails


# In this order: the image has to exist before the checks that look into it, and the slowest come last.
STEPS = [
    Step("builder", ["tools/setup-builder.sh"], "The build environment could not move to the new date. Often just the network: try again."),
    Step("facet-needs", ["tools/facet.sh", "deps"], "What Facet is built with is not there on this date."),
    Step("packages", ["tools/build-packages.sh"], "Something of ours no longer compiles. If it is Facet, look for the change in Qt or Frameworks."),
    Step("sign", ["tools/repo.sh", "build"], "Our packages could not be signed. Is the key here?"),
    Step("signatures", ["tools/repo.sh", "check", "out/packages-DAY"], "pacman would refuse our packages."),
    Step("image", ["tools/build-iso.sh", "--release"], "Arch's packages for this date don't go together. Usually fixed by a later date."),
    Step("quick-checks", ["tools/check.sh"], "A unit test or a check of our own files fails."),
    Step("software-sets", ["tools/check-packages.sh"], "A software set or graphics driver can't be installed. Was a package renamed? Or one of our programs doesn't find a library, because it was not built again."),
    Step("nvidia", ["tools/check-nvidia.sh"], "NVIDIA's driver does not compile for one of the kernels. Wait for a later date."),
    Step("facet-tests", ["tools/facet.sh", "test"], "KWin's own tests fail with the new libraries."),
    Step("facet-compare", ["tests/facet/compare.sh"], "A piece in Rust no longer does the same as the original."),
    Step("machines", ["tests/vm/all.sh", "--bundles"], "Installing, starting, updating or using the system fails in a virtual machine. Pictures: out/vm-shots."),
]


def run(steps, logs, day="", root=ROOT):
    """Runs the steps in order. Returns the one that failed, or None."""
    logs.mkdir(parents=True, exist_ok=True)
    for number, step in enumerate(steps, 1):
        log, started = logs / f"{number:02}-{step.name}.log", time.time()
        print(f"{number:2}/{len(steps)} {step.name:14}", end=" ")
        with log.open("wb") as out:
            command = [part.replace("DAY", day.replace("/", ".")) for part in step.command]
            code = subprocess.run(command, cwd=root, stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT).returncode
        minutes = (time.time() - started) / 60
        print(f"{'ok' if code == 0 else 'FAILED'}, {minutes:.0f} min")
        if code:
            tail = log.read_text(errors="replace").splitlines()[-15:]
            print(f"\n{step.why}\nThe end of {log}:\n  " + "\n  ".join(tail))
            return step
    return None


class Pin:
    """The date in iso/snapshot and the packages that belong to it. Goes back unless told to stay."""

    def __init__(self, root, day):
        self.file, self.repo = root / "iso/snapshot", root / ".build/repo"
        self.saved = root / ".build/repo-before-move"
        self.day, self.stays = day, False

    def __enter__(self):
        self.before = self.file.read_text()
        shutil.rmtree(self.saved, ignore_errors=True)
        if self.repo.exists():
            shutil.copytree(self.repo, self.saved, symlinks=True)
        self.file.write_text(self.day + "\n")
        return self

    def __exit__(self, *_):
        if not self.stays:
            self.file.write_text(self.before)
            if self.saved.exists():
                shutil.rmtree(self.repo, ignore_errors=True)
                self.saved.rename(self.repo)
        shutil.rmtree(self.saved, ignore_errors=True)


def git(*args):
    return subprocess.check_output(["git", "-C", ROOT, *args], text=True).strip()


def ready_to_move():
    if git("status", "--porcelain"):
        sys.exit("There are changes that are not committed. A tested date has to belong to one commit.")
    free = shutil.disk_usage(ROOT).free / 1e9
    if free < 25:
        sys.exit(f"Only {free:.0f} GB free. Building and testing needs about 25.")


def move(day):
    with Pin(ROOT, day) as pin:
        failed = run(STEPS, ROOT / "out/advance", day)
        pin.stays = not failed
    if failed:
        sys.exit(f"\nNothing moved. iso/snapshot is back at {pin.before.strip()}, and nobody got anything of this.\n"
                 "Before you build for the old date again, run tools/setup-builder.sh.")
    git("commit", "-q", "-m", f"Arch of {day}: everything builds and passes", "iso/snapshot")
    print(f"\n{day} works. It is committed, but nobody gets it yet. Look at out/vm-shots, then run: tools/advance.sh --publish")


def there(url):
    try:
        with urlopen(url, timeout=30) as answer:
            return answer.status == 200
    except OSError:
        return False


def order(stamp):
    """2026/12/16 < 2026/12/16-2 < 2026/12/16-10 < 2026/12/17, like Stamp in crates/system/src/channel.rs."""
    day, _, again = stamp.partition("-")
    return arch.parse_date(day), int(again or 1)


def publish(day):
    """Our packages first, and the date last: whoever sees the date has to find the packages."""
    ready_to_move()
    tested = (ROOT / "iso/snapshot").read_text().strip()
    day = day or tested
    if order(day)[0] != order(tested)[0]:
        sys.exit(f"Only {tested} was tested.")
    channel = ROOT / "channel/stable"
    if order(channel.read_text().strip()) >= order(day):
        sys.exit(f"Systems already get {channel.read_text().strip()}. For new packages on the same date, see docs/RELEASING.md.")
    if git("branch", "--show-current") != "main":
        sys.exit("Publish from the main branch.")
    release = "packages-" + day.replace("/", ".")
    address = f"{RELEASES}/{release}/saphirre.db.sig"
    if not there(address):
        git("push", "-q", "origin", "main")  # the release names the commit it was built from
        subprocess.run([ROOT / "tools/repo.sh", "publish", ROOT / "out" / release, "--yes"], check=True)
    for _ in range(20):
        if there(address):
            break
        time.sleep(3)
    else:
        sys.exit(f"The packages were uploaded, but can't be downloaded without logging in: {address}\nIs the project public? The date was not moved.")
    channel.write_text(day + "\n")
    git("commit", "-q", "-m", f"Everyone gets Arch of {day}", "channel/stable")
    git("push", "-q", "origin", "main")
    # The next update test starts from what people have now.
    disks = ROOT / "out/vm-disks"
    for end in (".qcow2", "-vars.fd"):
        subprocess.run(["cp", "--reflink=auto", disks / f"uefi{end}", disks / f"published{end}"], check=True)
    (disks / "published.date").write_text(day + "\n")
    print(f"Published. Systems move to {day} with their next update.")


def main():
    p = argparse.ArgumentParser(prog="tools/advance.sh", description="Move Saphirre to a newer day of Arch, if everything still works there.")
    p.add_argument("--dry-run", action="store_true", help="only show what would change and what would be done")
    p.add_argument("--security", action="store_true", help="only show whether an update for a security problem waits for us")
    p.add_argument("--publish", nargs="?", const="", metavar="DATE-2", help="put the tested date online, or newer packages of ours for it")
    p.add_argument("--to", metavar="YYYY/MM/DD", help="this date instead of the newest complete one")
    args = p.parse_args()
    if args.publish is not None:
        if args.dry_run or args.security or args.to:
            p.error("--publish goes alone")
        return publish(args.publish)

    now = datetime.now(timezone.utc).date()
    current = arch.parse_date((ROOT / "iso/snapshot").read_text())
    last = arch.parse_date(args.to) if args.to else now
    if not current <= last <= now:
        p.error(f"--to has to be between {arch.stamp(current)} and today")
    old, day, new = arch.newest(current, last)
    facet = arch.facet_version(ROOT)
    print(f"Now {arch.stamp(current)}, newest complete day {arch.stamp(day)}\n")
    if not args.security:
        arch.changes(old, new, facet, arch.kde_kwin())
        ours, theirs = arch.nvidia(ROOT)
        if ours != theirs:
            print(f"UPDATE packages/nvidia-580xx, the driver for older cards: {ours} -> {theirs}. It often fixes security problems.")
        print()
    print("Security, from Arch's tracker:")
    urgent = arch.security(old, new, arch.shipped(ROOT, old), facet, arch.advisories())
    if args.security:
        # For scripts: 10 means don't wait for the weekly move.
        return 10 if urgent else 0
    if day == current:
        print("\nThere is no newer day.")
        return 0
    if args.dry_run:
        print("\nWould do:")
        for number, step in enumerate(STEPS, 1):
            print(f"{number:2} {' '.join(step.command)}")
        print("   commit iso/snapshot. If anything fails, everything goes back.")
        return 0
    ready_to_move()
    (ROOT / ".build").mkdir(exist_ok=True)
    with (ROOT / ".build/advance.lock").open("w") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            sys.exit("A move is already running.")
        print()
        move(arch.stamp(day))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError) as e:
        sys.exit(f"error: {e}")
