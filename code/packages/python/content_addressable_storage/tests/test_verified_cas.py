"""CAS02 conformance: opaque objects, explicit providers, and owned publication.

The tests use independent standard-library hashes as application-selected
providers. Filesystem tests qualify the private held-root Linux adapter, not
an adversarial-host sandbox. No Kiln module is imported by this test suite.
"""

from __future__ import annotations

import hashlib
import os
import pathlib
import pickle
import subprocess
import sys
import tempfile
import textwrap
import unittest
from unittest import mock

from coding_adventures_content_addressable_storage import (
    BackendError,
    CorruptObject,
    Digest,
    HashAlgorithm,
    InvalidDigest,
    MemoryBackend,
    MissingObject,
    ObjectTooLarge,
    VerifiedCAS,
)

SHA256 = HashAlgorithm("sha256", 32, lambda data: hashlib.sha256(data).digest())
SHA1 = HashAlgorithm("sha1", 20, lambda data: hashlib.sha1(data).digest())


class PureStoreTests(unittest.TestCase):
    def test_round_trip_and_deduplication_for_opaque_bytes(self) -> None:
        backend = MemoryBackend()
        cas = VerifiedCAS(backend, SHA256)
        for data in [b"", b"hello", bytes(range(256)), b"x" * 4096]:
            with self.subTest(size=len(data)):
                address = cas.put(data)
                self.assertEqual(address, cas.put(data))
                self.assertEqual(address.hex, hashlib.sha256(data).hexdigest())
                self.assertEqual(cas.get(address), data)

    def test_algorithm_is_selected_by_the_consumer_and_namespaced(self) -> None:
        backend = MemoryBackend()
        # This is a Git-shaped byte string; the store cannot interpret it.
        payload = b"blob 5\0hello"
        sha1_store, sha256_store = (
            VerifiedCAS(backend, SHA1),
            VerifiedCAS(backend, SHA256),
        )
        one, two = sha1_store.put(payload), sha256_store.put(payload)
        self.assertEqual(one.hex, hashlib.sha1(payload).hexdigest())
        self.assertEqual(two.hex, hashlib.sha256(payload).hexdigest())
        self.assertEqual(sha1_store.get(one), payload)
        self.assertEqual(sha256_store.get(two), payload)
        self.assertNotEqual(one, two)

    def test_wrong_algorithm_and_length_refuse_before_backend_access(self) -> None:
        backend = mock.Mock()
        cas = VerifiedCAS(backend, SHA256)
        for address in [
            Digest("sha1", bytes(20)),
            Digest("sha256", bytes(20)),
            "not a Digest",
        ]:
            with self.subTest(address=address), self.assertRaises(InvalidDigest):
                cas.get(address)  # type: ignore[arg-type]
        backend.read.assert_not_called()

    def test_hash_provider_output_and_payload_types_are_validated(self) -> None:
        for name in ["../outside", "SHA256", "", "a" * 33]:
            with self.subTest(name=name), self.assertRaises(InvalidDigest):
                HashAlgorithm(name, 32, lambda data: bytes(32))
        for size in [True, 0, 65]:
            with self.subTest(size=size), self.assertRaises(InvalidDigest):
                HashAlgorithm("test", size, lambda data: b"x")
        for result in [None, bytearray(32), bytes(31)]:
            backend = mock.Mock()
            provider = HashAlgorithm("test", 32, lambda data, result=result: result)  # type: ignore[arg-type,return-value]
            with self.subTest(result=type(result)), self.assertRaises(InvalidDigest):
                VerifiedCAS(backend, provider).put(b"payload")
            backend.put_if_absent.assert_not_called()
        with self.assertRaises(InvalidDigest):
            VerifiedCAS(MemoryBackend(), SHA256).put(bytearray(b"mutable"))  # type: ignore[arg-type]

    def test_digest_is_immutable_and_hex_is_strict(self) -> None:
        address = Digest.from_hex("sha256", "ab" * 32)
        self.assertEqual(address.value, bytes.fromhex("ab" * 32))
        self.assertEqual(address.hex, "ab" * 32)
        for text in ["AB" * 32, "a", "", "gg", "aa ", "00" * 65]:
            with self.subTest(text=text), self.assertRaises(InvalidDigest):
                Digest.from_hex("sha256", text)
        for value in [b"", bytes(65), bytearray(32)]:
            with self.subTest(value=type(value)), self.assertRaises(InvalidDigest):
                Digest("sha256", value)  # type: ignore[arg-type]
        with self.assertRaises(AttributeError):
            address.value = bytes(32)  # type: ignore[misc]

    def test_missing_corrupt_and_backend_failure_are_distinct(self) -> None:
        address = SHA256.digest(b"expected")
        cas = VerifiedCAS(MemoryBackend(), SHA256)
        with self.assertRaises(MissingObject):
            cas.get(address)
        corrupt = mock.Mock(read=mock.Mock(return_value=b"changed"))
        with self.assertRaises(CorruptObject):
            VerifiedCAS(corrupt, SHA256).get(address)
        failure = OSError("unit I/O failure")
        backend = mock.Mock(read=mock.Mock(side_effect=failure))
        with self.assertRaises(BackendError) as error:
            VerifiedCAS(backend, SHA256).get(address)
        self.assertIs(error.exception.__cause__, failure)
        self.assertNotIn("expected", str(error.exception))

    def test_existing_corrupt_or_colliding_bytes_are_not_accepted_on_put(self) -> None:
        backend = mock.Mock(put_if_absent=mock.Mock(return_value=b"other payload"))
        with self.assertRaises(CorruptObject):
            VerifiedCAS(backend, SHA256).put(b"requested payload")
        # Equal digests do not permit different stored bytes to replace the
        # requested object, even with an intentionally weak test hash.
        collision = HashAlgorithm("unit", 1, lambda data: b"x")
        with self.assertRaises(CorruptObject):
            VerifiedCAS(backend, collision).put(b"requested payload")

    def test_typed_backend_refusals_are_preserved(self) -> None:
        refusal = ObjectTooLarge(10, 5)
        backend = mock.Mock(put_if_absent=mock.Mock(side_effect=refusal))
        with self.assertRaises(ObjectTooLarge) as error:
            VerifiedCAS(backend, SHA256).put(b"payload")
        self.assertIs(error.exception, refusal)

    def test_provider_and_backend_protocol_failures_are_explicit(self) -> None:
        with self.assertRaises(InvalidDigest):
            HashAlgorithm("unit", 1, None)  # type: ignore[arg-type]
        provider = HashAlgorithm(
            "unit", 1, mock.Mock(side_effect=RuntimeError("provider"))
        )
        with self.assertRaisesRegex(InvalidDigest, "provider failed"):
            provider.digest(b"content")
        with self.assertRaises(InvalidDigest):
            VerifiedCAS(MemoryBackend(), None)  # type: ignore[arg-type]
        with self.assertRaises(BackendError):
            VerifiedCAS(object(), SHA256)  # type: ignore[arg-type]
        bad = mock.Mock(put_if_absent=mock.Mock(side_effect=OSError("storage failure")))
        with self.assertRaises(BackendError) as failure:
            VerifiedCAS(bad, SHA256).put(b"secret payload")
        self.assertNotIn("secret payload", str(failure.exception))
        refusal = CorruptObject(SHA256.digest(b"expected"))
        with self.assertRaises(CorruptObject) as preserved:
            VerifiedCAS(mock.Mock(read=mock.Mock(side_effect=refusal)), SHA256).get(
                SHA256.digest(b"expected")
            )
        self.assertIs(preserved.exception, refusal)
        with self.assertRaises(CorruptObject):
            VerifiedCAS(mock.Mock(read=mock.Mock(return_value=None)), SHA256).get(
                SHA256.digest(b"expected")
            )

    def test_memory_refuses_mutable_payloads_and_untyped_addresses(
        self,
    ) -> None:
        backend = MemoryBackend()
        with self.assertRaises(InvalidDigest):
            backend.read("not an address")  # type: ignore[arg-type]
        with self.assertRaises(InvalidDigest):
            backend.put_if_absent(SHA256.digest(b"x"), bytearray(b"x"))  # type: ignore[arg-type]

    def test_pure_imports_do_not_load_filesystem_or_legacy_adapters(self) -> None:
        source = pathlib.Path(__file__).resolve().parents[1] / "src"
        script = "\n".join(
            [
                "import sys",
                "sys.path.insert(0, " + repr(str(source)) + ")",
                "import coding_adventures_content_addressable_storage as cas",
                "assert cas.VerifiedCAS and cas.MemoryBackend",
                "prefix = 'coding_adventures_content_addressable_storage.'",
                "assert prefix + 'filesystem' not in sys.modules",
                "assert prefix + '_legacy' not in sys.modules",
                "assert 'coding_adventures_sha1' not in sys.modules",
            ]
        )
        result = subprocess.run(
            [sys.executable, "-I", "-S", "-c", script], capture_output=True, check=False
        )
        self.assertEqual(result.returncode, 0, result.stderr.decode())

    def test_consumer_filelike_backend_needs_no_native_resource_provider(self) -> None:
        source = pathlib.Path(__file__).resolve().parents[1] / "src"
        # Preload Python's pure data/type infrastructure before guarding the
        # CAS import. Module loading itself uses the interpreter's loader;
        # CAS operations below cannot select an OS/native backend or handles.
        script = textwrap.dedent("""
            import builtins
            import dataclasses
            import hashlib
            import io
            import os
            import re
            import sys
            from typing import Protocol

            sys.path.insert(0, __CAS_SOURCE__)
            original_import = builtins.__import__
            denied = {'os', 'pathlib', 'tempfile', 'socket', 'subprocess'}

            def guarded_import(name, globals=None, locals=None, fromlist=(), level=0):
                requested = fromlist or ()
                if (name in denied or name.endswith('.filesystem')
                        or name.endswith('._legacy')
                        or name in {'filesystem', '_legacy'}
                        or any(item in {'filesystem', '_legacy', 'LinuxFileBackend',
                                        'FileBackend', 'LocalDiskStore'}
                               for item in requested)):
                    raise AssertionError('native resource provider selected')
                return original_import(name, globals, locals, fromlist, level)

            builtins.__import__ = guarded_import
            from coding_adventures_content_addressable_storage import (
                CorruptObject, Digest, HashAlgorithm, MissingObject,
                ObjectBackend, VerifiedCAS,
            )

            class ByteFile(Protocol):
                def getvalue(self) -> bytes: ...

            class FileContainer(Protocol):
                def lookup(self, address: Digest) -> ByteFile: ...
                def insert_once(self, address: Digest, data: bytes) -> ByteFile: ...

            class StreamFiles:
                def __init__(self):
                    self.files = dict()
                def lookup(self, address):
                    return self.files[address]
                def insert_once(self, address, data):
                    # The supplied synchronous container owns the atomic
                    # insert-if-absent primitive. This in-process test does
                    # not qualify browser/OPFS transaction semantics.
                    return self.files.setdefault(address, io.BytesIO(data))

            class FileLikeBackend(ObjectBackend):
                def __init__(self, files: FileContainer):
                    self.files = files
                def read(self, address: Digest) -> bytes:
                    return self.files.lookup(address).getvalue()
                def put_if_absent(self, address: Digest, data: bytes) -> bytes:
                    return self.files.insert_once(address, data).getvalue()

            def forbidden_io(*args, **kwargs):
                raise AssertionError('native resource operation attempted')

            builtins.open = forbidden_io
            builtins.input = forbidden_io
            for operation in ('open', 'read', 'write', 'stat', 'lstat', 'fstat',
                              'mkdir', 'link', 'unlink', 'listdir', 'scandir',
                              'rename', 'replace', 'remove', 'rmdir', 'chdir'):
                setattr(os, operation, forbidden_io)

            files = StreamFiles()
            algorithm = HashAlgorithm('sha256', 32,
                                      lambda data: hashlib.sha256(data).digest())
            cas = VerifiedCAS(FileLikeBackend(files), algorithm)
            data = b'filelike opaque bytes'
            address = cas.put(data)
            assert cas.get(address) == data
            assert cas.put(data) == address and len(files.files) == 1
            assert isinstance(files.files[address], io.BytesIO)
            try:
                cas.get(algorithm.digest(b'absent'))
            except MissingObject:
                pass
            else:
                raise AssertionError('missing virtual file accepted')
            stream = files.files[address]
            stream.seek(0)
            stream.write(b'corrupt')
            stream.truncate()
            for operation in (lambda: cas.get(address), lambda: cas.put(data)):
                try:
                    operation()
                except CorruptObject:
                    pass
                else:
                    raise AssertionError('corrupt virtual file accepted')
            prefix = 'coding_adventures_content_addressable_storage.'
            assert prefix + 'filesystem' not in sys.modules
            assert prefix + '_legacy' not in sys.modules
        """).replace("__CAS_SOURCE__", repr(str(source)))
        result = subprocess.run(
            [sys.executable, "-I", "-S", "-c", script],
            capture_output=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr.decode())

    def test_legacy_type_identity_and_pickle_paths_stay_stable(self) -> None:
        from coding_adventures_content_addressable_storage import (
            BlobStore,
            ContentAddressableStore,
            _decode_hex_prefix,
            _legacy,
        )

        self.assertIs(BlobStore, _legacy.BlobStore)
        self.assertIs(ContentAddressableStore, _legacy.ContentAddressableStore)
        self.assertEqual(
            ContentAddressableStore.__module__,
            "coding_adventures_content_addressable_storage",
        )
        self.assertIs(
            pickle.loads(pickle.dumps(ContentAddressableStore)), ContentAddressableStore
        )
        self.assertEqual(_decode_hex_prefix("ab"), b"\xab")


