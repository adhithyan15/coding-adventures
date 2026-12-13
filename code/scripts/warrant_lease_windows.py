"""Windows-backed D174 package lease for a trusted Git common directory.

The persistent two-byte file contains a lock range followed by the crash fence.
Only this module creates lease objects. Existing objects must already have the
same protected current-user security policy as a newly created object.
The common Git directory may also trust LocalSystem and Administrators with
namespace modification. The private directory and lock file grant only the
current token user access.
"""

from __future__ import annotations

import ctypes as ct
import hashlib
import os
import secrets
import sys
import time
from contextlib import ExitStack, contextmanager
from pathlib import Path

_P = ct.c_void_p
_D = ct.c_uint32
_B = ct.c_int32
_W = ct.c_uint16
_FILE_ALL_ACCESS = 0x001F01FF
_READ_CONTROL = 0x20000
_READ_ATTRIBUTES = 0x80
_INVALID_HANDLE = ct.c_void_p(-1).value


class _Attributes(ct.Structure):
    _fields_ = [("length", _D), ("descriptor", _P), ("inheritable", _B)]


class _FileID(ct.Structure):
    _fields_ = [("volume", ct.c_uint64), ("identifier", ct.c_ubyte * 16)]


class _Tags(ct.Structure):
    _fields_ = [("attributes", _D), ("tag", _D)]


class _Standard(ct.Structure):
    _fields_ = [
        ("allocation", ct.c_int64),
        ("size", ct.c_int64),
        ("links", _D),
        ("deleting", ct.c_ubyte),
        ("directory", ct.c_ubyte),
    ]


class _Overlapped(ct.Structure):
    _fields_ = [
        ("internal", ct.c_size_t),
        ("internal_high", ct.c_size_t),
        ("offset", _D),
        ("offset_high", _D),
        ("event", _P),
    ]


class _Ace(ct.Structure):
    _fields_ = [
        ("kind", ct.c_ubyte),
        ("flags", ct.c_ubyte),
        ("size", _W),
        ("mask", _D),
    ]


class _ACLSize(ct.Structure):
    _fields_ = [("count", _D), ("used", _D), ("free", _D)]


def _check_deadline(deadline):
    if time.monotonic() >= deadline:
        raise TimeoutError("D174 Windows lease deadline expired")


