"""Pass legacy native premises, then independently check fixed source snapshots.

Application boundary only. No installed source or general command interface;
all records remain partial unauthenticated diagnostics. VER35ar/aq.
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
import ver35_mir_driver_probe as mir
from ver35_elf import NativeError, project_elf64
from ver35_installed_capture import CaptureError, _stream
from ver35_source_map import SourceMapError, decode_source_map

SCHEMA = "ver35-source-map-fixture-diagnostic-v1"
UNSUPPORTED = b"ver35 local source map unsupported\n"
BUDGET = b"ver35 local source map budget exceeded\n"
ROOT = (b'\xef\xbb\xbf// caf\xc3\xa9\r\nmod source_module;\r\n'
        b'pub fn fixture() -> String { format!("{}", source_module::VALUE) }\r\n')
MODULE = b"pub const VALUE: u32 = 7; // \xce\xbb\r\n"
ORIGINAL = {"/input/source-fixture.rs": ROOT, "/input/source_module.rs": MODULE}
FIXTURES = {
    "valid": dict(ORIGINAL),
    "unsupported": ORIGINAL | {
        "/input/source-fixture.rs": ROOT + b'#[path="source_extra.rs"] mod extra;\npub fn extra_value() -> u32 { extra::VALUE }\n',
        "/input/source_extra.rs": b"pub const VALUE: u32 = 9;\n",
    },
    "hash-control": dict(ORIGINAL),
    "byte-budget": ORIGINAL | {"/input/source-fixture.rs": ROOT + b" " * (8 * 1024 * 1024 + 1 - len(ROOT))},
    "type-error": ORIGINAL | {"/input/source-fixture.rs": b'mod source_module;\npub fn mismatch() -> u32 { "deliberate mismatch" }\n'},
}


class SourceProbeError(Exception):
    """Fixed refusal without raw compiler output, source or local paths."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated", "semantic_completeness": "not-established", "build_receipt": "not-authenticated"}


def _identity(payload):
    return {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}


def probe_source_map(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    case = "trusted-definition-driver-build"
    try:
        fixed = mir.probe_typed_mir(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                    source_sha256=source_sha256, docker=docker)
        built = fixed["inventory_fixtures"]["build"]
        native = built["cases"][case]
        driver = _stream(native["streams"]["artifact"], compiler._frame_limits(case)[1])
        if (_identity(driver) != fixed["driver"] or _identity(driver) != fixed["inventory_fixtures"]["driver"]
                or asdict(project_elf64(driver, architecture="x86_64")) != native["native_projection"]):
            raise SourceProbeError("source map native identity or projection differs")
    except (mir.MirDriverError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise SourceProbeError("source map native build admission refused") from None
    runtime, source_map = {}, None
    try:
        for name, sources in FIXTURES.items():
            profile = "source-map-" + name
            inputs = {"opt/rust/bin/ver35-definition-driver": driver}
            # Only this application's closed fixture dictionaries enter the
            # existing bounded runtime assembler; never a caller source map.
            inputs.update({compiler.outer._image_path(path): raw for path, raw in sources.items()})
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: inventory._runtime_assets(root, run, inputs, built["tools"]),
                (profile,), docker=docker
            )
            if result["tools"] != fixed["runtime"]["valid"]["tools"]:
                raise SourceProbeError("source map runtime tool context differs")
            if name == "valid":
                payload = _stream(result["cases"][profile]["streams"]["artifact"], 64 * 1024)
                source_map = decode_source_map(payload, profile="fixed-fixture", sources=ORIGINAL)
            runtime[name] = result
    except (compiler.CompilerError, compiler.outer.ProbeError, CaptureError, SourceMapError, KeyError, ValueError, TypeError):
        raise SourceProbeError("isolated source map fixture refused") from None
    return _states() | {"mir_fixtures": fixed, "driver": _identity(driver), "source_map": source_map.describe(),
                       "fixtures": {name: {path: _identity(raw) for path, raw in sources.items()} for name, sources in FIXTURES.items()},
                       "runtime": runtime, "scripts": {name: compiler._script("source-map-" + name) for name in FIXTURES}}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = probe_source_map(**vars(args))
    except SourceProbeError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
