"""Pass native premises then exercise only fixed preloaded-loader source roots.

Application boundary, no caller source or generic compiler command. Journals
and finite expected controls remain partial unauthenticated data. VER35bd.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ver35_compiler_probe as compiler
import ver35_definition_probe as inventory
import ver35_extern_probe as prior
import ver35_installed_extern_views as views
import ver35_loader_journal as loader
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream

SCHEMA = "ver35-preloaded-loader-fixture-diagnostic-v1"
REFUSAL = b"ver35 source loader refused\n"
MODULE = b"pub fn value() -> u32 { 7 }\r\n"
DENIED = b"pub fn unadmitted() -> u32 { 9 }\n"
POSITIVE = (b'\xef\xbb\xbf#![allow(dead_code)]\r\n// \xce\xbb\r\n#[path="source_module.rs"] mod child;\r\n'
            b'pub fn value() -> u32 { child::value() }\r\nmod included { include!("/input/source_module.rs"); }\r\n')
FIXTURES = {
    "valid": POSITIVE,
    "text-denied": POSITIVE + b'include!("/input/ver35-denied.rs");\n',
    "binary-denied": POSITIVE + b'const _: &[u8] = include_bytes!("/input/ver35-denied.rs");\n',
    "string-denied": POSITIVE + b'const _: &str = include_str!("/input/source_module.rs");\n',
    "budget": POSITIVE + b"".join(f'mod budget_{index} {{ include!("/input/source_module.rs"); }}\n'.encode() for index in range(1025)),
    "type-error": POSITIVE + b'pub fn mismatch() -> u32 { "deliberate mismatch" }\n',
    "source-budget": b" " * (8 * 1024 * 1024 + 1),
}
DENIALS = {"text-denied": ("text", "other"), "binary-denied": ("binary", "other"), "string-denied": ("binary", "module")}


class LoaderProbeError(Exception):
    """Fixed refusal without source, producer request text or local paths."""


def _states():
    return {"schema": SCHEMA, "diagnostic_only": True, "capability_verdict": "not-evaluated",
            "eligibility": "not-evaluated", "semantic_completeness": "not-established",
            "source_loader_completeness": "not-established", "metadata_loader": "not-covered",
            "build_receipt": "not-authenticated"}


def probe_source_loader(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    try:
        fixed = prior.probe_extern_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                          source_sha256=source_sha256, docker=docker)
        driver, built = views._native_context(fixed)
        runtime, journals = {}, {}
        for name, source in FIXTURES.items():
            case = "loader-" + name
            sources = {"/input/source-fixture.rs": source, "/input/source_module.rs": MODULE}
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/ver35-denied.rs": DENIED}
            inputs.update({path.lstrip("/"): raw for path, raw in sources.items()})
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: inventory._runtime_assets(root, run, inputs, built["tools"]),
                (case,), docker=docker
            )
            if result["tools"] != fixed["runtime"]["valid"]["tools"]:
                raise LoaderProbeError("source loader fixture tool context differs")
            if name != "source-budget":
                payload = _stream(result["cases"][case]["streams"]["artifact"], loader.MAX_BYTES)
                journal = loader.decode_loader_journal(payload, profile="fixed-fixture", sources=sources)
                if name in ("valid", "type-error"):
                    loader.require_preloaded_reads(payload, profile="fixed-fixture", sources=sources)
                elif name == "budget":
                    if not journal.budget_exceeded:
                        raise LoaderProbeError("source loader budget control was not observed")
                elif (journal.budget_exceeded or not any((row.operation, row.target) == DENIALS[name]
                                                        and row.result == "denied" for row in journal.requests)):
                    raise LoaderProbeError("source loader intended denial was not observed")
                journals[name] = journal.describe()
            runtime[name] = result
    except (prior.ExternProbeError, views.ExternCaptureError, compiler.CompilerError, CaptureError,
            loader.LoaderJournalError, NativeError, KeyError, ValueError, TypeError):
        raise LoaderProbeError("isolated preloaded source loader fixture refused") from None
    return _states() | {"premises": fixed, "driver": views._identity(driver), "runtime": runtime, "journals": journals,
                       "fixtures": {name: views._identity(source) for name, source in FIXTURES.items()},
                       "module": views._identity(MODULE), "synthetic_denied_file": views._identity(DENIED),
                       "scripts": {name: compiler._script("loader-" + name) for name in FIXTURES}}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("toolchain", "metadata-pins", "support-pins", "source-sha256"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args(argv)
    try:
        result = probe_source_loader(**vars(args))
    except LoaderProbeError as error:
        print(json.dumps(_states() | {"status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
