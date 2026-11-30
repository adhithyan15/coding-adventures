"""Exercise the private lease, its durable fence, and Windows kernel behavior."""

import contextlib
import ctypes as ct
import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
import warrant_lease_windows as lease

NATIVE = lease._Native
USER = "S-1-5-21-1-2-3-1001"
PRIVATE = (USER, True, [(0, 0, lease._FILE_ALL_ACCESS, USER)])


class FakeKernel:
    """Retain object IDs, handles, lock ownership and persisted bytes across owners."""

    def __init__(self):
        self.handles = {}
        self.serial = 10
        self.objects = {}
        self.fences = {}
        self.locks = set()
        self.fail = None
        self.writes = []
        self.private = PRIVATE

    def user_sid(self):
        return USER

    @contextlib.contextmanager
    def creation_security(self, sid):
        assert sid == USER
        yield PRIVATE

    def mkdir(self, path, attributes):
        assert attributes == PRIVATE
        self.objects.setdefault(path, b"private directory")

    def open(self, path, *, directory=False, create=None, write=False):
        if create is not None:
            assert create == PRIVATE and write and not directory
            if path in self.fences:
                err = OSError("exists")
                err.winerror = 80
                raise err
            self.fences[path] = b""
        elif not directory:
            assert path in self.fences
        self.serial += 1
        handle = self.serial
        self.handles[handle] = path
        self.objects.setdefault(path, os.fsencode(path))
        return handle

    def close_handle(self, handle):
        assert self.handles.pop(handle)

    def identity(self, handle, *, directory):
        path = self.handles[handle]
        if self.fail == "identity" and not directory:
            return str(handle).encode("ascii")  # the pathname reopen now disagrees
        if self.fail == "hardlink" and not directory:
            raise OSError("hard link")
        return self.objects[path]

    def security(self, handle):
        path = self.handles[handle]
        if path.name == "vos-d174-locks" or path.suffix == ".lock":
            return self.private
        return PRIVATE

    def lock(self, handle):
        path = self.handles[handle]
        if path in self.locks:
            raise OSError("busy")
        self.locks.add(path)

    def unlock(self, handle):
        self.locks.remove(self.handles[handle])

    def info(self, handle, cls, structure):
        assert cls == 1 and structure is lease._Standard
        return SimpleNamespace(size=len(self.fences[self.handles[handle]]))

    def write(self, handle, offset, data):
        path = self.handles[handle]
        assert path in self.locks
        if self.fail == "flush":
            raise OSError("flush refused")
        self.fences[path] = self.fences[path][:offset] + data
        self.writes.append((offset, data))

    def read(self, handle):
        fence = self.fences[self.handles[handle]]
        if fence not in (b"\0I", b"\0D"):
            raise OSError("unknown fence")
        return fence[1:]


class PortableLeaseTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.common, self.package = self.root / "metadata", self.root / "package"
        self.kernel = FakeKernel()
        native = mock.patch.object(lease, "_Native", return_value=self.kernel)
        native.start()
        self.addCleanup(native.stop)

    def acquire(self, package=None):
        return lease.WindowsPackageLease(
            self.common, package or self.package, deadline=time.monotonic() + 10
        )

    def test_actual_identity_key_and_busy_before_state_write(self):
        alias = self.root / "alternate-spelling"
        self.kernel.objects[alias] = self.kernel.objects[self.package] = (
            b"one native ID"
        )
        first = self.acquire()
        try:
            with self.assertRaisesRegex(OSError, "busy"):
                self.acquire(alias)
            self.assertEqual(self.kernel.writes, [(0, b"\0I")])
            first.mark_dirty()
            first.reset_idle(all_trees_quiescent=True)
        finally:
            first.close()
        second = self.acquire(alias)
        self.assertEqual(first.path, second.path)
        second.close()
        second.close()
        self.assertEqual(self.kernel.handles, {})
        self.assertEqual(self.kernel.writes, [(0, b"\0I"), (1, b"D"), (1, b"I")])

    def test_interruption_and_unknown_state_never_initialize_existing_file(self):
        first = self.acquire()
        first.mark_dirty()
        first.reset_idle(all_trees_quiescent=False)
        first.close()
        for value in (b"\0D", b"", b"\0", b"\0X", b"XI", b"\0Imore"):
            with self.subTest(value=value):
                self.kernel.fences[first.path] = value
                with self.assertRaises(OSError):
                    self.acquire()
                self.assertEqual(self.kernel.fences[first.path], value)
                self.assertEqual(self.kernel.handles, {})
                self.assertEqual(self.kernel.locks, set())

    def test_refuse_unsafe_existing_objects_and_clean_partial_handles(self):
        for stage in ("identity", "hardlink", "policy", "flush"):
            with self.subTest(stage=stage):
                self.kernel.fail = stage
                self.kernel.private = (
                    (USER, False, PRIVATE[2]) if stage == "policy" else PRIVATE
                )
                self.kernel.fences.clear()
                with self.assertRaises(OSError):
                    self.acquire()
                self.assertEqual(self.kernel.handles, {})
                self.assertEqual(self.kernel.locks, set())

    def test_nul_in_either_path_refuses_before_any_native_open(self):
        for common, package in (
            (self.root / "meta\0suffix", self.package),
            (self.common, self.root / "package\0suffix"),
        ):
            with (
                self.subTest(common=common, package=package),
                self.assertRaisesRegex(
                    ValueError, "invalid Windows lease directory path"
                ),
            ):
                lease.WindowsPackageLease(
                    common, package, deadline=time.monotonic() + 10
                )
        lease._Native.assert_not_called()

    def test_deadline_and_durability_error_block_dispatch(self):
        with self.assertRaises(TimeoutError):
            lease.WindowsPackageLease(
                self.common, self.package, deadline=time.monotonic() - 1
            )
        self.assertEqual(self.kernel.writes, [])
        owner = self.acquire()
        self.kernel.fail = "flush"
        try:
            with self.assertRaisesRegex(OSError, "flush"):
                owner.mark_dirty()
        finally:
            owner.close()

    def test_acl_trust_on_namespace_and_private_leaf(self):
        other = "S-1-1-0"
        read = 0x120089
        own_all = (0, 0, lease._FILE_ALL_ACCESS, USER)
        lease._common_policy((USER, False, [own_all, (0, 0, read, other)]), USER)
        # INHERIT_ONLY on the common parent grants no rights on that object.
        lease._common_policy(
            (USER, False, [own_all, (0, 8, lease._FILE_ALL_ACCESS, other)]), USER
        )
        for mask in [0x40, 0x40000, 0x80000, 0x10000, 0x40000000, 0x10000000]:
            with self.subTest(mask=mask), self.assertRaises(OSError):
                lease._common_policy(
                    (USER, False, [own_all, (0, 0, mask, other)]), USER
                )
        for policy in [
            (USER, False, [own_all]),
            (other, True, [own_all]),
            (USER, True, []),
            (USER, True, [own_all, (0, 0, read, other)]),
            (USER, True, [(0, 0x10, lease._FILE_ALL_ACCESS, USER)]),
        ]:
            with self.subTest(policy=policy), self.assertRaises(OSError):
                lease._private_policy(policy, USER)

    def test_state_write_checks_exact_byte_count_before_flush(self):
        api = object.__new__(NATIVE)
        api.SetFilePointerEx = mock.Mock(return_value=1)
        api.WriteFile = mock.Mock(return_value=1)  # leaves count at zero
        api.FlushFileBuffers = mock.Mock(return_value=1)
        with self.assertRaisesRegex(OSError, "incomplete"):
            api.write(90, 1, b"D")
        api.FlushFileBuffers.assert_not_called()

    def test_handle_type_links_file_identity_and_no_delete_sharing(self):
        api = object.__new__(NATIVE)
        api.CreateFileW = mock.Mock(return_value=111)
        api.open(self.common, directory=True)
        args = api.CreateFileW.call_args.args
        self.assertEqual(args[2:6], (3, None, 3, 0x00200000 | 0x02000000))
        api.open(self.package, create=123, write=True)
        args = api.CreateFileW.call_args.args
        self.assertEqual(args[2:6], (3, 123, 1, 0x00200000))
        api.GetFileType = mock.Mock(return_value=1)
        volume = 0xFEDCBA9898765432
        file_id = b"0123456789abcdef"
        for attributes, links, deleting, filetype, accepted in [
            (0, 1, False, 1, True),
            (0x400, 1, False, 1, False),
            (0x10, 1, False, 1, False),
            (0, 2, False, 1, False),
            (0, 1, True, 1, False),
            (0, 1, False, 3, False),
        ]:
            with self.subTest(
                attributes=attributes, links=links, deleting=deleting, filetype=filetype
            ):
                api.GetFileType.return_value = filetype
                api.info = mock.Mock(
                    side_effect=[
                        SimpleNamespace(attributes=attributes),
                        SimpleNamespace(
                            directory=False, links=links, deleting=deleting
                        ),
                        SimpleNamespace(volume=volume, identifier=file_id),
                    ]
                )
                if accepted:
                    self.assertEqual(
                        api.identity(111, directory=False),
                        volume.to_bytes(8, "little") + file_id,
                    )
                else:
                    with self.assertRaises(OSError):
                        api.identity(111, directory=False)


