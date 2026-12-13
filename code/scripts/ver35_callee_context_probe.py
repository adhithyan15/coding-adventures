"""Own fifty fixed frames before checking each context's own import data.

Alias spelling cannot replace resolved identity. The actual std control must
be visible in the combined table even without a referenced std callee; core
and self aliases named std stay distinct. This is finite owned correspondence
under trusted tooling, never source/effect/eligibility authentication. VER35cp.
"""

from __future__ import annotations

import ver35_callee_context_refusal as refusal
import ver35_callee_import_context as context
import ver35_mir_driver_probe as mir
import ver35_resolver_callee_probe as prior
from ver35_core_import_policy import ImportPolicyError, check_core_imports
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_driver_probe import _runtime_assets
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream

compiler, _identity = prior.compiler, prior._identity
ORIGINAL_MIR = dict(mir.FIXTURES)
ALIASES = {"valid": ("core", "benign"), "std": ("std", "benign"),
           "core-alias": ("core", "std"), "self-alias": ("self", "std")}
FIXTURES = {name: b"#![no_std]\nextern crate "+declared.encode("ascii")+b" as "+alias.encode("ascii")+b";\n"+ORIGINAL_MIR["valid"]
            for name, (declared, alias) in ALIASES.items()} | {name: ORIGINAL_MIR[name] for name in ("unsupported", "type-error", "definition-budget")}


class ContextProbeError(Exception):
    """Fixed refusal without raw source/native/compiler streams or paths."""


def _premise(value):
    snapshot = value.callees.mir
    omitted = {snapshot.inventory.definitions[index].kind for index in snapshot.unprojected_mir_keys}
    if (not value.callees.definitions or not snapshot.unavailable_functions or not {"const", "constructor"} <= omitted
            or not any(block.callee is not None and block.callee.kind == "function-pointer" for body in snapshot.bodies for block in body.blocks)):
        raise ContextProbeError("callee/import fixed body obligations differ")


def _intended(value, name):
    # Rust's no_std prelude contributes one implicit `core as core` binding.
    # The only other declaration must be this fixed source's intended alias.
    imports = value.extern_projection
    declared, alias = ALIASES[name]
    matching = [row for row in imports.bindings if (row.declared_name, row.alias) == (declared, alias)]
    names = {row.index: row.name for row in imports.crates}
    if len(imports.bindings) != 2 or len(matching) != 1:
        raise ContextProbeError("callee/import intended declaration differs")
    selected = matching[0]
    implicit = [row for row in imports.bindings if row.definition != selected.definition]
    if (len(implicit) != 1 or (implicit[0].declared_name, implicit[0].alias, implicit[0].kind) != ("core", "core", "external")
            or names.get(implicit[0].crate) != "core"):
        raise ContextProbeError("callee/import implicit core declaration differs")
    valid = (selected.kind == "local-self" and selected.crate == 0) if name == "self-alias" else (
        selected.kind == "external" and names.get(selected.crate) == declared)
    if not valid or name == "std" and selected.crate in {row.index for row in value.callees.mir.external_crates}:
        raise ContextProbeError("callee/import intended resolved identity differs")


def probe_callee_context(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    try:
        fixed = prior.probe_resolver_callees(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                             source_sha256=source_sha256, docker=docker)
        views = prior._views(fixed["resolver_fixtures"])
        built = views[-1]["build"]
        driver = _native(built, instrumented=False)
        catalogs = tuple(view["runtime"]["valid"]["tools"] for view in views[2:]) + tuple(
            views[0]["runtime"][case]["tools"] for case in sorted(prior.JSON_CASES)) + tuple(
            fixed["runtime"][name]["tools"] for name in ORIGINAL_MIR)
        if (fixed["schema"] != "ver35-resolver-callee-probe-v1" or set(fixed["runtime"]) != set(ORIGINAL_MIR)
                or any(_identity(driver) != view["driver"] for view in (fixed, *views))
                or built["source"]["sha256"] != source_sha256
                or any(views[-2]["fixtures"][name] != _identity(raw) for name, raw in ORIGINAL_MIR.items())
                or any(type(catalog) is not dict or not catalog for catalog in catalogs)
                or any(catalog != catalogs[0] for catalog in catalogs)):
            raise ContextProbeError("callee/import native source or fixture context differs")
    except (prior.ResolverCalleeError, DefinitionCoverageError, NativeError, CaptureError, KeyError, ValueError, TypeError):
        raise ContextProbeError("callee/import owned build admission refused") from None
    runtime, contexts, matched = {}, {}, None
    try:
        for name, raw in FIXTURES.items():
            case = "callee-context-"+name
            inputs = {"opt/rust/bin/ver35-definition-driver": driver, "input/mir-fixture.rs": raw}
            result = compiler._compiler_session(
                toolchain, lambda root, run, inputs=inputs: _runtime_assets(root, run, inputs, built["tools"]), (case,), docker=docker
            )
            if result["tools"] != catalogs[0]:
                raise ContextProbeError("callee/import runtime catalog differs")
            if name in ALIASES:
                payload = _stream(result["cases"][case]["streams"]["artifact"], context.MAX_BYTES)
                value = context.decode_context(payload)
                _premise(value)
                _intended(value, name)
                checked = None
                try:
                    checked = check_core_imports(value.extern_projection.canonical)
                except ImportPolicyError:
                    if name != "std":
                        raise ContextProbeError("callee/import permitted alias policy refused") from None
                    outcome = "expected-known-std-refusal"
                else:
                    if name == "std":
                        raise ContextProbeError("callee/import known std unexpectedly satisfied policy")
                    outcome = "baseline-satisfied-data-only"
                contexts[name] = {"context": value.describe(), "policy_outcome": outcome,
                                  "import_policy": None if checked is None else checked.describe()}
            elif name == "type-error":
                payload = _stream(result["cases"][case]["streams"]["stderr"], compiler.MAX_CAPTURE)
                matched = refusal.require_context_type_error(payload)
            runtime[name] = result
    except (compiler.CompilerError, CaptureError, context.CalleeContextError, refusal.ContextRefusalError, KeyError, ValueError, TypeError):
        raise ContextProbeError("isolated callee/import fixed controls refused") from None
    return {"schema": "ver35-callee-context-probe-v1", "fixtures": fixed, "driver": _identity(driver),
            "runtime": runtime, "contexts": contexts, "refusal": matched.describe(),
            "sources": {name: _identity(raw) for name, raw in FIXTURES.items()},
            "source_correspondence": "owned-fixed-fixtures", "producer_context": "owned-one-TyCtxt-under-tool-trust",
            "producer_origin": "not-authenticated", "source_binding": "not-established", "metadata_binding": "not-established",
            "effect_closure": "not-established", "semantic_completeness": "not-established",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
