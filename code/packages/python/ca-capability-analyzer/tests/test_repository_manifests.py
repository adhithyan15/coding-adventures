"""Drift guard: every Python manifest in the repository must still load.

The loader rejects a whole manifest for one unknown ``category:action`` pair,
but nothing else runs it over the repository. So a manifest can drift to a
string outside the Spec 13 table and stay unnoticed until an analyzer gates
that package (issue #24242). This test reads each manifest and loads it::

    code/packages/python/<name>/required_capabilities.json
    code/programs/python/<name>/required_capabilities.json
"""

import json
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, register_namespace, run_main

from coding_adventures_ca_capability_analyzer.manifest import (
    load_manifest,
    normalize_capability,
)

# tests -> ca-capability-analyzer -> python -> packages -> code
_CODE = Path(__file__).resolve().parents[4]


def _manifests() -> list[Path]:
    return sorted(
        path
        for kind in ("packages", "programs")
        for path in (_CODE / kind / "python").glob("*/required_capabilities.json")
    )


def test_every_python_manifest_uses_the_closed_table() -> None:
    manifests = _manifests()
    # A wrong root would find nothing and pass, so name some that must be there.
    names = {path.parent.name for path in manifests}
    assert {"actor", "cli-runtime-model", "clr-vm-simulator"} <= names

    rejected = []
    for path in manifests:
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            if isinstance(data, list):
                # Legacy array shape: load_manifest refuses the root, so check
                # each entry on its own.
                for entry in data:
                    normalize_capability(entry)
            else:
                load_manifest(path)
        except ValueError as error:
            rejected.append(f"{path.relative_to(_CODE)}: {error}")
    assert not rejected, "\n".join(rejected)


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(
        suite, "ca-capability-analyzer/test_repository_manifests", globals()
    )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
