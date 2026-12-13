"""One fresh build owns all forty-two ordinary resolver/callee contexts.

Nine identities, ten runtime catalogs and the original MIR are independently
bound before four fixed callee roots. This is finite structural evidence,
not authenticated source closure, resolved instances or effect policy.
Existing public fixture applications retain their own behavior. VER35ck.
"""

from __future__ import annotations

import ver35_mir_callee_probe as callee
import ver35_resolver_fixture_probe as prior
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream

compiler = callee.compiler
_identity = callee._identity
JSON_CASES = frozenset(("typed-mir-json-type-error", "source-map-json-type-error", "extern-json-type-error"))


class ResolverCalleeError(Exception):
    """Fixed refusal without source/native/diagnostic bytes or private paths."""


def _views(reference):
    primary = reference["resolver"]
    modules = primary["legacy_modules"]
    uses = modules["premises"]
    loader = uses["premises"]
    extern = loader["premises"]
    source = extern["source_fixtures"]
    mir = source["mir_fixtures"]
    return (reference, primary, modules, uses, loader, extern, source, mir, mir["inventory_fixtures"])


def probe_resolver_callees(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    try:
        reference = prior.probe_resolver_fixture_json(toolchain=toolchain, metadata_pins=metadata_pins,
                                                       support_pins=support_pins, source_sha256=source_sha256, docker=docker)
        views = _views(reference)
        built = views[-1]["build"]
        driver = _native(built, instrumented=False)
        if (reference["schema"] != "ver35-resolver-fixture-json-probe-v1"
                or set(reference["runtime"]) != JSON_CASES or set(reference["refusals"]) != JSON_CASES
                or set(views[1]["refusals"]) != {"use-type-error", "module-type-error"}
                or any(_identity(driver) != view["driver"] for view in views)
                or built["source"]["sha256"] != source_sha256):
            raise ResolverCalleeError("resolver callee native source context differs")
        catalogs = tuple(view["runtime"]["valid"]["tools"] for view in views[2:]) + tuple(
            reference["runtime"][case]["tools"] for case in sorted(JSON_CASES))
        old_mir = _stream(views[-2]["runtime"]["valid"]["cases"]["typed-mir-valid"]["streams"]["artifact"], compiler.MAX_CAPTURE)
    except (prior.ResolverFixtureError, DefinitionCoverageError, NativeError, CaptureError, KeyError, ValueError, TypeError):
        raise ResolverCalleeError("resolver callee owned build admission refused") from None
    try:
        runtime, projection, matched = callee._run_controls(toolchain=toolchain, built=built, driver=driver, old_mir=old_mir,
                                                           tool_catalogs=catalogs, docker=docker)
    except callee.MirCalleeProbeError:
        raise ResolverCalleeError("isolated resolver callee controls refused") from None
    return {"schema": "ver35-resolver-callee-probe-v1", "resolver_fixtures": reference, "driver": _identity(driver),
            "runtime": runtime, "projection": projection, "refusal": matched,
            "fixtures": {name: _identity(value) for name, value in callee.FIXTURES.items()},
            "source_correspondence": "owned-fixed-fixtures", "producer_origin": "not-authenticated",
            "metadata_binding": "not-established", "source_binding": "not-established", "instance_resolution": "not-resolved",
            "semantic_completeness": "not-established", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
