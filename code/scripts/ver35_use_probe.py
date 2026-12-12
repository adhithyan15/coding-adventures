"""Project only fixed resolved use fixtures after native/parser premises.

This application stages harmless compiler inputs, never executes their code
and accepts no caller source or flags. Same-frame IDs and finite observations
are partial unauthenticated data, not import/effects closure. VER35bg.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_probe as compiler
import ver35_definition_probe as inventory
import ver35_installed_extern_views as views
import ver35_loader_probe as prior
import ver35_use_projection as uses
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream

SCHEMA = "ver35-use-fixture-diagnostic-v1"
UNSUPPORTED = b"ver35 use projection unsupported\n"
BUDGET = b"ver35 use projection budget exceeded\n"
POSITIVE = (b"#![no_std]\n#![allow(unused_imports, dead_code, non_upper_case_globals)]\n"
            b"use core::fmt as presentation;\n"
            b"mod local { pub struct Pair(pub u32); pub const MAGIC:u32=7; pub fn value()->u32 {7} }\n"
            b"use local::Pair as Both;\nuse local::{MAGIC as magic, value as value_alias};\n"
            b"use local::*;\nuse core::stringify as build_name;\n"
            b"pub fn sample()->u32 {value_alias()+magic}\n")
FIXTURES = {
    "valid": POSITIVE,
    "std": POSITIVE + b"extern crate std as benign;\nuse benign::fs as pretend_pure;\n",
    "unknown": POSITIVE + b"use core::primitive::u8 as Byte;\n",
    "unsupported": b"#![allow(non_ascii_idents, mixed_script_confusables)]\n" + POSITIVE + 'use core::fmt as 安全;\n'.encode(),
    "budget": POSITIVE + b"".join(f"use core::fmt as fmt_{index};\n".encode() for index in range(1025)),
    "type-error": POSITIVE + b'pub fn mismatch()->u32 {"deliberate mismatch"}\n',
}


class UseProbeError(Exception):
    """Fixed refusal without compiler strings, source, native bytes or paths."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated", "semantic_completeness": "not-established",
            "source_binding": "not-established", "dependency_completeness": "not-established",
            "producer_origin": "not-authenticated", "build_receipt": "not-authenticated"}


def _obligations(projection, case):
    aliases = [row.alias for row in projection.uses if row.kind == "single"]
    if len(aliases) != len(set(aliases)):
        raise UseProbeError("use fixture aliases are not unique")
    rows = {row.alias: {slot.namespace: slot for slot in row.namespaces}
            for row in projection.uses if row.kind == "single"}
    names = {row.index: row.name for row in projection.extern_projection.crates}
    def target(alias, namespace, kind, target_kind, crate=None):
        slot = rows.get(alias, {}).get(namespace)
        return (slot is not None and slot.kind == kind and slot.target_kind == target_kind
                and (crate is None or names.get(slot.crate) == crate))
    expected = (target("presentation", "type", "external", "module", "core")
                and target("Both", "type", "local", "struct")
                and target("Both", "value", "local", "constructor")
                and rows["Both"]["type"].definition != rows["Both"]["value"].definition
                and target("magic", "value", "local", "const")
                and target("value_alias", "value", "local", "function")
                and target("build_name", "macro", "external", "macro", "core"))
    description = projection.describe()
    # The pinned successful HIR retains non-definition results in one injected
    # prelude glob and one nested container. Keep all six unknowns visible;
    # these finite shapes are premises, never inferred namespace targets.
    containers = [row.kind for row in projection.uses if row.kind in ("glob", "nested")
                  and all(slot.kind == "unknown" for slot in row.namespaces)]
    if (not expected or description["nested_use_count"] != 1 or description["glob_use_count"] != 2
            or description["single_use_count"] != (5 if case == "valid" else 6)
            or sorted(containers) != ["glob", "nested"]
            or description["unknown_namespace_count"] != (7 if case == "unknown" else 6)):
        raise UseProbeError("use fixture namespace obligations differ")
    if case == "std" and not target("pretend_pure", "type", "external", "module", "std"):
        raise UseProbeError("use fixture actual std target differs")
    if case == "unknown" and not target("Byte", "type", "unknown", None):
        raise UseProbeError("use fixture non-definition resolution differs")


def probe_use_driver(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    try:
        fixed = prior.probe_source_loader(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                          source_sha256=source_sha256, docker=docker)
        driver, built = views._native_context(fixed["premises"])
        if views._identity(driver) != fixed["driver"]:
            raise UseProbeError("use fixture loader coordinator native identity differs")
        runtime, projections = {}, {}
        for name, source in FIXTURES.items():
            profile = "use-" + name
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/use-fixture.rs": source}
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: inventory._runtime_assets(root, run, inputs, built["tools"]),
                (profile,), docker=docker
            )
            if result["tools"] != fixed["premises"]["runtime"]["valid"]["tools"]:
                raise UseProbeError("use fixture runtime tool context differs")
            if name in ("valid", "std", "unknown"):
                payload = _stream(result["cases"][profile]["streams"]["artifact"], uses.MAX_BYTES)
                projection = uses.decode_use_projection(payload, profile="fixed-fixture")
                _obligations(projection, name)
                projections[name] = projection.describe()
            runtime[name] = result
    except (prior.LoaderProbeError, views.ExternCaptureError, compiler.CompilerError, CaptureError,
            uses.UseProjectionError, NativeError, KeyError, ValueError, TypeError):
        raise UseProbeError("isolated resolved use fixture refused") from None
    return _states() | {"premises": fixed, "driver": views._identity(driver), "runtime": runtime,
                       "projections": projections, "fixtures": {name: views._identity(source) for name, source in FIXTURES.items()},
                       "scripts": {name: compiler._script("use-" + name) for name in FIXTURES}}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = probe_use_driver(**vars(args))
    except UseProbeError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
