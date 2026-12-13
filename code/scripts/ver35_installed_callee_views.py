"""Six installed data views share original inputs, never compiler-local IDs.

Own the complete fixed fixture suite and original admitted archive before
staging one immutable image. Structural callee identities cannot borrow an
import/effect verdict from another compiler invocation. Every unknown and
source/SDK trust limitation stays visible. VER35cn.
"""

from __future__ import annotations

import ver35_installed_compile as installed
import ver35_installed_definitions as staging
import ver35_installed_module_views as legacy
import ver35_mir_callees as callees
import ver35_resolver_callee_probe as probe
from ver35_core_import_policy import ImportPolicyError
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_elf import NativeError
from ver35_extern_projection import ExternError
from ver35_installed_capture import CaptureError, _stream
from ver35_loader_journal import LoaderJournalError
from ver35_source_map import SourceMapError
from ver35_use_projection import UseProjectionError

compiler = probe.compiler
CASES = (*legacy.CASES, compiler.INSTALLED_CALLEE_CASE)
_identity = probe._identity


class CalleeCaptureError(Exception):
    """Fixed refusal without raw source/native/compiler streams or paths."""


def capture_installed_callee_views(*, package, version, source_revision, artifact, git_dir, toolchain,
                                  metadata_pins, support_pins, source_sha256, docker=None):
    try:
        inspected, members = installed._admit_codec(package=package, version=version, source_revision=source_revision,
                                                    artifact=artifact, git_dir=git_dir, core_alloc=True)
    except installed.InstalledCompileError:
        raise CalleeCaptureError("installed callee source/export admission refused") from None
    try:
        fixed = probe.probe_resolver_callees(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                             source_sha256=source_sha256, docker=docker)
        views = probe._views(fixed["resolver_fixtures"])
        built = views[-1]["build"]
        driver = _native(built, instrumented=False)
        if (fixed["schema"] != "ver35-resolver-callee-probe-v1"
                or set(fixed["runtime"]) != set(probe.callee.FIXTURES)
                or any(_identity(driver) != view["driver"] for view in (fixed, *views))
                or built["source"]["sha256"] != source_sha256):
            raise CalleeCaptureError("installed callee native source context differs")
        catalogs = tuple(view["runtime"]["valid"]["tools"] for view in views[2:]) + tuple(
            views[0]["runtime"][case]["tools"] for case in sorted(probe.JSON_CASES)) + tuple(
            fixed["runtime"][name]["tools"] for name in probe.callee.FIXTURES)
        if (any(type(catalog) is not dict or not catalog for catalog in catalogs)
                or any(catalog != catalogs[0] for catalog in catalogs)):
            raise CalleeCaptureError("installed callee fixture runtime context differs")
        runtime = compiler._compiler_session(
            toolchain, lambda root, run: staging._stage(root, run, members, driver, built["tools"]), CASES, docker=docker
        )
        if (runtime["tools"] != catalogs[0] or set(runtime["cases"]) != set(CASES)
                or runtime["invocations"] != {case: list(compiler._profile_argv(case)) for case in CASES}):
            raise CalleeCaptureError("installed callee runtime context differs")
        sources = {"/input/codec/"+name: members[name] for name in ("src/lib.rs", "src/capabilities.rs")}
        source_map, imports, import_policy, journal, use_projection, use_policy, module, module_policy = legacy._decode_views(runtime, sources)
        payload = _stream(runtime["cases"][compiler.INSTALLED_CALLEE_CASE]["streams"]["artifact"], callees.MAX_BYTES)
        projection = callees.decode_callees(payload, profile="installed-codec")
        if not projection.definitions:
            raise CalleeCaptureError("installed callee external definition premise differs")
    except (probe.ResolverCalleeError, DefinitionCoverageError, NativeError, compiler.CompilerError, CaptureError,
            SourceMapError, ExternError, ImportPolicyError, LoaderJournalError, UseProjectionError,
            legacy.modules.ModuleProjectionError, callees.CalleeError, KeyError, ValueError, TypeError):
        raise CalleeCaptureError("isolated installed callee views refused") from None
    return legacy._states() | {"schema": "ver35-installed-callee-views-diagnostic-v1", "package": "rust/wasm-leb128",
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
                              "metadata_binding": "not-established", "instance_resolution": "not-resolved",
                              "statement_effects": "not-analyzed"}
