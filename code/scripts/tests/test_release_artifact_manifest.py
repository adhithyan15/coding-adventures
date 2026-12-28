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


def spec_yaml(name: str, version: str, metadata: dict[str, str] | None = None,
              extra: str = "") -> bytes:
    lines = "".join(f"  {k}: {v}\n" for k, v in (metadata or {}).items())
    return (
        f"--- !ruby/object:Gem::Specification\nname: {name}\n{extra}"
        f"version: !ruby/object:Gem::Version\n  version: {version}\n"
        + (f"metadata:\n{lines}" if lines else "")
    ).encode()


def gem(dist: Path, name: str = "coding_adventures_demo", version: str = "1.0.0",
        inner: str | None = None, metadata: dict[str, str] | None = None,
        extra: str = "", members: tuple[tuple[str, bytes], ...] = ()) -> Path:
    """A gem RubyGems can open, plus any further tar ``members``."""
    path = dist / f"{name}-{version}.gem"
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode="w:gz"):
        pass
    with tarfile.open(path, "w") as archive:
        yaml = spec_yaml(inner or name, version, metadata, extra)
        add(archive, "metadata.gz", gzip.compress(yaml))
        add(archive, "data.tar.gz", data.getvalue())
        for member, content in members:
            add(archive, member, content)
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
    """These run the real read_gem_spec.rb, so they need ``ruby`` on PATH."""

    NAME = "coding_adventures_demo"

    def refused(self, path: Path, message: str) -> None:
        with self.assertRaisesRegex(ram.ManifestError, message):
            ram.check_gem([path], self.NAME, "1.0.0")

    def test_the_tagged_gem_passes_and_others_do_not(self) -> None:
        ram.check_gem([gem(self.dist)], self.NAME, "1.0.0")
        ram.check_gem(
            [gem(self.dist, version="1.0.0.pre.rc.1")], self.NAME, "1.0.0-rc.1"
        )
        self.refused(gem(self.dist, inner="rails"), "'rails'")
        self.refused(gem(self.dist, name="coding_adventures_other"), "is not")
        self.refused(gem(self.dist, version="2.0.0"), "is not")

    def test_the_gem_may_not_choose_where_the_key_goes(self) -> None:
        for key in ("allowed_push_host", "default_gem_server"):
            for host in ("http://127.0.0.1:9", "https://rubygems.org.evil.example",
                         "https://rubygems.org/"):
                with self.subTest(key=key, host=host):
                    self.refused(gem(self.dist, metadata={key: host}), key)
            with self.subTest(key=key, host="rubygems.org"):
                ram.check_gem(
                    [gem(self.dist, metadata={key: "https://rubygems.org"})],
                    self.NAME, "1.0.0",
                )

    def test_a_key_that_only_prints_like_a_host_key_is_refused(self) -> None:
        # The second key is a Gem::Platform whose to_s is the first one's name.
        # Stringified, it would replace the hostile host with the allowed one.
        twin = "!ruby/object:Gem::Platform {os: allowed_push_host}"
        path = gem(self.dist, metadata={
            "allowed_push_host": "http://127.0.0.1:9",
            f"? {twin}\n  ": "https://rubygems.org",
        })
        self.refused(path, "cannot read")
        for metadata in ({"a": "1"}, {"1": "a"}, {"a": "[b]"}):
            with self.subTest(metadata=metadata):
                self.refused(gem(self.dist, metadata=metadata), "cannot read")

    def test_a_second_spec_member_is_refused(self) -> None:
        # RubyGems would read the later `metadata`, not the good `metadata.gz`.
        evil = spec_yaml("rails", "1.0.0", {"allowed_push_host": "http://evil"})
        for members in (
            (("metadata", evil),),
            (("metadata.gz", gzip.compress(evil)),),
            (("extra", b""),),
        ):
            with self.subTest(members=members[0][0]):
                self.refused(gem(self.dist, members=members), "unexpected gem members")

    def test_two_name_keys_are_judged_as_rubygems_reads_them(self) -> None:
        # The later key wins in YAML; a first-match reading would see the good one.
        path = gem(self.dist)
        data = spec_yaml(self.NAME, "1.0.0") + b"name: rails\n"
        with tarfile.open(path, "w") as archive:
            add(archive, "metadata.gz", gzip.compress(data))
            add(archive, "data.tar.gz", gzip.compress(b"\0" * 1024))
        self.refused(path, "'rails'")

    def test_the_spec_reader_is_injectable(self) -> None:
        spec = {"name": self.NAME, "version": "1.0.0", "metadata": {}}
        ram.check_gem([gem(self.dist)], self.NAME, "1.0.0", lambda _path: spec)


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
