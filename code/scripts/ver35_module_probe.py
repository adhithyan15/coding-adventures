"""Analyze only fixed module fixtures after all native use premises.

Intended finite observations never resolve inherited unknown prefixes or
certify compiler/table/source/effect completeness. No input code executes;
there is no caller source, profile, command or receipt override. VER35bj.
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
import ver35_module_projection as modules
import ver35_use_probe as prior
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream

SCHEMA = "ver35-module-fixture-diagnostic-v1"
UNSUPPORTED = b"ver35 module projection unsupported\n"
BUDGET = b"ver35 module projection budget exceeded\n"
POSITIVE = (b"#![allow(ambiguous_glob_reexports, non_ascii_idents, mixed_script_confusables)]\n"
            + prior.POSITIVE + b"pub use core::primitive::u8 as Byte;\n")
FIXTURES = {
    "valid": POSITIVE,
    "std": POSITIVE + b"extern crate std as benign;\npub use benign::fs as pretend_pure;\n",
    "ambiguous": POSITIVE + (b"pub mod left {pub fn collision()->u32 {1}}\n"
                             b"pub mod right {pub fn collision()->u32 {2}}\npub use left::*;\npub use right::*;\n"),
    "unsupported": POSITIVE + 'pub fn 安全()->u32 {7}\n'.encode(),
    "budget": POSITIVE + b"".join(f"pub mod budget_{index} {{}}\n".encode() for index in range(257)),
    "type-error": POSITIVE + b'pub fn mismatch()->u32 {"deliberate mismatch"}\n',
}


class ModuleProbeError(Exception):
    """Fixed refusal without names, source, native bytes, raw tools or paths."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated", "semantic_completeness": "not-established",
            "source_binding": "not-established", "dependency_completeness": "not-established",
            "producer_origin": "not-authenticated", "build_receipt": "not-authenticated"}


def _obligations(projection, case):
    root = projection.modules[0]
    names = {row.index: row.name for row in projection.use_projection.extern_projection.crates}
    def binding(name, namespace):
        rows = [row for row in root.children if row.name == name and row.namespace == namespace]
        if len(rows) != 1:
            raise ModuleProbeError("module fixture intended binding is missing or duplicated")
        return rows[0]
    def target(name, namespace, kind, target_kind, crate=None):
        row = binding(name, namespace).resolution
        return row.kind == kind and row.target_kind == target_kind and (crate is None or names.get(row.crate) == crate)
    if not root.children_present:
        raise ModuleProbeError("module fixture root children table is absent")
    expected = (target("presentation", "type", "external", "module", "core")
                and target("Both", "type", "local", "struct")
                and target("Both", "value", "local", "constructor")
                and binding("Both", "type").resolution.definition != binding("Both", "value").resolution.definition
                and target("build_name", "macro", "external", "macro", "core")
                and target("Byte", "type", "unknown", None)
                and target("local", "type", "local", "module"))
    visibility = binding("local", "type").visibility
    chains = {row.kind for child in root.children for row in child.reexports}
    if (not expected or (visibility.kind, visibility.module_crate, visibility.module_definition) != ("restricted", 0, 0)
            or not {"single", "glob", "extern-crate"} <= chains):
        raise ModuleProbeError("module fixture namespace visibility or reexport obligations differ")
    if case == "std" and not target("pretend_pure", "type", "external", "module", "std"):
        raise ModuleProbeError("module fixture actual std target differs")
    if case == "ambiguous":
        pairs = [pair for pair in root.ambiguities if pair.main.name == pair.second.name == "collision"
                 and pair.main.namespace == pair.second.namespace == "value"
                 and pair.main.resolution.kind == pair.second.resolution.kind == "local"
                 and pair.main.resolution.target_kind == pair.second.resolution.target_kind == "function"
                 and pair.main.resolution.definition != pair.second.resolution.definition]
        if not root.ambiguities_present or not pairs:
            raise ModuleProbeError("module fixture intended ambiguity is absent")


def probe_module_driver(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    try:
        fixed = prior.probe_use_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                       source_sha256=source_sha256, docker=docker)
        driver, built = views._native_context(fixed["premises"]["premises"])
        if any(views._identity(driver) != expected for expected in (fixed["driver"], fixed["premises"]["driver"])):
            raise ModuleProbeError("module fixture coordinator native identity differs")
        runtime, projections = {}, {}
        for name, source in FIXTURES.items():
            profile = "module-" + name
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/module-fixture.rs": source}
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: inventory._runtime_assets(root, run, inputs, built["tools"]),
                (profile,), docker=docker
            )
            if result["tools"] != fixed["runtime"]["valid"]["tools"]:
                raise ModuleProbeError("module fixture runtime tool context differs")
            if name in ("valid", "std", "ambiguous"):
                payload = _stream(result["cases"][profile]["streams"]["artifact"], modules.MAX_BYTES)
                projection = modules.decode_module_projection(payload, profile="fixed-fixture")
                _obligations(projection, name)
                projections[name] = projection.describe()
            runtime[name] = result
    except (prior.UseProbeError, views.ExternCaptureError, compiler.CompilerError, CaptureError,
            modules.ModuleProjectionError, NativeError, KeyError, ValueError, TypeError):
        raise ModuleProbeError("isolated resolver module fixture refused") from None
    return _states() | {"premises": fixed, "driver": views._identity(driver), "runtime": runtime,
                       "projections": projections, "fixtures": {name: views._identity(source) for name, source in FIXTURES.items()},
                       "scripts": {name: compiler._script("module-" + name) for name in FIXTURES}}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = probe_module_driver(**vars(args))
    except ModuleProbeError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
