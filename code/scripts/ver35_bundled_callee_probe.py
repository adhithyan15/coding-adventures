"""Original callee and own import contexts retain sealed source/native roles.

Exact nested MIR bytes are finite data correspondence, never an ordinal-ID
join or transferred import policy. Missing bodies, indirect calls and unresolved
instances remain visible; neither structure nor policy authenticates effects.
VER35dq.
"""

from __future__ import annotations

import copy

import ver35_bundled_extractor_probe as original
import ver35_callee_context_probe as contexts
import ver35_mir_callee_probe as callees

native, mir = original.native, original.mir
builder, sources, compiler, _identity = original.builder, original.sources, original.compiler, original._identity


class BundledCalleeError(Exception):
    """Fixed refusal without source/native/projection/diagnostic bytes or paths."""


def _fixtures():
    rows = {"typed-mir-valid": {"input/mir-fixture.rs": mir.FIXTURES["valid"]}}
    for prefix, fixtures in (("mir-callees", callees.FIXTURES), ("callee-context", contexts.FIXTURES)):
        rows.update((prefix+"-"+name, {"input/mir-fixture.rs": raw}) for name, raw in fixtures.items())
    return rows


def _observe(case, result, reference):
    values = native._case(result, case)
    if type(values[0]) is not int:
        raise BundledCalleeError("bundled callee status integer differs")
    if case == "typed-mir-valid":
        value = mir.decode_projection(values[3], profile="fixed-fixture")
        mir._premise(value)
    elif case == "mir-callees-valid":
        value = callees.callees.decode_callees(values[3], profile="fixed-fixture")
        if not value.definitions or value.mir.canonical != reference:
            raise BundledCalleeError("bundled callee original nested MIR bytes differ")
    elif case == "mir-callees-type-error":
        value = callees.refusal.require_callee_type_error(values[2])
    elif case.startswith("callee-context-") and case.removeprefix("callee-context-") in contexts.ALIASES:
        name = case.removeprefix("callee-context-")
        value = contexts.context.decode_context(values[3])
        contexts._premise(value)
        contexts._intended(value, name)
        checked = None
        try:
            checked = contexts.check_core_imports(value.extern_projection.canonical)
        except contexts.ImportPolicyError:
            if name != "std":
                raise BundledCalleeError("bundled callee intended own import policy refused") from None
            outcome = "expected-known-std-refusal"
        else:
            if name == "std":
                raise BundledCalleeError("bundled callee own known std policy unexpectedly passed")
            outcome = "baseline-satisfied-data-only"
        return {"context": value.describe(), "policy_outcome": outcome,
                "import_policy": None if checked is None else checked.describe()}
    elif case == "callee-context-type-error":
        value = contexts.refusal.require_context_type_error(values[2])
    else:
        return None
    return value.describe()


def probe_bundled_callees(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        built = builder.build_bundled_definition_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                        source_bundle_sha256=source_bundle_sha256, docker=docker)
        driver = native._native(built, source)
        fixtures, runtime, observations, catalog, reference = _fixtures(), {}, {}, None, None
        for case, files in fixtures.items():
            inputs = {"opt/rust/bin/ver35-definition-driver": driver} | files
            staged = []

            def stage(root, run, inputs=inputs, staged=staged):
                payloads, tools = native._runtime_assets(root, run, inputs, built["tools"])
                staged.append(copy.deepcopy(tools))
                return payloads, tools

            result = compiler._compiler_session(toolchain, stage, (case,), docker=docker)
            observed = _observe(case, result, reference)
            if (len(staged) != 1 or result["tools"] != staged[0]
                    or any(identity != built["tools"].get(path) for path, identity in result["tools"].items())):
                raise BundledCalleeError("bundled callee staged or build tool context differs")
            if catalog is None:
                catalog = copy.deepcopy(result["tools"])
            elif result["tools"] != catalog:
                raise BundledCalleeError("bundled callee selected tool catalogs differ")
            if case == "typed-mir-valid":
                reference = native._stream(result["cases"][case]["streams"]["artifact"], compiler.MAX_CAPTURE)
            runtime[case] = result
            if observed is not None:
                observations[case] = observed
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, native.StatementProbeError,
            native.NativeError, native.CaptureError, mir.ProjectionError, mir.MirDriverError, callees.callees.CalleeError,
            callees.refusal.CalleeRefusalError, contexts.ContextProbeError, contexts.context.CalleeContextError, contexts.refusal.ContextRefusalError,
            compiler.CompilerError, compiler.outer.ProbeError, KeyError, ValueError, TypeError):
        raise BundledCalleeError("owned sealed-source original callee controls refused") from None
    return {"schema": "ver35-bundled-callee-probe-v1", "source_bundle": source.describe(), "build": built, "driver": _identity(driver),
            "native_binary_alias": "verified-bundled-native-at-fixed-callee-path", "runtime": runtime, "observations": observations,
            "fixtures": {case: {path: _identity(raw) for path, raw in files.items()} for case, files in fixtures.items()},
            "scripts": {case: compiler._script(case) for case in fixtures}, "diagnostic_only": True,
            "mir_snapshot_relation": "exact-original-canonical-data-only", "import_policy_scope": "own-four-combined-contexts-only",
            "native_coverage": "not-measured", "source_binding": "not-established", "metadata_binding": "not-established",
            "source_loader_completeness": "not-established", "metadata_loader": "not-covered", "dependency_completeness": "not-established",
            "instance_resolution": "not-resolved", "type_effect_closure": "not-established", "physical_read_observation": "not-established",
            "mapping_completeness": "not-established", "semantic_completeness": "not-established", "producer_origin": "not-authenticated",
            "build_receipt": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
