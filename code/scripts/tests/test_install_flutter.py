"""Tests for ci/install_flutter.py.  No network: the download is injected."""

from __future__ import annotations

import hashlib
import io
import json
import os
import stat
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "ci"))

import install_flutter as setup

SCRIPT = b"#!/bin/sh\n"


def zipped(entries: list[tuple[str, int, bytes]]) -> bytes:
    """A small zip from (name, Unix mode, content)."""
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as bundle:
        for name, mode, content in entries:
            info = zipfile.ZipInfo(name)
            info.external_attr = mode << 16
            bundle.writestr(info, content)
    return buffer.getvalue()


def tarred(entries: list[tuple[str, int, bytes]]) -> bytes:
    """The same, as tar.xz.  A link's content is its target."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:xz") as bundle:
        for name, mode, content in entries:
            info = tarfile.TarInfo(name)
            info.mode = mode & 0o7777
            if stat.S_ISLNK(mode):
                info.type, info.linkname = tarfile.SYMTYPE, content.decode()
                bundle.addfile(info)
            elif stat.S_ISCHR(mode):  # stands for a hard link here
                info.type, info.linkname = tarfile.LNKTYPE, content.decode()
                bundle.addfile(info)
            elif stat.S_ISFIFO(mode):
                info.type = tarfile.FIFOTYPE
                bundle.addfile(info)
            else:
                info.size = len(content)
                bundle.addfile(info, io.BytesIO(content))
    return buffer.getvalue()


def file(name: str, mode: int = 0o100755) -> tuple[str, int, bytes]:
    return (name, mode, SCRIPT)


def link(name: str, target: str) -> tuple[str, int, bytes]:
    return (name, 0o120777, target.encode())


#: (runner, archive builder) for the two archive formats.
FORMATS = (
    (("macOS", "ARM64"), zipped),
    (("Linux", "X64"), tarred),
)


class InstallTests(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.env = {
            "RUNNER_TOOL_CACHE": str(self.root / "tools"),
            "RUNNER_TEMP": str(self.root),
            "GITHUB_PATH": str(self.root / "path"),
        }
        self.sdk = self.root / "tools" / "flutter-fp" / setup.VERSION
        self.asked: list[Path] = []

    def install(
        self,
        data: bytes,
        runner: tuple[str, str] = ("Linux", "X64"),
        digest: str | None = None,
        says: str = setup.VERSION,
        **extra,
    ) -> Path:
        self.env["RUNNER_OS"], self.env["RUNNER_ARCH"] = runner
        name = setup.ARCHIVES[runner][0]
        fetched: list[str] = []

        def fetch(url: str, target: Path) -> None:
            fetched.append(url)
            target.write_bytes(data)

        def ask(launcher: Path) -> str:
            self.asked.append(launcher)
            return says

        binaries = setup.install(
            self.env,
            archives={runner: (name, digest or hashlib.sha256(data).hexdigest())},
            fetch=fetch,
            ask_version=ask,
            **extra,
        )
        self.assertEqual(fetched, [setup.BASE_URL + name])
        return binaries

    def assert_nothing_installed(self) -> None:
        self.assertFalse(self.sdk.exists())
        self.assertFalse((self.root / "path").exists())
        self.assertEqual(self.asked, [])

    def test_both_formats_install_files_and_inward_links(self) -> None:
        for runner, build in FORMATS:
            with self.subTest(runner=runner):
                binaries = self.install(
                    build(
                        [
                            file("flutter/bin/flutter"),
                            file("flutter/f/Versions/A/Headers/h.h", 0o100644),
                            link("flutter/f/Versions/Current", "A"),
                            link("flutter/f/Headers", "Versions/Current/Headers"),
                        ]
                    ),
                    runner,
                )
                self.assertEqual(binaries, self.sdk / "flutter" / "bin")
                self.assertTrue((binaries / "flutter").stat().st_mode & stat.S_IXUSR)
                self.assertEqual(
                    (self.sdk / "flutter/f/Headers/h.h").read_bytes(), SCRIPT
                )
                self.assertIn(f"{binaries}\n", (self.root / "path").read_text())

    def test_windows_uses_the_batch_launcher(self) -> None:
        data = zipped([file("flutter/bin/flutter.bat", 0)])
        self.install(data, ("Windows", "X64"))
        self.assertEqual(self.asked[0].name, "flutter.bat")

    def test_a_wrong_digest_aborts_before_extraction(self) -> None:
        extracted: list[str] = []
        with self.assertRaisesRegex(setup.SetupError, "SHA-256 mismatch"):
            self.install(
                tarred([file("flutter/bin/flutter")]),
                digest="0" * 64,
                extract=lambda handle, name, destination: extracted.append(name),
            )
        self.assertEqual(extracted, [])
        self.assert_nothing_installed()

    def test_traversal_entries_are_refused(self) -> None:
        for name in (
            "flutter/../../escape",
            "/absolute",
            "other/file",
            "flutter/a\\b",
            "flutter/c:d",
            "flutter/bin/flutter.bat.",
            "flutter/bin /x",
            "flutter/bin/NUL",
            "flutter/com1.txt",
        ):
            for runner, build in FORMATS:
                with self.subTest(name=name, runner=runner):
                    data = build([file("flutter/bin/flutter"), file(name)])
                    with self.assertRaisesRegex(setup.SetupError, "unsafe archive"):
                        self.install(data, runner)
                    self.assert_nothing_installed()
        self.assertFalse((self.root / "escape").exists())

    def test_escaping_links_are_refused(self) -> None:
        cases = {
            "absolute": [link("flutter/l", "/etc")],
            "climbs out": [link("flutter/l", "../..")],
            "the root itself": [link("flutter", "bin")],
            "empty": [link("flutter/l", "")],
            # Each target looks fine alone; together they leave flutter/.
            "chain": [link("flutter/a/up", ".."), link("flutter/b", "a/up/..")],
            "below a link": [link("flutter/d", "bin"), link("flutter/d/l", "x")],
        }
        for label, links in cases.items():
            for runner, build in FORMATS:
                if label == "empty" and build is tarred:
                    continue
                with self.subTest(label=label, runner=runner):
                    data = build([file("flutter/bin/flutter"), *links])
                    with self.assertRaisesRegex(setup.SetupError, "unsafe link"):
                        self.install(data, runner)
                    self.assert_nothing_installed()

    def test_no_file_is_written_through_a_link(self) -> None:
        for runner, build in FORMATS:
            with self.subTest(runner=runner):
                data = build([link("flutter/l", "bin"), file("flutter/l/planted")])
                # The file makes a real directory first, so the link cannot.
                with self.assertRaises(FileExistsError):
                    self.install(data, runner)
                self.assert_nothing_installed()

    def test_special_tar_members_are_refused(self) -> None:
        for entry in (
            ("flutter/pipe", stat.S_IFIFO | 0o644, b""),
            ("flutter/hard", stat.S_IFCHR | 0o644, b"/etc/passwd"),
        ):
            with self.subTest(name=entry[0]):
                data = tarred([entry])
                with self.assertRaisesRegex(setup.SetupError, "unsafe archive entry"):
                    self.install(data)
                self.assert_nothing_installed()

    def test_an_earlier_directory_is_not_reused(self) -> None:
        planted = self.sdk / "planted"
        planted.parent.mkdir(parents=True)
        planted.write_text("x")
        self.install(tarred([file("flutter/bin/flutter")]))
        self.assertFalse(planted.exists())

    def test_wrong_version_and_missing_launcher_stay_off_path(self) -> None:
        with self.assertRaisesRegex(setup.SetupError, "reports 1.0"):
            self.install(tarred([file("flutter/bin/flutter")]), says="1.0")
        with self.assertRaisesRegex(setup.SetupError, "launcher is missing"):
            self.install(tarred([file("flutter/README")]))
        self.assertFalse((self.root / "path").exists())

    def test_runner_variables_and_known_runners_are_required(self) -> None:
        with self.assertRaisesRegex(setup.SetupError, "RUNNER_OS"):
            setup.install(self.env)
        self.env.update(RUNNER_OS="macOS", RUNNER_ARCH="X64")
        with self.assertRaisesRegex(setup.SetupError, "no pinned Flutter"):
            setup.install(self.env)

    def test_download_retries_then_gives_up(self) -> None:
        calls: list[str] = []

        def opener(url: str, timeout: int):
            calls.append(url)
            raise OSError("down")

        with self.assertRaisesRegex(setup.SetupError, "could not download"):
            setup.download("u", self.root / "f", opener, lambda _: None)
        self.assertEqual(calls, ["u"] * setup.ATTEMPTS)

    def test_download_streams_the_whole_body(self) -> None:
        body = os.urandom(3 * 1024 * 1024 + 7)
        setup.download("u", self.root / "f", lambda url, timeout: io.BytesIO(body))
        self.assertEqual((self.root / "f").read_bytes(), body)

    @unittest.skipIf(os.name == "nt", "the fake launcher is a shell script")
    def test_reported_version_reads_json_after_progress_text(self) -> None:
        launcher = self.root / "flutter"
        report = json.dumps({"frameworkVersion": "9.8.7"})
        launcher.write_text(f"#!/bin/sh\necho Building\necho '{report}'\n")
        launcher.chmod(0o755)
        self.assertEqual(setup.reported_version(launcher), "9.8.7")


class PinTableTests(unittest.TestCase):
    def test_the_table_covers_the_release_runners(self) -> None:
        self.assertEqual(
            set(setup.ARCHIVES),
            {("Linux", "X64"), ("Windows", "X64"), ("macOS", "ARM64")},
        )

    def test_every_row_is_well_formed(self) -> None:
        self.assertEqual(
            setup.BASE_URL,
            "https://storage.googleapis.com/flutter_infra_release/releases/",
        )
        directories = {"Linux": "linux", "Windows": "windows", "macOS": "macos"}
        for (system, arch), (name, digest) in setup.ARCHIVES.items():
            with self.subTest(system=system):
                self.assertTrue(name.startswith(f"stable/{directories[system]}/"))
                self.assertIn(f"_{setup.VERSION}-stable.", name)
                self.assertEqual("_arm64_" in name, arch == "ARM64")
                self.assertTrue(
                    name.endswith(".tar.xz" if system == "Linux" else ".zip")
                )
                self.assertRegex(digest, r"\A[0-9a-f]{64}\Z")
        digests = [digest for _, digest in setup.ARCHIVES.values()]
        self.assertEqual(len(set(digests)), len(digests))


if __name__ == "__main__":
    unittest.main()
