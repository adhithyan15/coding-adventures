"""Tests for the macOS CAS02 filesystem backend.

Covers the backend protocol against a temporary root: round trip through
VerifiedCAS, no-replace publication, missing reads, size bound, invalid
inputs, close semantics, and the shared root/algorithm/hex layout.

Run directly (BUILD wiring awaits the #21282 split confirmation):
PYTHONPATH=src python3 -m unittest tests.test_macos_backend -v
"""

from __future__ import annotations

import hashlib
import os
import tempfile
import unittest

from coding_adventures_content_addressable_storage.core import (
    BackendError,
    CorruptObject,
    Digest,
    HashAlgorithm,
    InvalidDigest,
    MissingObject,
    ObjectTooLarge,
    VerifiedCAS,
)
from coding_adventures_content_addressable_storage.macos import MacFileBackend


def _sha256() -> HashAlgorithm:
    return HashAlgorithm("sha256", 32, lambda data: hashlib.sha256(data).digest())


class MacFileBackendTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = self._tmp.name
        self.algorithm = _sha256()

    def _backend(self, limit: int = 1 << 20) -> MacFileBackend:
        return MacFileBackend(self.root, max_object_bytes=limit)

    def test_put_get_round_trip(self) -> None:
        with self._backend() as backend:
            cas = VerifiedCAS(backend, self.algorithm)
            address = cas.put(b"opaque bytes")
            self.assertEqual(address.hex, hashlib.sha256(b"opaque bytes").hexdigest())
            self.assertEqual(cas.get(address), b"opaque bytes")

    def test_layout_is_root_algorithm_hex(self) -> None:
        with self._backend() as backend:
            cas = VerifiedCAS(backend, self.algorithm)
            address = cas.put(b"layout probe")
        expect = os.path.join(self.root, "sha256", address.hex)
        self.assertTrue(os.path.isfile(expect))
        with open(expect, "rb") as handle:
            self.assertEqual(handle.read(), b"layout probe")

    def test_no_replace_returns_existing_bytes(self) -> None:
        with self._backend() as backend:
            address = self.algorithm.digest(b"first writer")
            self.assertEqual(
                backend.put_if_absent(address, b"first writer"), b"first writer"
            )
            self.assertEqual(
                backend.put_if_absent(address, b"second writer"), b"first writer"
            )
            self.assertEqual(backend.read(address), b"first writer")

    def test_preexisting_wrong_bytes_are_corrupt_not_repaired(self) -> None:
        with self._backend() as backend:
            cas = VerifiedCAS(backend, self.algorithm)
            address = self.algorithm.digest(b"genuine")
            os.makedirs(os.path.join(self.root, "sha256"), exist_ok=True)
            with open(os.path.join(self.root, "sha256", address.hex), "wb") as handle:
                handle.write(b"tampered")
            with self.assertRaises(CorruptObject):
                cas.put(b"genuine")

    def test_missing_read(self) -> None:
        with self._backend() as backend:
            address = self.algorithm.digest(b"absent")
            with self.assertRaises(KeyError):
                backend.read(address)
            with self.assertRaises(MissingObject):
                VerifiedCAS(backend, self.algorithm).get(address)

    def test_size_bound(self) -> None:
        with self._backend(limit=4) as backend:
            address = self.algorithm.digest(b"12345")
            with self.assertRaises(ObjectTooLarge):
                backend.put_if_absent(address, b"12345")

    def test_invalid_inputs(self) -> None:
        with self._backend() as backend:
            address = self.algorithm.digest(b"ok")
            with self.assertRaises(InvalidDigest):
                backend.read("not-a-digest")  # type: ignore[arg-type]
            with self.assertRaises(InvalidDigest):
                backend.put_if_absent(address, "not-bytes")  # type: ignore[arg-type]
            with self.assertRaises(ValueError):
                MacFileBackend(self.root, max_object_bytes=0)
            with self.assertRaises(BackendError):
                MacFileBackend(
                    os.path.join(self.root, "no-such-dir"), max_object_bytes=8
                )

    def test_close_then_use_refuses(self) -> None:
        backend = self._backend()
        backend.close()
        address = self.algorithm.digest(b"late")
        with self.assertRaises(BackendError):
            backend.read(address)
        with self.assertRaises(BackendError):
            backend.put_if_absent(address, b"late")

    def test_wrong_algorithm_address_rejected(self) -> None:
        other = HashAlgorithm("sha1x", 4, lambda data: b"\x00" * 4)
        with self._backend() as backend:
            cas = VerifiedCAS(backend, self.algorithm)
            with self.assertRaises(InvalidDigest):
                cas.get(Digest("sha1x", b"\x00" * 4))
            self.assertIsNotNone(other)

    def test_linux_alias_identity(self) -> None:
        from coding_adventures_content_addressable_storage import (
            FileBackend,
            LinuxFileBackend,
        )

        self.assertIs(FileBackend, LinuxFileBackend)


if __name__ == "__main__":
    unittest.main()
