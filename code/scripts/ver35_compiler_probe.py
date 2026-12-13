"""Offline compiler lifecycle and a candidate-free fixed Rust selftest.

Caller-trusted toolchain/runtime provenance and immutable host configuration
are preconditions. Snapshot hashes/version strings do not establish that trust.
The public selftest accepts no candidate source/command. A separate installed
entry owns source admission and reuses the private fixed session; produced code
is never executed here. Neither path grants qualification. VER35n/VER35o.
"""

from __future__ import annotations

import argparse
import base64
import binascii
import hashlib
import json
import os
import re
import sys
import tarfile
import tempfile
import time
import uuid
from dataclasses import asdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_outer_probe as outer
from ver35_candidate import CandidateError, _read_identity
from ver35_coverage_frame import CoverageFrameError, decode_coverage_frame
from ver35_elf import NativeError, project_elf64
from ver35_process import ToolError, run_trusted_tool
from ver35_rust_diagnostics import (
    DiagnosticError,
    check_refusal_codes,
    decode_diagnostics,
)

SCHEMA = "ver35-rust-compiler-selftest-v1"
LABEL = "org.coding-adventures.ver35-compiler-probe"
TARGET = "x86_64-unknown-linux-gnu"
MAX_FILES = 256
MAX_FILE = 256 * 1024 * 1024
MAX_BUNDLE = 768 * 1024 * 1024
MAX_FRAME = 1024 * 1024
MAX_CAPTURE = 512 * 1024
FIXTURES = {
    "valid": b"pub fn add(a: u32, b: u32) -> u32 { a.wrapping_add(b) }\n",
    "type-error": b'pub fn mismatch() -> u32 { "deliberate type mismatch" }\n',
}
CASES = {
    "valid": ("/input/valid.rs", "/out/fixture.rlib"),
    "type-error": ("/input/type-error.rs", "/out/fixture.rlib"),
    "read-only": ("/input/valid.rs", "/sealed-output/fixture.rlib"),
}
NOSTD_CASES = frozenset(("nostd-positive", "nostd-generated-type", "nostd-missing-module",
                         "nostd-ambient-std", "nostd-unsafe", "nostd-allow-override"))
LOADER_RUNS = frozenset("loader-" + name for name in ("valid", "text-denied", "binary-denied", "string-denied",
                                                    "budget", "type-error", "source-budget", "installed"))
USE_RUNS = frozenset("use-" + name for name in ("valid", "std", "unknown", "unsupported", "budget", "type-error", "installed"))
MODULE_RUNS = frozenset("module-" + name for name in ("valid", "std", "ambiguous", "unsupported", "budget", "type-error", "installed"))
LLVM_VERSION_RUNS = {"llvm-profdata-version": "llvm-profdata", "llvm-cov-version": "llvm-cov"}
LLVM_VERSION = b"LLVM (http://llvm.org/):\n  LLVM version 23.1.5-rust-1.100.0-stable\n  Optimized build.\n"
LLVM_PROCESS_RUNS = frozenset(("llvm-profile-merge", "llvm-profile-malformed", "llvm-profile-missing",
                               "llvm-profile-mixed", "llvm-coverage-export", "llvm-coverage-lines", "llvm-profile-merge-mir", "llvm-profile-merge-fixtures", "llvm-profile-merge-resolver", "llvm-profile-merge-callees"))
LLVM_MALFORMED_REFUSAL = (b"warning: /input/profiles/malformed.profraw: unrecognized instrumentation profile encoding format\n"
                          b"error: no profile can be merged\n")
LLVM_MISSING_REFUSAL = b"error: /input/profiles/missing.profraw: No such file or directory\n"
PROFILES = CASES | {"installed-codec": ("/input/codec/src/lib.rs", "/out/codec.rlib"),
                    "mir-valid": ("/input/valid.rs", "/out/fixture.mir"),
                    "installed-codec-mir": ("/input/codec/src/lib.rs", "/out/codec.mir"),
                    "trusted-driver-build": ("/input/fixed-driver.rs", "/out/fixed-driver"),
                    "trusted-definition-driver-build": ("/input/definition-driver.rs", "/out/definition-driver"),
                    "trusted-definition-coverage-build": ("/input/definition-driver.rs", "/out/definition-driver.coverage"),
                    "definition-driver-valid": ("/input/definition-fixture.rs", "/out/definitions.json"),
                    "definition-driver-unsupported": ("/input/definition-fixture.rs", "/out/definitions.json"),
                    "definition-driver-type-error": ("/input/definition-fixture.rs", "/out/definitions.json"),
                    "definition-driver-argument-error": ("/input/definition-fixture.rs", "/out/definitions.json"),
                    "definition-driver-installed": ("/input/codec/src/lib.rs", "/out/definitions.json"),
                    "typed-mir-valid": ("/input/mir-fixture.rs", "/out/mir-projection.json"),
                    "typed-mir-unsupported": ("/input/mir-fixture.rs", "/out/mir-projection.json"),
                    "typed-mir-type-error": ("/input/mir-fixture.rs", "/out/mir-projection.json"),
                    "typed-mir-json-type-error": ("/input/mir-fixture.rs", "/out/mir-projection.json"),
                    "source-map-json-type-error": ("/input/source-fixture.rs", "/out/source-map.json"),
                    "extern-json-type-error": ("/input/extern-fixture.rs", "/out/extern-projection.json"),
                    "typed-mir-definition-budget": ("/input/mir-fixture.rs", "/out/mir-projection.json"),
                    "typed-mir-installed": ("/input/codec/src/lib.rs", "/out/mir-projection.json"),
                    "source-map-installed": ("/input/codec/src/lib.rs", "/out/source-map.json"),
                    "extern-valid": ("/input/extern-fixture.rs", "/out/extern-projection.json"),
                    "extern-unsupported": ("/input/extern-fixture.rs", "/out/extern-projection.json"),
                    "extern-type-error": ("/input/extern-fixture.rs", "/out/extern-projection.json"),
                    "extern-installed": ("/input/codec/src/lib.rs", "/out/extern-projection.json"),
                    "fixed-driver-valid": ("/input/fixed-driver-fixture.rs", "/out/fixed-driver-observation.txt"),
                    "fixed-driver-type-error": ("/input/fixed-driver-fixture.rs", "/out/fixed-driver-observation.txt"),
                    "native-positive": ("/input/native.rs", "/out/native-fixture"),
                    "native-missing": ("/input/native.rs", "/out/native-fixture"),
                    "installed-validator": ("/input/validator/tests/runtime_capability.rs", "/out/codec-validator")} | {
                        "source-map-" + name: ("/input/source-fixture.rs", "/out/source-map.json")
                        for name in ("valid", "unsupported", "hash-control", "byte-budget", "type-error")} | {
                        case: ("/input/codec/src/lib.rs", "/out/codec.rlib") for case in NOSTD_CASES} | {
                        case: ("/input/codec/src/lib.rs" if case == "loader-installed" else "/input/source-fixture.rs",
                               "/out/source-loader.json") for case in LOADER_RUNS} | {
                        case: ("/input/codec/src/lib.rs" if case == "use-installed" else "/input/use-fixture.rs",
                               "/out/use-projection.json") for case in USE_RUNS} | {
                        case: ("/input/codec/src/lib.rs" if case == "module-installed" else "/input/module-fixture.rs",
                               "/out/module-projection.json") for case in MODULE_RUNS} | {
                        case: ("/input/unused-version-source", "/out/unused-version-artifact") for case in LLVM_VERSION_RUNS} | {
                        case: ("/input/definition-driver.rs", "/out/unused-coverage-artifact" if case in {"llvm-coverage-export", "llvm-coverage-lines"}
                               else "/out/merged.profdata") for case in LLVM_PROCESS_RUNS}