class _Native:
    def __init__(self):
        if sys.platform != "win32":
            raise OSError("Windows package lease requires Windows")
        kernel = ct.WinDLL("kernel32", use_last_error=True)
        security = ct.WinDLL("advapi32", use_last_error=True)
        wide = ct.c_wchar_p
        pointer = ct.POINTER(_P)
        dword = ct.POINTER(_D)
        functions = (
            (kernel, "CreateFileW", _P, [wide, _D, _D, _P, _D, _D, _P]),
            (kernel, "CreateDirectoryW", _B, [wide, _P]),
            (kernel, "GetFileInformationByHandleEx", _B, [_P, ct.c_int, _P, _D]),
            (kernel, "SetFileInformationByHandle", _B, [_P, ct.c_int, _P, _D]),
            (kernel, "GetFileType", _D, [_P]),
            (kernel, "CloseHandle", _B, [_P]),
            (kernel, "LocalFree", _P, [_P]),
            (kernel, "GetCurrentProcess", _P, []),
            (kernel, "FlushFileBuffers", _B, [_P]),
            (kernel, "SetFilePointerEx", _B, [_P, ct.c_int64, _P, _D]),
            (kernel, "ReadFile", _B, [_P, _P, _D, dword, _P]),
            (kernel, "WriteFile", _B, [_P, _P, _D, dword, _P]),
            (kernel, "LockFileEx", _B, [_P, _D, _D, _D, _D, _P]),
            (kernel, "UnlockFileEx", _B, [_P, _D, _D, _D, _P]),
            (security, "OpenProcessToken", _B, [_P, _D, pointer]),
            (security, "GetTokenInformation", _B, [_P, ct.c_int, _P, _D, dword]),
            (security, "ConvertSidToStringSidW", _B, [_P, pointer]),
            (
                security,
                "ConvertStringSecurityDescriptorToSecurityDescriptorW",
                _B,
                [wide, _D, pointer, dword],
            ),
            (
                security,
                "GetSecurityInfo",
                _D,
                [_P, ct.c_int, _D, pointer, pointer, pointer, pointer, pointer],
            ),
            (security, "GetSecurityDescriptorControl", _B, [_P, ct.POINTER(_W), dword]),
            (security, "GetAclInformation", _B, [_P, _P, _D, ct.c_int]),
            (security, "GetAce", _B, [_P, _D, pointer]),
            (security, "IsValidSid", _B, [_P]),
            (security, "GetLengthSid", _D, [_P]),
        )
        for library, name, result, arguments in functions:
            fn = getattr(library, name)
            fn.argtypes, fn.restype = arguments, result
            setattr(self, name, fn)

    @staticmethod
    def check(ok, operation, error=None):
        if not ok:
            code = ct.get_last_error() if error is None else error
            raise OSError(None, f"D174 Windows lease {operation} failed", None, code)

    def close_handle(self, handle):
        self.check(self.CloseHandle(handle), "CloseHandle")

    def sid_text(self, sid):
        text = _P()
        self.check(
            self.ConvertSidToStringSidW(sid, ct.byref(text)), "ConvertSidToStringSidW"
        )
        try:
            return ct.wstring_at(text)
        finally:
            self.LocalFree(text)

    def user_sid(self):
        token = _P()
        self.check(
            self.OpenProcessToken(self.GetCurrentProcess(), 8, ct.byref(token)),
            "OpenProcessToken",
        )
        try:
            needed = _D()
            sized = self.GetTokenInformation(token, 1, None, 0, ct.byref(needed))
            if (
                sized
                or ct.get_last_error() != 122
                or not ct.sizeof(_P) <= needed.value <= 65536
            ):
                raise OSError("invalid Windows TokenUser size")
            storage = ct.create_string_buffer(needed.value)
            self.check(
                self.GetTokenInformation(token, 1, storage, needed, ct.byref(needed)),
                "GetTokenInformation(TokenUser)",
            )
            return self.sid_text(_P.from_buffer(storage))
        finally:
            self.close_handle(token)

    @contextmanager
    def creation_security(self, sid, *, inherit_to_children=False):
        descriptor = _P()
        flags = "OICI" if inherit_to_children else ""
        self.check(
            self.ConvertStringSecurityDescriptorToSecurityDescriptorW(
                f"O:{sid}D:P(A;{flags};FA;;;{sid})", 1, ct.byref(descriptor), None
            ),
            "owner-only security descriptor",
        )
        try:
            attributes = _Attributes(ct.sizeof(_Attributes), descriptor, False)
            yield ct.byref(attributes)
        finally:
            self.LocalFree(descriptor)

    def security(self, handle):
        owner, dacl, descriptor = _P(), _P(), _P()
        code = self.GetSecurityInfo(
            handle,
            1,
            5,
            ct.byref(owner),
            None,
            ct.byref(dacl),
            None,
            ct.byref(descriptor),
        )
        self.check(code == 0, "GetSecurityInfo", code)
        try:
            if not owner or not dacl:
                raise OSError("Windows lease requires an owner and a non-null DACL")
            control, revision = _W(), _D()
            self.check(
                self.GetSecurityDescriptorControl(
                    descriptor, ct.byref(control), ct.byref(revision)
                ),
                "GetSecurityDescriptorControl",
            )
            info = _ACLSize()
            self.check(
                self.GetAclInformation(dacl, ct.byref(info), ct.sizeof(info), 2),
                "GetAclInformation",
            )
            aces = []
            for index in range(info.count):
                entry = _P()
                self.check(self.GetAce(dacl, index, ct.byref(entry)), "GetAce")
                ace = _Ace.from_address(entry.value)
                if ace.kind not in (0, 1) or ace.size < ct.sizeof(_Ace) + 8:
                    raise OSError("unsupported Windows lease ACL entry")
                sid = entry.value + ct.sizeof(_Ace)
                if not self.IsValidSid(sid) or self.GetLengthSid(
                    sid
                ) > ace.size - ct.sizeof(_Ace):
                    raise OSError("invalid Windows lease ACL SID")
                aces.append((ace.kind, ace.flags, ace.mask, self.sid_text(sid)))
            return self.sid_text(owner), bool(control.value & 0x1000), aces
        finally:
            self.LocalFree(descriptor)

    def open(
        self,
        path,
        *,
        directory=False,
        create=None,
        write=False,
        delete=False,
        share_delete=False,
    ):
        access = _READ_CONTROL | _READ_ATTRIBUTES
        if write:
            access |= 0x80000000 | 0x40000000  # GENERIC_READ | GENERIC_WRITE
        if delete:
            access |= (
                0x10000  # DELETE, used for disposition of the exact opened object.
            )
        # A verification reopen must share the existing owner's DELETE access.
        # The first handle continues to deny delete sharing until it closes.
        sharing = 3 | (4 if share_delete else 0)
        flags = 0x00200000 | (0x02000000 if directory else 0)
        handle = self.CreateFileW(
            str(path),
            access,
            sharing,
            create,
            1 if create is not None else 3,
            flags,
            None,
        )
        self.check(handle != _INVALID_HANDLE, "CreateFileW")
        return handle

    def info(self, handle, info_class, structure):
        result = structure()
        self.check(
            self.GetFileInformationByHandleEx(
                handle, info_class, ct.byref(result), ct.sizeof(result)
            ),
            "GetFileInformationByHandleEx",
        )
        return result

    def identity(self, handle, *, directory):
        tags = self.info(handle, 9, _Tags)
        standard = self.info(handle, 1, _Standard)
        if (
            self.GetFileType(handle) != 1
            or tags.attributes & 0x400
            or standard.deleting
            or bool(tags.attributes & 0x10) != directory
            or bool(standard.directory) != directory
            or (not directory and standard.links != 1)
        ):
            raise OSError(
                "unsafe Windows lease object type, reparse point, or link count"
            )
        file_id = self.info(handle, 18, _FileID)
        identifier = bytes(file_id.identifier)
        if identifier == bytes(16):
            raise OSError("Windows lease filesystem supplied no file identity")
        return file_id.volume.to_bytes(8, "little") + identifier

    def mkdir(self, path, attributes, *, exclusive=False):
        if not self.CreateDirectoryW(str(path), attributes):
            error = ct.get_last_error()
            self.check(not exclusive and error == 183, "CreateDirectoryW", error)

    def dispose(self, handle):
        # FILE_DISPOSITION_INFO.DeleteFile is one NT BOOLEAN. Deletion occurs
        # on close; a nonempty directory or incompatible open handle refuses.
        delete = ct.c_ubyte(1)
        self.check(
            self.SetFileInformationByHandle(
                handle, 4, ct.byref(delete), ct.sizeof(delete)
            ),
            "SetFileInformationByHandle(FileDispositionInfo)",
        )

    def lock(self, handle):
        position = _Overlapped()
        # LOCKFILE_FAIL_IMMEDIATELY | LOCKFILE_EXCLUSIVE_LOCK, offset zero.
        self.check(
            self.LockFileEx(handle, 3, 0, 1, 0, ct.byref(position)),
            "LockFileEx(nonblocking)",
        )

    def unlock(self, handle):
        self.check(
            self.UnlockFileEx(handle, 0, 1, 0, ct.byref(_Overlapped())), "UnlockFileEx"
        )

    def read(self, handle):
        if self.info(handle, 1, _Standard).size != 2:
            raise OSError("unknown or incomplete Windows lease crash fence")
        buf, count = ct.create_string_buffer(2), _D()
        self.check(self.SetFilePointerEx(handle, 0, None, 0), "seek state")
        self.check(self.ReadFile(handle, buf, 2, ct.byref(count), None), "read state")
        if count.value != 2 or buf.raw not in (b"\0I", b"\0D"):
            raise OSError("unknown or incomplete Windows lease crash fence")
        return buf.raw[1:]

    def write(self, handle, offset, data):
        count = _D()
        self.check(self.SetFilePointerEx(handle, offset, None, 0), "seek state")
        self.check(
            self.WriteFile(handle, data, len(data), ct.byref(count), None),
            "write state",
        )
        if count.value != len(data):
            raise OSError("incomplete Windows lease state write")
        self.check(self.FlushFileBuffers(handle), "flush state")


