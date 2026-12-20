"""Fresh-process hard limits before exec, without unsafe threaded preexec hooks.

This worker imports only the standard library. Its tiny enforcement probe checks
both mapped address space and heap allocation; unsupported hosts fail closed.
It is not an OS capability sandbox or a defense against a compromised kernel.
"""
from __future__ import annotations

import argparse
import hashlib
import mmap
import os
import sys


def disable_core_dumps():
    import resource
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))


def apply_limits(memory_mib: int, cpu_seconds: int):
    import resource
    resource.setrlimit(resource.RLIMIT_AS, (memory_mib * 1024 * 1024,) * 2)
    resource.setrlimit(resource.RLIMIT_CPU, (cpu_seconds,) * 2)
    disable_core_dumps()
    resource.setrlimit(resource.RLIMIT_NOFILE, (64, 64))


def probe():
    apply_limits(64, 2)
    try:
        mapping = mmap.mmap(-1, 128 * 1024 * 1024)
    except (MemoryError, OSError):
        pass
    else:
        mapping.close()
        return 77
    try:
        allocation = bytearray(128 * 1024 * 1024)
    except MemoryError:
        return 0
    else:
        del allocation
        return 78


def main(argv):
    parser = argparse.ArgumentParser()
    parser.add_argument("--probe", action="store_true")
    parser.add_argument("--memory-mib", type=int, default=512)
    parser.add_argument("--cpu-seconds", type=int, default=20)
    parser.add_argument("--expected-sha256")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args(argv)
    if args.probe:
        return probe()
    if not 64 <= args.memory_mib <= 4096 or not 1 <= args.cpu_seconds <= 120:
        return 79
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not command or not args.expected_sha256:
        return 80
    apply_limits(args.memory_mib, args.cpu_seconds)
    digest = hashlib.sha256()
    with open(command[0], "rb") as stream:
        while block := stream.read(1024 * 1024):
            digest.update(block)
    if digest.hexdigest() != args.expected_sha256:
        return 81
    os.execve(command[0], command, {"PATH": os.defpath, "LANG": "C", "LC_ALL": "C"})
    return 82


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except (ImportError, AttributeError, ValueError, OSError):
        # Never fall back to unbounded execution or print patient-derived input.
        sys.exit(83)
