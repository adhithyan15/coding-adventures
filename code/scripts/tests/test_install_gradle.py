"""Tests for ci/install_gradle.py.  No network: the download is injected."""

from __future__ import annotations

import hashlib
import io
import stat
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "ci"))

import install_gradle as setup

PREFIX = f"gradle-{setup.VERSION}"


def archive(entries: dict[str, int] | None = None) -> bytes:
    """A small zip: name -> Unix mode."""
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as bundle:
        for name, mode in (entries or {f"{PREFIX}/bin/gradle": 0o100755}).items():
            info = zipfile.ZipInfo(name)
            info.external_attr = mode << 16
            bundle.writestr(info, "#!/bin/sh\n")
    return buffer.getvalue()


class InstallTests(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.env = {
            "RUNNER_OS": "Linux",
            "RUNNER_TOOL_CACHE": str(self.root / "tools"),
            "RUNNER_TEMP": str(self.root),
            "GITHUB_PATH": str(self.root / "path"),
        }

    def install(self, data: bytes, digest: str | None = None, says: str = setup.VERSION):
        self.asked: list[Path] = []

        def ask(launcher: Path) -> str:
            self.asked.append(launcher)
            return says

        return setup.install(
            self.env,
            digest=digest or hashlib.sha256(data).hexdigest(),
            fetch=lambda url, target: target.write_bytes(data),
            ask_version=ask,
        )

    def test_verified_archive_is_installed_and_added_to_path(self) -> None:
        binaries = self.install(archive())
        self.assertEqual((self.root / "path").read_text(), f"{binaries}\n")
        self.assertTrue((binaries / "gradle").stat().st_mode & stat.S_IXUSR)
        self.assertEqual(self.asked, [binaries / "gradle"])

    def test_windows_checks_the_batch_launcher(self) -> None:
        self.env["RUNNER_OS"] = "Windows"
        self.install(archive({f"{PREFIX}/bin/gradle.bat": 0o100644}))
        self.assertEqual(self.asked[0].name, "gradle.bat")

    def test_a_wrong_digest_writes_and_runs_nothing(self) -> None:
        with self.assertRaisesRegex(setup.SetupError, "SHA-256 mismatch"):
            self.install(archive(), digest="0" * 64)
        self.assertFalse((self.root / "tools").exists())
        self.assertFalse((self.root / "path").exists())
        self.assertEqual(self.asked, [])

    def test_unsafe_entries_are_refused(self) -> None:
        for name, mode in (
            (f"{PREFIX}/../escape", 0o100644),
            ("/absolute", 0o100644),
            ("other/file", 0o100644),
            (f"{PREFIX}/a\\b", 0o100644),
            (f"{PREFIX}/c:d", 0o100644),
            (f"{PREFIX}/link", 0o120777),
        ):
            with self.subTest(name=name):
                with self.assertRaisesRegex(setup.SetupError, "unsafe archive entry"):
                    self.install(archive({name: mode}))
                self.assertFalse((self.root / "path").exists())

    def test_an_earlier_directory_is_not_reused(self) -> None:
        planted = self.root / "tools" / "gradle-first-party" / setup.VERSION / "planted"
        planted.parent.mkdir(parents=True)
        planted.write_text("x")
        self.install(archive())
        self.assertFalse(planted.exists())

    def test_wrong_version_and_missing_launcher_stay_off_path(self) -> None:
        with self.assertRaisesRegex(setup.SetupError, "reports 1.0"):
            self.install(archive(), says="1.0")
        with self.assertRaisesRegex(setup.SetupError, "launcher is missing"):
            self.install(archive({f"{PREFIX}/README": 0o100644}))
        self.assertFalse((self.root / "path").exists())

    def test_the_runner_variables_are_required(self) -> None:
        del self.env["GITHUB_PATH"]
        with self.assertRaisesRegex(setup.SetupError, "GITHUB_PATH"):
            self.install(archive())

    def test_download_retries_then_gives_up(self) -> None:
        calls: list[str] = []

        def opener(url: str, timeout: int):
            calls.append(url)
            raise OSError("down")

        with self.assertRaisesRegex(setup.SetupError, "could not download"):
            setup.download(setup.URL, self.root / "f", opener, lambda _: None)
        self.assertEqual(calls, [setup.URL] * setup.ATTEMPTS)

    def test_the_pin_is_https_from_gradle(self) -> None:
        self.assertTrue(
            setup.URL.startswith("https://services.gradle.org/distributions/")
        )
        self.assertRegex(setup.SHA256, r"\A[0-9a-f]{64}\Z")


if __name__ == "__main__":
    unittest.main()
