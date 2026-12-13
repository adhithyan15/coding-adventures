"""Forty-two fixed instrumented peers preserve opaque profiles and unknowns.

Own both builds and every complete source dictionary. The existing resolver
plans retain loader support and the denied file; four callee plans use only
the original MIR fixtures. Native profile processing is separate confined
work, never a host-side parser or caller-restored report. VER35cl.
"""

from __future__ import annotations

import ver35_resolver_callee_probe as production
import ver35_resolver_coverage as base
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_driver_probe import _runtime_assets
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError

compiler, builder = base.compiler, base.builder
_identity, _identities = base._identity, base.base._identities


class CalleeCoverageError(Exception):
    """Fixed refusal without native/profile/source bytes or private paths."""


def _views(reference):
    return (reference, *production._views(reference["resolver_fixtures"]))


def _plans(reference):
    plans = list(base._plans(reference["resolver_fixtures"]))
    for name, raw in production.callee.FIXTURES.items():
        plans.append(("mir-callees-"+name, {"input/mir-fixture.rs": raw}, reference["runtime"][name],
                      {"input/mir-fixture.rs": reference["fixtures"][name]}))
    return tuple(plans)


def probe_callee_coverage(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                 "source_sha256": source_sha256, "docker": docker}
    try:
        reference = production.probe_resolver_callees(**arguments)
        built = builder.build_definition_coverage_driver(**arguments)
        views = _views(reference)
        production_build = views[-1]["build"]
        original, driver = _native(production_build, instrumented=False), _native(built, instrumented=True)
        if (reference["schema"] != "ver35-resolver-callee-probe-v1" or original == driver
                or any(_identity(original) != view["driver"] for view in views)
                or built["source"]["sha256"] != source_sha256
                or any(built[key] != production_build[key] for key in ("source", "metadata", "support", "tools", "llvm_linker_input"))):
            raise CalleeCoverageError("callee coverage native source or build context differs")
        plans = _plans(reference)
        if len(plans) != 42 or {case for case, *_ in plans} != compiler.CALLEE_COVERAGE_RUNS:
            raise CalleeCoverageError("callee coverage fixed profile set differs")
        if any(_identities(sources) != identities for _, sources, _, identities in plans):
            raise CalleeCoverageError("callee coverage fixed source identities differ")
    except (production.ResolverCalleeError, builder.DriverError, base.base.FixtureCoverageError, DefinitionCoverageError,
            compiler.outer.ProbeError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise CalleeCoverageError("callee coverage owned build admission refused") from None
    runtime = {}
    try:
        for case, sources, expected, _ in plans:
            inputs = {"opt/rust/bin/ver35-definition-driver": driver} | sources
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: _runtime_assets(root, run, inputs, built["tools"]),
                (case,), docker=docker, capture="callee-coverage"
            )
            if any(result[key] != expected[key] for key in ("tools", "cases", "invocations")):
                raise CalleeCoverageError("callee coverage finite output or runtime context differs")
            runtime[case] = result
    except (compiler.CompilerError, KeyError, ValueError, TypeError):
        raise CalleeCoverageError("isolated instrumented callee fixture refused") from None
    return {"schema": "ver35-callee-coverage-probe-v1", "production": reference, "build": built,
            "driver": _identity(driver), "runtime": runtime,
            "fixtures": {case: _identities(sources) for case, sources, _, _ in plans},
            "diagnostic_only": True, "profile_format": "not-validated", "measurement_status": "not-measured",
            "production_artifact_coverage": "not-established", "semantic_completeness": "not-established",
            "producer_origin": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
