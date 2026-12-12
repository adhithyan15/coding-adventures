"""Offline fixed GNU native linker diagnostic; no candidate objects or execution.

Host discovery touches only caller-trusted system tools/configuration. Their
provenance/immutability are preconditions, not established by snapshot hashes.
Contract: VER35p-offline-native-linker-selftest.md.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_probe as compiler
from ver35_candidate import _read_identity

SCHEMA = "ver35-native-linker-selftest-v1"
GCC = "/usr/lib/gcc/x86_64-linux-gnu/14"
LIBEXEC = "/usr/libexec/gcc/x86_64-linux-gnu/14"
SYSTEM = "/usr/lib/x86_64-linux-gnu"
SOURCE = b"fn main() { assert_eq!(7u32.wrapping_add(9), 16); }\n"
RESOURCES = {
    name: (GCC if name in {"crtbeginS.o", "crtendS.o", "libgcc.a", "libgcc_s.so", "liblto_plugin.so"} else SYSTEM) + "/" + name
    for name in ("Scrt1.o", "crti.o", "crtn.o", "crtbeginS.o", "crtendS.o", "libgcc.a", "libgcc_s.so",
                 "liblto_plugin.so", "libc.so", "libc_nonshared.a", "libm.so", "libpthread.a", "libdl.a", "librt.a", "libutil.a")
}


def _query(run, option):
    result = run(["/usr/bin/cc", option], 4096)
    if result.returncode:
        raise compiler.CompilerError("trusted native linker metadata is unavailable")
    return result.stdout.decode("ascii").strip()


def _path_query(run, option, expected):
    value = _query(run, option)
    if not value.startswith("/") or os.path.normpath(value) != expected:
        raise compiler.CompilerError("trusted native linker layout is unsupported")


def _linker_tools_bundle(toolchain, run, *, input_bytes, input_files, profile="standard"):
    max_files, max_bundle = compiler._bundle_limits(profile)
    if _query(run, "-dumpfullversion") != "14.2.0" or _query(run, "-print-file-name=specs") != "specs":
        raise compiler.CompilerError("trusted native linker profile is unsupported")
    _path_query(run, "-print-prog-name=collect2", LIBEXEC + "/collect2")
    _path_query(run, "-print-prog-name=lto-wrapper", LIBEXEC + "/lto-wrapper")
    if _query(run, "-print-prog-name=ld.bfd") not in {"ld.bfd", "/usr/bin/ld.bfd"}:
        raise compiler.CompilerError("trusted linker driver selection is unsupported")
    for name, expected in RESOURCES.items():
        _path_query(run, "-print-file-name=" + name, expected)
    payloads, identities = compiler._toolchain_bundle(toolchain, run, input_bytes=input_bytes, input_files=input_files,
                                                     profile=profile)
    total = sum(map(len, payloads.values()))

    def add(logical):
        nonlocal total
        name = compiler.outer._image_path(logical)
        remaining = min(compiler.MAX_FILE, max_bundle - total - input_bytes)
        if remaining <= 0 or len(payloads) >= max_files - input_files:
            raise compiler.CompilerError("native linker bundle exceeds limits")
        identity, payload = _read_identity(Path(logical).resolve(strict=True), remaining, collect=True)
        if name in payloads:
            if payloads[name] != payload:
                raise compiler.CompilerError("native linker staging identity collides")
            return
        total += identity["length"]
        payloads[name], identities[logical] = payload, identity

    tools = ("/usr/bin/cc", "/usr/bin/ld.bfd", LIBEXEC + "/collect2", LIBEXEC + "/lto-wrapper", GCC + "/liblto_plugin.so")
    for tool in tools:
        add(tool)
        result = run(["/usr/bin/ldd", tool], 128 * 1024)
        if result.returncode or not result.stdout.strip():
            raise compiler.CompilerError("trusted native linker runtime is unavailable")
        for line in result.stdout.decode("ascii").splitlines():
            if re.fullmatch(r"\s*linux-vdso\.so\.1 \(0x[0-9a-f]+\)\s*", line):
                continue
            match = re.fullmatch(r"\s*(?:[A-Za-z0-9_+.-]+ => )?(/[^\s]+) \(0x[0-9a-f]+\)\s*", line)
            if match is None or not match[1].startswith(("/lib/x86_64-linux-gnu/", "/usr/lib/x86_64-linux-gnu/", "/lib64/")):
                raise compiler.CompilerError("trusted native linker runtime metadata is unsupported")
            add(match[1])
    for path in RESOURCES.values():
        add(path)
    add("/lib/x86_64-linux-gnu/libmvec.so.1")
    return payloads, identities


def _linker_bundle(toolchain, run):
    payloads, identities = _linker_tools_bundle(toolchain, run, input_bytes=len(SOURCE), input_files=1)
    payloads["input/native.rs"] = SOURCE
    return payloads, identities


def probe_native_linker(toolchain, *, docker=None):
    result = compiler._compiler_session(toolchain, _linker_bundle, ("native-positive", "native-missing"), docker=docker)
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "build_receipt": "not-authenticated", "linker_profile": "gcc-14.2.0-linux-x86_64-gnu-bfd",
            "input": {"sha256": hashlib.sha256(SOURCE).hexdigest(), "length": len(SOURCE)}, **result}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--toolchain", required=True, help="caller-trusted Rust1.100 toolchain root")
    args = parser.parse_args(argv)
    try:
        result = probe_native_linker(args.toolchain)
    except compiler.CompilerError as error:
        print(json.dumps({"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
                          "status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
