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
import stat
import sys
import tempfile
import threading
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

    @unittest.skipUnless(hasattr(os, "O_NOFOLLOW"), "no-follow opens only (POSIX)")
    def test_symlink_at_final_is_refused(self) -> None:
        # Refusal is mandatory even when the target holds the right bytes:
        # object paths must never be followed.
        address = self.algorithm.digest(b"linked")
        namespace = os.path.join(self.root, "sha256")
        os.makedirs(namespace, exist_ok=True)
        outside = os.path.join(self.root, "outside-target")
        with open(outside, "wb") as handle:
            handle.write(b"linked")
        os.symlink(outside, os.path.join(namespace, address.hex))
        with self._backend() as backend, self.assertRaises(BackendError):
            backend.read(address)

    def test_read_side_bound_trips_on_planted_object(self) -> None:
        address = self.algorithm.digest(b"12345")
        namespace = os.path.join(self.root, "sha256")
        os.makedirs(namespace, exist_ok=True)
        with open(os.path.join(namespace, address.hex), "wb") as handle:
            handle.write(b"12345")
        with self._backend(limit=4) as backend, self.assertRaises(ObjectTooLarge):
            backend.read(address)

    @unittest.skipUnless(hasattr(os, "mkfifo"), "POSIX FIFOs only")
    def test_fifo_at_final_is_refused_without_hang(self) -> None:
        address = self.algorithm.digest(b"fifo")
        namespace = os.path.join(self.root, "sha256")
        os.makedirs(namespace, exist_ok=True)
        os.mkfifo(os.path.join(namespace, address.hex))
        outcome: list[object] = []

        def attempt() -> None:
            try:
                with self._backend() as backend:
                    backend.read(address)
            except Exception as error:
                outcome.append(error)
            else:
                outcome.append(None)

        worker = threading.Thread(target=attempt, daemon=True)
        worker.start()
        worker.join(timeout=10)
        self.assertFalse(worker.is_alive(), "read blocked on a FIFO")
        self.assertEqual(len(outcome), 1)
        self.assertIsInstance(outcome[0], BackendError)

    def test_root_identity_change_is_refused(self) -> None:
        nested = os.path.join(self.root, "store")
        os.mkdir(nested)
        backend = MacFileBackend(nested, max_object_bytes=1 << 20)
        address = self.algorithm.digest(b"late")
        os.rename(nested, os.path.join(self.root, "store-moved"))
        os.mkdir(nested)
        try:
            with self.assertRaises(BackendError):
                backend.read(address)
        finally:
            backend.close()

    def test_namespace_path_is_a_file(self) -> None:
        with open(os.path.join(self.root, "sha256"), "wb") as handle:
            handle.write(b"not a dir")
        with self._backend() as backend:
            address = self.algorithm.digest(b"blocked")
            with self.assertRaises(BackendError):
                backend.put_if_absent(address, b"blocked")

    def test_staging_collision_skips_to_free_name(self) -> None:
        namespace = os.path.join(self.root, "sha256")
        os.makedirs(namespace, exist_ok=True)
        for taken in (1, 2):
            with open(os.path.join(namespace, f".pending-{taken}"), "wb") as handle:
                handle.write(b"squat")
        with self._backend() as backend:
            address = self.algorithm.digest(b"collision")
            self.assertEqual(backend.put_if_absent(address, b"collision"), b"collision")
        self.assertTrue(os.path.isfile(os.path.join(namespace, address.hex)))

    def test_staging_exhaustion_fails_closed(self) -> None:
        namespace = os.path.join(self.root, "sha256")
        os.makedirs(namespace, exist_ok=True)
        for taken in range(1, 101):
            with open(os.path.join(namespace, f".pending-{taken}"), "wb") as handle:
                handle.write(b"squat")
        with self._backend() as backend:
            address = self.algorithm.digest(b"exhausted")
            with self.assertRaises(BackendError):
                backend.put_if_absent(address, b"exhausted")

    def test_staged_identity_mismatch_preserves_entry(self) -> None:
        # Simulate a swapped staged temp: publication must refuse and must
        # NOT unlink the uncertain entry.
        from unittest import mock

        address = self.algorithm.digest(b"swapped")
        namespace = os.path.join(self.root, "sha256")
        os.makedirs(namespace, exist_ok=True)
        staged = os.path.join(namespace, ".pending-1")
        with (
            self._backend() as backend,
            mock.patch.object(
                MacFileBackend,
                "_linked_identity",
                staticmethod(lambda path: (0, 0)),
            ),
            self.assertRaises(BackendError),
        ):
            backend.put_if_absent(address, b"swapped")
        self.assertTrue(os.path.isfile(staged))
        with open(staged, "rb") as handle:
            self.assertEqual(handle.read(), b"swapped")
        self.assertFalse(os.path.exists(os.path.join(namespace, address.hex)))

    @unittest.skipIf(sys.platform == "win32", "POSIX permission bits only")
    def test_namespace_dirs_are_owner_only(self) -> None:
        with self._backend() as backend:
            cas = VerifiedCAS(backend, self.algorithm)
            cas.put(b"private")
        mode = stat.S_IMODE(os.stat(os.path.join(self.root, "sha256")).st_mode)
        self.assertEqual(mode, 0o700)


if __name__ == "__main__":
    unittest.main()
