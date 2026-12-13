"""Seven original loader peers retain opaque profiles from a sealed source set.

The owner admits source before tools and owns both native builds. Each complete
ordinary packet remains its own production reference; matching a wrapper
journal does not independently observe physical reads or close source/effects.
No profile is parsed here, and no candidate code executes. VER35dh.
"""

from __future__ import annotations

import copy

import ver35_bundled_loader_probe as production
import ver35_statement_coverage as capture

native, prior = production.native, production.prior
builder, sources, compiler = production.builder, production.sources, production.compiler
_identity = production._identity
MODE = "bundled-loader-coverage"
SCHEMA = "ver35-instrumented-bundled-loader-session-v1"
ALIAS = "verified-bundled-native-at-fixed-loader-path"


class BundledLoaderCoverageError(Exception):
    """Fixed refusal without source/native/profile/journal bytes or paths."""


def _reference(reference, source):
    original = native._native(reference["build"], source)
    if (reference["schema"] != "ver35-bundled-loader-probe-v1" or reference["source_bundle"] != source.describe()
            or reference["driver"] != _identity(original) or reference["native_binary_alias"] != ALIAS
            or set(reference["runtime"]) != set(prior.FIXTURES)
            or reference["fixtures"] != {name: _identity(raw) for name, raw in prior.FIXTURES.items()}
            or reference["module"] != _identity(prior.MODULE) or reference["synthetic_denied_file"] != _identity(prior.DENIED)
            or reference["scripts"] != {name: compiler._script("loader-"+name) for name in prior.FIXTURES}):
        raise BundledLoaderCoverageError("loader coverage production source or native context differs")
    journals, catalog = {}, None
    for name in prior.FIXTURES:
        run = reference["runtime"][name]
        observed = production._observe(name, run)
        if observed is not None:
            journals[name] = observed
        if catalog is None:
            catalog = copy.deepcopy(run["tools"])
        if run["tools"] != catalog or any(identity != reference["build"]["tools"].get(path) for path, identity in run["tools"].items()):
            raise BundledLoaderCoverageError("loader coverage production tool context differs")
    if reference["journals"] != journals:
        raise BundledLoaderCoverageError("loader coverage recomputed production journals differ")
    return original


def probe_bundled_loader_coverage(*, toolchain, metadata_pins, support_pins, source_bundle_sha256, docker=None):
    arguments = {"toolchain": toolchain, "metadata_pins": metadata_pins, "support_pins": support_pins,
                 "source_bundle_sha256": source_bundle_sha256, "docker": docker}
    try:
        source = builder._source(sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        reference = production.probe_bundled_loader(**arguments)
        original = _reference(reference, source)
        built = builder.build_bundled_definition_coverage_driver(**arguments)
        driver = capture._instrumented(built, source)
        if original == driver or any(built[key] != reference["build"][key] for key in ("source_bundle", "metadata", "support", "tools", "llvm_linker_input")):
            raise BundledLoaderCoverageError("loader coverage separate source-identical build differs")
        runtime = {}
        for name, raw in prior.FIXTURES.items():
            case = "loader-"+name
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/source-fixture.rs": raw,
                      "input/source_module.rs": prior.MODULE, "input/ver35-denied.rs": prior.DENIED}
            staged = []

            def stage(root, run, inputs=inputs, staged=staged):
                payloads, tools = native._runtime_assets(root, run, inputs, built["tools"])
                staged.append(copy.deepcopy(tools))
                return payloads, tools

            run = compiler._compiler_session(toolchain, stage, (case,), docker=docker, capture=MODE)
            capture._admit_case(run, case, schema=SCHEMA, mode=MODE)
            if (len(staged) != 1 or run["tools"] != staged[0]
                    or any(identity != built["tools"].get(path) for path, identity in run["tools"].items())
                    or any(run[key] != reference["runtime"][name][key] for key in ("tools", "cases", "invocations"))):
                raise BundledLoaderCoverageError("loader coverage finite peer or staged tools differ")
            runtime[name] = run
    except (sources.SourceSnapshotError, builder.pure.SourceBundleError, builder.BundledBuildError, production.BundledLoaderError,
            native.StatementProbeError, capture.StatementCoverageError, native.NativeError, native.CaptureError,
            production.loader.LoaderJournalError, compiler.CompilerError, KeyError, ValueError, TypeError):
        raise BundledLoaderCoverageError("owned sealed-source loader instrumented peers refused") from None
    return {"schema": "ver35-bundled-loader-coverage-probe-v1", "production": reference, "build": built,
            "source_bundle": source.describe(), "driver": _identity(driver), "native_binary_alias": ALIAS, "runtime": runtime,
            "fixtures": {name: _identity(raw) for name, raw in prior.FIXTURES.items()}, "module": _identity(prior.MODULE),
            "synthetic_denied_file": _identity(prior.DENIED),
            "scripts": {name: compiler._script("loader-"+name, capture=MODE) for name in prior.FIXTURES},
            "diagnostic_only": True, "profile_format": "not-validated", "measurement_status": "not-measured",
            "production_artifact_coverage": "not-established", "source_loader_completeness": "not-established",
            "source_binding": "not-established", "metadata_binding": "not-established", "metadata_loader": "not-covered",
            "physical_read_observation": "not-established", "import_policy": "not-evaluated-for-loader-fixtures",
            "effect_closure": "not-established", "semantic_completeness": "not-established", "producer_origin": "not-authenticated",
            "build_receipt": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
