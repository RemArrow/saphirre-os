"""Read the dated pacman databases and the release and security notices."""

import gzip
import io
import json
import re
import shlex
import subprocess
import tarfile
from dataclasses import dataclass
from datetime import date, timedelta
from functools import cache
from http.client import HTTPException
from time import sleep
from urllib.error import HTTPError
from urllib.request import urlopen

ARCHIVE = "https://archive.archlinux.org/repos"
KDE = "https://download.kde.org/stable/plasma/"
NVIDIA = "https://download.nvidia.com/XFree86/Linux-x86_64/"
TRACKER = "https://security.archlinux.org"
PAUSE = 5  # seconds before another try
# A readable core.db alone doesn't mean the day's upload is finished.
REPOS = {
    "core": ("linux-lts", "systemd"),
    "extra": ("linux-zen", "mesa", "qt6-base", "qt6-declarative", "kcoreaddons", "plasma-workspace",
              "plasma-desktop", "kwin", "nvidia-open-dkms", "nvidia-utils"),
    "multilib": ("lib32-mesa", "lib32-nvidia-utils"),
}


class Incomplete(ValueError):
    """A date to skip while walking back from today."""


def parse_date(text):
    if not re.fullmatch(r"[0-9]{4}/[0-9]{2}/[0-9]{2}\n?", text):
        raise ValueError(f"expected YYYY/MM/DD, got {text!r}")
    return date.fromisoformat(text.strip().replace("/", "-"))


def stamp(day):
    return day.isoformat().replace("-", "/")


def fetch(url, tries=4):
    """Slow servers and lost connections get another chance, because nobody watches this."""
    for left in reversed(range(tries)):
        try:
            with urlopen(url, timeout=60) as response:
                if not response.url.startswith("https://"):
                    raise ValueError(f"refusing insecure redirect from {url}")
                return response.read()
        except HTTPError as e:
            if e.code in (404, 410):
                raise Incomplete(f"{url} returned {e.code}") from e
            problem = e
        except (HTTPException, OSError) as e:
            problem = e
        if left:
            print(f"Again — {url}: {problem}")
            sleep(PAUSE)
    raise OSError(f"{url}: {problem}") from problem


@dataclass(frozen=True)
class Package:
    version: str
    groups: tuple = ()
    depends: tuple = ()
    provides: tuple = ()


def dep_name(spec):
    return re.split("[<>=]", spec, maxsplit=1)[0]


def database(data):
    # Read only the desc records. Don't unpack any archive paths onto the host.
    if data.startswith(b"\x1f\x8b"):
        data = gzip.decompress(data)  # also check the trailer on a truncated download
    packages = {}
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:*") as db:
        for item in db:
            if not item.isfile() or not item.name.endswith("/desc"):
                continue
            fields = {}
            for part in db.extractfile(item).read().decode().strip().split("\n\n"):
                key, *values = part.splitlines()
                fields[key] = values
            name, = fields["%NAME%"]
            version, = fields["%VERSION%"]
            if not name or not version or name in packages:
                raise ValueError(f"invalid or duplicate package {name!r}")
            packages[name] = Package(version, tuple(fields.get("%GROUPS%", ())),
                                     tuple(map(dep_name, fields.get("%DEPENDS%", ()))),
                                     tuple(map(dep_name, fields.get("%PROVIDES%", ()))))
    return packages


def snapshot(day):
    packages = {}
    for repo, required in REPOS.items():
        url = f"{ARCHIVE}/{stamp(day)}/{repo}/os/x86_64/{repo}.db"
        data = fetch(url)
        try:
            found = database(data)
        except (tarfile.TarError, OSError, EOFError, KeyError, ValueError) as e:
            raise Incomplete(f"{repo}.db unreadable ({e})") from e
        missing = set(required) - found.keys()
        if missing:
            raise Incomplete(f"{repo}.db missing {', '.join(sorted(missing))}")
        # pacman takes the first matching repository.
        for name, package in found.items():
            packages.setdefault(name, package)
    return packages


def newest(current, today):
    if current > today:
        raise ValueError(f"pin {stamp(current)} is in the future (UTC)")
    old = snapshot(current)
    day = today
    while day > current:
        try:
            return old, day, snapshot(day)
        except Incomplete as e:
            print(f"Skip {stamp(day)} — {e}")
            day -= timedelta(days=1)
    return old, current, old


def facet_version(root):
    source = (root / "facet/CMakeLists.txt").read_text()
    match = re.search(r'^set\(PROJECT_VERSION "([0-9.]+)"\)', source, re.M)
    if not match:
        raise ValueError("cannot identify the KWin version in facet/CMakeLists.txt")
    return match[1]


def upstream(version):
    return version.split(":")[-1].split("-")[0]


def release(version):
    return tuple(map(int, version.split(".")))


def kde_kwin():
    # Arch may still be packaging the latest KDE release. Check the source itself.
    versions = re.findall(r'href=["\']([0-9]+\.[0-9]+\.[0-9]+)/["\']', fetch(KDE).decode())
    if not versions:
        raise ValueError(f"cannot find Plasma releases at {KDE}")
    for version in sorted(versions, key=release, reverse=True):
        if f"kwin-{version}.tar.xz" in fetch(f"{KDE}{version}/").decode():
            return version
    raise ValueError(f"cannot find the KWin release at {KDE}")


def nvidia(root):
    """Our own package of the driver for older cards, and NVIDIA's newest one of the same series."""
    ours = re.search(r"^pkgver=([0-9.]+)$", (root / "packages/nvidia-580xx/PKGBUILD").read_text(), re.M)
    if not ours:
        raise ValueError("cannot read the version of packages/nvidia-580xx")
    series = ours[1].split(".")[0]
    versions = re.findall(rf"href='({series}\.[0-9.]+)/'", fetch(NVIDIA).decode())
    if not versions:
        raise ValueError(f"cannot find drivers at {NVIDIA}")
    return ours[1], max(versions, key=release)