@unittest.skipUnless(
    sys.platform == "win32", "requires native Windows ACLs and locking"
)
class NativeLeaseTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.common = self.root / "test-metadata"
        self.package = self.root / "MixedCasePackage"
        native = lease._Native()
        with native.creation_security(native.user_sid()) as security:
            native.mkdir(self.common, security)
        self.package.mkdir()

    def acquire(self, package=None):
        return lease.WindowsPackageLease(
            self.common, package or self.package, deadline=time.monotonic() + 10
        )

    def test_private_acl_file_id_aliases_and_no_replace(self):
        api = lease._Native()
        aliases = [self.package, self.package.with_name(self.package.name.swapcase())]
        short = ct.WinDLL("kernel32", use_last_error=True).GetShortPathNameW
        short.argtypes = [ct.c_wchar_p, ct.POINTER(ct.c_wchar), lease._D]
        short.restype = lease._D
        out = ct.create_unicode_buffer(32768)
        if 0 < short(str(self.package), out, len(out)) < len(out):
            aliases.append(Path(out.value))  # 8.3 generation can be off on a volume.
        owner = self.acquire()
        try:
            for obj, is_dir in [(owner.path.parent, True), (owner.path, False)]:
                handle = api.open(obj, directory=is_dir)
                try:
                    lease._private_policy(api.security(handle), api.user_sid())
                finally:
                    api.close_handle(handle)
                with self.assertRaises(OSError):
                    obj.rename(obj.with_name(obj.name + "-moved"))
            for alias in aliases:
                if alias.exists():  # only physical aliases count on case-sensitive NTFS
                    with self.assertRaises(OSError):
                        self.acquire(alias)
            owner.mark_dirty()
            owner.reset_idle(all_trees_quiescent=True)
        finally:
            owner.close()
        for alias in aliases:
            if alias.exists():
                other = self.acquire(alias)
                try:
                    self.assertEqual(other.key, owner.key)
                finally:
                    other.close()

    def test_abrupt_decoupled_owner_death_preserves_dirty(self):
        script = """
import sys, time
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from warrant_lease_windows import WindowsPackageLease
owner = WindowsPackageLease(sys.argv[2], sys.argv[3], deadline=time.monotonic()+15)
owner.mark_dirty()
Path(sys.argv[4]).touch()
time.sleep(60)
"""
        marker = self.root / "ready"
        child = subprocess.Popen(
            [
                sys.executable,
                "-I",
                "-c",
                script,
                str(SCRIPTS),
                str(self.common),
                str(self.package),
                str(marker),
            ]
        )
        try:
            limit = time.monotonic() + 15
            while not marker.exists():
                self.assertIsNone(child.poll())
                self.assertLess(time.monotonic(), limit)
                time.sleep(0.025)
            with self.assertRaises(OSError) as busy:
                self.acquire()
            self.assertEqual(busy.exception.winerror, 33)  # ERROR_LOCK_VIOLATION
        finally:
            child.kill()
            child.wait(timeout=10)
        with self.assertRaisesRegex(OSError, "DIRTY"):
            self.acquire()

    def test_unsafe_common_namespace_refuses_before_creating_lease_directory(self):
        api = lease._Native()
        user = api.user_sid()
        self.common = self.root / "shared-metadata"
        sd = lease._P()
        api.check(
            api.ConvertStringSecurityDescriptorToSecurityDescriptorW(
                f"O:{user}D:P(A;;FA;;;{user})(A;;DC;;;WD)", 1, ct.byref(sd), None
            ),
            "test ACL",
        )
        try:
            attrs = lease._Attributes(ct.sizeof(lease._Attributes), sd, False)
            api.mkdir(self.common, ct.byref(attrs))
        finally:
            api.LocalFree(sd)
        with self.assertRaisesRegex(OSError, "namespace modification"):
            self.acquire()
        self.assertEqual(list(self.common.iterdir()), [])

    def test_rejects_extra_read_ace_on_preexisting_lease_directory(self):
        api = lease._Native()
        user = api.user_sid()
        sd = lease._P()
        api.check(
            api.ConvertStringSecurityDescriptorToSecurityDescriptorW(
                f"O:{user}D:P(A;;FA;;;{user})(A;;FR;;;WD)", 1, ct.byref(sd), None
            ),
            "test ACL",
        )
        try:
            attrs = lease._Attributes(ct.sizeof(lease._Attributes), sd, False)
            api.mkdir(self.common / "vos-d174-locks", ct.byref(attrs))
        finally:
            api.LocalFree(sd)
        with self.assertRaisesRegex(OSError, "current-user-only"):
            self.acquire()
        self.assertEqual(list((self.common / "vos-d174-locks").iterdir()), [])

    def test_rejects_preexisting_hardlink_without_changing_state(self):
        owner = self.acquire()
        owner.close()
        link = self.root / "second-name"
        os.link(owner.path, link)
        with self.assertRaises(OSError):
            self.acquire()
        self.assertEqual(link.read_bytes(), b"\0I")

    def test_junction_cannot_redirect_private_lease_creation(self):
        import _winapi

        junction = self.common / "vos-d174-locks"
        outside = self.root / "outside"
        outside.mkdir()
        _winapi.CreateJunction(str(outside), str(junction))
        try:
            with self.assertRaises(OSError):
                self.acquire()
            self.assertEqual(list(outside.iterdir()), [])
        finally:
            junction.rmdir()
