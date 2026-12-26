#!/usr/bin/env python3
"""tools/advance.sh without a network: reading Arch's lists, judging security problems, and putting everything back."""
import contextlib, io, sys, tarfile, tempfile, unittest
from datetime import date
from http.client import IncompleteRead
from pathlib import Path
from unittest import mock
from urllib.error import HTTPError

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import advance, arch_snapshot as arch


def db(packages):
    out = io.BytesIO()
    with tarfile.open(fileobj=out, mode="w:gz") as t:
        for name, (version, extra) in packages.items():
            data = f"%NAME%\n{name}\n\n%VERSION%\n{version}\n\n{extra}".encode()
            info = tarfile.TarInfo(f"{name}-{version}/desc")
            info.size = len(data)
            t.addfile(info, io.BytesIO(data))
    return out.getvalue()


def repos(version="1-1", without=()):
    return {r: db({n: (version, "") for n in names if n not in without}) for r, names in arch.REPOS.items()}


def quiet(f, *args):
    with contextlib.redirect_stdout(io.StringIO()) as out:
        return f(*args), out.getvalue()


class Lists(unittest.TestCase):
    def test_reads_what_pacman_reads(self):
        found = arch.database(db({"a": ("1:2-3", "%DEPENDS%\nb>=2\nlibc.so=6-64\n\n%PROVIDES%\nx=1\n\n%GROUPS%\nkf6\n")}))
        self.assertEqual(found["a"], arch.Package("1:2-3", ("kf6",), ("b", "libc.so"), ("x",)))

    def test_a_download_that_stopped_is_noticed(self):
        with self.assertRaises((EOFError, OSError, tarfile.TarError)):
            arch.database(db({"a": ("1-1", "x" * 5000)})[:-20])

    def test_a_slow_server_gets_another_chance(self):
        class Answer(io.BytesIO):
            url = "https://example.org/x"

        def server(*answers):
            return mock.patch.object(arch, "urlopen", side_effect=answers)

        missing = HTTPError("https://example.org/x", 404, "Not Found", {}, None)
        with mock.patch.object(arch, "sleep"):
            with server(TimeoutError(), IncompleteRead(b""), HTTPError("https://example.org/x", 503, "Busy", {}, None), Answer(b"yes")):
                self.assertEqual(quiet(arch.fetch, Answer.url)[0], b"yes")
            with server(*[TimeoutError()] * 4) as asked:
                self.assertRaises(OSError, quiet, arch.fetch, Answer.url)
                self.assertEqual(asked.call_count, 4)
            # What isn't there won't come by asking again.
            with server(missing) as asked:
                self.assertRaises(arch.Incomplete, arch.fetch, Answer.url)
                self.assertEqual(asked.call_count, 1)

    def test_dates_are_checked(self):
        self.assertEqual(arch.stamp(arch.parse_date("2026/12/16\n")), "2026/12/16")
        for bad in ("2026-12-16", "2026/13/01", "2026/12/16/..", ""):
            self.assertRaises(ValueError, arch.parse_date, bad)

    def test_takes_the_newest_complete_day(self):
        days = {"2026/12/16": repos(), "2026/12/20": repos("2-1"), "2026/12/21": repos("3-1", without=("mesa",)),
                "2026/12/22": repos("4-1") | {"extra": repos("4-1")["extra"][:-9]}}

        def fetch(url):
            day, repo = url.removeprefix(arch.ARCHIVE + "/")[:10], url.split("/")[-1].removesuffix(".db")
            if day not in days:
                raise arch.Incomplete("404")
            return days[day][repo]

        with mock.patch.object(arch, "fetch", fetch):
            (_, day, new), said = quiet(arch.newest, date(2026, 12, 16), date(2026, 12, 23))
            self.assertEqual((arch.stamp(day), new["mesa"].version), ("2026/12/20", "2-1"))
            self.assertEqual(said.count("Skip"), 3)
            (_, day, _), _ = quiet(arch.newest, date(2026, 12, 20), date(2026, 12, 20))
            self.assertEqual(arch.stamp(day), "2026/12/20")

    def test_knows_what_we_ship(self):
        p = arch.Package
        packages = {"limine": p("1-1", depends=("mtools",)), "mtools": p("1-1"), "steam": p("1-1", depends=("font",)), "a-font": p("1-1", provides=("font",)),
                    "nvidia-utils": p("1-1"), "linux-zen": p("1-1", provides=("ntsync",)), "linux-hardened": p("1-1", provides=("ntsync",)),
                    "wine": p("1-1", depends=("ntsync",)), "emacs": p("1-1")}
        self.assertEqual(arch.shipped(ROOT, packages), packages.keys() - {"emacs", "linux-hardened"})


