"""Git-history regressions for CI-S19's trusted legacy shard exception."""

from __future__ import annotations

import hashlib
import json
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

VALIDATOR = Path(__file__).with_name("ci_s19_legacy_shard_migration.py")
MANIFEST = "code/specs/data/ci-s19-legacy-shard-migrations.json"
SCRIPT = "code/scripts/ci_s19_legacy_shard_migration.py"
PLANS = "code/packages/typescript/human-language-data/src/doc-shard-cli.ts"
DOCUMENT = "code/packages/go/graph/CHANGELOG.md"
DIRECTORY = "code/packages/go/graph/CHANGELOG.d"
OLD = DIRECTORY + "/legacy.md"
META = DIRECTORY + "/_meta.md"
WRAPPER = "# Unreleased\n\n"
PREAMBLE = "# Changelog\n\n## Unreleased\n\n"
HISTORICAL = "- History.\n"
BODY = "- Added legacy bridge.\n"


def digest(text: bytes) -> str:
    return hashlib.sha256(text).hexdigest()


def ranked(rank: int, content: str) -> str:
    first = content.splitlines()[0]
    slug = re.sub(r"[^A-Za-z0-9]+", "-", first).strip("-").upper()[:60].rstrip("-")
    return f"{DIRECTORY}/{rank:05d}-{slug}-{digest(first.encode())[:8]}.md"


class GitFixture:
    def __init__(self, root: Path, *, approved: bool = True) -> None:
        self.root = root
        self.replacement = ranked(20, BODY)
        self.history = ranked(10, HISTORICAL)
        self.write(META, PREAMBLE)
        self.write(self.history, HISTORICAL)
        self.write(OLD, WRAPPER + BODY)
        self.write(DOCUMENT, PREAMBLE + HISTORICAL)
        self.write(SCRIPT, VALIDATOR.read_bytes())
        self.write(
            PLANS,
            'const plans = [{\n  path: "'
            + DOCUMENT
            + '",\n  newestFirst: true,\n  entryShape: "bullet",\n}];\n',
        )
        item = {
            "legacy_path": OLD,
            "legacy_sha256": digest((WRAPPER + BODY).encode()),
            "wrapper": WRAPPER,
            "replacement_path": self.replacement,
            "replacement_sha256": digest(BODY.encode()),
            "monolith_path": DOCUMENT,
            "monolith_sha256": digest((PREAMBLE + HISTORICAL).encode()),
            "newest_first": True,
        }
        self.write(
            MANIFEST,
            json.dumps({"version": 1, "migrations": [item] if approved else []}) + "\n",
        )
        self.git("init", "-q")
        self.git("config", "user.name", "Fixture")
        self.git("config", "user.email", "fixture@example.test")
        self.commit("base")
        self.base = self.git("rev-parse", "HEAD").stdout.strip()

    def git(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["git", *args], cwd=self.root, capture_output=True, text=True, check=True
        )

    def write(self, path: str, content: str | bytes) -> None:
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(content.encode() if isinstance(content, str) else content)

    def remove(self, path: str) -> None:
        (self.root / path).unlink()

    def commit(self, message: str) -> None:
        self.git("add", "-A")
        self.git("commit", "-qm", message)

    def migration(self, *, exact: bool = True) -> None:
        self.remove(OLD)
        self.remove(DOCUMENT)
        if not exact:
            self.write(self.history, "- Wrong history.\n")
        self.commit("byte-exact migration" if exact else "broken migration")

    def normalize(self, body: str = BODY, *, path: str | None = None) -> None:
        self.write(path or self.replacement, body)
        self.commit("normalize bridge")

    def check(self) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["python3", "-I", str(VALIDATOR), self.base, "HEAD"],
            cwd=self.root,
            capture_output=True,
            text=True,
            check=False,
        )