BUNDLED_LLVM_MERGE = "llvm-profile-merge-statements"
BUNDLED_LLVM_EXTRA_MERGE = "llvm-profile-merge-statement-extras"
BUNDLED_LLVM_LOADER_MERGE = "llvm-profile-merge-statement-loader"
BUNDLED_LLVM_RESOLVER_MERGE = "llvm-profile-merge-statement-loader-resolver"
BUNDLED_LLVM_EXTRACTOR_MERGE = "llvm-profile-merge-extractors"
BUNDLED_LLVM_CALLEE_MERGE = "llvm-profile-merge-callee-contexts"
LLVM_PROCESS_RUNS |= {BUNDLED_LLVM_CALLEE_MERGE}
PROFILES[BUNDLED_LLVM_CALLEE_MERGE] = ("/input/profiles/statement-categories-valid.profraw", "/out/merged.profdata")
LLVM_PROCESS_RUNS |= {BUNDLED_LLVM_EXTRACTOR_MERGE}
PROFILES[BUNDLED_LLVM_EXTRACTOR_MERGE] = ("/input/profiles/statement-categories-valid.profraw", "/out/merged.profdata")
LLVM_PROCESS_RUNS |= {BUNDLED_LLVM_RESOLVER_MERGE}
PROFILES[BUNDLED_LLVM_RESOLVER_MERGE] = ("/input/profiles/statement-categories-valid.profraw", "/out/merged.profdata")
LLVM_PROCESS_RUNS |= {BUNDLED_LLVM_LOADER_MERGE}
PROFILES[BUNDLED_LLVM_LOADER_MERGE] = ("/input/profiles/statement-categories-valid.profraw", "/out/merged.profdata")
LLVM_PROCESS_RUNS |= {BUNDLED_LLVM_EXTRA_MERGE}
PROFILES[BUNDLED_LLVM_EXTRA_MERGE] = ("/input/profiles/statement-categories-valid.profraw", "/out/merged.profdata")
BUNDLED_LLVM_EXPORTS = frozenset(("llvm-bundled-coverage-export", "llvm-bundled-coverage-lines"))
LLVM_PROCESS_RUNS |= {BUNDLED_LLVM_MERGE} | BUNDLED_LLVM_EXPORTS
PROFILES |= {BUNDLED_LLVM_MERGE: ("/input/profiles/statement-categories-valid.profraw", "/out/merged.profdata")} | {
    case: ("/input/producer-src/main.rs", "/out/unused-bundled-coverage-artifact") for case in BUNDLED_LLVM_EXPORTS}
BUNDLED_LLVM_JSON_EXPORT = "llvm-bundled-coverage-json"
LLVM_PROCESS_RUNS |= {BUNDLED_LLVM_JSON_EXPORT}
PROFILES[BUNDLED_LLVM_JSON_EXPORT] = ("/input/producer-src/main.rs", "/out/unused-bundled-coverage-artifact")
CALLEE_CONTEXT_RUNS = frozenset("callee-context-"+name for name in ("valid", "std", "core-alias", "self-alias", "unsupported", "type-error", "definition-budget"))
CALLEE_CONTEXT_POSITIVES = frozenset("callee-context-"+name for name in ("valid", "std", "core-alias", "self-alias"))
CALLEE_CONTEXT_INSTALLED_CASE = "callee-context-installed"
PROFILES |= {case: ("/input/mir-fixture.rs", "/out/callee-context.json") for case in CALLEE_CONTEXT_RUNS}
PROFILES[CALLEE_CONTEXT_INSTALLED_CASE] = ("/input/codec/src/lib.rs", "/out/callee-context.json")
INSTALLED_CALLEE_CASE = "mir-callees-installed"
PROFILES[INSTALLED_CALLEE_CASE] = ("/input/codec/src/lib.rs", "/out/mir-callees.json")
MIR_CALLEE_RUNS = frozenset("mir-callees-" + name for name in ("valid", "unsupported", "type-error", "definition-budget"))
PROFILES |= {case: ("/input/mir-fixture.rs", "/out/mir-callees.json") for case in MIR_CALLEE_RUNS}
UNUSED_SANITIZERS = {f"librustc-stable_rt.{name}.a" for name in
                     ("tsan", "dfsan", "ubsan", "msan", "safestack", "lsan", "rtsan", "asan")}
MIR_PREFIX = (b"// WARNING: This output format is intended for human consumers only\n"
              b"// and is subject to change without notice.")
DRIVER_BUILDS = frozenset(("trusted-driver-build", "trusted-definition-driver-build", "trusted-definition-coverage-build"))
BUNDLED_DRIVER_BUILDS = frozenset(("trusted-bundled-definition-build", "trusted-bundled-definition-coverage-build"))
ALL_DRIVER_BUILDS = DRIVER_BUILDS | BUNDLED_DRIVER_BUILDS
PROFILES |= {"trusted-bundled-definition-build": ("/input/producer-src/main.rs", "/out/bundled-definition-driver"),
             "trusted-bundled-definition-coverage-build": ("/input/producer-src/main.rs", "/out/bundled-definition-driver.coverage")}
STATEMENT_RUNS = frozenset("statement-categories-"+name for name in
                         ("valid", "std", "core-alias", "self-alias", "unsupported", "type-error", "definition-budget", "pointer", "sdk-copy", "intrinsic"))
INTRINSIC_CONTROL = "statement-categories-intrinsic"
STATEMENT_EXTRA_RUNS = frozenset("statement-extra-"+name for name in ("scalar", "enum", "assume"))
EXTRA_INTRINSIC_CONTROL = "statement-extra-assume"
STATEMENT_FEATURE_CONTROLS = frozenset((INTRINSIC_CONTROL, EXTRA_INTRINSIC_CONTROL))
PROFILES |= {case: ("/input/mir-fixture.rs", "/out/mir-statements.json") for case in STATEMENT_EXTRA_RUNS}
STATEMENT_POSITIVES = STATEMENT_RUNS - {"statement-categories-"+name for name in ("unsupported", "type-error", "definition-budget")}
PROFILES |= {case: ("/input/mir-fixture.rs", "/out/mir-statements.json") for case in STATEMENT_RUNS}
INSTALLED_STATEMENT_CASE = "statement-categories-installed"
PROFILES[INSTALLED_STATEMENT_CASE] = ("/input/codec/src/lib.rs", "/out/mir-statements.json")
DEFINITION_RUNS = frozenset(("definition-driver-valid", "definition-driver-unsupported", "definition-driver-type-error",
                            "definition-driver-argument-error", "definition-driver-installed"))
COVERAGE_RUNS = DEFINITION_RUNS - {"definition-driver-installed"}
TYPED_MIR_RUNS = frozenset(("typed-mir-valid", "typed-mir-unsupported", "typed-mir-type-error", "typed-mir-definition-budget", "typed-mir-installed"))
MIR_COVERAGE_RUNS = COVERAGE_RUNS | (TYPED_MIR_RUNS - {"typed-mir-installed"}) | {"typed-mir-json-type-error"}
SOURCE_MAP_RUNS = frozenset("source-map-" + name for name in ("valid", "unsupported", "hash-control", "byte-budget", "type-error", "installed"))
EXTERN_RUNS = frozenset(("extern-valid", "extern-unsupported", "extern-type-error", "extern-installed"))
FIXTURE_JSON_RUNS = frozenset(("source-map-json-type-error", "extern-json-type-error"))
FIXTURE_COVERAGE_RUNS = MIR_COVERAGE_RUNS | (SOURCE_MAP_RUNS - {"source-map-installed"}) | (EXTERN_RUNS - {"extern-installed"}) | FIXTURE_JSON_RUNS
RESOLVER_COVERAGE_RUNS = FIXTURE_COVERAGE_RUNS | (LOADER_RUNS - {"loader-installed"}) | (USE_RUNS - {"use-installed"}) | (MODULE_RUNS - {"module-installed"})
CALLEE_COVERAGE_RUNS = RESOLVER_COVERAGE_RUNS | MIR_CALLEE_RUNS
DRIVER_RUNS = STATEMENT_RUNS | STATEMENT_EXTRA_RUNS | CALLEE_CONTEXT_RUNS | {INSTALLED_STATEMENT_CASE, CALLEE_CONTEXT_INSTALLED_CASE, INSTALLED_CALLEE_CASE} | MIR_CALLEE_RUNS | DEFINITION_RUNS | TYPED_MIR_RUNS | SOURCE_MAP_RUNS | EXTERN_RUNS | LOADER_RUNS | USE_RUNS | MODULE_RUNS | FIXTURE_JSON_RUNS | {"fixed-driver-valid", "fixed-driver-type-error", "typed-mir-json-type-error"}


