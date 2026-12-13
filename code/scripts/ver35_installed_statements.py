"""Eight installed views share bytes, not invocation-local IDs or verdicts.

Own original package admission and fresh bundled fixed controls first. One
verified native is staged at two fixed command paths; only each combined
packet joins its own nested context. Effects/SDK/source/eligibility stay open.
VER35cy.
"""

from __future__ import annotations

import copy

import ver35_installed_callee_context as prior
import ver35_statement_probe as probe
from ver35_core_import_policy import check_core_imports

compiler, installed, staging, legacy = prior.compiler, prior.installed, prior.staging, prior.legacy
callees, context, statements = prior.callees, prior.context, probe.statements
_identity, _stream = probe._identity, probe._stream
CASES = (*prior.CASES, compiler.INSTALLED_STATEMENT_CASE)
ALIAS = "opt/rust/bin/ver35-bundled-definition-driver"
LEGACY_ALIAS = "opt/rust/bin/ver35-definition-driver"


class InstalledStatementError(Exception):
    """Fixed refusal without private source, paths, native or diagnostic data."""


def _stage(root, run, members, driver, expected_tools):
    payloads, tools = staging._stage(root, run, members, driver, expected_tools)
    if (payloads.get(LEGACY_ALIAS) != driver or ALIAS in payloads or len(payloads) >= compiler.MAX_FILES
            or sum(map(len, payloads.values()))+len(driver) > compiler.MAX_BUNDLE):
        raise compiler.CompilerError("installed statement binary alias collides or exceeds bounds")
    payloads[ALIAS] = driver
    return payloads, tools


