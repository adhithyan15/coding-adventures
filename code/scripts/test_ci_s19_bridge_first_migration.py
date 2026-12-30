"""Real-Git controls for the trusted bridge-first CI-S19 approval shape."""

from __future__ import annotations

import base64
import hashlib
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # portfolio runs with -I
from test_ci_s19_legacy_shard_migration import (
    BODY,
    DIRECTORY,
    DOCUMENT,
    HISTORICAL,
    MANIFEST,
    META,
    OLD,
    PLANS,
    PREAMBLE,
    SCRIPT,
    VALIDATOR,
    WRAPPER,
    GitFixture,
    digest,
    ranked,
)

NEW_WRAPPER = "## Unreleased\n\n"
BRIDGE_PLAN = (
    'const plans = [{\n  path: "'
    + DOCUMENT
    + '",\n  headingLevel: 2,\n  newestFirst: true,\n}];\n'
)
FIXTURES = Path(__file__).resolve().parent / "fixtures/ci_s19_bridge_first"
ENCODED = {"migrated-00020.md", "migrated-meta.md"}
SOURCE_COMMITS = {
    "base": "d7ec02fa3d210357afb0cac7c6695a09879da041",
    "normalization": "5b1405dcbf87d2a97a29315cd456c46eb4d55405",
    "migration": "38d50b8b6c2003419676e156a4e5da4820fed862",
    "final": "4d2f53a9766dd41dbec06a80b50107cf51775b29",
}
PINNED_BLOBS = {
    "base-meta.md": "23a04b7febf9b5b3c36c6125e305fb2c65da6185",
    "base-bridges.md": "b6efa8c1ce4a2060222ea099d946f3281ede568f",
    "base-monolith.md": "95b7612da785b3a876345c7bccec1ff7c1bdc347",
    "base-plan.ts": "bd3370dd2699f9aaea05096c129783c48a50dd46",
    "normalized-bridge.md": "b3596db16ac480a1a06c61491f28499827a49dda",
    "migrated-meta.md": "4dc68c6ff8e4ba0e0e4e14d5025b38d958d9c3b0",
    "migrated-00020.md": "099f1530921169f5509facc936ef19b54c10f526",
    "migrated-00010.md": "88386cf52d86a8a1975563f2e62a012c77252ceb",
    "migrated-plan.ts": "f166507a260c5d66ca0113aee89fd330c146341c",
    "final-plan.ts": "cdc06b1d342cff398385021f7dd3ac51e4c2c68d",
}


def git_blob_id(content: bytes) -> str:
    prefix = f"blob {len(content)}\0".encode()
    return hashlib.sha1(prefix + content).hexdigest()


def source_bytes(name: str) -> bytes:
    if name in ENCODED:
        return base64.b64decode(
            (FIXTURES / (name + ".b64")).read_bytes().strip(), validate=True
        )
    return (FIXTURES / name).read_bytes()


class BridgeFixture(GitFixture):
    def __init__(self, root: Path) -> None:
        super().__init__(root)
        self.bridge = ranked(200, NEW_WRAPPER + BODY)
        document = json.loads((self.root / MANIFEST).read_text())
        document["bridge_first_migrations"] = [
            {
                "legacy_path": OLD,
                "legacy_sha256": digest((WRAPPER + BODY).encode()),
                "wrapper": WRAPPER,
                "replacement_wrapper": NEW_WRAPPER,
                "body_sha256": digest(BODY.encode()),
                "replacement_path": self.bridge,
                "replacement_sha256": digest((NEW_WRAPPER + BODY).encode()),
                "monolith_path": DOCUMENT,
                "monolith_sha256": digest((PREAMBLE + HISTORICAL).encode()),
                "final_sha256": digest(
                    (PREAMBLE + NEW_WRAPPER + BODY + HISTORICAL).encode()
                ),
                "plan_sha256_migration": digest(BRIDGE_PLAN.encode()),
                "plan_sha256_final": digest(BRIDGE_PLAN.encode()),
                "newest_first": True,
            }
        ]
        self.write(MANIFEST, json.dumps(document) + "\n")
        self.commit("trusted old and bridge-first approvals")
        self.base = self.git("rev-parse", "HEAD").stdout.strip()

    def bridge_normalize(
        self, *, content: str = NEW_WRAPPER + BODY, path: str | None = None
    ) -> None:
        self.remove(OLD)
        self.write(path or self.bridge, content)
        self.commit("normalize inherited bridge before monolith")

    def monolith_migrate(self) -> None:
        self.remove(DOCUMENT)
        self.write(PLANS, BRIDGE_PLAN)
        self.commit("migrate original monolith")

    def pass_case(self) -> None:
        self.bridge_normalize()
        self.monolith_migrate()