@unittest.skipUnless(
    sys.platform == "linux",
    "CAS02 descriptor-relative filesystem profile is Linux-only",
)
class FileStoreTests(unittest.TestCase):
    def setUp(self) -> None:
        from coding_adventures_content_addressable_storage import LinuxFileBackend

        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = pathlib.Path(self.tmp.name)
        self.backend = LinuxFileBackend(self.root, max_object_bytes=1 << 20)
        self.addCleanup(self.backend.close)
        self.cas = VerifiedCAS(self.backend, SHA256)

    def test_disk_and_memory_produce_identical_addresses(self) -> None:
        for data in [b"", b"file", bytes(range(256))]:
            address = self.cas.put(data)
            self.assertEqual(address, VerifiedCAS(MemoryBackend(), SHA256).put(data))
            self.assertEqual(self.cas.get(address), data)
            self.assertEqual(self.cas.put(data), address)
            self.assertEqual((self.root / "sha256" / address.hex).read_bytes(), data)
        self.assertEqual(list(self.root.rglob(".pending-*")), [])

    def test_corrupt_existing_object_is_not_overwritten(self) -> None:
        address = self.cas.put(b"original")
        path = self.root / "sha256" / address.hex
        path.chmod(0o600)
        path.write_bytes(b"corrupt")
        with self.assertRaises(CorruptObject):
            self.cas.get(address)
        with self.assertRaises(CorruptObject):
            self.cas.put(b"original")
        self.assertEqual(path.read_bytes(), b"corrupt")

    def test_bound_refusal_and_missing_object(self) -> None:
        with self.assertRaises(MissingObject):
            self.cas.get(SHA256.digest(b"absent"))
        with self.assertRaises(ObjectTooLarge):
            self.cas.put(bytes((1 << 20) + 1))

    def test_root_and_descendant_symlinks_do_not_redirect(self) -> None:
        from coding_adventures_content_addressable_storage import LinuxFileBackend

        outside = self.root / "outside"
        outside.mkdir()
        link = self.root / "root-link"
        link.symlink_to(outside, target_is_directory=True)
        with self.assertRaises(OSError):
            LinuxFileBackend(link, max_object_bytes=100)
        (self.root / "sha256").symlink_to(outside, target_is_directory=True)
        with self.assertRaises(BackendError):
            self.cas.put(b"must stay inside")
        self.assertEqual(list(outside.iterdir()), [])

    def test_leaf_symlink_and_fifo_are_refused_without_blocking(self) -> None:
        directory = self.root / "sha256"
        directory.mkdir()
        address = SHA256.digest(b"object")
        leaf = directory / address.hex
        target = self.root / "target"
        target.write_bytes(b"outside target")
        leaf.symlink_to(target)
        with self.assertRaises(BackendError):
            self.cas.get(address)
        leaf.unlink()
        os.mkfifo(leaf)
        with self.assertRaises(CorruptObject):
            self.cas.get(address)
        self.assertEqual(target.read_bytes(), b"outside target")

    def test_close_is_idempotent_and_operations_after_close_refuse(self) -> None:
        self.backend.close()
        self.backend.close()
        with self.assertRaises(BackendError):
            self.cas.put(b"closed")
        with self.assertRaises(BackendError):
            self.cas.get(SHA256.digest(b"closed"))

    def test_partial_write_failure_removes_only_owned_temporary(self) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        with (
            mock.patch.object(
                filesystem.os, "write", side_effect=OSError("unit disk failure")
            ),
            self.assertRaises(BackendError),
        ):
            self.cas.put(b"new object")
        self.assertEqual(list(self.root.rglob(".pending-*")), [])
        self.assertFalse(
            (self.root / "sha256" / SHA256.digest(b"new object").hex).exists()
        )

    def test_constructor_bounds_missing_root_and_context(
        self,
    ) -> None:
        from coding_adventures_content_addressable_storage import (
            LinuxFileBackend,
            filesystem,
        )

        for limit in [True, 0, -1]:
            with self.subTest(limit=limit), self.assertRaises(ValueError):
                LinuxFileBackend(self.root, max_object_bytes=limit)
        missing = self.root / "not-created-implicitly"
        with self.assertRaises(FileNotFoundError):
            LinuxFileBackend(missing, max_object_bytes=10)
        self.assertFalse(missing.exists())
        with (
            mock.patch.object(filesystem.sys, "platform", "unsupported"),
            self.assertRaises(BackendError),
        ):
            LinuxFileBackend(self.root, max_object_bytes=10)
        with LinuxFileBackend(self.root, max_object_bytes=100) as selected:
            cas = VerifiedCAS(selected, SHA256)
            self.assertEqual(cas.get(cas.put(b"selected")), b"selected")
        with self.assertRaises(BackendError):
            selected.__enter__()
        with self.assertRaises(InvalidDigest):
            self.backend.read("not a digest")  # type: ignore[arg-type]
        with self.assertRaises(InvalidDigest):
            self.backend.put_if_absent(SHA256.digest(b"x"), bytearray(b"x"))  # type: ignore[arg-type]

    def test_collision_bound_preserves_unowned_pending_entries(self) -> None:
        address = SHA256.digest(b"new object")
        directory = self.root / address.algorithm
        directory.mkdir()
        for counter in range(64):
            (directory / f".pending-{address.hex}-{counter}").write_bytes(b"unowned")
        with self.assertRaisesRegex(BackendError, "collision bound"):
            self.cas.put(b"new object")
        self.assertEqual(len(list(directory.iterdir())), 64)
        self.assertTrue(
            all(path.read_bytes() == b"unowned" for path in directory.iterdir())
        )

    def test_short_writes_complete_and_zero_progress_cleans_up(self) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        real_write = filesystem.os.write
        with mock.patch.object(
            filesystem.os,
            "write",
            side_effect=lambda fd, data: real_write(fd, data[:1]),
        ):
            self.assertEqual(
                self.cas.get(self.cas.put(b"short writes")), b"short writes"
            )
        with (
            mock.patch.object(filesystem.os, "write", return_value=0),
            self.assertRaises(BackendError),
        ):
            self.cas.put(b"no progress")
        self.assertEqual(list(self.root.rglob(".pending-*")), [])

    def test_concurrent_publication_verifies_winners_actual_bytes(self) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        def winner(source: str, destination: str, **kwargs: object) -> None:
            directory = kwargs["dst_dir_fd"]
            fd = os.open(
                destination,
                os.O_WRONLY | os.O_CREAT | os.O_EXCL,
                0o600,
                dir_fd=directory,
            )
            try:
                os.write(fd, b"other writer's corrupt payload")
            finally:
                os.close(fd)
            raise FileExistsError(destination)

        with (
            mock.patch.object(filesystem.os, "link", side_effect=winner),
            self.assertRaises(CorruptObject),
        ):
            self.cas.put(b"requested payload")
        path = self.root / "sha256" / SHA256.digest(b"requested payload").hex
        self.assertEqual(path.read_bytes(), b"other writer's corrupt payload")
        self.assertEqual(list(self.root.rglob(".pending-*")), [])

    def test_namespace_replacement_refuses_publication(
        self,
    ) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        real_sync = filesystem.os.fsync
        outside = self.root / "outside"
        outside.mkdir()

        def replace_namespace(fd: int) -> None:
            real_sync(fd)
            (self.root / "sha256").rename(self.root / "retired")
            (self.root / "sha256").symlink_to(outside, target_is_directory=True)

        with (
            mock.patch.object(filesystem.os, "fsync", side_effect=replace_namespace),
            self.assertRaisesRegex(BackendError, "namespace binding changed"),
        ):
            self.cas.put(b"must not publish through replacement")
        self.assertEqual(list(outside.iterdir()), [])
        self.assertEqual(list((self.root / "retired").iterdir()), [])

    def test_uncertain_pending_name_is_preserved_instead_of_deleted(self) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        real_sync = filesystem.os.fsync
        unknown = []

        def replace_pending(fd: int) -> None:
            real_sync(fd)
            pending = next((self.root / "sha256").glob(".pending-*"))
            pending.rename(self.root / "preserved-original")
            pending.write_bytes(b"unidentified replacement")
            unknown.append(pending)

        with (
            mock.patch.object(filesystem.os, "fsync", side_effect=replace_pending),
            self.assertRaisesRegex(BackendError, "binding changed"),
        ):
            self.cas.put(b"owned source")
        self.assertEqual(unknown[0].read_bytes(), b"unidentified replacement")
        self.assertEqual(
            (self.root / "preserved-original").read_bytes(), b"owned source"
        )
        self.assertFalse(
            (self.root / "sha256" / SHA256.digest(b"owned source").hex).exists()
        )

    def test_unbounded_or_unstable_existing_bytes_are_not_accepted(self) -> None:
        from coding_adventures_content_addressable_storage import filesystem

        address = self.cas.put(b"original")
        path = self.root / "sha256" / address.hex
        path.chmod(0o600)
        real_read = filesystem.os.read
        changed = False

        def mutate_during_read(fd: int, size: int) -> bytes:
            nonlocal changed
            result = real_read(fd, size)
            if not changed:
                changed = True
                path.write_bytes(b"different size and content")
            return result

        with (
            mock.patch.object(filesystem.os, "read", side_effect=mutate_during_read),
            self.assertRaises(CorruptObject),
        ):
            self.cas.get(address)
        path.write_bytes(bytes((1 << 20) + 1))
        with self.assertRaises(ObjectTooLarge):
            self.cas.get(address)


if __name__ == "__main__":
    unittest.main()
