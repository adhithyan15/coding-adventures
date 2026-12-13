"""Repository-local manifest edges must name their actual tracked providers.

This is metadata qualification, not installation or runtime source attestation.
The production policy separately checks whether a source is local; its alias
support deliberately does not promise that an arbitrary local target is ours.
"""

import copy
import subprocess
import tomllib
import unittest
from pathlib import Path

APP = Path(__file__).resolve().parents[1]
ROOT = APP.parents[3]
NAMES = ("neural-graph-vm", "neural-network", "multi-directed-graph")
EXPECTED = {
    "coding-adventures-" + name: {"path": "../../../packages/python/" + name, "editable": True}
    for name in NAMES
}


def assert_owned_sources(case, document):
    """Use the application's declared three-edge contract, not policy aliases."""
    sources = document.get("tool", {}).get("uv", {}).get("sources", {})
    case.assertEqual(sources, EXPECTED, "NN59 requires its three exact local source bindings")
    for name, source in sources.items():
        target = (APP / source["path"] / "pyproject.toml").resolve()
        case.assertTrue(target.is_relative_to(ROOT), "source must remain in this repository")
        relative = target.relative_to(ROOT).as_posix()
        tracked = subprocess.run(
            ["git", "ls-files", "--error-unmatch", "--", relative],
            cwd=ROOT,
            capture_output=True,
            check=False,
        )
        case.assertEqual(tracked.returncode, 0, "provider manifest must actually be tracked")
        project = tomllib.loads(target.read_text(encoding="utf-8"))["project"]
        case.assertEqual(project["name"], name, "source target must provide the declared name")


class LocalSourcesTests(unittest.TestCase):
    def test_actual_manifest_binds_all_three_existing_requirements(self):
        document = tomllib.loads((APP / "pyproject.toml").read_text(encoding="utf-8"))
        self.assertEqual(set(document["project"]["dependencies"]), set(EXPECTED))
        assert_owned_sources(self, document)

    def test_correct_fixture_uses_actual_tracked_provider_names(self):
        assert_owned_sources(self, {"tool": {"uv": {"sources": copy.deepcopy(EXPECTED)}}})

    def test_missing_wrong_target_and_nonlocal_controls_are_rejected(self):
        for name in EXPECTED:
            for fault in ("missing", "wrong-target", "outside"):
                with self.subTest(name=name, fault=fault):
                    sources = copy.deepcopy(EXPECTED)
                    if fault == "missing":
                        del sources[name]
                    else:
                        sources[name]["path"] = (
                            "../../../packages/python/test-bootstrap" if fault == "wrong-target" else "../../../../outside"
                        )
                    with self.assertRaisesRegex(AssertionError, "three exact local source bindings"):
                        assert_owned_sources(self, {"tool": {"uv": {"sources": sources}}})

    def test_noneditable_or_extra_source_is_not_the_declared_profile(self):
        for fault in ("noneditable", "extra"):
            sources = copy.deepcopy(EXPECTED)
            if fault == "noneditable":
                sources["coding-adventures-neural-graph-vm"]["editable"] = False
            else:
                sources["unexpected"] = {"path": "."}
            with self.assertRaisesRegex(AssertionError, "three exact local source bindings"):
                assert_owned_sources(self, {"tool": {"uv": {"sources": sources}}})