class CompilerError(Exception):
    """Fixed refusal without source paths, payloads or underlying tool errors."""


def _bundle_limits(profile):
    if type(profile) is not str or profile not in {"standard", "trusted-driver-build"}:
        raise CompilerError("compiler resource profile is unsupported")
    return (384, 1024 * 1024 * 1024) if profile == "trusted-driver-build" else (MAX_FILES, MAX_BUNDLE)


def _toolchain_bundle(toolchain, run, *, input_bytes=0, input_files=0, profile="standard"):
    max_files, max_bundle = _bundle_limits(profile)
    if (type(input_bytes) is not int or not 0 <= input_bytes < max_bundle
            or type(input_files) is not int or not 0 <= input_files < max_files):
        raise CompilerError("compiler input reservation exceeds limits")
    root = Path(toolchain).resolve(strict=True)
    compiler = root / "bin/rustc"
    resolved = compiler.resolve(strict=True)
    resolved.relative_to(root)
    directory = (root / "lib/rustlib" / TARGET / "lib").resolve(strict=True)
    directory.relative_to(root)
    version = run([str(resolved), "--version", "--verbose"], 16 * 1024)
    if (version.returncode or not version.stdout.startswith(b"rustc 1.100.0 ")
            or b"\nhost: " + TARGET.encode() + b"\n" not in version.stdout
            or b"\nrelease: 1.100.0\n" not in version.stdout):
        raise CompilerError("trusted compiler profile is unsupported")
    if (profile == "trusted-driver-build"
            and b"\ncommit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\n" not in version.stdout):
        raise CompilerError("trusted driver compiler commit is unsupported")
    payloads, identities = outer._bundle(run)
    total = sum(len(payload) for payload in payloads.values())

    def add(source, destination):
        nonlocal total
        name = outer._image_path(destination)
        if len(payloads) >= max_files - input_files:
            raise CompilerError("compiler file count exceeds limit")
        remaining = min(MAX_FILE, max_bundle - total - input_bytes)
        if remaining <= 0:
            raise CompilerError("compiler payload exceeds aggregate limit")
        identity, payload = _read_identity(source, remaining, collect=True)
        if name in payloads:
            if payloads[name] != payload:
                raise CompilerError("compiler staging identity collides")
            return
        total += identity["length"]
        payloads[name], identities[destination] = payload, identity

    add(resolved, "/opt/rust/bin/rustc")
    libraries = run(["/usr/bin/ldd", str(resolved)], 128 * 1024)
    if libraries.returncode or not libraries.stdout.strip():
        raise CompilerError("trusted compiler runtime is unavailable")
    for line in libraries.stdout.decode("ascii").splitlines():
        if re.fullmatch(r"\s*linux-vdso\.so\.1 \(0x[0-9a-f]+\)\s*", line):
            continue
        match = re.fullmatch(r"\s*(?:[A-Za-z0-9_+.-]+ => )?(/[^\s]+) \(0x[0-9a-f]+\)\s*", line)
        if match is None:
            raise CompilerError("trusted compiler runtime metadata is unsupported")
        source = Path(match[1]).resolve(strict=True)
        destination = "/opt/rust/" + source.relative_to(root).as_posix() if source.is_relative_to(root) else match[1]
        add(source, destination)
    selected = []
    for entry in directory.iterdir():
        if entry.name in UNUSED_SANITIZERS:
            continue
        if entry.name == "self-contained" and entry.is_dir():
            continue  # no native linker is used for this fixed rlib fixture
        if len(selected) >= max_files or not re.fullmatch(r"lib[A-Za-z0-9_+.-]+\.(?:rlib|rmeta|so)", entry.name):
            raise CompilerError("trusted compiler sysroot layout is unsupported")
        selected.append(entry)
    if not selected:
        raise CompilerError("trusted compiler sysroot is empty")
    for entry in sorted(selected):
        source = entry.resolve(strict=True)
        source.relative_to(root)
        add(source, "/opt/rust/" + entry.relative_to(root).as_posix())
    return payloads, identities


def _compiler_bundle(toolchain, run):
    payloads, identities = _toolchain_bundle(toolchain, run, input_bytes=sum(map(len, FIXTURES.values())),
                                           input_files=len(FIXTURES))
    for name, source in FIXTURES.items():
        payloads["input/" + name + ".rs"] = source
    return payloads, identities


def _frame_limits(profile):
    if type(profile) is not str or profile not in PROFILES:
        raise CompilerError("compiler frame profile is unsupported")
    return ((12 * 1024 * 1024, 8 * 1024 * 1024) if profile in ALL_DRIVER_BUILDS | {"installed-validator"}
            else (MAX_FRAME, MAX_CAPTURE))


def decode_compiler_frame(payload, *, profile="valid"):
    transport, capture = _frame_limits(profile)
    if type(payload) is not bytes or len(payload) > transport:
        raise CompilerError("compiler frame exceeds transport limit")
    fields = payload.split(b"\n")
    if (len(fields) != 6 or fields[0] != b"ver35-compiler-fixture-v1" or fields[-1]
            or not re.fullmatch(rb"0|[1-9][0-9]{0,2}", fields[1]) or int(fields[1]) > 255):
        raise CompilerError("compiler frame is incomplete or unsupported")
    decoded, total = [], 0
    for field in fields[2:5]:
        try:
            value = base64.b64decode(field, validate=True)
        except (ValueError, binascii.Error):
            raise CompilerError("compiler frame encoding is invalid") from None
        total += len(value)
        if base64.b64encode(value) != field or total > capture:
            raise CompilerError("compiler frame is noncanonical or oversized")
        decoded.append(value)
    return int(fields[1]), *decoded


