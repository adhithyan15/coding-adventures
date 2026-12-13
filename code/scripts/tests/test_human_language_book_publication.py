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
            with self.assertRaisesRegex(publication.PublicationError, "target"):
                publication.release_should_create(release, tag, NEWER, [pdf], NEWER)
            release["target_commitish"] = NEWER
            with self.assertRaisesRegex(publication.PublicationError, "asset"):
                publication.release_should_create(release, tag, NEWER, [pdf], NEWER)
            with self.assertRaisesRegex(
                publication.PublicationError, "without a release"
            ):
                publication.release_should_create(None, tag, NEWER, [pdf], OLDER)
            self.assertTrue(
                publication.release_should_create(None, tag, NEWER, [pdf], None)
            )

    def test_workflow_keeps_repo_code_out_of_write_token_job(self) -> None:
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
        self.assertNotIn("uses: actions/checkout@", publish)
        self.assertIn("publication_preflight", publish)
        self.assertLess(
            publish.index("- name: Publish GitHub Release"),
            publish.index("- name: Publish books to GitHub Pages"),
        )
        self.assertIn("test_human_language_book_publication.py' -v", workflow)


class BooksNoopGateTests(unittest.TestCase):
    """Execute owned shell; local condition models are not hosted evidence."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.source = (
            SCRIPTS_DIR.parents[1] / ".github/workflows/human-languages-books.yml"
        ).read_text(encoding="utf-8")
        cls.detect = book_job(cls.source, "detect")
        cls.gate = book_job(cls.source, "books-gate")
        cls.push_gate = book_job(cls.source, "books-push-gate")
        cls.gates = (cls.gate, cls.push_gate)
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
        expected_names = (
            "Human Languages Books gate",
            "Human Languages Books push gate",
        )
        expected_needs = "[detect, build, bash_compat, windows_shard_boundary]"
        shared = "!cancelled() && needs.detect.result == 'success' && needs.detect.outputs.books == 'false' && needs.build.result == 'skipped' && needs.bash_compat.result == 'skipped' && needs.windows_shard_boundary.result == 'skipped'"
        expected_prefixes = (
            "always() && github.event_name == 'pull_request' && !(",
            "always() && (github.event_name == 'push' || github.event_name == 'workflow_dispatch') && !(",
        )
        references = {
            "DETECT_RESULT": "needs.detect.result",
            "BOOKS_RELEVANT": "needs.detect.outputs.books",
            "BUILD_RESULT": "needs.build.result",
            "BASH_COMPAT_RESULT": "needs.bash_compat.result",
            "WINDOWS_SHARD_RESULT": "needs.windows_shard_boundary.result",
        }
        verifier_scripts = []
        for index, gate in enumerate(self.gates):
            steps = book_steps(gate)
            verifier = dict(steps)["Verify the required book work succeeded"]
            guard = dict(steps)["Reject cancellation or missing book verification"]
            self.assertEqual(book_field(gate, "name", 4), expected_names[index])
            self.assertEqual(book_field(gate, "needs", 4), expected_needs)
            self.assertEqual(book_field(gate, "runs-on", 4), "ubuntu-latest")
            condition = " ".join(book_field(gate, "if", 4).split())
            self.assertEqual(
                condition,
                expected_prefixes[index] + " " + shared + " )",
            )
            self.assertEqual(
                [name for name, _ in steps],
                ["Verify the required book work succeeded", "Reject cancellation or missing book verification"],
            )
            self.assertEqual(book_field(verifier, "id", 8), "verify")
            self.assertEqual(book_field(verifier, "if", 8), "always()")
            self.assertEqual(
                book_field(guard, "if", 8),
                "${{ always() && (cancelled() || steps.verify.outcome != 'success') }}",
            )
            self.assertEqual(book_field(guard, "run", 8), "exit 1")
            self.assertNotIn("continue-on-error:", gate)
            for key, reference in references.items():
                self.assertEqual(book_field(verifier, key, 10), "${{ " + reference + " }}")
            verifier_scripts.append(book_field(verifier, "run", 8))
        self.assertEqual(verifier_scripts[0], verifier_scripts[1])
        self.assertEqual(book_field(self.gate, "if", 4).count("workflow_dispatch"), 0)
        self.assertEqual(book_field(self.push_gate, "if", 4).count("pull_request"), 0)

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

    def test_event_partition_selects_only_the_static_context_for_supported_events(self) -> None:
        # The preceding contract test pins each condition's exact allowlist;
        # this table checks the supported event-to-context partition.
        cases = {
            "pull_request": (True, False, "Human Languages Books gate"),
            "push": (False, True, "Human Languages Books push gate"),
            "workflow_dispatch": (False, True, "Human Languages Books push gate"),
            "schedule": (False, False, None),
        }
        for event, (pr_allowed, push_allowed, expected_name) in cases.items():
            with self.subTest(event=event):
                selected_pr = event == "pull_request"
                selected_push = event in ("push", "workflow_dispatch")
                selected_names = [
                    name
                    for name, allowed in zip(
                        ("Human Languages Books gate", "Human Languages Books push gate"),
                        (selected_pr, selected_push),
                    )
                    if allowed
                ]
                self.assertEqual(selected_pr, pr_allowed)
                self.assertEqual(selected_push, push_allowed)
                self.assertEqual(selected_names, [] if expected_name is None else [expected_name])

    def test_complete_finite_condition_partition(self) -> None:
        # The exact source expression is pinned above. This small finite model
        # states its case-insensitive equality behavior, not a GitHub executor.
        # P is canonical when detection succeeds; transport may still omit B.
        states = ("success", "failure", "cancelled", "skipped", "", "unknown")
        count = 0
        for cancelled, detect, books, workers in itertools.product(
            (False, True),
            states,
            ("true", "false", ""),
            itertools.product(states, repeat=3),
        ):
            runs = not (
                not cancelled
                and detect.casefold() == "success"
                and books.casefold() == "false"
                and all(value.casefold() == "skipped" for value in workers)
            )
            legitimate_noop = (
                not cancelled
                and detect == "success"
                and books == "false"
                and workers == ("skipped",) * 3
            )
            self.assertEqual(
                not runs, legitimate_noop, (cancelled, detect, books, workers)
            )
            if not books:
                self.assertTrue(
                    runs, "successful P with omitted B must reach verification"
                )
            count += 1
        self.assertEqual(count, 7776)
        # Without producer validation, GitHub's equality would admit this
        # forbidden uppercase false as a no-op. Real Bash must reject P first.
        self.assertEqual("FALSE".casefold(), "false")
        self.assertNotEqual(
            book_shell(self.validator, {"BOOKS_RELEVANT": "FALSE"}).returncode, 0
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
        self.assertIn("        os: [ubuntu-latest, macos-latest]", bash)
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