class BridgeFirstMigrationTest(unittest.TestCase):
    def fixture(self) -> BridgeFixture:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        return BridgeFixture(Path(temporary.name))

    def denied(self, fixture: BridgeFixture) -> None:
        result = fixture.check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("STOP:", result.stderr)

    def test_reviewed_24281_blobs_replayed_in_actual_order(self) -> None:
        """Replay A then B source bytes on a trusted-base Git history."""
        pins = json.loads((FIXTURES / "pins.json").read_text())
        self.assertEqual(set(pins), set(PINNED_BLOBS))
        for name, oid in PINNED_BLOBS.items():
            content = source_bytes(name)
            self.assertEqual(git_blob_id(content), oid, name)
            self.assertEqual(pins[name]["git_blob"], oid, name)
            self.assertEqual(
                pins[name].get("encoding"), "base64" if name in ENCODED else None
            )
            stage = (
                "base"
                if name.startswith("base-")
                else (
                    "normalization"
                    if name.startswith("normalized-")
                    else ("final" if name.startswith("final-") else "migration")
                )
            )
            self.assertEqual(pins[name]["source_commit"], SOURCE_COMMITS[stage], name)

        fixture = self.fixture()
        fixture.remove(fixture.history)
        fixture.remove(OLD)
        old_bridge = DIRECTORY + "/bridges.md"
        new_bridge = DIRECTORY + "/00200-UNRELEASED-c00d56f7.md"
        old_section = DIRECTORY + "/00020-UNRELEASED-c00d56f7.md"
        release_section = DIRECTORY + "/00010-0-1-0-459d14ca.md"
        paths = {
            "base-meta.md": META,
            "base-bridges.md": old_bridge,
            "base-monolith.md": DOCUMENT,
            "base-plan.ts": PLANS,
            "normalized-bridge.md": new_bridge,
            "migrated-meta.md": META,
            "migrated-00020.md": old_section,
            "migrated-00010.md": release_section,
            "migrated-plan.ts": PLANS,
            "final-plan.ts": PLANS,
        }
        for name in PINNED_BLOBS:
            self.assertEqual(pins[name]["source_path"], paths[name], name)
        for name in (
            "base-meta.md",
            "base-bridges.md",
            "base-monolith.md",
            "base-plan.ts",
        ):
            fixture.write(paths[name], source_bytes(name))
        trusted_manifest = (
            Path(__file__).resolve().parents[1]
            / "specs/data/ci-s19-legacy-shard-migrations.json"
        )
        fixture.write(MANIFEST, trusted_manifest.read_bytes())
        fixture.commit("trusted base with exact reviewed source bytes")
        fixture.base = fixture.git("rev-parse", "HEAD").stdout.strip()

        fixture.remove(old_bridge)
        fixture.write(new_bridge, source_bytes("normalized-bridge.md"))
        fixture.commit("replay reviewed A bridge normalization")
        a = fixture.git("rev-parse", "HEAD").stdout.strip()
        self.assertEqual(
            fixture.git("rev-parse", f"{a}:{new_bridge}").stdout.strip(),
            PINNED_BLOBS["normalized-bridge.md"],
        )
        self.assertEqual(
            fixture.git("rev-parse", f"{a}:{DOCUMENT}").stdout.strip(),
            PINNED_BLOBS["base-monolith.md"],
        )

        fixture.remove(DOCUMENT)
        for name in (
            "migrated-meta.md",
            "migrated-00020.md",
            "migrated-00010.md",
            "migrated-plan.ts",
        ):
            fixture.write(paths[name], source_bytes(name))
        fixture.commit("replay reviewed B monolith migration")
        b = fixture.git("rev-parse", "HEAD").stdout.strip()
        for name in (
            "migrated-meta.md",
            "migrated-00020.md",
            "migrated-00010.md",
            "migrated-plan.ts",
        ):
            self.assertEqual(
                fixture.git("rev-parse", f"{b}:{paths[name]}").stdout.strip(),
                PINNED_BLOBS[name],
            )
        fixture.write(PLANS, source_bytes("final-plan.ts"))
        fixture.commit("replay reviewed final plan-order edit")
        final = fixture.git("rev-parse", "HEAD").stdout.strip()
        self.assertEqual(
            fixture.git("rev-parse", f"{final}:{PLANS}").stdout.strip(),
            PINNED_BLOBS["final-plan.ts"],
        )
        result = fixture.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_two_stage_bridge_first_with_older_approval_present(self) -> None:
        fixture = self.fixture()
        fixture.pass_case()
        result = fixture.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_wrong_base_legacy_body_or_wrapper(self) -> None:
        for content in (WRAPPER + "- Wrong.\n", "# Other\n\n" + BODY):
            with self.subTest(content=content):
                fixture = self.fixture()
                fixture.write(OLD, content)
                fixture.commit("mutate trusted old bridge")
                fixture.base = fixture.git("rev-parse", "HEAD").stdout.strip()
                fixture.pass_case()
                self.denied(fixture)

    def test_wrong_new_wrapper_body_rank_or_digest(self) -> None:
        cases = (
            ("# Unreleased\n\n" + BODY, None),
            (NEW_WRAPPER + "- Wrong.\n", None),
            (NEW_WRAPPER + BODY, ranked(100, NEW_WRAPPER + BODY)),
            (NEW_WRAPPER + BODY, self.fixture().bridge.replace(".md", "-bad.md")),
        )
        for content, path in cases:
            with self.subTest(content=content, path=path):
                fixture = self.fixture()
                fixture.bridge_normalize(content=content, path=path)
                fixture.monolith_migrate()
                self.denied(fixture)

    def test_missing_or_inverted_intermediate(self) -> None:
        fixture = self.fixture()
        fixture.remove(OLD)
        fixture.remove(DOCUMENT)
        fixture.write(fixture.bridge, NEW_WRAPPER + BODY)
        fixture.commit("combined single-step result")
        self.denied(fixture)

        fixture = self.fixture()
        fixture.monolith_migrate()
        fixture.bridge_normalize()
        self.denied(fixture)

    def test_duplicate_missing_or_wrong_order_bridge(self) -> None:
        fixture = self.fixture()
        fixture.pass_case()
        fixture.write(ranked(300, NEW_WRAPPER + BODY), NEW_WRAPPER + BODY)
        fixture.commit("duplicate bridge section")
        self.denied(fixture)

        fixture = self.fixture()
        fixture.pass_case()
        fixture.remove(fixture.bridge)
        fixture.commit("remove ranked bridge section")
        self.denied(fixture)

        fixture = self.fixture()
        fixture.pass_case()
        replacement = ranked(5, NEW_WRAPPER + BODY)
        fixture.remove(fixture.bridge)
        fixture.write(replacement, NEW_WRAPPER + BODY)
        fixture.commit("put bridge after old sections")
        self.denied(fixture)

    def test_changed_original_projection_or_intervening_rewrite(self) -> None:
        fixture = self.fixture()
        fixture.bridge_normalize()
        fixture.write(fixture.history, "- Changed history.\n")
        fixture.monolith_migrate()
        self.denied(fixture)

        fixture = self.fixture()
        fixture.bridge_normalize()
        fixture.write(fixture.bridge, "## Other\n\n" + BODY)
        fixture.commit("intervening bridge rewrite")
        fixture.write(fixture.bridge, NEW_WRAPPER + BODY)
        fixture.monolith_migrate()
        self.denied(fixture)

    def test_duplicate_approval_or_unlisted_extra_deletion(self) -> None:
        fixture = self.fixture()
        data = json.loads((fixture.root / MANIFEST).read_text())
        data["bridge_first_migrations"].append(dict(data["bridge_first_migrations"][0]))
        fixture.write(MANIFEST, json.dumps(data) + "\n")
        fixture.commit("duplicate trusted bridge approval")
        fixture.base = fixture.git("rev-parse", "HEAD").stdout.strip()
        fixture.pass_case()
        self.denied(fixture)

        fixture = self.fixture()
        extra = DIRECTORY + "/another-legacy.md"
        fixture.write(extra, "- Another.\n")
        fixture.commit("add unlisted old shard")
        fixture.base = fixture.git("rev-parse", "HEAD").stdout.strip()
        fixture.pass_case()
        fixture.remove(extra)
        fixture.commit("delete unlisted old shard")
        self.denied(fixture)

    def test_missing_plan_or_candidate_self_approval(self) -> None:
        fixture = self.fixture()
        fixture.pass_case()
        fixture.write(PLANS, "const plans = [];\n")
        fixture.commit("drop plan")
        self.denied(fixture)

        fixture = self.fixture()
        fixture.pass_case()
        fixture.write(
            PLANS,
            '// { path: "'
            + DOCUMENT
            + '", headingLevel: 2, newestFirst: true, }\nconst plans = [];\n',
        )
        fixture.commit("comment-only fake plan object")
        self.denied(fixture)

        for shape in ("headingLevel: 3,", 'headingLevel: 2,\n  entryShape: "bullet",'):
            with self.subTest(shape=shape):
                fixture = self.fixture()
                fixture.pass_case()
                fixture.write(
                    PLANS,
                    'const plans = [{\n  path: "'
                    + DOCUMENT
                    + '",\n  '
                    + shape
                    + "\n  newestFirst: true,\n}];\n",
                )
                fixture.commit("wrong bridge document plan")
                self.denied(fixture)

        fixture = self.fixture()
        fixture.pass_case()
        fixture.write(MANIFEST, (fixture.root / MANIFEST).read_bytes() + b"\n")
        fixture.commit("candidate edits trusted approval")
        self.denied(fixture)

        fixture = self.fixture()
        fixture.pass_case()
        fixture.write(SCRIPT, VALIDATOR.read_bytes() + b"\n# candidate edit\n")
        fixture.commit("candidate edits trusted validator")
        self.denied(fixture)


if __name__ == "__main__":
    unittest.main()