def capture_installed_statements(*, package, version, source_revision, artifact, git_dir, toolchain,
                                metadata_pins, support_pins, source_bundle_sha256, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                    artifact=artifact, git_dir=git_dir, core_alloc=True)
    except installed.InstalledCompileError:
        raise InstalledStatementError("installed statement source/export admission refused") from None
    try:
        source = probe.builder._source(probe.sources.snapshot_producer_sources(expected_sha256=source_bundle_sha256), source_bundle_sha256)
        fixed = probe.probe_bundled_statements(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                               source_bundle_sha256=source_bundle_sha256, docker=docker)
        built = fixed["build"]
        driver = probe._native(built, source)
        if (fixed["schema"] != "ver35-bundled-statement-probe-v1" or fixed["driver"] != _identity(driver)
                or fixed["source_bundle"] != source.describe() or set(fixed["runtime"]) != set(probe.FIXTURES)
                or fixed["sources"] != {name: _identity(raw) for name, raw in probe.FIXTURES.items()}
                or fixed["intrinsic_feature_context"] != "fixed-bootstrap-core-intrinsics-fixture-only"
                or fixed["scripts"] != {"statement-categories-"+name: compiler._script("statement-categories-"+name) for name in probe.FIXTURES}):
            raise InstalledStatementError("installed statement producer fixture context differs")
        catalogs = []
        for name in probe.FIXTURES:
            run = fixed["runtime"][name]
            probe._case(run, "statement-categories-"+name)
            catalogs.append(run["tools"])
        if (any(catalog != catalogs[0] for catalog in catalogs)
                or any(identity != built["tools"].get(path) for catalog in catalogs for path, identity in catalog.items())):
            raise InstalledStatementError("installed statement fixture tool contexts differ")
        staged = []

        def stage(root, run):
            payloads, tools = _stage(root, run, members, driver, built["tools"])
            staged.append(copy.deepcopy(tools))
            return payloads, tools

        runtime = compiler._compiler_session(toolchain, stage, CASES, docker=docker)
        if (type(runtime) is not dict or set(runtime) != {"image", "tools", "cases", "invocations"}
                or len(staged) != 1 or runtime["tools"] != staged[0] or runtime["tools"] != catalogs[0]
                or set(runtime["cases"]) != set(CASES)
                or runtime["invocations"] != {case: list(compiler._profile_argv(case)) for case in CASES}):
            raise InstalledStatementError("installed statement runtime context differs")
        for case in CASES:
            row = runtime["cases"][case]
            values = (row["returncode"], *(_stream(row["streams"][name], compiler.MAX_CAPTURE) for name in ("stdout", "stderr", "artifact")))
            if type(values[0]) is not int or values[0] != 0 or compiler._case(case, values) != row:
                raise InstalledStatementError("installed statement runtime case data differs")
        sources = {"/input/codec/"+name: members[name] for name in ("src/lib.rs", "src/capabilities.rs")}
        source_map, imports, import_policy, journal, use_projection, use_policy, module, module_policy = legacy._decode_views(runtime, sources)
        callee = callees.decode_callees(_stream(runtime["cases"][compiler.INSTALLED_CALLEE_CASE]["streams"]["artifact"], callees.MAX_BYTES), profile="installed-codec")
        combined = context.decode_context(_stream(runtime["cases"][compiler.CALLEE_CONTEXT_INSTALLED_CASE]["streams"]["artifact"], context.MAX_BYTES))
        statement = statements.decode_statements(_stream(runtime["cases"][compiler.INSTALLED_STATEMENT_CASE]["streams"]["artifact"], statements.MAX_BYTES))
        if (not callee.definitions or not combined.callees.definitions or not statement.context.callees.definitions
                or not statement.describe()["statement_count"] or not statement.describe()["statement_categories"]["assign"]):
            raise InstalledStatementError("installed statement external or row premise differs")
        context_policy = check_core_imports(combined.extern_projection.canonical)
        statement_policy = check_core_imports(statement.context.extern_projection.canonical)
    except (probe.StatementProbeError, probe.builder.BundledBuildError, probe.sources.SourceSnapshotError, probe.builder.pure.SourceBundleError,
            compiler.CompilerError, probe.NativeError, probe.CaptureError, prior.prior.SourceMapError, prior.prior.ExternError,
            prior.prior.ImportPolicyError, prior.prior.LoaderJournalError, prior.prior.UseProjectionError, legacy.modules.ModuleProjectionError,
            callees.CalleeError, context.CalleeContextError, statements.StatementError, KeyError, ValueError, TypeError):
        raise InstalledStatementError("isolated installed statement views refused") from None
    return legacy._states() | {"schema": "ver35-installed-statements-diagnostic-v1", "package": "rust/wasm-leb128", "version": version,
                              "source_revision": source_revision, "source_export_correspondence": "matched",
                              "artifact": {"sha256": inspected.sha256, "length": inspected.length},
                              "declaration": _identity(members["required_capabilities.json"]),
                              "installed_members": {name: _identity(raw) for name, raw in sorted(members.items())},
                              "source_bundle": source.describe(), "fixtures": fixed, "driver": _identity(driver), "runtime": runtime,
                              "scripts": {case: compiler._script(case) for case in CASES}, "view_relation": "same-immutable-input-image",
                              "compiler_local_ids": "not-joined", "native_binary_aliases": "one-verified-native-two-fixed-paths",
                              "source_map": source_map.describe(), "extern_projection": imports.describe(), "import_policy": import_policy.describe(),
                              "loader_journal": journal.describe(), "use_projection": use_projection.describe(), "use_import_policy": use_policy.describe(),
                              "module_projection": module.describe(), "module_import_policy": module_policy.describe(), "callee_projection": callee.describe(),
                              "callee_import_policy": "not-established", "callee_import_context": combined.describe(), "context_import_policy": context_policy.describe(),
                              "statements": statement.describe(), "statement_import_policy": statement_policy.describe(), "sdk_body_effects": "not-projected",
                              "type_place_operand_effects": "not-analyzed", "instance_resolution": "not-resolved", "source_binding": "not-established",
                              "metadata_binding": "not-established", "effect_closure": "not-established", "native_coverage": "not-measured"}