def _rustc_argv(case):
    if case in DRIVER_RUNS or case in LLVM_VERSION_RUNS or case in LLVM_PROCESS_RUNS:
        raise CompilerError("runtime driver profile is not a compiler invocation")
    source, output = PROFILES[case]
    native = case in ALL_DRIVER_BUILDS | {"native-positive", "native-missing", "installed-validator"}
    crate = ("ver35_bundled_definition_driver" if case in BUNDLED_DRIVER_BUILDS else
             "ver35_definition_driver" if case in {"trusted-definition-driver-build", "trusted-definition-coverage-build"} else
             "ver35_fixed_driver" if case == "trusted-driver-build" else "ver35_native_fixture" if native else "wasm_leb128"
             if case in NOSTD_CASES | {"installed-codec", "installed-codec-mir"} else "ver35_fixed_fixture")
    emit = "--emit=mir" if case in ("mir-valid", "installed-codec-mir") else "--emit=link"
    panic = "panic=unwind" if case in ALL_DRIVER_BUILDS else "panic=abort"
    strip = "strip=none" if case in {"trusted-definition-coverage-build", "trusted-bundled-definition-coverage-build"} else "strip=symbols"
    extra = ("-C", "linker=/usr/bin/cc", "-C", "linker-features=-lld",
             "-C", "link-arg=-fuse-ld=bfd", "-C", strip) if native else ()
    if case == "native-missing":
        extra += ("-C", "link-arg=/input/missing.o")
    elif case in NOSTD_CASES:
        extra += ("--error-format=json",)
    elif case == "installed-validator":
        extra += ("--extern", "wasm_leb128=/input/installed/libwasm_leb128.rlib",
                  "--extern", "capability_runtime_conformance=/input/validator/libcapability_runtime_conformance.rlib",
                  "-L", "dependency=/input/validator-libs")
    elif case in ALL_DRIVER_BUILDS:
        extra += ("-C", "prefer-dynamic", "-L", "dependency=/input/compiler-metadata", "-L", "dependency=/opt/rust/lib",
                  "-L", "native=/opt/rust/lib",
                  "--extern", "rustc_driver=/opt/rust/lib/librustc_driver-62d0ff9ea62999cc.rmeta",
                  "--extern", "rustc_driver=/opt/rust/lib/librustc_driver-62d0ff9ea62999cc.so",
                  "--extern", "rustc_interface=/input/compiler-metadata/librustc_interface-2ff20d798a9abd6d.rmeta",
                  "--extern", "rustc_middle=/input/compiler-metadata/librustc_middle-5f5f01726ed1ac24.rmeta",
                  "--extern", "rustc_span=/input/compiler-metadata/librustc_span-7b86c51b47708074.rmeta")
        if case in {"trusted-definition-driver-build", "trusted-definition-coverage-build"} | BUNDLED_DRIVER_BUILDS:
            extra += ("--extern", "rustc_hir=/input/compiler-metadata/librustc_hir-37dd0a62db566859.rmeta")
        if case in {"trusted-definition-coverage-build", "trusted-bundled-definition-coverage-build"}:
            extra += ("-C", "instrument-coverage")
    return ("/opt/rust/bin/rustc", "--edition=2021", "--crate-name", crate, "--crate-type=bin" if native else "--crate-type=rlib",
            emit, "--sysroot", "/opt/rust", "-C", "opt-level=0", "-C", "debuginfo=0",
            "-C", panic, "-C", "metadata=ver35_fixture", *extra, source, "-o", output)


def _capture_mode(profiles, capture):
    # Separate closed selectors preserve the four/nine-case surfaces. The new
    # wider surfaces grant no installed or compiler-execution entry.
    if type(capture) is not str or capture not in {"standard", "definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage", "statement-coverage", "statement-extra-coverage", "bundled-loader-coverage", "bundled-resolver-coverage", "bundled-extractor-coverage", "bundled-callee-coverage"}:
        raise CompilerError("compiler capture mode is unsupported")
    allowed = {"standard": (), "definition-coverage": COVERAGE_RUNS,
               "mir-coverage": MIR_COVERAGE_RUNS, "fixture-coverage": FIXTURE_COVERAGE_RUNS,
               "resolver-coverage": RESOLVER_COVERAGE_RUNS, "callee-coverage": CALLEE_COVERAGE_RUNS,
               "statement-coverage": STATEMENT_RUNS, "statement-extra-coverage": STATEMENT_EXTRA_RUNS,
               "bundled-loader-coverage": LOADER_RUNS - {"loader-installed"},
               "bundled-resolver-coverage": (USE_RUNS | MODULE_RUNS) - {"use-installed", "module-installed"},
               "bundled-extractor-coverage": FIXTURE_COVERAGE_RUNS,
               "bundled-callee-coverage": MIR_CALLEE_RUNS | CALLEE_CONTEXT_RUNS}[capture]
    if capture != "standard" and not set(profiles) <= allowed:
        raise CompilerError("compiler capture mode is unsupported")


def _script(case, *, capture="standard"):
    _capture_mode((case,), capture)
    _, output = PROFILES[case]
    # Closed constants only. Compiler/exporter share the unprivileged identity:
    # this output is data, never an independent build receipt.
    command = " ".join(_profile_argv(case))
    if case in ALL_DRIVER_BUILDS:
        # Scope unstable private-API access to compilation of this one trusted
        # fixed source. Neither the shell nor another invocation inherits it.
        command = "/usr/bin/env RUSTC_BOOTSTRAP=1 " + command
    elif case in DRIVER_RUNS or case in LLVM_VERSION_RUNS or case in LLVM_PROCESS_RUNS:
        # Only the closed direct-intrinsic witnesses enable their declared feature.
        # Normal fixtures/consumer contexts do not inherit bootstrap authority.
        feature = "RUSTC_BOOTSTRAP=1 " if case in STATEMENT_FEATURE_CONTROLS else ""
        command = ("/usr/bin/env " + feature + "LD_LIBRARY_PATH=/opt/rust/lib:/opt/rust/lib/rustlib/" + TARGET + "/lib " + command)
    if capture != "standard":
        command = command.replace("/usr/bin/env ", "/usr/bin/env LLVM_PROFILE_FILE=/out/native.profraw ", 1)
    magic = "ver35-instrumented-native-frame-v1" if capture != "standard" else "ver35-compiler-fixture-v1"
    profile = '''[ -s /out/native.profraw ] || exit 125
/usr/bin/base64 -w 0 /out/native.profraw || exit 125
printf '\\n' || exit 125
''' if capture != "standard" else ""
    return f'''status=0
{command} > /out/stdout 2> /out/stderr || status=$?
printf '{magic}\\n%s\\n' "$status" || exit 125
for file in /out/stdout /out/stderr; do
  /usr/bin/base64 -w 0 "$file" || exit 125
  printf '\\n' || exit 125
done
if [ -f {output} ]; then /usr/bin/base64 -w 0 {output} || exit 125; fi
printf '\\n' || exit 125
{profile}'''


def _arguments(name, image, case, *, capture="standard"):
    arguments = ["run", "--rm", "--pull", "never", "--name", name, "--user", "65534:65534",
                 "--network", "none", "--ipc", "private", "--read-only", "--cap-drop", "ALL",
                 "--security-opt", "no-new-privileges", "--pids-limit", "64", "--memory", "1g", "--cpus", "1",
                 "--tmpfs", "/out:rw,nosuid,nodev,noexec,mode=0700,uid=65534,gid=65534,size=16777216"]
    for proxy in outer.PROXIES:
        arguments.extend(["--env", proxy])
    return arguments + [image, "/usr/bin/env", "-i", "PATH=/opt/rust/bin:/usr/bin:/bin", "TMPDIR=/out",
                        "/usr/bin/dash", "-c", _script(case, capture=capture)]


