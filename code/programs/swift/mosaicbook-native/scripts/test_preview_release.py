"""Archive boundary tests without the macOS toolchain."""

from pathlib import Path
import runpy
from tempfile import TemporaryDirectory
import unittest
import warnings
from zipfile import ZipFile

RELEASE = runpy.run_path(str(Path(__file__).with_name("preview-release.py")))
VERSION = "0.1.0-preview.1"
COMMIT = "a" * 40
BUNDLE = RELEASE["BUNDLE"]


class PreviewReleaseTests(unittest.TestCase):
    def setUp(self):
        self.temp = TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.files = {
            f"{BUNDLE}/{name}": name.encode() for name in RELEASE["APP_MEMBERS"]
        }
        self.payload = {
            **self.files,
            "release.json": RELEASE["manifest"](self.files, VERSION, COMMIT),
        }

    def archive(self, name, members):
        path = self.root / name
        RELEASE["write_archive"](path, members)
        return path

    def test_identical_files_produce_identical_archives(self):
        first = self.archive("first.zip", self.payload)
        second = self.archive("second.zip", dict(reversed(tuple(self.payload.items()))))
        self.assertEqual(first.read_bytes(), second.read_bytes())
        self.assertEqual(
            RELEASE["read_archive"](first.read_bytes(), VERSION, COMMIT), self.files
        )

    def test_claimed_source_version_and_file_digests_are_checked(self):
        data = self.archive("first.zip", self.payload).read_bytes()
        with self.assertRaisesRegex(ValueError, "release source identity"):
            RELEASE["read_archive"](data, VERSION, "b" * 40)
        with self.assertRaisesRegex(ValueError, "release source identity"):
            RELEASE["read_archive"](data, "0.1.1-preview.1", COMMIT)

        binary = f"{BUNDLE}/{RELEASE['EXECUTABLE']}"
        tampered = self.archive(
            "tampered.zip", {**self.payload, binary: b"different executable"}
        )
        with self.assertRaisesRegex(ValueError, "file hashes differ"):
            RELEASE["read_archive"](tampered.read_bytes(), VERSION, COMMIT)

    def test_extra_and_duplicate_paths_are_refused(self):
        extra = self.archive(
            "extra.zip", {**self.payload, "../unexpected": b"unexpected"}
        )
        with self.assertRaisesRegex(ValueError, "ZIP member"):
            RELEASE["read_archive"](extra.read_bytes(), VERSION, COMMIT)

        duplicate = self.archive("duplicate.zip", self.payload)
        with warnings.catch_warnings(), ZipFile(duplicate, "a") as archive:
            warnings.simplefilter("ignore", UserWarning)
            archive.writestr("release.json", self.payload["release.json"])
        with self.assertRaisesRegex(ValueError, "duplicate ZIP member"):
            RELEASE["read_archive"](duplicate.read_bytes(), VERSION, COMMIT)

    def test_stable_and_malformed_version_are_not_preview_names(self):
        for version in ("1.0.0", "0.1.0", "0.1.0-preview.0", "0.1.0-preview.1/extra"):
            with self.subTest(version=version), self.assertRaises(ValueError):
                RELEASE["artifact_name"](version)

    def test_external_digest_guard_rejects_before_extraction(self):
        archive = self.archive(
            "mosaicbook-native-v0.1.0-preview.1-macos-arm64.zip", self.payload
        )
        assets = self.root / "assets"
        assets.mkdir()
        archive.rename(assets / archive.name)
        (assets / "SHA256SUMS").write_text("not used\n")
        output = self.root / "extracted"

        with self.assertRaisesRegex(ValueError, "supplied digest"):
            RELEASE["verify"](assets, output, VERSION, COMMIT, "b" * 64)
        self.assertFalse(output.exists())

    def test_external_digest_guard_is_independent_of_checksum_file(self):
        archive = self.archive(
            "mosaicbook-native-v0.1.0-preview.1-macos-arm64.zip", self.payload
        )
        digest = RELEASE["sha256"](archive.read_bytes())
        assets = self.root / "assets"
        assets.mkdir()
        archive.rename(assets / archive.name)
        (assets / "SHA256SUMS").write_text("wrong\n")

        with self.assertRaisesRegex(ValueError, "ZIP checksum"):
            RELEASE["verify"](assets, self.root / "extracted", VERSION, COMMIT, digest)

    def test_local_verifier_does_not_execute_the_extracted_app(self):
        source = Path(__file__).with_name("preview-release.py").read_text()
        self.assertNotIn('"--verify-bundle"', source)


if __name__ == "__main__":
    unittest.main()
