"""Own seven old loader controls under explicit sealed producer source roles.

The original loader packets and source predicates remain unchanged. A wrapper
journal is finite trusted-tool data, not independent physical-read observation,
source/SDK/effect completeness or release authority. No candidate code executes.
VER35df.
"""

from __future__ import annotations

import copy

import ver35_loader_probe as prior
import ver35_statement_probe as native

builder, sources, compiler = native.builder, native.sources, native.compiler
_identity, _stream = native._identity, native._stream
loader = prior.loader


class BundledLoaderError(Exception):
    """Fixed refusal without source/native/journal/diagnostic bytes or paths."""


def _observe(name, result):
    case = "loader-"+name
    values = native._case(result, case)
    if type(values[0]) is not int:
        raise BundledLoaderError("bundled loader status integer differs")
    if name == "source-budget":
        return None
    retained = {"/input/source-fixture.rs": prior.FIXTURES[name], "/input/source_module.rs": prior.MODULE}
    payload = values[3]
    journal = loader.decode_loader_journal(payload, profile="fixed-fixture", sources=retained)
    if name in ("valid", "type-error"):
        loader.require_preloaded_reads(payload, profile="fixed-fixture", sources=retained)
    elif name == "budget":
        if not journal.budget_exceeded:
            raise BundledLoaderError("bundled loader intended budget witness differs")
    elif (journal.budget_exceeded or not any((row.operation, row.target) == prior.DENIALS[name] and row.result == "denied" for row in journal.requests)):
        raise BundledLoaderError("bundled loader intended denial witness differs")
    return journal.describe()


def probe_bundled_loader(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        built = builder.build_bundled_definition_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                        source_bundle_sha256=source_bundle_sha256, docker=docker)
        driver = native._native(built, source)
        runtime, journals, catalog = {}, {}, None
        for name, raw in prior.FIXTURES.items():
            case = "loader-"+name
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/source-fixture.rs": raw,
                      "input/source_module.rs": prior.MODULE, "input/ver35-denied.rs": prior.DENIED}
            staged = []

            def stage(root, run, inputs=inputs, staged=staged):
                payloads, tools = native._runtime_assets(root, run, inputs, built["tools"])
                staged.append(copy.deepcopy(tools))
                return payloads, tools

            result = compiler._compiler_session(toolchain, stage, (case,), docker=docker)
            observed = _observe(name, result)
            if (len(staged) != 1 or result["tools"] != staged[0]
                    or any(identity != built["tools"].get(path) for path, identity in result["tools"].items())):
                raise BundledLoaderError("bundled loader staged or build tool context differs")
            if catalog is None:
                catalog = copy.deepcopy(result["tools"])
            elif result["tools"] != catalog:
                raise BundledLoaderError("bundled loader selected tool catalogs differ")
            runtime[name] = result
            if observed is not None:
                journals[name] = observed
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, native.StatementProbeError,
            compiler.CompilerError, native.NativeError, native.CaptureError, loader.LoaderJournalError, KeyError, ValueError, TypeError):
        raise BundledLoaderError("owned sealed-source loader controls refused") from None
    return {"schema": "ver35-bundled-loader-probe-v1", "source_bundle": source.describe(), "build": built, "driver": _identity(driver),
            "native_binary_alias": "verified-bundled-native-at-fixed-loader-path", "runtime": runtime, "journals": journals,
            "fixtures": {name: _identity(raw) for name, raw in prior.FIXTURES.items()}, "module": _identity(prior.MODULE),
            "synthetic_denied_file": _identity(prior.DENIED), "scripts": {name: compiler._script("loader-"+name) for name in prior.FIXTURES},
            "diagnostic_only": True, "source_loader_completeness": "not-established", "metadata_loader": "not-covered",
            "source_binding": "not-established", "metadata_binding": "not-established", "physical_read_observation": "not-established",
            "import_policy": "not-evaluated-for-loader-fixtures", "native_coverage": "not-measured", "effect_closure": "not-established",
            "semantic_completeness": "not-established", "producer_origin": "not-authenticated", "build_receipt": "not-authenticated",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