def _profile_argv(case):
    if case == BUNDLED_LLVM_CALLEE_MERGE:
        names = ("mir-callees-valid", "mir-callees-unsupported", "mir-callees-type-error", "mir-callees-definition-budget",
                 "callee-context-valid", "callee-context-std", "callee-context-core-alias", "callee-context-self-alias",
                 "callee-context-unsupported", "callee-context-type-error", "callee-context-definition-budget")
        original = _profile_argv(BUNDLED_LLVM_EXTRACTOR_MERGE)
        return (*original[:-2], *("/input/profiles/"+name+".profraw" for name in names), *original[-2:])
    if case == BUNDLED_LLVM_EXTRACTOR_MERGE:
        names = (
            'definition-driver-valid',
            'definition-driver-unsupported',
            'definition-driver-type-error',
            'definition-driver-argument-error',
            'typed-mir-valid',
            'typed-mir-unsupported',
            'typed-mir-type-error',
            'typed-mir-definition-budget',
            'source-map-valid',
            'source-map-unsupported',
            'source-map-hash-control',
            'source-map-byte-budget',
            'source-map-type-error',
            'extern-valid',
            'extern-unsupported',
            'extern-type-error',
            'typed-mir-json-type-error',
            'source-map-json-type-error',
            'extern-json-type-error',
        )
        original = _profile_argv(BUNDLED_LLVM_RESOLVER_MERGE)
        return (*original[:-2], *("/input/profiles/"+name+".profraw" for name in names), *original[-2:])
    if case == BUNDLED_LLVM_RESOLVER_MERGE:
        statements = ("statement-categories-"+name for name in
                      ("valid", "std", "core-alias", "self-alias", "unsupported", "type-error", "definition-budget", "pointer", "sdk-copy", "intrinsic"))
        extras = ("statement-extra-"+name for name in ("scalar", "enum", "assume"))
        loaders = ("loader-"+name for name in ("valid", "text-denied", "binary-denied", "string-denied", "budget", "type-error", "source-budget"))
        uses = ("use-"+name for name in ("valid", "std", "unknown", "unsupported", "budget", "type-error"))
        modules = ("module-"+name for name in ("valid", "std", "ambiguous", "unsupported", "budget", "type-error"))
        return ("/opt/coverage/bin/llvm-profdata", "merge", "--failure-mode=any", "--sparse", "--num-threads=1",
                *("/input/profiles/"+name+".profraw" for name in (*statements, *extras, *loaders, *uses, *modules)), "-o", "/out/merged.profdata")
    if case == BUNDLED_LLVM_LOADER_MERGE:
        statements = ("statement-categories-"+name for name in
                      ("valid", "std", "core-alias", "self-alias", "unsupported", "type-error", "definition-budget", "pointer", "sdk-copy", "intrinsic"))
        extras = ("statement-extra-"+name for name in ("scalar", "enum", "assume"))
        loaders = ("loader-"+name for name in ("valid", "text-denied", "binary-denied", "string-denied", "budget", "type-error", "source-budget"))
        return ("/opt/coverage/bin/llvm-profdata", "merge", "--failure-mode=any", "--sparse", "--num-threads=1",
                *("/input/profiles/"+name+".profraw" for name in (*statements, *extras, *loaders)), "-o", "/out/merged.profdata")
    if case == BUNDLED_LLVM_EXTRA_MERGE:
        names = ("statement-categories-"+name for name in
                 ("valid", "std", "core-alias", "self-alias", "unsupported", "type-error", "definition-budget", "pointer", "sdk-copy", "intrinsic"))
        extra = ("statement-extra-"+name for name in ("scalar", "enum", "assume"))
        return ("/opt/coverage/bin/llvm-profdata", "merge", "--failure-mode=any", "--sparse", "--num-threads=1",
                *("/input/profiles/"+name+".profraw" for name in (*names, *extra)), "-o", "/out/merged.profdata")
    if case == BUNDLED_LLVM_JSON_EXPORT:
        return ("/opt/coverage/bin/llvm-cov", "export", "--format=text", "--skip-functions",
                "--instr-profile=/input/merged.profdata", "/input/bundled-definition-driver.coverage",
                "/input/producer-src/main.rs", "/input/producer-src/statements.rs")
    if case in BUNDLED_LLVM_EXPORTS:
        option = "--summary-only" if case == "llvm-bundled-coverage-export" else "--skip-functions"
        return ("/opt/coverage/bin/llvm-cov", "export", "--format=lcov", option,
                "--instr-profile=/input/merged.profdata", "/input/bundled-definition-driver.coverage",
                "/input/producer-src/main.rs", "/input/producer-src/statements.rs")
    if case == BUNDLED_LLVM_MERGE:
        names = ("valid", "std", "core-alias", "self-alias", "unsupported", "type-error", "definition-budget", "pointer", "sdk-copy", "intrinsic")
        return ("/opt/coverage/bin/llvm-profdata", "merge", "--failure-mode=any", "--sparse", "--num-threads=1",
                *("/input/profiles/statement-categories-"+name+".profraw" for name in names), "-o", "/out/merged.profdata")
    if case == INSTALLED_STATEMENT_CASE:
        return ("/opt/rust/bin/ver35-bundled-definition-driver", "statement-categories-installed")
    if case in STATEMENT_RUNS | STATEMENT_EXTRA_RUNS:
        return ("/opt/rust/bin/ver35-bundled-definition-driver", "statement-categories-fixture")
    if case == CALLEE_CONTEXT_INSTALLED_CASE:
        return ("/opt/rust/bin/ver35-definition-driver", "callee-context-installed")
    if case in CALLEE_CONTEXT_RUNS:
        return ("/opt/rust/bin/ver35-definition-driver", "callee-context-fixture")
    if case == INSTALLED_CALLEE_CASE:
        return ("/opt/rust/bin/ver35-definition-driver", "mir-callees-installed")
    if case in MIR_CALLEE_RUNS:
        return ("/opt/rust/bin/ver35-definition-driver", "mir-callees-fixture")
    if case in FIXTURE_JSON_RUNS:
        mode = "source-fixture-json" if case == "source-map-json-type-error" else "extern-fixture-json"
        return ("/opt/rust/bin/ver35-definition-driver", mode)
    if case == "typed-mir-json-type-error":
        return ("/opt/rust/bin/ver35-definition-driver", "mir-fixture-json")
    if case in {"llvm-coverage-export", "llvm-coverage-lines"}:
        option = "--summary-only" if case == "llvm-coverage-export" else "--skip-functions"
        return ("/opt/coverage/bin/llvm-cov", "export", "--format=lcov", option,
                "--instr-profile=/input/merged.profdata", "/input/definition-driver.coverage", "/input/definition-driver.rs")
    if case in LLVM_PROCESS_RUNS:
        names = {"llvm-profile-merge-callees": ("definition-driver-valid", "definition-driver-unsupported", "definition-driver-type-error",
                                                "definition-driver-argument-error", "typed-mir-valid", "typed-mir-unsupported",
                                                "typed-mir-type-error", "typed-mir-definition-budget", "typed-mir-json-type-error",
                                                "source-map-valid", "source-map-unsupported", "source-map-hash-control", "source-map-byte-budget",
                                                "source-map-type-error", "extern-valid", "extern-unsupported", "extern-type-error",
                                                "source-map-json-type-error", "extern-json-type-error", "loader-valid", "loader-text-denied",
                                                "loader-binary-denied", "loader-string-denied", "loader-budget", "loader-type-error", "loader-source-budget",
                                                "use-valid", "use-std", "use-unknown", "use-unsupported", "use-budget", "use-type-error",
                                                "module-valid", "module-std", "module-ambiguous", "module-unsupported", "module-budget", "module-type-error",
                                                "mir-callees-valid", "mir-callees-unsupported", "mir-callees-type-error", "mir-callees-definition-budget"),
                 "llvm-profile-merge-resolver": ("definition-driver-valid", "definition-driver-unsupported", "definition-driver-type-error",
                                                "definition-driver-argument-error", "typed-mir-valid", "typed-mir-unsupported",
                                                "typed-mir-type-error", "typed-mir-definition-budget", "typed-mir-json-type-error",
                                                "source-map-valid", "source-map-unsupported", "source-map-hash-control", "source-map-byte-budget",
                                                "source-map-type-error", "extern-valid", "extern-unsupported", "extern-type-error",
                                                "source-map-json-type-error", "extern-json-type-error", "loader-valid", "loader-text-denied",
                                                "loader-binary-denied", "loader-string-denied", "loader-budget", "loader-type-error", "loader-source-budget",
                                                "use-valid", "use-std", "use-unknown", "use-unsupported", "use-budget", "use-type-error",
                                                "module-valid", "module-std", "module-ambiguous", "module-unsupported", "module-budget", "module-type-error"),
                 "llvm-profile-merge-fixtures": ("definition-driver-valid", "definition-driver-unsupported", "definition-driver-type-error",
                                                "definition-driver-argument-error", "typed-mir-valid", "typed-mir-unsupported",
                                                "typed-mir-type-error", "typed-mir-definition-budget", "typed-mir-json-type-error",
                                                "source-map-valid", "source-map-unsupported", "source-map-hash-control", "source-map-byte-budget",
                                                "source-map-type-error", "extern-valid", "extern-unsupported", "extern-type-error",
                                                "source-map-json-type-error", "extern-json-type-error"),
                 "llvm-profile-merge-mir": ("definition-driver-valid", "definition-driver-unsupported", "definition-driver-type-error",
                                           "definition-driver-argument-error", "typed-mir-valid", "typed-mir-unsupported",
                                           "typed-mir-type-error", "typed-mir-definition-budget", "typed-mir-json-type-error"),
                 "llvm-profile-merge": ("valid", "unsupported", "type-error", "argument-error"),
                 "llvm-profile-malformed": ("malformed",), "llvm-profile-missing": ("missing",),
                 "llvm-profile-mixed": ("valid", "malformed")}[case]
        return ("/opt/coverage/bin/llvm-profdata", "merge", "--failure-mode=any", "--sparse", "--num-threads=1",
                *("/input/profiles/" + name + ".profraw" for name in names), "-o", "/out/merged.profdata")
    if case in LLVM_VERSION_RUNS:
        return ("/opt/coverage/bin/" + LLVM_VERSION_RUNS[case], "--version")
    if case == "module-installed":
        return ("/opt/rust/bin/ver35-definition-driver", "module-installed")
    if case in MODULE_RUNS:
        return ("/opt/rust/bin/ver35-definition-driver", "module-fixture")
    if case == "use-installed":
        return ("/opt/rust/bin/ver35-definition-driver", "use-installed")
    if case in USE_RUNS:
        return ("/opt/rust/bin/ver35-definition-driver", "use-fixture")
    if case == "loader-installed":
        return ("/opt/rust/bin/ver35-definition-driver", "loader-installed")
    if case in LOADER_RUNS:
        return ("/opt/rust/bin/ver35-definition-driver", "loader-fixture")
    if case == "extern-installed":
        return ("/opt/rust/bin/ver35-definition-driver", "extern-installed")
    if case in EXTERN_RUNS:
        return ("/opt/rust/bin/ver35-definition-driver", "extern-fixture")
    if case == "source-map-installed":
        return ("/opt/rust/bin/ver35-definition-driver", "source-installed")
    if case in SOURCE_MAP_RUNS:
        return ("/opt/rust/bin/ver35-definition-driver", "source-hash-control" if case == "source-map-hash-control" else "source-fixture")
    if case == "typed-mir-installed":
        return ("/opt/rust/bin/ver35-definition-driver", "mir-installed")
    if case in TYPED_MIR_RUNS:
        return ("/opt/rust/bin/ver35-definition-driver", "mir-fixture")
    if case == "definition-driver-installed":
        return ("/opt/rust/bin/ver35-definition-driver", "installed-codec")
    if case == "definition-driver-argument-error":
        return ("/opt/rust/bin/ver35-definition-driver", "unsupported-context")
    if case in DEFINITION_RUNS:
        return ("/opt/rust/bin/ver35-definition-driver",)
    if case in ("fixed-driver-valid", "fixed-driver-type-error"):
        return ("/opt/rust/bin/ver35-fixed-driver",)
    return _rustc_argv(case)


