"""Conformance tests for the closed Spec 13 capability taxonomy."""

from __future__ import annotations

import hashlib
import json
import subprocess
import unittest
from pathlib import Path
from typing import Any

import jsonschema

REPO_ROOT = Path(__file__).resolve().parents[3]
SCHEMA_ROOT = REPO_ROOT / "code/specs/schemas"
FIXTURE_PATH = (
    REPO_ROOT / "code/specs/fixtures/capability-security-v1/taxonomy.json"
)
TARGETS_PATH = REPO_ROOT / "code/specs/fixtures/capability-security-v1/targets.json"

# One grammar-valid target per category, so that a rejection in a pair test is
# caused by the pair and never by the target.
SAMPLE_TARGETS = {
    "clipboard": "default",
    "notification": "default",
    "serial": "COM3",
}


class CapabilityTaxonomyTest(unittest.TestCase):
    """Keep both manifests on the same exhaustive category/action contract."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.taxonomy = json.loads(FIXTURE_PATH.read_text(encoding="utf-8"))
        cls.taxonomy_schema = cls.load_schema("capability_taxonomy.schema.json")
        cls.manifest_schemas = {
            "required": cls.load_schema("required_capabilities.schema.json"),
            "agent": cls.load_schema("agent_manifest.schema.json"),
        }

    @staticmethod
    def load_schema(name: str) -> dict[str, Any]:
        schema = json.loads((SCHEMA_ROOT / name).read_text(encoding="utf-8"))
        jsonschema.Draft202012Validator.check_schema(schema)
        return schema

    def test_taxonomy_fixture_is_schema_valid_and_closed(self) -> None:
        jsonschema.Draft202012Validator(self.taxonomy_schema).validate(self.taxonomy)
        categories = self.taxonomy["categories"]
        actions = self.taxonomy["all_actions"]
        valid_count = sum(len(allowed) for allowed in categories.values())
        invalid_count = len(categories) * len(actions) - valid_count
        self.assertEqual(36, valid_count)
        self.assertEqual(270, invalid_count)
        self.assertEqual(self.taxonomy["expected_valid_pair_count"], valid_count)
        self.assertEqual(
            self.taxonomy["expected_invalid_cross_pair_count"], invalid_count
        )

    def test_both_manifest_schemas_accept_all_36_valid_pairs(self) -> None:
        for schema_name, schema in self.manifest_schemas.items():
            validator = jsonschema.Draft202012Validator(schema)
            for category, actions in self.taxonomy["categories"].items():
                for action in actions:
                    with self.subTest(
                        schema=schema_name, category=category, action=action
                    ):
                        errors = list(
                            validator.iter_errors(
                                self.manifest(schema_name, category, action)
                            )
                        )
                        self.assertEqual([], [error.message for error in errors])

    def test_both_manifest_schemas_reject_all_270_invalid_cross_pairs(self) -> None:
        for schema_name, schema in self.manifest_schemas.items():
            validator = jsonschema.Draft202012Validator(schema)
            for category, allowed in self.taxonomy["categories"].items():
                for action in self.taxonomy["all_actions"]:
                    if action in allowed:
                        continue
                    with self.subTest(
                        schema=schema_name, category=category, action=action
                    ):
                        errors = list(
                            validator.iter_errors(
                                self.manifest(schema_name, category, action)
                            )
                        )
                        self.assertTrue(errors, "invalid cross-pair must fail closed")

    def test_both_manifest_schemas_reject_unknown_vocabulary(self) -> None:
        for schema_name, schema in self.manifest_schemas.items():
            validator = jsonschema.Draft202012Validator(schema)
            for category, action in (
                ("filesystem", "read"),
                ("fs", "destroy"),
                ("device", "read"),
                ("device", "write"),
                ("camera", "read"),
                ("audio", "read"),
                ("hid", "read"),
            ):
                with self.subTest(
                    schema=schema_name, category=category, action=action
                ):
                    errors = list(
                        validator.iter_errors(
                            self.manifest(schema_name, category, action)
                        )
                    )
                    self.assertTrue(errors, "unknown vocabulary must fail closed")

    def test_device_categories_are_closed_and_named(self) -> None:
        # Spelled out independently of the fixture, so that a fixture edit
        # cannot quietly widen or narrow the device pairs.
        categories = self.taxonomy["categories"]
        self.assertEqual(["write"], categories["audio"])
        self.assertEqual(["read", "write"], categories["clipboard"])
        self.assertEqual(["exec"], categories["gpu"])
        self.assertEqual(["read", "write"], categories["serial"])
        self.assertEqual(["list", "connect"], categories["bluetooth"])
        self.assertEqual(["list", "connect"], categories["hid"])
        self.assertEqual(["write"], categories["notification"])
        self.assertNotIn("device", categories)
        self.assertNotIn("camera", categories)

    def test_both_manifest_schemas_enforce_the_target_grammars(self) -> None:
        cases = json.loads(TARGETS_PATH.read_text(encoding="utf-8"))
        self.assertGreater(len(cases["invalid"]), 100)
        for schema_name, schema in self.manifest_schemas.items():
            validator = jsonschema.Draft202012Validator(schema)
            for expected, rows in ((True, cases["valid"]), (False, cases["invalid"])):
                for category, action, target in rows:
                    # net targets are narrower in agent manifests; no row is net.
                    manifest = self.manifest(schema_name, category, action, target)
                    with self.subTest(
                        schema=schema_name, row=(category, action, target)
                    ):
                        self.assertEqual(
                            expected, not list(validator.iter_errors(manifest))
                        )

    def test_nondeterminism_categories_are_closed_and_named(self) -> None:
        # VER00 section 6.3 adds rand, thread and ui so a simulated host can
        # control every source of nondeterminism a unit test meets. Spell
        # the new pairs out here, independently of the fixture, so a fixture
        # edit cannot quietly widen or narrow them.
        categories = self.taxonomy["categories"]
        self.assertEqual(["read"], categories["rand"])
        self.assertEqual(["spawn", "message"], categories["thread"])
        self.assertEqual(["read", "write", "event"], categories["ui"])
        accepted = [
            ("rand", "read"),
            ("thread", "spawn"),
            ("thread", "message"),
            ("ui", "read"),
            ("ui", "write"),
            ("ui", "event"),
        ]
        # Each new action belongs to exactly one category, and the old
        # categories must not pick the new actions up, nor the new
        # categories the old actions.
        rejected = [
            ("rand", "write"),
            ("rand", "sleep"),
            ("thread", "fork"),
            ("thread", "exec"),
            ("thread", "read"),
            ("ui", "message"),
            ("ui", "spawn"),
            ("ui", "list"),
            ("proc", "spawn"),
            ("stdout", "event"),
            ("net", "message"),
            ("time", "spawn"),
        ]
        for schema_name, schema in self.manifest_schemas.items():
            validator = jsonschema.Draft202012Validator(schema)
            for category, action in accepted:
                with self.subTest(schema=schema_name, pair=(category, action)):
                    validator.validate(self.manifest(schema_name, category, action))
            for category, action in rejected:
                with self.subTest(schema=schema_name, pair=(category, action)):
                    self.assertTrue(
                        list(
                            validator.iter_errors(
                                self.manifest(schema_name, category, action)
                            )
                        ),
                        "a cross-pair with a new category or action must fail",
                    )

    def test_there_is_no_all_or_wildcard_category_or_action(self) -> None:
        # D21 has no escape hatch: over-declaring must be impossible, so no
        # category or action may stand for "everything".
        for schema_name, schema in self.manifest_schemas.items():
            validator = jsonschema.Draft202012Validator(schema)
            for category, action in (
                ("all", "read"),
                ("*", "read"),
                ("rand", "all"),
                ("thread", "*"),
                ("ui", "all"),
            ):
                with self.subTest(schema=schema_name, pair=(category, action)):
                    self.assertTrue(
                        list(
                            validator.iter_errors(
                                self.manifest(schema_name, category, action)
                            )
                        )
                    )

    def test_new_capabilities_still_require_a_justification(self) -> None:
        validator = jsonschema.Draft202012Validator(self.manifest_schemas["required"])
        for category, action in (("rand", "read"), ("thread", "spawn"), ("ui", "event")):
            manifest = self.manifest("required", category, action)
            del manifest["capabilities"][0]["justification"]
            with self.subTest(pair=(category, action)):
                self.assertTrue(list(validator.iter_errors(manifest)))
            manifest["capabilities"][0]["justification"] = "short"
            with self.subTest(pair=(category, action), justification="short"):
                self.assertTrue(list(validator.iter_errors(manifest)))

    def test_agent_manifest_schema_versions_are_explicitly_evolved(self) -> None:
        validator = jsonschema.Draft202012Validator(self.manifest_schemas["agent"])
        legacy = self.manifest("agent", "net", "connect")
        validator.validate(legacy)

        current = dict(legacy)
        current["version"] = 2
        current["channels"] = {
            "reads": {},
            "writes": {"agent-output": 1},
        }
        validator.validate(current)

        missing = dict(current)
        missing["channels"] = {
            "reads": {},
            "writes": ["agent-output"],
        }
        self.assertTrue(list(validator.iter_errors(missing)))

        legacy_with_current_binding = dict(legacy)
        legacy_with_current_binding["channels"] = current["channels"]
        self.assertTrue(list(validator.iter_errors(legacy_with_current_binding)))

        # Schema v3 adds allowed_tools, and the published schema must mirror the
        # Rust gate in chief-of-staff-agent-manifest. The prose, README and
        # CHANGELOG were once evolved for v3 while this file was not, which left
        # a v3 manifest failing its own published contract -- and this schema is
        # what a reviewer, an editor, or a non-Rust consumer reads to learn what
        # a signed manifest authorizes.
        v3 = dict(current)
        v3["version"] = 3
        v3["allowed_tools"] = ["artifact.write", "context.append_entry"]
        validator.validate(v3)

        v3_no_tools = dict(v3)
        v3_no_tools["allowed_tools"] = []
        validator.validate(v3_no_tools)

        # Required at v3: "calls no tools" is declared, never defaulted into.
        v3_missing_tools = {k: v for k, v in v3.items() if k != "allowed_tools"}
        self.assertTrue(list(validator.iter_errors(v3_missing_tools)))

        # Earlier versions may not carry a tool surface, or a consumer trusting
        # `version` would be told something false about the signed bytes.
        for older in (1, 2):
            smuggled = dict(v3)
            smuggled["version"] = older
            if older == 1:
                smuggled["channels"] = legacy["channels"]
            self.assertTrue(list(validator.iter_errors(smuggled)))

        # A bare namespace names no tool and would invite prefix matching.
        for bad in ("artifact", "Artifact.create", "artifact..create", ".create", "artifact."):
            malformed = dict(v3)
            malformed["allowed_tools"] = [bad]
            self.assertTrue(
                list(validator.iter_errors(malformed)), f"must reject {bad!r}"
            )

        duplicated = dict(v3)
        duplicated["allowed_tools"] = ["artifact.write", "artifact.write"]
        self.assertTrue(list(validator.iter_errors(duplicated)))

        # Schema v4 adds tool_capabilities: D18D capability SCOPES, matched
        # against a ToolDefinition's required_capabilities. Colon-delimited
        # (smart_home:read) -- a different separator and a different namespace
        # from both tool identifiers and the OS capability triples.
        v4 = dict(v3)
        v4["version"] = 4
        v4["tool_capabilities"] = ["smart_home:read", "smart_home:write"]
        validator.validate(v4)

        v4_empty = dict(v4)
        v4_empty["tool_capabilities"] = []
        validator.validate(v4_empty)

        v4_missing = {k: v for k, v in v4.items() if k != "tool_capabilities"}
        self.assertTrue(list(validator.iter_errors(v4_missing)))

        # v3 carried allowed_tools but granted no tool capabilities.
        v3_smuggled = dict(v4)
        v3_smuggled["version"] = 3
        self.assertTrue(list(validator.iter_errors(v3_smuggled)))

        for bad in ("smart_home::read", ":read", "smart_home:", "smart home:read", ""):
            malformed = dict(v4)
            malformed["tool_capabilities"] = [bad]
            self.assertTrue(
                list(validator.iter_errors(malformed)), f"must reject {bad!r}"
            )

        v4_dup = dict(v4)
        v4_dup["tool_capabilities"] = ["smart_home:read", "smart_home:read"]
        self.assertTrue(list(validator.iter_errors(v4_dup)))

        invalid = dict(current)
        invalid["channels"] = {
            "reads": {},
            "writes": {"agent-output": 0},
        }
        self.assertTrue(list(validator.iter_errors(invalid)))

    def test_repository_required_capabilities_use_only_valid_pairs(self) -> None:
        known_categories = set(self.taxonomy["categories"])
        known_actions = set(self.taxonomy["all_actions"])
        allowed = {
            (category, action)
            for category, actions in self.taxonomy["categories"].items()
            for action in actions
        }
        manifest_paths = sorted(REPO_ROOT.glob("code/**/required_capabilities.json"))
        self.assertGreater(len(manifest_paths), 300)
        for manifest_path in manifest_paths:
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            # Some legacy build-dependency manifests use the same filename but
            # contain a JSON array, or use a legacy string-list capability
            # shape. They are not structured Spec 13 capability manifests.
            if not isinstance(manifest, dict):
                continue
            # A separate legacy class contains package metadata objects with
            # no capability declaration at all. Do not silently treat those
            # objects as schema-v1 empty manifests.
            if "capabilities" not in manifest:
                continue
            capabilities = manifest["capabilities"]
            if not isinstance(capabilities, list) or any(
                not isinstance(capability, dict) for capability in capabilities
            ):
                continue
            for index, capability in enumerate(capabilities):
                pair = (capability.get("category"), capability.get("action"))
                # Legacy vocabulary is separately inventoried for migration.
                # This regression gate proves there are no invalid cross-pairs
                # among manifests already using the current vocabulary.
                if pair[0] not in known_categories or pair[1] not in known_actions:
                    continue
                with self.subTest(
                    manifest=manifest_path.relative_to(REPO_ROOT),
                    capability=index,
                    pair=pair,
                ):
                    self.assertIn(pair, allowed)

    def test_v1_manifests_validate_except_the_shrink_only_ledger(self) -> None:
        """Every tracked manifest must validate against the v1 schema.

        Validity is decided from the file itself, never from its own
        `$schema` field: a manifest cannot opt out of the check by omitting
        or misspelling that field. Files are enumerated with `git ls-files`,
        so untracked build output is never read and no directory name is
        skipped by accident.

        A known set of legacy manifests does not validate yet. They are listed
        in a ledger that may only shrink, and each entry is frozen by the
        SHA-256 of its exact bytes:
        - a manifest outside the ledger that is invalid fails the test;
        - a listed manifest that now validates must be removed from the ledger;
        - a listed manifest whose bytes changed fails the test, so an invalid
          manifest cannot quietly gain capabilities while it waits to be fixed.
        """
        ledger_path = REPO_ROOT / "code/specs/data/required-capabilities-v1-invalid-ledger.json"
        ledger = json.loads(ledger_path.read_text(encoding="utf-8"))["invalid_manifests"]
        validator = jsonschema.Draft202012Validator(self.manifest_schemas["required"])
        tracked = subprocess.run(
            ["git", "ls-files", "-z", "--", "code/*required_capabilities.json"],
            cwd=REPO_ROOT,
            capture_output=True,
            check=True,
        ).stdout.decode("utf-8").split("\0")
        invalid: dict[str, str] = {}
        for relative in filter(None, tracked):
            raw = (REPO_ROOT / relative).read_bytes()
            try:
                manifest = json.loads(raw)
                valid = isinstance(manifest, dict) and not list(validator.iter_errors(manifest))
            except json.JSONDecodeError:
                valid = False
            if not valid:
                invalid[relative] = hashlib.sha256(raw).hexdigest()
        self.assertGreater(len(tracked), 3000)
        self.assertEqual(sorted(set(invalid) - set(ledger)), [], "new invalid manifests")
        self.assertEqual(sorted(set(ledger) - set(invalid)), [], "fixed manifests still in the ledger")
        changed = sorted(path for path in invalid.keys() & ledger.keys() if invalid[path] != ledger[path])
        self.assertEqual(changed, [], "ledgered manifests changed without being fixed")

    def test_c_and_cpp_package_names_are_accepted(self) -> None:
        validator = jsonschema.Draft202012Validator(self.manifest_schemas["required"])
        for package in ("c/ct-compare", "cpp/ct-compare"):
            manifest = {
                "version": 1,
                "package": package,
                "capabilities": [],
                "justification": "Pure computation.",
            }
            with self.subTest(package=package):
                self.assertEqual(list(validator.iter_errors(manifest)), [])

    def test_camera_media_authority_free_manifest_is_schema_valid(self) -> None:
        manifest_path = (
            REPO_ROOT
            / "code/packages/rust/smart-home-camera-media/required_capabilities.json"
        )
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        validator = jsonschema.Draft202012Validator(
            self.manifest_schemas["required"]
        )
        validator.validate(manifest)
        self.assertEqual("rust/smart-home-camera-media", manifest["package"])
        self.assertEqual([], manifest["capabilities"])
        self.assertTrue(manifest["justification"].strip())

    @staticmethod
    def manifest(
        schema_name: str, category: str, action: str, target: str | None = None
    ) -> dict[str, Any]:
        capability = {
            "category": category,
            "action": action,
            "target": SAMPLE_TARGETS.get(category, "*") if target is None else target,
            "justification": "Exhaustive taxonomy conformance fixture.",
        }
        if schema_name == "required":
            return {
                "version": 1,
                "package": "go/taxonomy-test",
                "capabilities": [capability],
                "justification": "Exercises one category and action pair.",
            }
        return {
            "version": 1,
            "agent": "taxonomy-test",
            "description": "Exercises one capability taxonomy pair.",
            "privilege_tier": 0,
            "channels": {"reads": [], "writes": []},
            "capabilities": [capability],
            "justification": "Exercises one category and action pair.",
        }


if __name__ == "__main__":
    unittest.main()
