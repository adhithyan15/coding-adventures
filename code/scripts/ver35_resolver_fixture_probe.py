"""Own all fixed resolver and JSON peers with one production build.

The original thirty-six frames already include the stronger owned use/module
error witnesses. Add only three fixed JSON roots using the same admitted
producer, through the shared closed staging seam. No caller report/native/
source/command enters; ordinary correspondence is not coverage or authority.
VER35cf.
"""

from __future__ import annotations

import hashlib

import ver35_fixture_json_probe as fixture
import ver35_resolver_json_probe as prior
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError


class ResolverFixtureError(Exception):
    """Fixed refusal without native/source/diagnostic bytes or private paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def probe_resolver_fixture_json(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    try:
        reference = prior.probe_resolver_json_refusals(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                                       source_sha256=source_sha256, docker=docker)
        modules = reference["legacy_modules"]
        uses = modules["premises"]
        loader = uses["premises"]
        extern = loader["premises"]
        source = extern["source_fixtures"]
        mir = source["mir_fixtures"]
        inventory = mir["inventory_fixtures"]
        views = (modules, uses, loader, extern, source, mir, inventory)
        built = inventory["build"]
        driver = _native(built, instrumented=False)
        if (reference["schema"] != "ver35-resolver-json-probe-v1"
                or set(reference["refusals"]) != {"use-type-error", "module-type-error"}
                or any(_identity(driver) != view["driver"] for view in (reference, *views))
                or built["source"]["sha256"] != source_sha256):
            raise ResolverFixtureError("resolver fixed JSON native source context differs")
        catalogs = tuple(view["runtime"]["valid"]["tools"] for view in views)
    except (prior.ResolverJSONProbeError, DefinitionCoverageError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise ResolverFixtureError("resolver fixed JSON owned build admission refused") from None
    try:
        runtime, matched = fixture._run_controls(toolchain=toolchain, built=built, driver=driver,
                                                 tool_catalogs=catalogs, docker=docker)
    except fixture.FixtureJSONProbeError:
        raise ResolverFixtureError("isolated resolver fixed JSON controls refused") from None
    return {"schema": "ver35-resolver-fixture-json-probe-v1", "resolver": reference, "driver": _identity(driver),
            "runtime": runtime, "refusals": matched, "source_correspondence": "owned-fixed-fixtures",
            "producer_origin": "not-authenticated", "semantic_completeness": "not-established",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