def _private_policy(security, user, *, inherit_to_children=False):
    owner, protected, aces = security
    flags = (
        3 if inherit_to_children else 0
    )  # OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE
    if owner != user or not protected or aces != [(0, flags, _FILE_ALL_ACCESS, user)]:
        raise OSError("Windows lease requires a protected current-user-only DACL")


def _common_policy(security, user, *, private_parent_recheck=False):
    # The trusted common directory may grant ordinary read access. Do not let
    # another principal replace the lease directory between two invocations.
    owner, _, aces = security
    trusted = {user, "S-1-5-18", "S-1-5-32-544"}  # User, LocalSystem, Administrators.
    if owner not in trusted:
        raise OSError("untrusted Windows Git metadata owner")
    namespace = 0x40 | 0x10000  # DELETE_CHILD | DELETE
    security_rights = 0x40000 | 0x80000  # WRITE_DAC | WRITE_OWNER
    generic = 0x40000000 | 0x10000000  # GENERIC_WRITE | GENERIC_ALL
    metadata = 0x110  # Write attributes or extended attributes.
    unsafe = namespace | security_rights | generic | metadata
    for kind, flags, mask, sid in aces:
        if kind == 0 and not flags & 0x08 and sid not in trusted and mask & unsafe:
            stage = (
                "private-parent-recheck" if private_parent_recheck else "lease-admission"
            )
            rights = ",".join(
                name
                for name, bits in (
                    ("namespace", namespace),
                    ("security", security_rights),
                    ("generic", generic),
                    ("metadata", metadata),
                )
                if mask & bits
            )
            grant = "inherited" if flags & 0x10 else "explicit"
            raise OSError(
                "Windows Git parent permits untrusted lease namespace modification "
                f"(stage={stage} rights={rights} grant={grant})"
            )


