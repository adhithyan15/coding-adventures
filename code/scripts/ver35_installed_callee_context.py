"""Seven installed views retain separate IDs and each context's own policy.

Own the original archive and fifty fixed controls before staging one immutable
input image. Only the seventh packet joins its nested callee/import inventory;
the sixth cannot borrow that policy. Trusted compiler correspondence remains
finite, unauthenticated evidence with every dependency/effect gap. VER35cq.
"""

from __future__ import annotations

import ver35_callee_context_probe as probe
import ver35_installed_callee_views as prior
from ver35_core_import_policy import check_core_imports

compiler, installed, staging, legacy = prior.compiler, prior.installed, prior.staging, prior.legacy
context, callees, _identity = probe.context, prior.callees, prior._identity
CASES = (*prior.CASES, compiler.CALLEE_CONTEXT_INSTALLED_CASE)


class InstalledContextError(Exception):
    """Fixed refusal without raw source/native/compiler streams or paths."""


def capture_installed_callee_context(*, package, version, source_revision, artifact, git_dir, toolchain,
                                    metadata_pins, support_pins, source_sha256, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                    artifact=artifact, git_dir=git_dir, core_alloc=True)
    except installed.InstalledCompileError:
        raise InstalledContextError("installed context source/export admission refused") from None
    try:
        fixed = probe.probe_callee_context(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                           source_sha256=source_sha256, docker=docker)
        resolver = fixed["fixtures"]
        views = probe.prior._views(resolver["resolver_fixtures"])
        built = views[-1]["build"]
        driver = prior._native(built, instrumented=False)
        if (fixed["schema"] != "ver35-callee-context-probe-v1"
                or resolver["schema"] != "ver35-resolver-callee-probe-v1"
                or set(fixed["runtime"]) != set(probe.FIXTURES) or set(resolver["runtime"]) != set(probe.ORIGINAL_MIR)
                or any(_identity(driver) != view["driver"] for view in (fixed, resolver, *views))
                or built["source"]["sha256"] != source_sha256
                or fixed["sources"] != {name: _identity(raw) for name, raw in probe.FIXTURES.items()}
                or any(views[-2]["fixtures"][name] != _identity(raw) for name, raw in probe.ORIGINAL_MIR.items())):
            raise InstalledContextError("installed context native source or fixture context differs")
        catalogs = tuple(view["runtime"]["valid"]["tools"] for view in views[2:]) + tuple(
            views[0]["runtime"][case]["tools"] for case in sorted(probe.prior.JSON_CASES)) + tuple(
            resolver["runtime"][name]["tools"] for name in probe.ORIGINAL_MIR) + tuple(
            fixed["runtime"][name]["tools"] for name in probe.FIXTURES)
        if (any(type(catalog) is not dict or not catalog for catalog in catalogs)
                or any(catalog != catalogs[0] for catalog in catalogs)):
            raise InstalledContextError("installed context fixture runtime context differs")
        runtime = compiler._compiler_session(
            toolchain, lambda root, run: staging._stage(root, run, members, driver, built["tools"]), CASES, docker=docker
        )
        if (runtime["tools"] != catalogs[0] or set(runtime["cases"]) != set(CASES)
                or runtime["invocations"] != {case: list(compiler._profile_argv(case)) for case in CASES}):
            raise InstalledContextError("installed context runtime context differs")
        sources = {"/input/codec/"+name: members[name] for name in ("src/lib.rs", "src/capabilities.rs")}
        source_map, imports, import_policy, journal, use_projection, use_policy, module, module_policy = legacy._decode_views(runtime, sources)
        projection = callees.decode_callees(prior._stream(
            runtime["cases"][compiler.INSTALLED_CALLEE_CASE]["streams"]["artifact"], callees.MAX_BYTES), profile="installed-codec")
        combined = context.decode_context(prior._stream(
            runtime["cases"][compiler.CALLEE_CONTEXT_INSTALLED_CASE]["streams"]["artifact"], context.MAX_BYTES))
        if not projection.definitions or not combined.callees.definitions:
            raise InstalledContextError("installed context external definition premise differs")
        # The other three policies belong to other invocations. Independently
        # check this packet's own extern bytes after its strict shared admission.
        own_policy = check_core_imports(combined.extern_projection.canonical)
    except (probe.ContextProbeError, prior.DefinitionCoverageError, prior.NativeError, compiler.CompilerError, prior.CaptureError,
            prior.SourceMapError, prior.ExternError, prior.ImportPolicyError, prior.LoaderJournalError, prior.UseProjectionError,
            legacy.modules.ModuleProjectionError, callees.CalleeError, context.CalleeContextError, KeyError, ValueError, TypeError):
        raise InstalledContextError("isolated installed callee context refused") from None
    return legacy._states() | {"schema": "ver35-installed-callee-context-diagnostic-v1", "package": "rust/wasm-leb128",
                              "version": version, "source_revision": source_revision, "source_export_correspondence": "matched",
                              "artifact": {"sha256": inspected.sha256, "length": inspected.length},
                              "declaration": _identity(members["required_capabilities.json"]),
                              "installed_members": {name: _identity(raw) for name, raw in sorted(members.items())},
                              "view_relation": "same-immutable-input-image", "compiler_local_ids": "not-joined",
                              "fixtures": fixed, "driver": _identity(driver), "runtime": runtime,
                              "scripts": {case: compiler._script(case) for case in CASES},
                              "source_map": source_map.describe(), "extern_projection": imports.describe(),
                              "import_policy": import_policy.describe(), "loader_journal": journal.describe(),
                              "use_projection": use_projection.describe(), "use_import_policy": use_policy.describe(),
                              "module_projection": module.describe(), "module_import_policy": module_policy.describe(),
                              "callee_projection": projection.describe(), "callee_import_policy": "not-established",
                              "callee_import_context": combined.describe(), "context_import_policy": own_policy.describe(),
                              "producer_context": "owned-one-TyCtxt-under-tool-trust",
                              "metadata_binding": "not-established", "source_binding": "not-established",
                              "instance_resolution": "not-resolved", "statement_effects": "not-analyzed", "effect_closure": "not-established"}
