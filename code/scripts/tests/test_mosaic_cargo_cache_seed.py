"""Bounded registry and lock-plan controls, with no network or Cargo execution."""
from __future__ import annotations

import hashlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.append(str(Path(__file__).resolve().parents[1]))

import mosaic_cargo_cache_seed as seed


class CacheSeedTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        self.checkout = self.root / "subject"
        self.checkout.mkdir()
        self.source = self.root / "offline"
        self.destination = self.root / "private-cargo"
        self.plan = self.root / "approved-plan.json"
        self.archive = b"ordinary inert fixture archive"
        self.digest = hashlib.sha256(self.archive).hexdigest()
        self.body = f'''version = 4
[[package]]
name = "fixture"
version = "0.1.0"
[[package]]
name = "example"
version = "1.0.0"
source = "{seed.REGISTRY}"
checksum = "{self.digest}"
'''.encode()
        (self.checkout / "Cargo.lock").write_bytes(self.body)
        self.git("init", "-q")
        self.git("add", "Cargo.lock")
        self.git("commit", "-qm", "inert lock fixture")
        self.plan_data = {
            "schema": "mosaic-cargo-lock-plan-v1", "head": self.git("rev-parse", "HEAD"),
            "tree": self.git("rev-parse", "HEAD^{tree}"), "locks": {"Cargo.lock": hashlib.sha256(self.body).hexdigest()},
        }
        self.plan.write_text(json.dumps(self.plan_data))
        self.index = self.source / "registry/index" / seed.CACHE_ID / ".cache/ex/am/example"
        self.index.parent.mkdir(parents=True)
        self.row = dict(name="example", vers="1.0.0", cksum=self.digest, deps=[])
        self.write_index(self.row)
        self.archive_path = self.source / "registry/cache" / seed.CACHE_ID / "example-1.0.0.crate"
        self.archive_path.parent.mkdir(parents=True)
        self.archive_path.write_bytes(self.archive)

    def git(self, *args):
        return subprocess.run([
            "git", "-C", str(self.checkout), "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
            "-c", "commit.gpgsign=false", *args,
        ], env=seed.GIT_ENV, check=True, capture_output=True, text=True).stdout.strip()

    def write_index(self, row):
        self.index.write_bytes(seed.CACHE_HEADER + b'etag: "fixture"\0' + b"1.0.0\0" + json.dumps(row).encode() + b"\0")

    def run_seed(self):
        return seed.seed_cache(self.checkout, self.plan, self.destination, self.source)

    def assert_unpublished(self):
        self.assertFalse(self.destination.exists())
        self.assertEqual(list(self.root.glob("cargo-seed-*")), [])

    def test_complete_verified_cache_is_private_and_standard(self):
        result = self.run_seed()
        self.assertEqual((result["locks"], result["archives"]), (1, 1))
        self.assertEqual(self.destination.stat().st_mode & 0o777, 0o700)
        self.assertEqual((self.destination / self.archive_path.relative_to(self.source)).read_bytes(), self.archive)
        self.assertFalse((self.destination / "config.toml").exists())
        self.assertFalse((self.destination / "registry/src").exists())
        with self.assertRaisesRegex(seed.CacheSeedError, "new canonical directory"):
            self.run_seed()

    def test_archive_mismatch_and_missing_inputs_leave_no_destination(self):
        self.archive_path.write_bytes(b"wrong archive bytes")
        with self.assertRaisesRegex(seed.CacheSeedError, "archive checksum differs"):
            self.run_seed()
        self.assert_unpublished()
        self.archive_path.unlink()
        with self.assertRaisesRegex(seed.CacheSeedError, "missing or redirected archive"):
            self.run_seed()
        self.assert_unpublished()

    def test_wrong_index_identity_version_or_checksum_are_refused(self):
        for changed, reason in ((dict(name="different"), "wrong sparse index package"),
                                (dict(vers="1.0.1"), "invalid or duplicate sparse index version"),
                                (dict(cksum="a" * 64), "sparse index checksum differs")):
            with self.subTest(changed=changed):
                self.write_index({**self.row, **changed})
                with self.assertRaisesRegex(seed.CacheSeedError, reason):
                    self.run_seed()
                self.assert_unpublished()

    def test_checkout_bytes_and_approved_plan_are_bound(self):
        (self.checkout / "Cargo.lock").write_bytes(self.body + b"\n# changed physical bytes\n")
        with self.assertRaisesRegex(seed.CacheSeedError, "differs from its approved checkout bytes"):
            self.run_seed()
        self.assert_unpublished()
        (self.checkout / "Cargo.lock").write_bytes(self.body)
        self.plan_data["tree"] = "a" * 40
        self.plan.write_text(json.dumps(self.plan_data))
        with self.assertRaisesRegex(seed.CacheSeedError, "commit or tree differs"):
            self.run_seed()
        self.assert_unpublished()

    def test_online_encoding_uses_only_fixed_crates_io_origins(self):
        fixture = self

        class OfflineResponses:
            def open(self, url, timeout):
                self.asserted_timeout = timeout
                if url == "https://index.crates.io/ex/am/example":
                    return io.BytesIO(json.dumps(fixture.row).encode() + b"\n")
                fixture.assertEqual(url, "https://static.crates.io/crates/example/example-1.0.0.crate")
                return io.BytesIO(fixture.archive)

        registry = seed.RegistryInput(None)
        registry.network = OfflineResponses()
        data = registry.index("example", {"1.0.0": self.digest})
        seed.verify_index_rows("example", {"1.0.0": self.digest}, seed.offline_rows(data))
        with registry.archive("example", "1.0.0") as handle:
            self.assertEqual(handle.read(), self.archive)


if __name__ == "__main__":
    unittest.main()
