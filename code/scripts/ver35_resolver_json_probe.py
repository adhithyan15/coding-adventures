"""Own fresh resolver premises before strengthening two existing JSON frames.

No new native mode or source is needed: use/module already emit JSON. Their
earlier code-only transport descriptions remain intact. This application
independently binds the two fixed roots and stronger direct-primary data to
its fresh seven-view producer/runtime context. No authenticated receipt or
coverage/effects/eligibility upgrade is implied. VER35ce.
"""

from __future__ import annotations

import hashlib

import ver35_module_probe as prior
import ver35_resolver_refusal as refusal
from ver35_definition_coverage import DefinitionCoverageError, _native
from ver35_elf import NativeError
from ver35_installed_capture import CaptureError, _stream

compiler = prior.compiler


class ResolverJSONProbeError(Exception):
    """Fixed refusal without source/native bytes, diagnostics or host paths."""


def _identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def probe_resolver_json_refusals(*, toolchain, metadata_pins, support_pins, source_sha256, docker=None):
    try:
        fixed = prior.probe_module_driver(toolchain=toolchain, metadata_pins=metadata_pins, support_pins=support_pins,
                                          source_sha256=source_sha256, docker=docker)
        uses = fixed["premises"]
        loader = uses["premises"]
        extern = loader["premises"]
        source = extern["source_fixtures"]
        mir = source["mir_fixtures"]
        inventory = mir["inventory_fixtures"]
        views = (fixed, uses, loader, extern, source, mir, inventory)
        built = inventory["build"]
        driver = _native(built, instrumented=False)
        if (any(_identity(driver) != view["driver"] for view in views)
                or built["source"]["sha256"] != source_sha256):
            raise ResolverJSONProbeError("resolver primary native source context differs")
        if (fixed["fixtures"]["type-error"] != _identity(refusal.MODULE_ROOT)
                or uses["fixtures"]["type-error"] != _identity(refusal.USE_ROOT)):
            raise ResolverJSONProbeError("resolver primary fixed source identities differ")
    except (prior.ModuleProbeError, DefinitionCoverageError, CaptureError, NativeError, KeyError, ValueError, TypeError):
        raise ResolverJSONProbeError("resolver primary owned build admission refused") from None
    matched = {}
    try:
        for case, owner in (("use-type-error", uses), ("module-type-error", fixed)):
            runtime = owner["runtime"]["type-error"]
            if (set(runtime["cases"]) != {case} or runtime["invocations"] != {case: list(compiler._profile_argv(case))}
                    or any(runtime["tools"] != view["runtime"]["valid"]["tools"] for view in views)
                    or any(identity != built["tools"].get(name) for name, identity in runtime["tools"].items())):
                raise ResolverJSONProbeError("resolver primary runtime context differs")
            record = runtime["cases"][case]
            stderr = _stream(record["streams"]["stderr"], compiler.MAX_CAPTURE)
            if (type(record["returncode"]) is not int or record["returncode"] != 1
                    or _stream(record["streams"]["stdout"], compiler.MAX_CAPTURE)
                    or _stream(record["streams"]["artifact"], compiler.MAX_CAPTURE)):
                raise ResolverJSONProbeError("resolver primary exit or empty output differs")
            matched[case] = refusal.require_resolver_type_error(stderr, case=case).describe()
    except (CaptureError, refusal.ResolverRefusalError, KeyError, ValueError, TypeError):
        raise ResolverJSONProbeError("resolver primary owned runtime refusal differed") from None
    return {"schema": "ver35-resolver-json-probe-v1", "legacy_modules": fixed, "driver": _identity(driver),
            "refusals": matched, "source_correspondence": "owned-fixed-fixtures",
            "producer_origin": "not-authenticated", "semantic_completeness": "not-established",
            "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}
