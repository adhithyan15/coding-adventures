#!/usr/bin/env python3
"""Linux-only offline check: deny socket syscalls, then exec a local command.

This is a narrow test harness for the air-gap requirement, not a filesystem
sandbox. It requires libseccomp and fails if the filter cannot be installed.
The caller chooses the command; the filter is inherited by its descendants.
"""

from __future__ import annotations

import ctypes
import errno
import os
import sys


def deny_network() -> None:
    if sys.platform != "linux":
        raise RuntimeError("offline syscall harness requires Linux and libseccomp")
    lib = ctypes.CDLL("libseccomp.so.2", use_errno=True)
    lib.seccomp_init.argtypes = [ctypes.c_uint32]
    lib.seccomp_init.restype = ctypes.c_void_p
    lib.seccomp_syscall_resolve_name.argtypes = [ctypes.c_char_p]
    lib.seccomp_syscall_resolve_name.restype = ctypes.c_int
    lib.seccomp_rule_add.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_int, ctypes.c_uint]
    lib.seccomp_rule_add.restype = ctypes.c_int
    lib.seccomp_load.argtypes = [ctypes.c_void_p]
    lib.seccomp_load.restype = ctypes.c_int
    lib.seccomp_release.argtypes = [ctypes.c_void_p]
    context = lib.seccomp_init(0x7FFF0000)  # SCMP_ACT_ALLOW
    if not context:
        raise RuntimeError("seccomp_init failed")
    try:
        for name in (b"socket", b"socketpair", b"connect", b"bind", b"listen", b"accept", b"accept4",
                     b"sendto", b"sendmsg", b"sendmmsg", b"recvfrom", b"recvmsg", b"recvmmsg"):
            syscall = lib.seccomp_syscall_resolve_name(name)
            if syscall >= 0 and lib.seccomp_rule_add(context, 0x00050000 | errno.EPERM, syscall, 0):
                raise RuntimeError(f"cannot deny {name!r}")
        if lib.seccomp_load(context):
            raise RuntimeError("seccomp_load failed")
    finally:
        lib.seccomp_release(context)


def main() -> int:
    command = sys.argv[1:]
    if command and command[0] == "--":
        command = command[1:]
    if not command:
        raise SystemExit("usage: offline.py -- COMMAND [ARG ...]")
    deny_network()
    # Discard inherited non-stdio descriptors before exec, including any
    # possible pre-existing socket. This harness is a dedicated child process.
    os.closerange(3, os.sysconf("SC_OPEN_MAX"))
    os.execvp(command[0], command)
    return 1  # exec does not return


if __name__ == "__main__":
    raise SystemExit(main())