def changes(old, new, facet, kde):
    # Include split packages, even when only their Arch package release changed.
    def libraries(packages):
        return {n for n, p in packages.items()
                if n.startswith("qt6-") or n == "kcoreaddons" or "kf6" in p.groups}

    watched = libraries(old) | libraries(new)
    changed = sorted(n for n in watched if old.get(n) is None or new.get(n) is None
                     or old[n].version != new[n].version)
    names = [n for names in REPOS.values() for n in names]
    for name in names + sorted(set(changed) - set(names)):
        before = old[name].version if name in old else "absent"
        after = new[name].version if name in new else "absent"
        print(f"  {name:25} {before}" + (f" -> {after}" if before != after else " (same)"))
    if changed:
        print("Facet rebuild REQUIRED — Qt or KDE Frameworks changed.")
    else:
        print("Qt and KDE Frameworks unchanged. The release build still compiles Facet.")
    arch = upstream(new["kwin"].version)
    if release(kde) > release(facet) or release(arch) > release(facet):
        print(f"REVIEW KWin fixes — Facet is based on {facet}, KDE has {kde}, Arch has {arch}.")
        print("Check security and serious fixes for backporting. Facet stays frozen.")


def shipped(root, packages):
    """Include live media, all bundles, driver packages and their runtime dependencies."""
    todo = []
    for kind in ("core", "live"):
        for line in (root / f"iso/packages.{kind}").read_text().splitlines():
            todo.extend(line.partition("#")[0].split())
    bundles = root / "packages/saphirre-base/files/usr/share/saphirre/bundles"
    for path in bundles.glob("*.json"):
        todo.extend(json.loads(path.read_text())["packages"])
    source = (root / "crates/system/src/bundle.rs").read_text()
    drivers = re.findall(r'vec!\[("nvidia[^\]]*)\]', source)
    if not drivers:
        raise ValueError("cannot find driver_packages in crates/system/src/bundle.rs")
    for names in drivers:
        todo.extend(json.loads("[" + names + "]"))
    # The local recipes use literal depends arrays, apart from the Qt version bounds.
    for recipe in (root / "packages").glob("*/PKGBUILD"):
        for deps in re.findall(r"^\s*depends=\((.*?)\)\s*$", recipe.read_text(), re.M | re.S):
            todo.extend(map(dep_name, shlex.split(deps, comments=True)))
    providers = {}
    for name, pkg in packages.items():
        for alias in pkg.provides:
            providers.setdefault(alias, []).append(name)
    listed, seen = set(todo), set()
    while todo:
        name = todo.pop()
        if name in seen:
            continue
        seen.add(name)
        if name in packages:
            todo.extend(packages[name].depends)
        else:
            # One that we list ourselves is taken. Otherwise it depends on the hardware, or on what people pick.
            options = providers.get(name, ())
            todo.extend(listed.intersection(options) or options)
    return seen & packages.keys()


@cache
def compare(a, b):
    # Epoch, pkgrel, and versions like 6.12.1.zen1-1 need pacman's ordering.
    return int(subprocess.check_output(["vercmp", a, b], text=True))


def advisories():
    # Open CVEs alone miss the fixes already in Arch but newer than our pin.
    # Tracker groups give the package names and the first fixed builds.
    issues = json.loads(fetch(f"{TRACKER}/issues/vulnerable.json"))
    groups = json.loads(fetch(f"{TRACKER}/all.json"))
    if not isinstance(issues, list) or not isinstance(groups, list) or not groups:
        raise ValueError("unexpected Arch security tracker response")
    by_issue = {}
    for group in groups:
        if not isinstance(group, dict) or not group.get("packages") or not group.get("name"):
            raise ValueError("invalid Arch security group")
        for cve in group.get("issues", []):
            by_issue.setdefault(cve, []).append(group)
    result = {g["name"]: g for g in groups if g.get("fixed") or g.get("status") == "Vulnerable"}
    for issue in issues:
        if not isinstance(issue, dict) or not issue.get("name"):
            raise ValueError("invalid Arch vulnerability")
        if issue.get("packages"):
            result[issue["name"]] = issue
        elif issue["name"] in by_issue:
            for group in by_issue[issue["name"]]:
                result[group["name"]] = group
        else:
            raise ValueError(f"no Arch packages for {issue['name']}, check the tracker")
    return result.values()


def security(old, new, names, facet, groups):
    """Fast-track confirmed fixes. A higher version alone doesn't prove a fix."""
    urgent = False
    count = 0
    for group in groups:
        severity = group.get("severity")
        if not isinstance(group["packages"], list) or not isinstance(severity, str):
            raise ValueError(f"bad packages or severity in {group['name']}")
        fixed = group.get("fixed")
        for name in sorted(names.intersection(group["packages"])):
            before = facet if name == "kwin" else old[name].version
            if fixed and compare(before, fixed) >= 0:
                continue
            after = new[name].version if name in new else "absent"
            if name == "kwin":
                action = "review Facet manually (Arch's kwin is replaced)"
            elif fixed and name in new and compare(after, fixed) >= 0:
                action = f"fixed in {fixed}, candidate has {after}"
                if severity.lower() in ("critical", "high"):
                    urgent = True
            else:
                action = f"no confirmed fix in {after}"
            count += 1
            print(f"  {severity} {group['name']} {name} {before} — {action}")
    if urgent:
        print("URGENT — the candidate carries high or critical security fixes.")
    else:
        print("No urgent date move identified." + (" Review outstanding issues above." if count else ""))
    return urgent
