"""Executable contract for replay-safe book publication (HL00)."""

from __future__ import annotations

import hashlib
import importlib
import itertools
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))
publication = importlib.import_module("check_human_language_book_publication")

OLDER = "1" * 40
NEWER = "2" * 40


def book_job(source: str, name: str) -> str:
    """Read one literal Books job; this is not a general YAML interpreter."""
    matches = list(re.finditer(rf"^  {re.escape(name)}:\n", source, re.MULTILINE))
    if len(matches) != 1:
        raise ValueError(f"expected one Books job {name}")
    tail = source[matches[0].end() :]
    next_job = re.search(r"^  [\w-]+:\n", tail, re.MULTILINE)
    return tail[: next_job.start()] if next_job else tail


def book_steps(job: str) -> list[tuple[str, str]]:
    """Take named step blocks at the actual job-step indentation."""
    starts = list(re.finditer(r"^      - name: (.+)\n", job, re.MULTILINE))
    if len(starts) != len(re.findall(r"^      - ", job, re.MULTILINE)):
        raise ValueError("Books contract requires explicitly named steps")
    if len({match[1] for match in starts}) != len(starts):
        raise ValueError("duplicate Books step name")
    return [
        (
            match[1],
            job[
                match.end() : starts[i + 1].start() if i + 1 < len(starts) else len(job)
            ],
        )
        for i, match in enumerate(starts)
    ]


def book_field(block: str, key: str, indent: int) -> str | None:
    """Read a scalar or a literal/folded body, rejecting duplicate fields."""
    matches = list(
        re.finditer(rf"^{' ' * indent}{re.escape(key)}: (.*)$", block, re.MULTILINE)
    )
    if not matches:
        return None
    if len(matches) != 1:
        raise ValueError(f"duplicate Books field {key}")
    match = matches[0]
    if match[1] not in ("|", ">-"):
        return match[1]
    lines = []
    for line in block[match.end() + 1 :].splitlines():
        if line.strip() and not line.startswith(" " * (indent + 2)):
            break
        lines.append(line[indent + 2 :])
    return ("\n".join(lines) + "\n") if match[1] == "|" else " ".join(lines).strip()


def book_shell(
    step: str, values: dict[str, str | None]
) -> subprocess.CompletedProcess[str]:
    script = book_field(step, "run", 8)
    if script is None:
        raise ValueError("Books step lost its executable shell")
    environment = dict(os.environ)
    for key, value in values.items():
        if value is None:
            environment.pop(key, None)
        else:
            environment[key] = value
    return subprocess.run(
        ["bash", "--noprofile", "--norc", "-c", script],
        env=environment,
        capture_output=True,
        text=True,
        check=False,
    )


