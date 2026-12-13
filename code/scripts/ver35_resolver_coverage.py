"""Thirty-eight closed instrumented resolver peers, opaque and unmeasured.

Own both builds and all fixed input dictionaries. Loader controls stage a
synthetic denied file to prove denial despite existence; its identity must
remain bound alongside the admitted root/module. No caller source or profile
report enters this application. Earlier capture surfaces stay separate.
VER35cg.
"""

from __future__ import annotations

import hashlib

import ver35_fixture_coverage as base
import ver35_loader_probe as loader_probe
import ver35_module_probe as module_probe
import ver35_resolver_fixture_probe as production
import ver35_use_probe as use_probe
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_driver_probe import _runtime_assets
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError

compiler, builder = base.compiler, base.builder


class ResolverCoverageError(Exception):
    """Fixed refusal without native/profile/source bytes or private paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def _views(reference):
    primary = reference["resolver"]
    modules = primary["legacy_modules"]
    uses = modules["premises"]
    loader = uses["premises"]
    extern = loader["premises"]
    source = extern["source_fixtures"]
    mir = source["mir_fixtures"]
    return (reference, primary, modules, uses, loader, extern, source, mir, mir["inventory_fixtures"])


def _plans(reference):
    _, _, modules, uses, loader, extern, *_ = _views(reference)
    # Only an owned fixed data view enters the existing pure plan constructor.
    # Its source dictionaries still come from fixed original fixture modules.
    plans = list(base._plans({"legacy_extern": extern, "runtime": reference["runtime"], "refusals": reference["refusals"]}))
    for name, raw in loader_probe.FIXTURES.items():
        sources = {"input/source-fixture.rs": raw, "input/source_module.rs": loader_probe.MODULE,
                   "input/ver35-denied.rs": loader_probe.DENIED}
        identities = {"input/source-fixture.rs": loader["fixtures"][name], "input/source_module.rs": loader["module"],
                      "input/ver35-denied.rs": loader["synthetic_denied_file"]}
        plans.append(("loader-"+name, sources, loader["runtime"][name], identities))
    for prefix, path, fixtures, owner in (("use-", "input/use-fixture.rs", use_probe.FIXTURES, uses),
                                          ("module-", "input/module-fixture.rs", module_probe.FIXTURES, modules)):
        for name, raw in fixtures.items():
            plans.append((prefix+name, {path: raw}, owner["runtime"][name], {path: owner["fixtures"][name]}))
    return tuple(plans)


def probe_resolver_coverage(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                 "source_sha256": source_sha256, "docker": docker}
    try:
        reference = production.probe_resolver_fixture_json(**arguments)
        built = builder.build_definition_coverage_driver(**arguments)
        views = _views(reference)
        production_build = views[-1]["build"]
        original, driver = _native(production_build, instrumented=False), _native(built, instrumented=True)
        if (reference["schema"] != "ver35-resolver-fixture-json-probe-v1" or original == driver
                or any(_identity(original) != view["driver"] for view in views)
                or built["source"]["sha256"] != source_sha256
                or any(built[key] != production_build[key] for key in ("source", "metadata", "support", "tools", "llvm_linker_input"))):
            raise ResolverCoverageError("resolver coverage native source or build context differs")
        plans = _plans(reference)
        if len(plans) != 38 or {case for case, *_ in plans} != compiler.RESOLVER_COVERAGE_RUNS:
            raise ResolverCoverageError("resolver coverage fixed profile set differs")
        if any(base._identities(sources) != identities for _, sources, _, identities in plans):
            raise ResolverCoverageError("resolver coverage fixed source identities differ")
    except (production.ResolverFixtureError, builder.DriverError, base.FixtureCoverageError, DefinitionCoverageError,
            compiler.outer.ProbeError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise ResolverCoverageError("resolver coverage owned build admission refused") from None
    runtime = {}
    try:
        for case, sources, expected, _ in plans:
            inputs = {"opt/rust/bin/ver35-definition-driver": driver} | sources
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: _runtime_assets(root, run, inputs, built["tools"]),
                (case,), docker=docker, capture="resolver-coverage"
            )
            if any(result[key] != expected[key] for key in ("tools", "cases", "invocations")):
                raise ResolverCoverageError("resolver coverage finite output or runtime context differs")
            runtime[case] = result
    except (compiler.CompilerError, KeyError, ValueError, TypeError):
        raise ResolverCoverageError("isolated instrumented resolver fixture refused") from None
    return {"schema": "ver35-resolver-coverage-probe-v1", "production": reference, "build": built,
            "driver": _identity(driver), "runtime": runtime,
            "fixtures": {case: base._identities(sources) for case, sources, _, _ in plans},
            "diagnostic_only": True, "profile_format": "not-validated", "measurement_status": "not-measured",
            "production_artifact_coverage": "not-established", "semantic_completeness": "not-established",
            "producer_origin": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