class WindowsPackageLease:
    """Exclusive lease. The caller alone establishes when all trees are quiescent."""

    def __init__(self, common_dir, package, *, deadline):
        _check_deadline(deadline)
        common_dir, package = Path(common_dir), Path(package)
        for target in (common_dir, package):
            if (
                "\0" in os.fspath(target)
                or not target.is_absolute()
                or ".." in target.parts
                or len(os.fsencode(target)) > 16 * 1024
            ):
                raise ValueError("invalid Windows lease directory path")
        self._api = api = _Native()
        self._deadline = deadline
        self._owned = ExitStack()
        self._closed = False
        with ExitStack() as rollback:
            rollback.callback(self.close)
            sid = api.user_sid()
            pinned = {}
            for target in (common_dir, package):
                for part in (*reversed(target.parents), target):
                    _check_deadline(deadline)
                    # Case-sensitive NTFS directories exist. Share an open only
                    # for an identical spelling; the package key uses kernel IDs.
                    if str(part) not in pinned:
                        handle = self._hold(part, directory=True)
                        pinned[str(part)] = (
                            handle,
                            api.identity(handle, directory=True),
                        )
            common = pinned[str(common_dir)][0]
            _common_policy(api.security(common), sid)
            self._common = common
            self._sid = sid
            package_id = pinned[str(package)][1]
            self.key = hashlib.sha256(
                b"vos-d174-package-lease-windows-id-v1\0" + package_id
            ).hexdigest()
            directory = common_dir / "vos-d174-locks"
            self.path = directory / (self.key + ".lock")
            with api.creation_security(sid) as attributes:
                api.mkdir(directory, attributes)
                parent = self._hold(directory, directory=True)
                self._parent = parent
                self._parent_identity = api.identity(parent, directory=True)
                _private_policy(api.security(parent), sid)
                try:
                    handle = self._hold(self.path, create=attributes, write=True)
                    created = True
                except OSError as error:
                    if getattr(error, "winerror", None) not in (80, 183):
                        raise
                    handle = self._hold(self.path, write=True)
                    created = False
            self._handle = handle
            self._identity = api.identity(handle, directory=False)
            _private_policy(api.security(handle), sid)
            api.lock(handle)
            self._owned.callback(api.unlock, handle)
            self._check_binding()
            if created:
                if api.info(handle, 1, _Standard).size != 0:
                    raise OSError("new Windows lease file was not empty")
                api.write(handle, 0, b"\0I")
            if api.read(handle) != b"I":
                raise OSError("previous D174 lifecycle left a DIRTY Windows lease")
            _check_deadline(deadline)
            rollback.pop_all()

    def _hold(self, path, **kwargs):
        handle = self._api.open(path, **kwargs)
        self._owned.callback(self._api.close_handle, handle)
        return handle

    def _check_binding(self):
        if self._closed:
            raise ValueError("Windows package lease is closed")
        api = self._api
        reopened = api.open(self.path)
        try:
            if (
                api.identity(self._handle, directory=False) != self._identity
                or api.identity(reopened, directory=False) != self._identity
            ):
                raise OSError("Windows lease pathname identity changed")
        finally:
            api.close_handle(reopened)

    def mark_dirty(self):
        _check_deadline(self._deadline)
        self._check_binding()
        if self._api.read(self._handle) != b"I":
            raise OSError("Windows lease is not IDLE")
        self._api.write(self._handle, 1, b"D")

    def _verify_private_parent(self):
        self._check_binding()
        api = self._api
        _common_policy(
            api.security(self._common), self._sid, private_parent_recheck=True
        )
        _private_policy(api.security(self._parent), self._sid)
        named = api.open(self.path.parent, directory=True)
        try:
            if (
                api.identity(named, directory=True) != self._parent_identity
                or api.identity(self._parent, directory=True) != self._parent_identity
            ):
                raise OSError("Windows private lease directory identity changed")
        finally:
            api.close_handle(named)

    def create_private_run_directory(self):
        """Create the fresh, lease-scoped namespace for one runner handoff."""
        return WindowsPrivateRunDirectory(self)

    def reset_idle(self, *, all_trees_quiescent):
        if all_trees_quiescent is not True:
            return
        self._check_binding()
        if self._api.read(self._handle) == b"D":
            self._api.write(self._handle, 1, b"I")

    def close(self):
        if not self._closed:
            self._closed = True
            self._owned.close()