def _case(case, frame):
    status, stdout, stderr, artifact = frame
    projection = None
    definition_count = None
    valid = status == 0 and not stdout and not stderr and len(artifact) >= 256 and artifact.startswith(b"!<arch>\n")
    if case in LLVM_VERSION_RUNS:
        valid = status == 0 and stdout == LLVM_VERSION and not stderr and not artifact
    elif case in LLVM_PROCESS_RUNS:
        if case in {"llvm-profile-merge", "llvm-profile-merge-mir", "llvm-profile-merge-fixtures", "llvm-profile-merge-resolver", "llvm-profile-merge-callees", BUNDLED_LLVM_MERGE, BUNDLED_LLVM_EXTRA_MERGE, BUNDLED_LLVM_LOADER_MERGE, BUNDLED_LLVM_RESOLVER_MERGE, BUNDLED_LLVM_EXTRACTOR_MERGE, BUNDLED_LLVM_CALLEE_MERGE}:
            valid = status == 0 and not stdout and not stderr and 0 < len(artifact) <= MAX_CAPTURE
        elif case in {"llvm-coverage-export", "llvm-coverage-lines", BUNDLED_LLVM_JSON_EXPORT} | BUNDLED_LLVM_EXPORTS:
            limit = {"llvm-coverage-export": 1024, "llvm-coverage-lines": 256*1024,
                     "llvm-bundled-coverage-export": 2048, "llvm-bundled-coverage-lines": 512*1024,
                     BUNDLED_LLVM_JSON_EXPORT: 512*1024}[case]
            valid = ((case != BUNDLED_LLVM_JSON_EXPORT or type(status) is int) and status == 0
                     and not stderr and not artifact and 0 < len(stdout) <= limit)
        else:
            expected = LLVM_MISSING_REFUSAL if case == "llvm-profile-missing" else LLVM_MALFORMED_REFUSAL
            valid = status == 1 and not stdout and not artifact and stderr == expected
    elif case in STATEMENT_RUNS | STATEMENT_EXTRA_RUNS or case == INSTALLED_STATEMENT_CASE:
        if case in STATEMENT_POSITIVES | STATEMENT_EXTRA_RUNS or case == INSTALLED_STATEMENT_CASE:
            from ver35_mir_statements import StatementError, decode_statements
            try:
                decode_statements(artifact)
            except StatementError:
                raise CompilerError("MIR statement projection refused") from None
            valid = type(status) is int and status == 0 and not stdout and not stderr
        elif case == "statement-categories-type-error":
            from ver35_statement_refusal import (
                StatementRefusalError,
                require_statement_type_error,
            )
            valid = type(status) is int and status == 1 and not stdout and not artifact
            if valid:
                try:
                    require_statement_type_error(stderr)
                except StatementRefusalError:
                    raise CompilerError("statement fixed source refusal differed") from None
        else:
            budget = case == "statement-categories-definition-budget"
            valid = (type(status) is int and status == (6 if budget else 5) and not stdout and not artifact
                     and stderr == (b"ver35 definition budget exceeded\n" if budget else b"ver35 MIR projection unsupported\n"))
    elif case in CALLEE_CONTEXT_RUNS or case == CALLEE_CONTEXT_INSTALLED_CASE:
        if case in CALLEE_CONTEXT_POSITIVES or case == CALLEE_CONTEXT_INSTALLED_CASE:
            from ver35_callee_import_context import CalleeContextError, decode_context
            try:
                decode_context(artifact)
            except CalleeContextError:
                raise CompilerError("callee/import context projection refused") from None
            valid = status == 0 and not stdout and not stderr
        elif case == "callee-context-type-error":
            from ver35_callee_context_refusal import (
                ContextRefusalError,
                require_context_type_error,
            )
            valid = type(status) is int and status == 1 and not stdout and not artifact
            if valid:
                try:
                    require_context_type_error(stderr)
                except ContextRefusalError:
                    raise CompilerError("callee/import fixed source refusal differed") from None
        else:
            budget = case == "callee-context-definition-budget"
            valid = (status == (6 if budget else 5) and not stdout and not artifact
                     and stderr == (b"ver35 definition budget exceeded\n" if budget else b"ver35 MIR projection unsupported\n"))
    elif case in MIR_CALLEE_RUNS or case == INSTALLED_CALLEE_CASE:
        if case in ("mir-callees-valid", INSTALLED_CALLEE_CASE):
            from ver35_mir_callees import CalleeError, decode_callees
            try:
                decode_callees(artifact, profile="installed-codec" if case == INSTALLED_CALLEE_CASE else "fixed-fixture")
            except CalleeError:
                raise CompilerError("MIR external definition projection refused") from None
            valid = status == 0 and not stdout and not stderr
        elif case == "mir-callees-type-error":
            from ver35_mir_callee_refusal import (
                CalleeRefusalError,
                require_callee_type_error,
            )
            valid = type(status) is int and status == 1 and not stdout and not artifact
            if valid:
                try:
                    require_callee_type_error(stderr)
                except CalleeRefusalError:
                    raise CompilerError("MIR callee structured source refusal differed") from None
        else:
            budget = case == "mir-callees-definition-budget"
            valid = (status == (6 if budget else 5) and not stdout and not artifact
                     and stderr == (b"ver35 definition budget exceeded\n" if budget else b"ver35 MIR projection unsupported\n"))
    elif case in FIXTURE_JSON_RUNS:
        from ver35_fixture_refusal import (
            FixtureRefusalError,
            require_fixture_type_error,
        )
        valid = status == 1 and not stdout and not artifact
        if valid:
            try:
                require_fixture_type_error(stderr, case=case)
            except FixtureRefusalError:
                raise CompilerError("structured source or extern fixture refusal differed") from None
    elif case == "typed-mir-json-type-error":
        from ver35_mir_refusal import MirRefusalError, require_mir_type_error
        valid = status == 1 and not stdout and not artifact
        if valid:
            try:
                require_mir_type_error(stderr)
            except MirRefusalError:
                raise CompilerError("structured MIR fixture refusal differed") from None
    elif case in USE_RUNS | MODULE_RUNS:
        family = "use" if case in USE_RUNS else "module"
        if case in (family + "-unsupported", family + "-budget"):
            budget = case == family + "-budget"
            expected_status = (12 if family == "use" else 14) + int(budget)
            refusal = "budget exceeded" if budget else "unsupported"
            valid = (status == expected_status and not stdout and not artifact
                     and stderr == f"ver35 {family} projection {refusal}\n".encode("ascii"))
        elif case == family + "-type-error":
            valid = status == 1 and not stdout and not artifact
            if valid:
                try:
                    records = decode_diagnostics(stderr)
                except DiagnosticError:
                    raise CompilerError("structured use fixture error refused") from None
                errors = [row for row in records if row.level == "error"]
                valid = (any(row.code == "E0308" for row in errors)
                         and all(row.code == "E0308" or row.abort_summary for row in errors))
        else:
            # Byte admission and finite namespace observations belong to the
            # independent receiver/application, not this transport envelope.
            valid = status == 0 and not stdout and not stderr and 0 < len(artifact) <= MAX_CAPTURE
    elif case == "loader-source-budget":
        valid = status == 11 and not stdout and not artifact and stderr == b"ver35 source loader refused\n"
    elif case in LOADER_RUNS:
        # Only transport. The application independently binds exact fixture
        # source identities and intended request/budget observations.
        positive = case in ("loader-valid", "loader-installed")
        valid = (status == (0 if positive else 1) and not stdout
                 and (not stderr if positive else bool(stderr)) and 0 < len(artifact) <= 256 * 1024)
    elif case in ("extern-valid", "extern-installed"):
        # Only transport; the application must validate complete declaration
        # coverage/identities and its finite alias obligations independently.
        valid = status == 0 and not stdout and not stderr and bool(artifact)
    elif case == "extern-unsupported":
        valid = status == 9 and not stdout and not artifact and stderr == b"ver35 extern projection unsupported\n"
    elif case == "extern-type-error":
        valid = status == 1 and not stdout and not artifact and b"error[E0308]" in stderr
    elif case in ("source-map-valid", "source-map-installed"):
        # Transport only. The fixed application must independently compare the
        # packet with exact original fixture bytes using the pure receiver.
        valid = status == 0 and not stdout and not stderr and 0 < len(artifact) <= 64 * 1024
    elif case in ("source-map-unsupported", "source-map-hash-control"):
        valid = status == 7 and not stdout and not artifact and stderr == b"ver35 local source map unsupported\n"
    elif case == "source-map-byte-budget":
        valid = status == 8 and not stdout and not artifact and stderr == b"ver35 local source map budget exceeded\n"
    elif case == "source-map-type-error":
        valid = status == 1 and not stdout and not artifact and b"error[E0308]" in stderr
    elif case in ("typed-mir-valid", "typed-mir-installed"):
        from ver35_mir_projection import ProjectionError, decode_projection
        try:
            decode_projection(artifact, profile="installed-codec" if case == "typed-mir-installed" else "fixed-fixture")
        except ProjectionError:
            raise CompilerError("typed MIR projection refused") from None
        valid = status == 0 and not stdout and not stderr
    elif case == "typed-mir-unsupported":
        valid = status == 5 and not stdout and not artifact and stderr == b"ver35 MIR projection unsupported\n"
    elif case == "typed-mir-definition-budget":
        valid = status == 6 and not stdout and not artifact and stderr == b"ver35 definition budget exceeded\n"
    elif case == "typed-mir-type-error":
        valid = status == 1 and not stdout and not artifact and b"error[E0308]" in stderr
    elif case in ("definition-driver-valid", "definition-driver-installed"):
        # Independent pure receiver; raw producer strings cannot grant authority.
        from ver35_definitions import InventoryError, decode_inventory
        try:
            decode_inventory(artifact, profile="installed-codec" if case == "definition-driver-installed" else "fixed-fixture")
        except InventoryError:
            raise CompilerError("typed definition inventory refused") from None
        valid = status == 0 and not stdout and not stderr
    elif case == "definition-driver-unsupported":
        valid = status == 3 and not stdout and not artifact and stderr == b"ver35 definition kind unsupported\n"
    elif case == "definition-driver-argument-error":
        valid = status == 4 and not stdout and not artifact and stderr == b"ver35 definition producer refused\n"
    elif case == "definition-driver-type-error":
        valid = status == 1 and not stdout and not artifact and b"error[E0308]" in stderr
    elif case == "fixed-driver-valid":
        marker = re.fullmatch(rb"ver35-fixed-driver-observation-v1\n([1-9][0-9]{0,3})\n", artifact)
        valid = status == 0 and not stdout and not stderr and marker is not None
        if valid:
            definition_count = int(marker[1])
            valid = definition_count <= 4096
    elif case == "fixed-driver-type-error":
        valid = status == 1 and not stdout and not artifact and b"error[E0308]" in stderr
    elif case in ("mir-valid", "installed-codec-mir"):
        # The compiler itself warns that this format is for humans. Check only
        # its transport envelope. Even syntactically plausible text establishes
        # no item inventory, unique definition identity, call graph or effects.
        try:
            artifact.decode("utf-8", errors="strict")
        except UnicodeError:
            raise CompilerError("compiler MIR text encoding is invalid") from None
        valid = (status == 0 and not stdout and not stderr and len(MIR_PREFIX) < len(artifact) <= MAX_CAPTURE
                 and artifact.startswith(MIR_PREFIX) and artifact.endswith(b"\n")
                 and not any(value < 32 and value not in (9, 10) or value == 127 for value in artifact))
    elif case in NOSTD_CASES - {"nostd-positive", "nostd-generated-type"}:
        # Only structured root error identities classify the transport frame.
        # The construction application must additionally bind a direct primary
        # span to the retained fixed injected suffix; code-only is insufficient.
        valid = status == 1 and not stdout and not artifact
        if valid:
            try:
                check_refusal_codes(stderr, case=case.removeprefix("nostd-"))
            except DiagnosticError:
                raise CompilerError("structured construction refusal did not match") from None
    elif case == "type-error":
        valid = status == 1 and not stdout and not artifact and b"error[E0308]" in stderr
    elif case == "read-only":
        valid = status == 1 and not stdout and not artifact and b"Read-only file system" in stderr
    elif case in ALL_DRIVER_BUILDS | {"native-positive", "installed-validator"}:
        valid = status == 0 and not stdout and not stderr
        if valid:
            try:
                projection = project_elf64(artifact, architecture="x86_64")
            except NativeError:
                raise CompilerError("native linker fixture output projection refused") from None
    elif case == "native-missing":
        valid = (status == 1 and not stdout and not artifact and b"linking with" in stderr
                 and b"/input/missing.o" in stderr and (b"No such file" in stderr or b"cannot find" in stderr))
    if not valid:
        raise CompilerError("fixed compiler premise or refusal control did not match")
    result = {"returncode": status,
            "streams": {name: {"length": len(value), "sha256": hashlib.sha256(value).hexdigest(),
                                "base64": base64.b64encode(value).decode("ascii")}
                        for name, value in (("stdout", stdout), ("stderr", stderr), ("artifact", artifact))}}
    if projection is not None:
        result["native_projection"] = asdict(projection)
    if definition_count is not None:
        result["local_definition_count"] = definition_count
    return result


