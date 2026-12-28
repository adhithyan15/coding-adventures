"""Tests for code/scripts/ci/install_ruby.py.

Every collaborator (download, version probe, tool cache, pin table) is passed
in, so nothing here touches the network or patches a module.
"""

from __future__ import annotations

import hashlib
import importlib.util
import io
import re
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SPEC = importlib.util.spec_from_file_location(
    "install_ruby", ROOT / "code/scripts/ci/install_ruby.py"
)
install_ruby = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = install_ruby
SPEC.loader.exec_module(install_ruby)


def entry(name, data=b"", kind=tarfile.REGTYPE, link="", mode=0o644):
    info = tarfile.TarInfo(name)
    info.type, info.linkname, info.mode = kind, link, mode
    info.size = len(data) if kind == tarfile.REGTYPE else 0
    return info, data


def archive(*entries) -> bytes:
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as bundle:
        for info, data in entries:
            bundle.addfile(info, io.BytesIO(data))
    return buffer.getvalue()


GOOD = (
    entry("x64", kind=tarfile.DIRTYPE, mode=0o755),
    entry("x64/bin/ruby", b"#!ruby", mode=0o4777),
    entry("x64/lib/libruby.so.3.4.12", b"elf"),
    entry("x64/lib/libruby.so", kind=tarfile.SYMTYPE, link="libruby.so.3.4.12"),
)


def versions(_binaries: Path) -> tuple[str, str]:
    return f"ruby {install_ruby.VERSION} (2026-10-23) [x86_64-linux]", "3.6.9"


class InstallTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tmp = Path(temporary.name)
        self.cache = self.tmp / "cache"
        self.path_file = self.tmp / "github_path"
        self.env = {
            "RUNNER_OS": "Linux",
            "RUNNER_ARCH": "X64",
            "RUNNER_TOOL_CACHE": str(self.cache),
            "GITHUB_PATH": str(self.path_file),
        }
        self.destination = self.cache / "Ruby" / install_ruby.VERSION / "x64"

    def run_install(self, data: bytes, digest=None, probe=versions, env=None):
        pin = install_ruby.Pin(
            url="https://example.invalid/ruby.tar.gz",
            sha256=digest or hashlib.sha256(data).hexdigest(),
            root="x64",
        )
        return install_ruby.install(
            env or self.env,
            pins={("Linux", "X64"): pin},
            tool_cache=self.cache,
            fetch=lambda _url, target: target.write_bytes(data),
            ask_versions=probe,
        )

    def assert_nothing_installed(self) -> None:
        self.assertFalse(self.destination.exists())
        self.assertFalse(self.path_file.exists())

    def test_installs_and_adds_bin_to_path(self) -> None:
        binaries = self.run_install(archive(*GOOD))
        self.assertEqual(binaries, self.destination / "bin")
        self.assertEqual(self.path_file.read_text(), f"{binaries}\n")
        link = self.destination / "lib/libruby.so"
        self.assertTrue(link.is_symlink())
        self.assertEqual(link.read_bytes(), b"elf")
        # set-uid and group/world write are dropped
        self.assertEqual((binaries / "ruby").stat().st_mode & 0o7777, 0o755)

    def test_digest_mismatch_aborts_before_extraction(self) -> None:
        with self.assertRaisesRegex(install_ruby.SetupError, "SHA-256 mismatch"):
            self.run_install(archive(*GOOD), digest="0" * 64)
        self.assert_nothing_installed()

    def test_digest_mismatch_leaves_an_earlier_install_alone(self) -> None:
        self.destination.mkdir(parents=True)
        (self.destination / "old").write_text("old")
        with self.assertRaises(install_ruby.SetupError):
            self.run_install(archive(*GOOD), digest="0" * 64)
        self.assertEqual([p.name for p in self.destination.iterdir()], ["old"])

    def test_an_earlier_directory_is_never_reused(self) -> None:
        self.destination.mkdir(parents=True)
        (self.destination / "planted").write_text("x")
        self.run_install(archive(*GOOD))
        self.assertFalse((self.destination / "planted").exists())

    def test_unsafe_entries_are_rejected_and_nothing_is_written(self) -> None:
        sym, hard = tarfile.SYMTYPE, tarfile.LNKTYPE
        cases = {
            "parent": [entry("x64/../../escape", b"x")],
            "absolute": [entry("/tmp/escape", b"x")],
            "outside root": [entry("other/file", b"x")],
            "backslash": [entry("x64/..\\escape", b"x")],
            "duplicate": [entry("x64/a", b"1"), entry("x64/a", b"2")],
            "hard link": [entry("x64/a", b"1"), entry("x64/b", kind=hard, link="x64/a")],
            "device": [entry("x64/dev", kind=tarfile.CHRTYPE)],
            "fifo": [entry("x64/pipe", kind=tarfile.FIFOTYPE)],
            "absolute link": [entry("x64/l", kind=sym, link="/etc/passwd")],
            "parent link": [entry("x64/l", kind=sym, link="..")],
            "path link": [entry("x64/l", kind=sym, link="../../x")],
            "dangling link": [entry("x64/l", kind=sym, link="absent")],
            "link to link": [
                entry("x64/a", b"1"),
                entry("x64/b", kind=sym, link="a"),
                entry("x64/c", kind=sym, link="b"),
            ],
            "write below a link": [
                entry("x64/a", b"1"),
                entry("x64/d", kind=sym, link="a"),
                entry("x64/d/file", b"x"),
            ],
        }
        for label, bad in cases.items():
            with self.subTest(label):
                with self.assertRaisesRegex(install_ruby.SetupError, "unsafe"):
                    self.run_install(archive(*GOOD, *bad))
                # Checked before writing: not even the good entries appear.
                self.assertEqual(list(self.destination.iterdir()), [])
                self.assertFalse(self.path_file.exists())

    def test_wrong_reported_version_is_not_put_on_path(self) -> None:
        with self.assertRaisesRegex(install_ruby.SetupError, "reports"):
            self.run_install(archive(*GOOD), probe=lambda _b: ("ruby 3.4.120 x", "1"))
        self.assertFalse(self.path_file.exists())

    def test_refuses_unknown_platform_wrong_cache_and_missing_env(self) -> None:
        data = archive(*GOOD)
        for change, message in (
            ({"RUNNER_ARCH": "ARM64"}, "no pinned Ruby"),
            ({"RUNNER_TOOL_CACHE": str(self.tmp / "elsewhere")}, "tool cache"),
            ({"GITHUB_PATH": ""}, "missing environment"),
        ):
            with self.subTest(change):
                with self.assertRaisesRegex(install_ruby.SetupError, message):
                    self.run_install(data, env={**self.env, **change})
                self.assert_nothing_installed()