class LegacyShardMigrationTest(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.fixture = GitFixture(Path(self.temp.name))

    def pass_case(self) -> None:
        self.fixture.migration()
        self.fixture.normalize()

    def assert_denied(self) -> None:
        result = self.fixture.check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("STOP:", result.stderr)

    def test_byte_exact_migration_and_wrapper_only_transfer(self) -> None:
        self.pass_case()
        result = self.fixture.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_unapproved_candidate_manifest_cannot_authorize(self) -> None:
        fixture = GitFixture(Path(self.temp.name) / "unapproved", approved=False)
        fixture.migration()
        fixture.normalize()
        fixture.write(MANIFEST, (self.fixture.root / MANIFEST).read_bytes())
        fixture.commit("candidate self-approval")
        self.assertEqual(fixture.check().returncode, 1)

    def test_candidate_validator_edit_fails(self) -> None:
        self.pass_case()
        self.fixture.write(SCRIPT, VALIDATOR.read_bytes() + b"\n# candidate edit\n")
        self.fixture.commit("edit validator")
        self.assert_denied()

    def test_candidate_manifest_edit_fails(self) -> None:
        self.pass_case()
        self.fixture.write(
            MANIFEST, (self.fixture.root / MANIFEST).read_bytes() + b"\n"
        )
        self.fixture.commit("edit approved manifest on candidate")
        self.assert_denied()

    def test_ranked_meta_and_backlog_deletions_fail(self) -> None:
        for path in (self.fixture.history, META, "code/specs/VER-BACKLOG.d/legacy.md"):
            with self.subTest(path=path):
                temp = tempfile.TemporaryDirectory()
                self.addCleanup(temp.cleanup)
                fixture = GitFixture(Path(temp.name))
                if "BACKLOG.d/" in path:
                    fixture.write(path, "- Historical.\n")
                    fixture.commit("add backlog shard on base")
                    fixture.base = fixture.git("rev-parse", "HEAD").stdout.strip()
                fixture.migration()
                fixture.normalize()
                fixture.remove(path)
                fixture.commit("delete another shard")
                self.assertEqual(fixture.check().returncode, 1)

    def test_bad_body_or_digest_or_duplicate_fails(self) -> None:
        for kind in ("body", "digest", "duplicate", "embedded"):
            with self.subTest(kind=kind):
                temp = tempfile.TemporaryDirectory()
                self.addCleanup(temp.cleanup)
                fixture = GitFixture(Path(temp.name))
                fixture.migration()
                if kind == "body":
                    fixture.normalize("- Changed legacy bridge.\n")
                elif kind == "digest":
                    fixture.normalize(
                        path=fixture.replacement.replace(".md", "-bad.md")
                    )
                else:
                    fixture.normalize()
                    fixture.write(
                        ranked(30, BODY),
                        BODY if kind == "duplicate" else BODY + "More text.\n",
                    )
                    fixture.commit("duplicate body")
                self.assertEqual(fixture.check().returncode, 1)

    def test_missing_intermediate_or_bad_monolith_fails(self) -> None:
        for kind in ("missing", "wrong"):  # both have the right final note
            with self.subTest(kind=kind):
                temp = tempfile.TemporaryDirectory()
                self.addCleanup(temp.cleanup)
                fixture = GitFixture(Path(temp.name))
                fixture.migration(exact=kind != "wrong")
                if kind == "missing":
                    fixture.normalize()
                    # Rebuild history so deletion and replacement occur together.
                    fixture.git("reset", "--soft", fixture.base)
                    fixture.commit("combined non-byte-exact migration")
                else:
                    fixture.normalize()
                self.assertEqual(fixture.check().returncode, 1)

    def test_unregistered_plan_fails(self) -> None:
        self.pass_case()
        self.fixture.write(PLANS, "const plans = [];\n")
        self.fixture.commit("drop plan")
        self.assert_denied()

    def test_approved_base_bytes_and_wrapper_must_match(self) -> None:
        for kind in ("old", "wrapper", "monolith"):
            with self.subTest(kind=kind):
                temp = tempfile.TemporaryDirectory()
                self.addCleanup(temp.cleanup)
                fixture = GitFixture(Path(temp.name))
                if kind == "old":
                    fixture.write(OLD, WRAPPER + "- Different legacy bridge.\n")
                elif kind == "wrapper":
                    fixture.write(OLD, "# Other heading\n\n" + BODY)
                else:
                    fixture.write(DOCUMENT, PREAMBLE + "- Different history.\n")
                fixture.commit("alter pinned base bytes")
                fixture.base = fixture.git("rev-parse", "HEAD").stdout.strip()
                fixture.migration()
                fixture.normalize()
                self.assertEqual(fixture.check().returncode, 1)

    def test_historical_shard_rewrite_after_migration_fails(self) -> None:
        self.pass_case()
        self.fixture.write(self.fixture.history, "- Rewritten history.\n")
        self.fixture.commit("rewrite migrated history")
        self.assert_denied()

    def test_intervening_monolith_edit_cannot_be_discarded(self) -> None:
        self.fixture.write(DOCUMENT, PREAMBLE + "- Intervening edit.\n")
        self.fixture.commit("edit monolith before migration")
        self.pass_case()  # output still reconstructs the original base bytes
        self.assert_denied()

    def test_intervening_legacy_edit_cannot_be_discarded(self) -> None:
        self.fixture.write(OLD, WRAPPER + "- Intervening bridge edit.\n")
        self.fixture.commit("edit old shard before migration")
        self.pass_case()  # final rank still restores the original base body
        self.assert_denied()

    def test_malformed_unselected_approval_fails(self) -> None:
        document = json.loads((self.fixture.root / MANIFEST).read_text())
        bad = dict(document["migrations"][0])
        bad["legacy_path"] = DIRECTORY + "/another.md"
        bad["legacy_sha256"] = 7
        document["migrations"].append(bad)
        self.fixture.write(MANIFEST, json.dumps(document) + "\n")
        self.fixture.commit("malformed base approval")
        self.fixture.base = self.fixture.git("rev-parse", "HEAD").stdout.strip()
        self.pass_case()
        self.assert_denied()

    def test_unlisted_extra_legacy_deletion_fails(self) -> None:
        other = DIRECTORY + "/another-legacy.md"
        self.fixture.write(other, "- Another legacy note.\n")
        self.fixture.commit("add unlisted old note")
        self.fixture.base = self.fixture.git("rev-parse", "HEAD").stdout.strip()
        self.pass_case()
        self.fixture.remove(other)
        self.fixture.commit("remove unlisted note")
        self.assert_denied()

    def test_invalid_utf8_is_a_controlled_rejection(self) -> None:
        self.fixture.remove(OLD)
        self.fixture.remove(DOCUMENT)
        self.fixture.write(self.fixture.history, b"- \xff\n")
        self.fixture.commit("invalid migration bytes")
        self.fixture.normalize()
        result = self.fixture.check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("STOP: invalid UTF-8", result.stderr)

    def test_symlink_replacement_fails(self) -> None:
        self.fixture.migration()
        (self.fixture.root / self.fixture.replacement).symlink_to(BODY)
        self.fixture.commit("symlink replacement")
        self.assert_denied()

    def test_missing_git_ref_fails_closed(self) -> None:
        self.pass_case()
        result = subprocess.run(
            ["python3", "-I", str(VALIDATOR), self.fixture.base, "refs/does-not-exist"],
            cwd=self.fixture.root,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("STOP: git", result.stderr)


if __name__ == "__main__":
    unittest.main()