class WindowsPrivateRunDirectory:
    """Pinned scratch directory. Keep the package lease open through cleanup."""

    def __init__(self, lease):
        _check_deadline(lease._deadline)
        lease._verify_private_parent()
        self._lease = lease
        self._path = lease.path.parent / ("run-" + secrets.token_hex(16))
        if len(os.fsencode(self._path)) > 16 * 1024:
            raise ValueError("Windows private run directory exceeds path limit")
        api = lease._api
        with api.creation_security(lease._sid, inherit_to_children=True) as security:
            # A collision is an error; never reuse or remove the existing name.
            api.mkdir(self._path, security, exclusive=True)
        self._handle = api.open(self._path, directory=True, delete=True)
        try:
            self._id = api.identity(self._handle, directory=True)
            self.verify_name()
            _check_deadline(lease._deadline)
        except BaseException:
            # No deletion through a pathname whose creation/binding is uncertain.
            self.close()
            raise

    @property
    def path(self):
        return self._path

    def verify_name(self):
        if self._handle is None:
            raise ValueError("Windows private run directory is closed")
        lease = self._lease
        lease._verify_private_parent()
        api = lease._api
        named = api.open(self.path, directory=True, share_delete=True)
        try:
            if (
                api.identity(self._handle, directory=True) != self._id
                or api.identity(named, directory=True) != self._id
            ):
                raise OSError("Windows private run directory identity changed")
            _private_policy(api.security(named), lease._sid, inherit_to_children=True)
        finally:
            api.close_handle(named)

    def cleanup(self, *, all_trees_quiescent):
        """Remove flat handoff files by handle after all owned processes exit."""
        if all_trees_quiescent is not True:
            return
        self.verify_name()
        api = self._lease._api
        # This namespace contains only handoff files. Refuse unexpected
        # directories, reparse points, hardlinks or live files denying DELETE.
        with os.scandir(self.path) as entries:
            for entry in entries:
                child = api.open(entry.path, delete=True)
                try:
                    api.identity(child, directory=False)
                    api.dispose(child)
                finally:
                    api.close_handle(child)
        self.verify_name()
        api.dispose(self._handle)
        self.close()

    def close(self):
        """Release the pin. An interrupted run leaves its private files intact."""
        if self._handle is not None:
            self._lease._api.close_handle(self._handle)
            self._handle = None


def file_identity_from_fd(fd):
    """Identify the caller's already-open regular file without taking ownership."""
    if sys.platform != "win32":
        raise OSError("Windows file identity requires Windows")
    import msvcrt

    identity = _Native().identity(msvcrt.get_osfhandle(fd), directory=False)
    return int.from_bytes(identity[:8], "little"), identity[8:]
