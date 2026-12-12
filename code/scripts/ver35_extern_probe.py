"""Pass native source premises, then inspect only fixed resolved-import fixtures.

Application boundary; no installed source, rejection policy or capability
receipt. Partial unauthenticated compiler data only. VER35au/at.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from dataclasses import asdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_probe as compiler
import ver35_definition_probe as inventory
import ver35_source_map_probe as source_probe
from ver35_elf import NativeError, project_elf64
from ver35_extern_projection import ExternError, decode_extern_projection
from ver35_installed_capture import CaptureError, _stream

SCHEMA = "ver35-extern-fixture-diagnostic-v1"
UNSUPPORTED = b"ver35 extern projection unsupported\n"
FIXTURES = {
    "valid": (b"#![no_std]\nextern crate alloc as heap;\nextern crate std as benign;\nextern crate self as local;\n"
              b"pub struct Tag(pub u32);\npub fn value() -> heap::vec::Vec<u32> { let _ = local::Tag(7); heap::vec![1,2] }\n"
              b"pub fn supplied() -> benign::string::String { benign::string::String::new() }\n"),
    # Suppress only representation-warning noise in this private negative
    # fixture. The native ASCII guard must still specifically refuse it.
    "unsupported": ('#![no_std]\n#![allow(non_ascii_idents, mixed_script_confusables)]\n'
                    'extern crate std as 安全;\npub fn value() -> 安全::string::String { 安全::string::String::new() }\n').encode(),
    "type-error": b'#![no_std]\nextern crate std as benign;\npub fn mismatch() -> u32 { "deliberate mismatch" }\n',
}


class ExternProbeError(Exception):
    """Fixed refusal without source, native bytes, raw tool output or paths."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "eligibility": "not-evaluated",
            "capability_verdict": "not-evaluated", "semantic_completeness": "not-established", "build_receipt": "not-authenticated"}


def _identity(payload):
    return {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}


def _premise(projection):
    names = {row.index: row.name for row in projection.crates}
    triples = {(row.declared_name, row.alias, names[row.crate]) for row in projection.bindings if row.kind == "external"}
    required = {("core", "core", "core"), ("alloc", "heap", "alloc"), ("std", "benign", "std")}
    local = any(row.kind == "local-self" and row.alias == "local" for row in projection.bindings)
    if not required <= triples or not local or any(row.kind == "unresolved" for row in projection.bindings):
        raise ExternProbeError("fixed resolved extern obligations differ")


def probe_extern_driver(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    case = "trusted-definition-driver-build"
    try:
        fixed = source_probe.probe_source_map(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                              source_sha256=source_sha256, docker=docker)
        previous = fixed["mir_fixtures"]["inventory_fixtures"]
        built = previous["build"]
        native = built["cases"][case]
        driver = _stream(native["streams"]["artifact"], compiler._frame_limits(case)[1])
        if (any(_identity(driver) != expected for expected in (fixed["driver"], fixed["mir_fixtures"]["driver"], previous["driver"]))
                or asdict(project_elf64(driver, architecture="x86_64")) != native["native_projection"]):
            raise ExternProbeError("extern native identity or projection differs")
    except (source_probe.SourceProbeError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise ExternProbeError("extern native build admission refused") from None
    runtime, projection = {}, None
    try:
        for name, source in FIXTURES.items():
            profile = "extern-" + name
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/extern-fixture.rs": source}
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: inventory._runtime_assets(root, run, inputs, built["tools"]),
                (profile,), docker=docker
            )
            if result["tools"] != fixed["runtime"]["valid"]["tools"]:
                raise ExternProbeError("extern runtime tool context differs")
            if name == "valid":
                payload = _stream(result["cases"][profile]["streams"]["artifact"], compiler.MAX_CAPTURE)
                projection = decode_extern_projection(payload, profile="fixed-fixture")
                _premise(projection)
            runtime[name] = result
    except (compiler.CompilerError, CaptureError, ExternError, KeyError, ValueError, TypeError):
        raise ExternProbeError("isolated resolved extern fixture refused") from None
    return _states() | {"source_fixtures": fixed, "driver": _identity(driver), "projection": projection.describe(),
                       "fixtures": {name: _identity(source) for name, source in FIXTURES.items()}, "runtime": runtime,
                       "scripts": {name: compiler._script("extern-" + name) for name in FIXTURES}}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = probe_extern_driver(**vars(args))
    except ExternProbeError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
