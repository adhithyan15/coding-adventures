"""Tests for publish_github_release.py: a recording fake stands in for ``gh``."""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import publish_github_release as pgr

SCRIPT = Path(pgr.__file__)


def done(code: int = 0, out: str = "", err: str = ""):
    return subprocess.CompletedProcess([], code, out, err)


class FakeGh:
    """Records every call and the notes text it was handed."""

    def __init__(self, existing: dict | None = None, fail: str = "") -> None:
        self.existing, self.fail = existing, fail
        self.calls: list[list[str]] = []
        self.notes: list[str] = []

    def __call__(self, args):
        args = list(args)
        self.calls.append(args)
        if "--notes-file" in args:
            path = args[args.index("--notes-file") + 1]
            self.notes.append(Path(path).read_text(encoding="utf-8"))
        if self.fail and args[:2] == ["release", self.fail]:
            return done(1, err="HTTP 500")
        if args[:2] == ["release", "view"]:
            if self.existing is None:
                return done(1, err="release not found\n")
            return done(0, json.dumps(self.existing))
        if args[0] == "api":
            return done(0, "## Generated\n")
        return done(0, "https://example.test/release\n", "a warning\n")

    def verbs(self) -> list[str]:
        return [call[1] if call[0] == "release" else call[0] for call in self.calls]


class PublishTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        for name in ("a.zip", "b.zip", ".hidden.zip"):
            (self.root / name).write_text(name)
        (self.root / "dir.zip").mkdir()
        self.glob = str(self.root / "*.zip")

    def request(self, **changes):
        values = {"repository": "o/r", "tag": "v1", "body": "notes"}
        values["patterns"] = (self.glob,)
        values.update(changes)
        return pgr.ReleaseRequest(**values)

    def run_publish(self, gh: FakeGh, **changes) -> list[str]:
        said: list[str] = []
        pgr.publish(self.request(**changes), gh, said.append)
        return said

    def test_create_attaches_regular_files_including_hidden_ones(self) -> None:
        gh = FakeGh()
        self.run_publish(gh, verify_tag=True)
        self.assertEqual(gh.verbs(), ["view", "create"])
        create = gh.calls[1]
        self.assertEqual(create[2:6], ["v1", "--repo", "o/r", "--verify-tag"])
        self.assertEqual(create[create.index("--title") + 1], "v1")
        names = [Path(part).name for part in create[-3:]]
        self.assertEqual(names, [".hidden.zip", "a.zip", "b.zip"])
        self.assertEqual(gh.notes, ["notes"])
        for flag in ("--draft", "--prerelease", "--generate-notes", "--target"):
            self.assertNotIn(flag, create)

    def test_create_passes_every_requested_flag(self) -> None:
        gh = FakeGh()
        self.run_publish(
            gh,
            draft=True,
            prerelease=True,
            generate_notes=True,
            target="abc",
            name="Title",
        )
        create = gh.calls[1]
        for flag in ("--draft", "--prerelease", "--generate-notes"):
            self.assertIn(flag, create)
        self.assertEqual(create[create.index("--target") + 1], "abc")
        self.assertEqual(create[create.index("--title") + 1], "Title")
        self.assertNotIn("--verify-tag", create)

    def test_rerun_updates_clobbers_and_never_redrafts(self) -> None:
        gh = FakeGh({"body": "old", "isDraft": False, "name": "Kept"})
        self.run_publish(gh, draft=True, prerelease=True)
        self.assertEqual(gh.verbs(), ["view", "edit", "upload"])
        edit, upload = gh.calls[1], gh.calls[2]
        self.assertEqual(edit[edit.index("--title") + 1], "Kept")
        self.assertIn("--prerelease", edit)
        self.assertNotIn("--draft", edit)
        self.assertIn("--clobber", upload)

    def test_rerun_publishes_a_leftover_draft_after_uploading(self) -> None:
        gh = FakeGh({"isDraft": True, "body": "old"})
        self.run_publish(gh, verify_tag=True, body="")
        self.assertEqual(gh.verbs(), ["view", "edit", "upload", "edit"])
        self.assertIn("--draft=false", gh.calls[-1])
        self.assertIn("--verify-tag", gh.calls[-1])
        self.assertEqual(gh.notes, ["old"])

    def test_rerun_regenerates_notes_after_ours(self) -> None:
        gh = FakeGh({"isDraft": False, "body": "stale", "targetCommitish": "abc"})
        self.run_publish(gh, generate_notes=True, target="abc")
        self.assertEqual(gh.verbs(), ["view", "api", "edit", "upload"])
        self.assertEqual(gh.notes, ["notes\n\n## Generated"])
        self.assertNotIn("--target", gh.calls[2])

    def test_published_immutable_release_is_refused_before_any_change(self) -> None:
        gh = FakeGh({"isDraft": False, "isImmutable": True, "body": "old"})
        with self.assertRaisesRegex(pgr.ReleaseError, "immutable"):
            self.run_publish(gh)
        self.assertEqual(gh.verbs(), ["view"])
        self.assertIn("isImmutable", gh.calls[0][-1])

    def test_an_immutable_repository_draft_can_still_be_finished(self) -> None:
        gh = FakeGh({"isDraft": True, "isImmutable": True})
        self.run_publish(gh)
        self.assertEqual(gh.verbs(), ["view", "edit", "upload", "edit"])

    def test_gh_output_and_warnings_reach_the_log(self) -> None:
        said = self.run_publish(FakeGh())
        self.assertIn("https://example.test/release", said)
        self.assertIn("a warning", said)
        said = self.run_publish(FakeGh({"isDraft": False}), generate_notes=True)
        self.assertNotIn("## Generated", said)

    def test_unmatched_pattern_warns_or_fails_before_any_gh_call(self) -> None:
        missing = str(self.root / "*.deb")
        gh = FakeGh()
        said = self.run_publish(gh, patterns=(missing, self.glob))
        self.assertIn("::warning::", said[0])
        gh = FakeGh()
        with self.assertRaisesRegex(pgr.ReleaseError, "matches no file"):
            self.run_publish(gh, patterns=(missing,), fail_on_unmatched=True)
        self.assertEqual(gh.calls, [])

    def test_unsafe_or_colliding_inputs_are_refused(self) -> None:
        other = self.root / "sub"
        other.mkdir()
        (other / "a.zip").write_text("x")
        (other / "c#d").write_text("x")
        for changes, message in (
            ({"tag": "--delete"}, "invalid"),
            ({"tag": ""}, "invalid"),
            ({"repository": ""}, "invalid"),
            ({"patterns": (self.glob, str(other / "a.zip"))}, "same asset"),
            ({"patterns": (str(other / "c*"),)}, "unsupported"),
        ):
            gh = FakeGh()
            with self.subTest(changes=changes):
                with self.assertRaisesRegex(pgr.ReleaseError, message):
                    self.run_publish(gh, **changes)
                self.assertEqual(gh.calls, [])

    def test_lookup_error_is_not_treated_as_missing(self) -> None:
        gh = FakeGh(fail="view")
        with self.assertRaisesRegex(pgr.ReleaseError, "cannot look up"):
            self.run_publish(gh)
        self.assertEqual(gh.verbs(), ["view"])

    def test_a_failed_command_stops_the_publication(self) -> None:
        gh = FakeGh({"isDraft": True}, fail="upload")
        with self.assertRaisesRegex(pgr.ReleaseError, "upload failed"):
            self.run_publish(gh)
        self.assertEqual(gh.verbs(), ["view", "edit", "upload"])

    def test_request_reads_untrusted_text_from_the_environment(self) -> None:
        env = {
            "GITHUB_REPOSITORY": "o/r",
            "RELEASE_TAG": "v1",
            "RELEASE_BODY": "  $(id) `x`\n",
        }
        request = pgr.request_from(["--verify-tag", "x/*"], env)
        self.assertEqual(request.body, "$(id) `x`")
        self.assertEqual(request.patterns, ("x/*",))
        self.assertTrue(request.verify_tag)
        self.assertFalse(request.draft)

    def test_cli_fails_with_a_message_without_a_tag(self) -> None:
        result = subprocess.run(
            [sys.executable, str(SCRIPT)],
            env={"PATH": "/nonexistent"},
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn("Release publication failed", result.stderr)


if __name__ == "__main__":
    unittest.main()