class DownloadTests(unittest.TestCase):
    def test_retries_then_gives_up(self) -> None:
        calls, pauses = [], []

        def opener(url, timeout):
            calls.append(url)
            raise OSError("reset")

        with (
            tempfile.TemporaryDirectory() as tmp,
            self.assertRaisesRegex(install_ruby.SetupError, "could not download"),
        ):
            install_ruby.download("u", Path(tmp) / "f", opener, pauses.append)
        self.assertEqual((len(calls), pauses), (install_ruby.ATTEMPTS, [5, 10]))


class PinTests(unittest.TestCase):
    def test_pin_table_is_well_formed(self) -> None:
        self.assertTrue(install_ruby.PINS)
        for (os_name, arch), pin in install_ruby.PINS.items():
            with self.subTest(platform=(os_name, arch)):
                self.assertRegex(pin.sha256, r"\A[0-9a-f]{64}\Z")
                self.assertTrue(pin.url.startswith("https://github.com/ruby/ruby-builder/"))
                self.assertIn(f"/ruby-{install_ruby.VERSION}/", pin.url)
                self.assertNotIn("latest", pin.url)
                self.assertRegex(pin.root, r"\A[a-z0-9]+\Z")

    def test_version_matches_mise(self) -> None:
        mise = (ROOT / "mise.toml").read_text(encoding="utf-8")
        found = re.search(r'^ruby = "([^"]+)"$', mise, re.MULTILINE)
        self.assertEqual(found[1], install_ruby.VERSION)


class WorkflowTests(unittest.TestCase):
    def test_publish_and_deploy_use_the_script_on_the_pinned_runner(self) -> None:
        for name, job in (
            ("publish.yml", "build-ruby"),
            ("deploy-ml-learning.yml", "validate-language-consumers"),
        ):
            with self.subTest(workflow=name):
                text = (ROOT / ".github/workflows" / name).read_text(encoding="utf-8")
                self.assertNotIn("uses: ruby/", text)
                body = re.search(rf"^  {job}:\n((?:    .*\n|\s*\n)+)", text, re.MULTILINE)[1]
                self.assertIn("runs-on: ubuntu-24.04\n", body)
                self.assertIn("run: python3 -I code/scripts/ci/install_ruby.py\n", body)


if __name__ == "__main__":
    unittest.main()