class PublicationDecisionTests(unittest.TestCase):
    def test_older_run_cannot_replace_newer_pages(self) -> None:
        with self.assertRaisesRegex(publication.PublicationError, "older"):
            publication.pages_should_publish(OLDER, NEWER, "behind")

    def test_divergent_run_cannot_replace_pages(self) -> None:
        with self.assertRaisesRegex(publication.PublicationError, "diverged"):
            publication.pages_should_publish(OLDER, NEWER, "diverged")

    def test_same_source_replay_leaves_pages_alone(self) -> None:
        self.assertFalse(publication.pages_should_publish(NEWER, NEWER, None))
        self.assertTrue(publication.pages_should_publish(NEWER, OLDER, "ahead"))
        self.assertTrue(publication.pages_should_publish(NEWER, None, None))

    def test_pages_source_message_must_be_unambiguous(self) -> None:
        self.assertEqual(publication.parse_pages_source("deploy: " + NEWER), NEWER)
        with self.assertRaises(publication.PublicationError):
            publication.parse_pages_source("deploy: unknown")

    def test_pages_lookup_tracks_any_book_file_not_shared_branch_tip(self) -> None:
        class Reader(publication.GitHubReader):
            def get(self, path: str, *, missing_ok: bool = False) -> object:
                query = parse_qs(urlsplit(path).query)
                self.assert_path = query["path"]
                return [{"commit": {"message": "deploy: " + NEWER}}]

        reader = Reader("owner/repo", "read-token")
        self.assertEqual(reader.pages_source(), NEWER)
        self.assertEqual(reader.assert_path, ["human-languages/books"])

    def test_release_tag_stays_stable_across_attempt_dates(self) -> None:
        tag = "human-languages-v2026.10.26.12125"
        releases = [{"tag_name": tag}]
        self.assertEqual(
            publication.select_release_tag(releases, 12125, "2026.11.01"), tag
        )
        self.assertEqual(
            publication.select_release_tag([], 12126, "2026.10.26"),
            "human-languages-v2026.10.26.12126",
        )

    def test_run_creation_date_survives_midnight_and_checks_identity(self) -> None:
        class Reader(publication.GitHubReader):
            def get(self, path: str, *, missing_ok: bool = False) -> object:
                self.path = path
                return {
                    "head_sha": NEWER,
                    "run_number": 12126,
                    "created_at": "2026-10-25T23:59:00Z",
                }

        reader = Reader("owner/repo", "read-token")
        self.assertEqual(reader.run_date(42, 12126, NEWER), "2026.10.25")
        self.assertEqual(reader.path, "actions/runs/42")
        with self.assertRaisesRegex(publication.PublicationError, "identity"):
            reader.run_date(42, 12127, NEWER)

    def test_tag_target_peels_annotated_tags(self) -> None:
        class Reader(publication.GitHubReader):
            def get(self, path: str, *, missing_ok: bool = False) -> object:
                if path.startswith("git/ref/tags/"):
                    return {"object": {"type": "tag", "sha": OLDER}}
                self.path = path
                return {"object": {"type": "commit", "sha": NEWER}}

        reader = Reader("owner/repo", "read-token")
        self.assertEqual(reader.tag_target("human-languages-v2026.10.25.12126"), NEWER)
        self.assertEqual(reader.path, f"git/tags/{OLDER}")

    def test_exact_immutable_release_replay_skips_upload(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            pdf = Path(directory) / "punjabi.pdf"
            payload = b"%PDF-known-bytes"
            pdf.write_bytes(payload)
            tag = "human-languages-v2026.10.26.12125"
            release = {
                "tag_name": tag,
                "target_commitish": NEWER,
                "immutable": True,
                "assets": [
                    {
                        "name": pdf.name,
                        "size": len(payload),
                        "state": "uploaded",
                        "digest": "sha256:" + hashlib.sha256(payload).hexdigest(),
                    }
                ],
            }
            self.assertFalse(
                publication.release_should_create(release, tag, NEWER, [pdf], NEWER)
            )

            release["assets"][0]["digest"] = "sha256:" + "0" * 64
            with self.assertRaisesRegex(publication.PublicationError, "digest"):
                publication.release_should_create(release, tag, NEWER, [pdf], NEWER)

            with self.assertRaisesRegex(publication.PublicationError, "tag ref"):
                publication.release_should_create(release, tag, NEWER, [pdf], OLDER)

    def test_rerun_accepts_a_release_made_from_an_existing_tag(self) -> None:
        """--verify-tag leaves target_commitish as "main"; the tag ref decides."""
        with tempfile.TemporaryDirectory() as directory:
            pdf = Path(directory) / "punjabi.pdf"
            payload = b"%PDF-known-bytes"
            pdf.write_bytes(payload)
            tag = "human-languages-v2026.10.26.12125"
            release = {
                "tag_name": tag,
                "target_commitish": "main",
                "immutable": True,
                "assets": [
                    {
                        "name": pdf.name,
                        "size": len(payload),
                        "state": "uploaded",
                        "digest": "sha256:" + hashlib.sha256(payload).hexdigest(),
                    }
                ],
            }
            self.assertFalse(
                publication.release_should_create(release, tag, NEWER, [pdf], NEWER)
            )
            for elsewhere in (OLDER, None):
                with self.assertRaisesRegex(publication.PublicationError, "tag ref"):
                    publication.release_should_create(
                        release, tag, NEWER, [pdf], elsewhere
                    )

    def test_release_target_or_asset_set_mismatch_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            pdf = Path(directory) / "punjabi.pdf"
            pdf.write_bytes(b"%PDF-test")
            tag = "human-languages-v2026.10.26.12125"
            release = {
                "tag_name": tag,
                "target_commitish": OLDER,
                "immutable": True,
                "assets": [],
            }
            with self.assertRaisesRegex(publication.PublicationError, "tag ref"):
                publication.release_should_create(release, tag, NEWER, [pdf], OLDER)
            with self.assertRaisesRegex(publication.PublicationError, "asset"):
                publication.release_should_create(release, tag, NEWER, [pdf], NEWER)
            with self.assertRaisesRegex(
                publication.PublicationError, "without a release"
            ):
                publication.release_should_create(None, tag, NEWER, [pdf], OLDER)
            self.assertTrue(
                publication.release_should_create(None, tag, NEWER, [pdf], None)
            )

    def test_write_token_job_runs_only_the_pages_publisher(self) -> None:
        workflow = (
            SCRIPTS_DIR.parents[1] / ".github/workflows/human-languages-books.yml"
        ).read_text(encoding="utf-8")
        preflight = workflow.split("\n  publication_preflight:", 1)[1].split(
            "\n  publish:", 1
        )[0]
        publish = workflow.split("\n  publish:", 1)[1].split("\n  books-gate:", 1)[0]
        preflight_code = "\n".join(
            line for line in preflight.splitlines() if not line.lstrip().startswith("#")
        )
        self.assertIn("contents: read", preflight)
        self.assertIn("actions: read", preflight)
        self.assertNotIn("contents: write", preflight_code)
        self.assertIn("contents: write", publish)
        # One checkout, for the Pages publisher alone: only code/scripts, no
        # credentials, and before the download it would otherwise wipe.
        self.assertEqual(publish.count("uses: actions/checkout@"), 1)
        checkout = publish.split("- name: Checkout the Pages publisher", 1)[1]
        checkout = checkout.split("- name: ", 1)[0]
        for setting in (
            "persist-credentials: false",
            "sparse-checkout: code/scripts\n",
        ):
            self.assertIn(setting, checkout)
        self.assertNotIn("path:", checkout)
        self.assertLess(
            publish.index("- name: Checkout the Pages publisher"),
            publish.index("- name: Download the publication bundle"),
        )
        publish_code = "\n".join(
            line for line in publish.splitlines() if not line.lstrip().startswith("#")
        )
        self.assertEqual(
            re.findall(r"[\w./-]+\.(?:py|sh)\b", publish_code),
            ["code/scripts/deploy_gh_pages.py"],
        )
        # The release is made by the preinstalled gh, create-only: never a
        # third-party action, and never an overwrite of an existing release.
        self.assertIn('gh release create "$RELEASE_TAG"', publish)
        # The tag is made first, atomically; gh may only use it, because it
        # silently ignores --target when the tag already exists.
        self.assertIn('gh api --method POST "repos/$REPOSITORY/git/refs"', publish_code)
        self.assertIn("--verify-tag", publish_code)
        self.assertNotIn("--target", publish_code)
        for overwrite in ("--clobber", "gh release upload", "gh release edit"):
            self.assertNotIn(overwrite, publish)
        self.assertIn("publication_preflight", publish)
        self.assertLess(
            publish.index("- name: Publish GitHub Release"),
            publish.index("- name: Publish books to GitHub Pages"),
        )
        self.assertIn("test_human_language_book_publication.py' -v", workflow)


class BooksRequiredGateTests(unittest.TestCase):
    """Execute owned shell; local condition models are not hosted evidence."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.source = (
            SCRIPTS_DIR.parents[1] / ".github/workflows/human-languages-books.yml"
        ).read_text(encoding="utf-8")
        cls.detect = book_job(cls.source, "detect")
        cls.gate = book_job(cls.source, "books-gate")
        cls.detect_steps = book_steps(cls.detect)
        cls.gate_steps = book_steps(cls.gate)
        cls.validator = dict(cls.detect_steps)["Validate canonical book change output"]
        cls.verifier = dict(cls.gate_steps)["Verify the required book work succeeded"]
        cls.guard = dict(cls.gate_steps)[
            "Reject cancellation or missing book verification"
        ]

    def test_producer_binding_and_mandatory_validator(self) -> None:
        self.assertEqual(
            book_field(self.detect, "books", 6), "${{ steps.changes.outputs.books }}"
        )
        self.assertEqual(
            book_field(self.validator, "BOOKS_RELEVANT", 10),
            "${{ steps.changes.outputs.books }}",
        )
        self.assertEqual(
            self.detect_steps[-1][0], "Validate canonical book change output"
        )
        self.assertEqual(book_field(self.validator, "shell", 8), "bash")
        self.assertIsNone(book_field(self.validator, "if", 8))
        self.assertNotIn("continue-on-error:", self.detect)
        self.assertNotIn("${{", book_field(self.validator, "run", 8))

    def test_exact_job_and_final_guard_contract(self) -> None:
        self.assertEqual(
            book_field(self.gate, "name", 4),
            "${{ github.event_name == 'pull_request' && 'Human Languages Books gate' || 'Human Languages Books push gate' }}",
        )
        self.assertEqual(
            book_field(self.gate, "needs", 4),
            "[detect, build, bash_compat, windows_shard_boundary]",
        )
        self.assertEqual(book_field(self.gate, "runs-on", 4), "ubuntu-latest")
        self.assertEqual(
            " ".join(book_field(self.gate, "if", 4).split()),
            "always()",
        )
        self.assertEqual(
            [name for name, _ in self.gate_steps],
            [
                "Verify the required book work succeeded",
                "Reject cancellation or missing book verification",
            ],
        )
        self.assertEqual(book_field(self.verifier, "id", 8), "verify")
        self.assertEqual(book_field(self.verifier, "if", 8), "always()")
        self.assertEqual(
            book_field(self.guard, "if", 8),
            "${{ always() && (cancelled() || steps.verify.outcome != 'success') }}",
        )
        self.assertEqual(book_field(self.guard, "run", 8), "exit 1")
        self.assertNotIn("continue-on-error:", self.gate)
        for key, reference in {
            "DETECT_RESULT": "needs.detect.result",
            "BOOKS_RELEVANT": "needs.detect.outputs.books",
            "BUILD_RESULT": "needs.build.result",
            "BASH_COMPAT_RESULT": "needs.bash_compat.result",
            "WINDOWS_SHARD_RESULT": "needs.windows_shard_boundary.result",
        }.items():
            self.assertEqual(
                book_field(self.verifier, key, 10), "${{ " + reference + " }}"
            )

    def test_extracted_validator_rejects_noncanonical_producer(self) -> None:
        for value in (
            "true",
            "false",
            None,
            "",
            "TRUE",
            "FALSE",
            "False",
            " true",
            "false ",
            "false\n",
            "0",
            "1",
            "${{ false }}",
            "$(exit 0)",
        ):
            with self.subTest(value=value):
                result = book_shell(self.validator, {"BOOKS_RELEVANT": value})
                self.assertEqual(
                    result.returncode == 0,
                    value in ("true", "false"),
                    result.stdout + result.stderr,
                )

    def test_field_reader_refuses_hidden_or_duplicate_verdicts(self) -> None:
        for source in (
            self.gate + "      - run: exit 0\n",
            self.gate
            + "      - name: Reject cancellation or missing book verification\n        run: exit 0\n",
        ):
            with self.assertRaises(ValueError):
                book_steps(source)
        with self.assertRaises(ValueError):
            book_field(self.verifier + "        id: other\n", "id", 8)
        with self.assertRaises(ValueError):
            book_job(self.source, "absent")
        with self.assertRaises(ValueError):
            book_job(self.source + "\n  books-gate:\n", "books-gate")

    def test_real_verifier_accepts_only_complete_tuples(self) -> None:
        # Mutate each field of both accepted tuples. This executes the actual
        # workflow Bash, including missing/unknown/cancelled worker results.
        keys = (
            "DETECT_RESULT",
            "BOOKS_RELEVANT",
            "BUILD_RESULT",
            "BASH_COMPAT_RESULT",
            "WINDOWS_SHARD_RESULT",
        )
        cases = set()
        for base in (
            ("success", "true", "success", "success", "success"),
            ("success", "false", "skipped", "skipped", "skipped"),
        ):
            for index in range(len(keys)):
                values = (
                    ("true", "false", "", "FALSE", "false ")
                    if index == 1
                    else ("success", "failure", "cancelled", "skipped", "", "unknown")
                )
                for value in values:
                    changed = list(base)
                    changed[index] = value
                    cases.add(tuple(changed))
        for values in sorted(cases):
            with self.subTest(values=values):
                accepted = values in (
                    ("success", "true", "success", "success", "success"),
                    ("success", "false", "skipped", "skipped", "skipped"),
                )
                result = book_shell(self.verifier, dict(zip(keys, values)))
                self.assertEqual(
                    result.returncode == 0, accepted, result.stdout + result.stderr
                )

    def test_omitted_transport_fails_despite_successful_producer(self) -> None:
        for producer in ("true", "false"):
            self.assertEqual(
                book_shell(self.validator, {"BOOKS_RELEVANT": producer}).returncode, 0
            )
            for workers in (("success",) * 3, ("skipped",) * 3):
                values = dict(
                    zip(
                        (
                            "DETECT_RESULT",
                            "BOOKS_RELEVANT",
                            "BUILD_RESULT",
                            "BASH_COMPAT_RESULT",
                            "WINDOWS_SHARD_RESULT",
                        ),
                        ("success", "", *workers),
                    )
                )
                self.assertNotEqual(book_shell(self.verifier, values).returncode, 0)

    def test_final_guard_rejects_cancellation_and_every_incomplete_verifier(
        self,
    ) -> None:
        for cancelled, outcome in itertools.product(
            (False, True), ("success", "failure", "cancelled", "skipped", "", "unknown")
        ):
            # Pinned supported step-if expression is evaluated only here as a
            # local model. No env status-function witness is added to YAML.
            must_refuse = cancelled or outcome.casefold() != "success"
            if must_refuse:
                self.assertNotEqual(book_shell(self.guard, {}).returncode, 0)
            else:
                self.assertEqual((cancelled, outcome), (False, "success"))
        self.assertNotIn(
            "cancelled()",
            "\n".join(
                line for line in self.gate.splitlines() if line.startswith("          ")
            ),
        )

    def test_macos_bash_half_runs_daily_with_the_required_jobs_steps(self) -> None:
        # The macOS half of the compile-driver check moved out of the required
        # pull-request gate into a daily workflow. Its steps must be the gate's
        # steps, byte for byte, so the two halves test the same thing.
        daily = (
            SCRIPTS_DIR.parents[1] / ".github/workflows/human-languages-books-macos.yml"
        ).read_text(encoding="utf-8")
        job = book_job(daily, "bash_compat_macos")
        self.assertEqual(book_field(job, "runs-on", 4), "macos-latest")
        def steps(block: str) -> str:
            # The step list ends at the first line that is not indented as a
            # step (a blank line or the next job's leading comment).
            body = block.split("    steps:\n", 1)[1].splitlines()
            kept = list(itertools.takewhile(lambda line: line.startswith("      "), body))
            self.assertTrue(kept)
            return "\n".join(kept)

        self.assertEqual(steps(job), steps(book_job(self.source, "bash_compat")))
        # Daily and on demand only: never on a pull request or a push.
        on = daily.split("\non:\n", 1)[1].split("\n\n", 1)[0]
        self.assertEqual(
            on, "  schedule:\n    - cron: '41 4 * * *'\n  workflow_dispatch:"
        )
        for trigger in ("pull_request", "push:"):
            self.assertNotIn(trigger, on)

    def test_worker_selection_and_test_module_stay_selected(self) -> None:
        for name in ("build", "bash_compat", "windows_shard_boundary"):
            worker = book_job(self.source, name)
            self.assertEqual(book_field(worker, "needs", 4), "detect")
            condition = book_field(worker, "if", 4)
            self.assertIn(
                condition,
                (
                    "needs.detect.outputs.books == 'true'",
                    "${{ needs.detect.outputs.books == 'true' }}",
                ),
            )
        self.assertEqual(
            book_field(book_job(self.source, "build"), "runs-on", 4), "ubuntu-latest"
        )
        self.assertEqual(
            book_field(book_job(self.source, "windows_shard_boundary"), "runs-on", 4),
            "windows-latest",
        )
        bash = book_job(self.source, "bash_compat")
        # The required gate never waits on a hosted macOS runner; the macOS
        # half runs daily in its own workflow (checked below).
        self.assertIn("        os: [ubuntu-latest]\n", bash)
        self.assertNotIn("macos", bash.split("    steps:\n", 1)[0])
        self.assertIn("      fail-fast: false", bash)
        # Keep the already-selected file in both detector path lists and its
        # actual build unittest invocation, without another discovery registry.
        self.assertIn(
            '- "code/scripts/tests/test_human_language_book_publication.py"',
            self.source,
        )
        self.assertIn(
            "            code/scripts/tests/test_human_language_book_publication.py \\",
            self.detect,
        )
        self.assertIn(
            "-p 'test_human_language_book_publication.py' -v",
            book_job(self.source, "build"),
        )


if __name__ == "__main__":
    unittest.main()