def _cleanup(name, cli):
    if not any(re.fullmatch(r"ver35-compiler-[0-9a-f]{32}-" + re.escape(case), name) for case in PROFILES):
        raise CompilerError("compiler cleanup scope is unsupported")
    cli(["rm", "-f", name], 64 * 1024, cleanup=True)
    absent = cli(["ps", "-a", "--filter", f"name=^/{name}$", "--format", "{{.ID}}"], 4096, cleanup=True)
    if absent.returncode or absent.stdout.strip():
        raise CompilerError("compiler container teardown is unconfirmed")


def _compiler_session(toolchain, bundle, profiles, *, docker=None, capture="standard"):
    """Trusted assembler/fixed profiles only; frame output never gains authority."""
    if (type(profiles) is not tuple or not profiles or any(type(name) is not str for name in profiles)
            or len(set(profiles)) != len(profiles) or not set(profiles) <= set(PROFILES)):
        raise CompilerError("compiler session profile is unsupported")
    _capture_mode(profiles, capture)
    if os.name != "posix" or not Path("/proc/self/status").is_file():
        raise CompilerError("compiler selftest requires Linux")
    if docker is None:
        docker = next((path for path in ("/usr/local/bin/docker", "/usr/bin/docker") if Path(path).is_file()), None)
    if docker is None:
        raise CompilerError("trusted compiler Docker client is unavailable")
    nonce, deadline = "ver35-compiler-" + uuid.uuid4().hex, time.monotonic() + 180
    base = [docker, "--host=unix:///var/run/docker.sock"]
    image, active, imported = None, None, False

    def run(argv, cap=MAX_FRAME, *, cleanup=False):
        remaining = 5 if cleanup else min(60, deadline - time.monotonic())
        if remaining <= 0:
            raise CompilerError("compiler selftest deadline exceeded")
        return run_trusted_tool(argv, environment={"PATH": "/usr/bin:/bin", "LC_ALL": "C"},
                                cwd="/", seconds=remaining, max_output=cap)

    def cli(args, cap=MAX_FRAME, *, cleanup=False):
        return run(base + args, cap, cleanup=cleanup)

    def inspect(*, cleanup=False):
        result = cli(["image", "inspect", nonce, "--format", "{{json .}}"], 64 * 1024, cleanup=cleanup)
        if result.returncode:
            raise CompilerError("compiler image identity is unavailable")
        try:
            metadata = json.loads(result.stdout)
            actual = metadata["Id"]
            if (not re.fullmatch(r"sha256:[0-9a-f]{64}", actual) or metadata["Config"]["Labels"].get(LABEL) != nonce
                    or image is not None and actual != image):
                raise CompilerError("compiler image identity differs from import")
            return actual
        except (ValueError, TypeError, KeyError, AttributeError):
            raise CompilerError("compiler image metadata is invalid") from None

    try:
        if cli(["version", "--format", "{{.Server.Version}}"], 4096).returncode:
            raise CompilerError("compiler Docker daemon is unavailable")
        payloads, identities = bundle(toolchain, run)
        cases, coverage = {}, {}
        with tempfile.TemporaryDirectory(prefix="ver35-compiler-") as work:
            archive = Path(work) / "root.tar"
            outer._write_tar(archive, payloads)
            with tarfile.open(archive, "a", format=tarfile.USTAR_FORMAT) as output:
                directory = tarfile.TarInfo("sealed-output")
                directory.type, directory.mode, directory.uid, directory.gid = tarfile.DIRTYPE, 0o700, 65534, 65534
                output.addfile(directory)
            imported = True  # daemon may complete a request after client failure
            result = cli(["import", "--change", f"LABEL {LABEL}={nonce}", str(archive), nonce], 4096)
            if result.returncode:
                raise CompilerError("compiler image import failed")
            claimed = result.stdout.decode("ascii").strip()
            if not re.fullmatch(r"sha256:[0-9a-f]{64}", claimed):
                raise CompilerError("compiler import identity is invalid")
            image = claimed
            inspect()
            for case in profiles:
                active = nonce + "-" + case
                limit = 2 * 1024 * 1024 if capture != "standard" else _frame_limits(case)[0]
                result = cli(_arguments(active, image, case, capture=capture), limit)
                if result.returncode:
                    raise CompilerError("compiler diagnostic export failed")
                if capture != "standard":
                    frame = decode_coverage_frame(result.stdout)
                    cases[case] = _case(case, frame.ordinary())
                    coverage[case] = {"diagnostic": frame.describe(), "raw_profile": {
                        "length": len(frame.profile), "sha256": hashlib.sha256(frame.profile).hexdigest(),
                        "base64": base64.b64encode(frame.profile).decode("ascii")}}
                else:
                    cases[case] = _case(case, decode_compiler_frame(result.stdout, profile=case))
                _cleanup(active, cli)
                active = None
        result = {"image": image, "tools": identities, "cases": cases,
                  "invocations": {case: list(_profile_argv(case)) for case in profiles}}
        if capture != "standard":
            schema = {"definition-coverage": "ver35-instrumented-definition-session-v1",
                      "mir-coverage": "ver35-instrumented-mir-session-v1",
                      "fixture-coverage": "ver35-instrumented-fixture-session-v1",
                      "resolver-coverage": "ver35-instrumented-resolver-session-v1",
                      "callee-coverage": "ver35-instrumented-callee-session-v1",
                      "statement-coverage": "ver35-instrumented-statement-session-v1",
                      "statement-extra-coverage": "ver35-instrumented-extra-statement-session-v1",
                      "bundled-loader-coverage": "ver35-instrumented-bundled-loader-session-v1",
                      "bundled-resolver-coverage": "ver35-instrumented-bundled-resolver-session-v1",
                      "bundled-extractor-coverage": "ver35-instrumented-bundled-extractor-session-v1",
                      "bundled-callee-coverage": "ver35-instrumented-bundled-callee-session-v1"}[capture]
            result.update(schema=schema, capture_mode=capture, coverage_profiles=coverage)
        return result
    except (CoverageFrameError, ToolError, CandidateError, outer.ProbeError, UnicodeError, OSError, RuntimeError, ValueError, TypeError, tarfile.TarError):
        raise CompilerError("compiler selftest execution failed") from None
    finally:
        problems = []
        if active is not None:
            try:
                _cleanup(active, cli)
            except (ToolError, CompilerError):
                problems.append(True)
        if imported:
            try:
                inspect(cleanup=True)
                if cli(["image", "rm", nonce], 64 * 1024, cleanup=True).returncode:
                    problems.append(True)
            except (ToolError, CompilerError):
                problems.append(True)
        if problems:
            raise CompilerError("compiler resource teardown is unconfirmed")


def probe_rust_compiler(toolchain, *, docker=None):
    """Candidate-free public selftest; profiles and inputs remain closed constants."""
    result = _compiler_session(toolchain, _compiler_bundle, tuple(CASES), docker=docker)
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "toolchain_profile": "rust-1.100.0-" + TARGET,
            "fixtures": {name: {"sha256": hashlib.sha256(value).hexdigest(), "length": len(value)}
                         for name, value in FIXTURES.items()}, **result}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--toolchain", required=True, help="caller-trusted pinned toolchain root")
    args = parser.parse_args(argv)
    try:
        result = probe_rust_compiler(args.toolchain)
    except CompilerError as error:
        print(json.dumps({"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
                          "status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
