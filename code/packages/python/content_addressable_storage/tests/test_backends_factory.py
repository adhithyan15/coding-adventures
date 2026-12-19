"""Tests for the CAS02 backend factory.

Covers profile selection through the ObjectBackend interface: auto picks
the host file backend, explicit profiles construct, memory needs no root,
and unknown profiles, missing arguments, and unsupported platforms fail
with typed errors. No backend implementation is touched to add a profile.

Run directly (BUILD wiring awaits the #21282 split confirmation):
PYTHONPATH=src python3 -m unittest tests.test_backends_factory -v
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from coding_adventures_content_addressable_storage import backends
from coding_adventures_content_addressable_storage.core import BackendError


class BackendFactoryTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = self._tmp.name

    def test_auto_selects_host_file_backend(self) -> None:
        backend = backends.open_backend(
            "auto", root=self.root, max_object_bytes=1 << 20
        )
        if sys.platform == "darwin":
            from coding_adventures_content_addressable_storage.macos import (
                MacFileBackend,
            )

            self.assertIsInstance(backend, MacFileBackend)
        elif sys.platform == "linux":
            from coding_adventures_content_addressable_storage.filesystem import (
                LinuxFileBackend,
            )

            self.assertIsInstance(backend, LinuxFileBackend)
        else:
            self.fail(f"unexpected test platform {sys.platform}")
        backend.close()

    def test_explicit_memory_needs_no_root(self) -> None:
        from coding_adventures_content_addressable_storage.memory import MemoryBackend

        backend = backends.open_backend("memory")
        self.assertIsInstance(backend, MemoryBackend)

    def test_explicit_macos_round_trip(self) -> None:
        import hashlib

        from coding_adventures_content_addressable_storage import (
            HashAlgorithm,
            VerifiedCAS,
        )

        sha256 = HashAlgorithm(
            "sha256", 32, lambda data: hashlib.sha256(data).digest()
        )
        backend = backends.open_backend(
            "macos", root=self.root, max_object_bytes=1 << 20
        )
        cas = VerifiedCAS(backend, sha256)
        address = cas.put(b"factory bytes")
        self.assertEqual(cas.get(address), b"factory bytes")
        backend.close()

    def test_unknown_profile_rejected(self) -> None:
        with self.assertRaises(ValueError):
            backends.open_backend("plan9", root=self.root, max_object_bytes=8)

    def test_file_profiles_need_root_and_bound(self) -> None:
        with self.assertRaises(ValueError):
            backends.open_backend("macos", max_object_bytes=8)
        with self.assertRaises(ValueError):
            backends.open_backend("macos", root=self.root)

    def test_unsupported_platform_refuses(self) -> None:
        with (
            mock.patch.object(backends.sys, "platform", "win32"),
            self.assertRaises(BackendError),
        ):
            backends.open_backend("auto", root=self.root, max_object_bytes=8)

    def test_import_selects_no_provider(self) -> None:
        src = str(Path(__file__).resolve().parent.parent / "src")
        probe = (
            "import sys;"
            "import coding_adventures_content_addressable_storage.backends as b;"
            "mods = [m for m in sys.modules if m.endswith("
            "('.filesystem', '.macos', '._legacy'))];"
            "assert not mods, mods;"
            "assert b.open_backend('memory') is not None"
        )
        completed = subprocess.run(
            [sys.executable, "-c", probe],
            capture_output=True,
            text=True,
            env=dict(os.environ, PYTHONPATH=src),
            timeout=120,
        )
        self.assertEqual(completed.returncode, 0, completed.stderr)


if __name__ == "__main__":
    unittest.main()