class Security(unittest.TestCase):
    def judge(self, severity, fixed, old="1.0-1", new="1.1-1", name="openssl"):
        group = {"name": "AVG-1", "severity": severity, "fixed": fixed, "packages": [name]}
        p = arch.Package
        return quiet(arch.security, {name: p(old)}, {name: p(new)}, {name}, "6.8.4", [group])

    def test_only_a_waiting_fix_for_something_serious_is_urgent(self):
        self.assertTrue(self.judge("High", "1.1-1")[0])
        self.assertTrue(self.judge("Critical", "1.1-1")[0])
        self.assertFalse(self.judge("Medium", "1.1-1")[0])
        self.assertFalse(self.judge("High", "1.2-1")[0], "the new date does not have the fix either")
        self.assertFalse(self.judge("High", None)[0])

    def test_what_we_already_have_is_not_mentioned(self):
        urgent, said = self.judge("High", "1.0-1")
        self.assertFalse(urgent)
        self.assertNotIn("AVG-1", said)

    def test_kwin_is_ours(self):
        urgent, said = self.judge("High", "6.8.5-1", "6.8.4-2", "6.8.5-1", "kwin")
        self.assertFalse(urgent, "a new date does not fix Facet")
        self.assertIn("review Facet", said)


class Moving(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "iso").mkdir()
        (self.root / ".build/repo").mkdir(parents=True)
        (self.root / "iso/snapshot").write_text("2026/12/16\n")
        (self.root / ".build/repo/old").touch()

    def state(self):
        return (self.root / "iso/snapshot").read_text(), sorted(p.name for p in (self.root / ".build/repo").iterdir())

    def test_everything_goes_back(self):
        for error in (None, KeyboardInterrupt, OSError):
            with contextlib.suppress(KeyboardInterrupt, OSError), advance.Pin(self.root, "2026/12/23"):
                self.assertEqual(self.state(), ("2026/12/23\n", ["old"]))
                (self.root / ".build/repo/old").rename(self.root / ".build/repo/new")
                if error:
                    raise error
            self.assertEqual(self.state(), ("2026/12/16\n", ["old"]), error)

    def test_or_stays(self):
        with advance.Pin(self.root, "2026/12/23") as pin:
            (self.root / ".build/repo/old").rename(self.root / ".build/repo/new")
            pin.stays = True
        self.assertEqual(self.state(), ("2026/12/23\n", ["new"]))
        self.assertFalse((self.root / ".build/repo-before-move").exists())

    def test_stops_at_the_first_failure_and_says_why(self):
        steps = [advance.Step("one", ["true"], ""), advance.Step("two", ["sh", "-c", "echo the reason; exit 3"], "It means this."),
                 advance.Step("three", ["touch", "too-far"], "")]
        failed, said = quiet(advance.run, steps, self.root / "logs", "2026/12/23", self.root)
        self.assertIs(failed, steps[1])
        self.assertIn("It means this.", said)
        self.assertIn("the reason", said)
        self.assertFalse((self.root / "too-far").exists())
        self.assertIsNone(quiet(advance.run, steps[:1], self.root / "logs", "2026/12/23", self.root)[0])

    def test_dates_have_the_same_order_as_on_the_systems(self):
        stamps = ["2026/12/16", "2026/12/16-2", "2026/12/16-10", "2026/12/17", "2027/01/02"]
        self.assertEqual(sorted(reversed(stamps), key=advance.order), stamps)

    def test_the_steps_exist(self):
        for step in advance.STEPS:
            self.assertTrue((ROOT / step.command[0]).is_file(), step.command)


if __name__ == "__main__":
    unittest.main()
