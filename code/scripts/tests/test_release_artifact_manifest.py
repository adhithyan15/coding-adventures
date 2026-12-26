"""Tests for release_artifact_manifest.py on small real archives."""

from __future__ import annotations

import gzip
import io
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import release_artifact_manifest as ram

PACKAGE = "coding-adventures-demo"
PKG_DIR = "code/packages/python/demo"


def add(archive: tarfile.TarFile, name: str, data: bytes) -> None:
    info = tarfile.TarInfo(name)
    info.size = len(data)
    archive.addfile(info, io.BytesIO(data))


def wheel(dist: Path, name: str = "coding_adventures_demo", version: str = "1.0.0",
          inner: str | None = None, tag: str = "py3-none-any") -> Path:
    path = dist / f"{name}-{version}-{tag}.whl"
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr(
            f"{name}-{version}.dist-info/METADATA",
            f"Metadata-Version: 2.1\nName: {inner or name}\nVersion: {version}\n",
        )
    return path


def sdist(dist: Path, name: str = "coding_adventures_demo", version: str = "1.0.0",
          inner: str | None = None) -> Path:
    path = dist / f"{name}-{version}.tar.gz"
    with tarfile.open(path, "w:gz") as archive:
        data = f"Name: {inner or name}\nVersion: {version}\n".encode()
        add(archive, f"{name}-{version}/PKG-INFO", data)
    return path


def gem(dist: Path, name: str = "coding_adventures_demo", version: str = "1.0.0",
        inner: str | None = None) -> Path:
    path = dist / f"{name}-{version}.gem"
    yaml = (f"--- !ruby/object:Gem::Specification\nname: {inner or name}\n"
            f"version: !ruby/object:Gem::Version\n  version: {version}\n")
    with tarfile.open(path, "w") as archive:
        add(archive, "metadata.gz", gzip.compress(yaml.encode()))
    return path


class Case(unittest.TestCase):
    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.release = Path(temp.name)
        self.dist = self.release / "dist"
        self.dist.mkdir()

    def record(self) -> str:
        return ram.write_manifest(self.dist, self.release / "manifest.json")

    def check(self, digest: str) -> list[Path]:
        return ram.check_manifest(self.dist, self.release / "manifest.json", digest)

    def python(self, **kwargs) -> None:
        options = {"package": PACKAGE, "version": "1.0.0", "package_dir": PKG_DIR,
                   "min_wheels": 1} | kwargs
        ram.check_python(ram.flat_files(self.dist), **options)


class ManifestTests(Case):
    def setUp(self) -> None:
        super().setUp()
        (self.dist / "a").write_bytes(b"one")
        self.digest = self.record()

    def test_the_recorded_files_verify(self) -> None:
        self.assertEqual([p.name for p in self.check(self.digest)], ["a"])

    def test_added_removed_changed_and_linked_files_are_refused(self) -> None:
        def changed():
            (self.dist / "a").write_bytes(b"two")

        def added():
            (self.dist / "b").write_bytes(b"x")

        def replaced():
            (self.dist / "a").rename(self.dist / "c")

        def linked():
            (self.dist / "a").unlink()
            (self.dist / "a").symlink_to("/etc/hostname")

        def nested():
            (self.dist / "d").mkdir()

        for tamper in (changed, added, replaced, linked, nested):
            with self.subTest(tamper=tamper.__name__):
                self.tearDown_files()
                (self.dist / "a").write_bytes(b"one")
                digest = self.record()
                tamper()
                with self.assertRaises(ram.ManifestError):
                    self.check(digest)

    def tearDown_files(self) -> None:
        for path in self.dist.iterdir():
            path.rmdir() if path.is_dir() and not path.is_symlink() else path.unlink()

    def test_a_rewritten_manifest_is_refused(self) -> None:
        (self.dist / "a").write_bytes(b"two")
        self.record()  # manifest and file agree, but not with the job output
        with self.assertRaisesRegex(ram.ManifestError, "build job"):
            self.check(self.digest)

    def test_an_empty_build_is_refused(self) -> None:
        (self.dist / "a").unlink()
        with self.assertRaises(ram.ManifestError):
            self.record()


class PythonTests(Case):
    def test_tag_and_build_spellings_of_a_version_agree(self) -> None:
        wheel(self.dist, version="1.2.3rc1")
        sdist(self.dist, version="1.2.3rc1")
        self.python(version="1.2.3-rc.1", max_wheels=1)
        self.assertEqual(ram.pep440("1.0.0.post1"), "1.0.0.post1")
        self.assertEqual(ram.pep440("v01.0-alpha"), "1.0a0")

    def test_program_packages_may_carry_their_suffix(self) -> None:
        wheel(self.dist, name="coding_adventures_demo_program")
        sdist(self.dist, name="coding_adventures_demo_program")
        self.python(package_dir="code/programs/python/demo")
        with self.assertRaises(ram.ManifestError):
            self.python()

    def test_another_project_or_version_is_refused(self) -> None:
        cases = {
            "file name": lambda: wheel(self.dist, name="coding_adventures_other"),
            "file version": lambda: wheel(self.dist, version="2.0.0"),
            "inner name": lambda: wheel(self.dist, inner="coding-adventures-other"),
            "extra file": lambda: (self.dist / "x.txt").write_bytes(b""),
        }
        for label, plant in cases.items():
            with self.subTest(label=label):
                for path in self.dist.iterdir():
                    path.unlink()
                sdist(self.dist)
                wheel(self.dist, tag="cp313-cp313-any")
                self.python()
                plant()
                with self.assertRaises(ram.ManifestError):
                    self.python()

    def test_wheel_counts(self) -> None:
        sdist(self.dist)
        with self.assertRaises(ram.ManifestError):
            self.python()
        wheel(self.dist)
        with self.assertRaises(ram.ManifestError):
            self.python(min_wheels=4)


class GemTests(Case):
    def test_the_tagged_gem_passes_and_others_do_not(self) -> None:
        ram.check_gem([gem(self.dist)], "coding_adventures_demo", "1.0.0")
        ram.check_gem(
            [gem(self.dist, version="1.0.0.pre.rc.1")],
            "coding_adventures_demo", "1.0.0-rc.1",
        )
        for kwargs in ({"name": "coding_adventures_other"}, {"inner": "rails"},
                       {"version": "2.0.0"}):
            with self.subTest(kwargs=kwargs), self.assertRaises(ram.ManifestError):
                ram.check_gem([gem(self.dist, **kwargs)], "coding_adventures_demo", "1.0.0")


class CommandLineTests(Case):
    def test_write_then_verify(self) -> None:
        gem(self.dist)
        self.assertEqual(ram.main(["write", str(self.release)]), 0)
        digest = ram.sha256_file(self.release / "manifest.json")
        argv = ["verify", str(self.release), "--manifest-sha256", digest, "--kind",
                "gem", "--package", "coding_adventures_demo", "--version", "1.0.0"]
        self.assertEqual(ram.main(argv), 0)
        (self.release / "stray").write_bytes(b"")
        self.assertEqual(ram.main(argv), 1)


if __name__ == "__main__":
    unittest.main()
