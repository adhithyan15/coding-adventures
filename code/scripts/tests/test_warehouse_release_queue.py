"""Exercise the warehouse planner against real Git graphs and a fake GitHub API."""

from __future__ import annotations

import json
import argparse
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from datetime import UTC, datetime, timedelta
from io import StringIO
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import warehouse_release_queue as queue

NOW = datetime(2026, 12, 29, 20, 15, tzinfo=UTC)
STAMP = "2026-12-29T02:43:00Z"
SHA = "1" * 40


def comment(number, body, *, when=STAMP, owner="OWNER"):
    return {"id": number, "created_at": when, "body": body, "author_association": owner}


def request(number, branch, head, *, who="Alice", after="none", when=STAMP, review=None):
    line = review if review is not None else f"SECURITY REVIEW PASSED at {head}"
    return comment(
        number,
        f"queue-request v1\nrequester: {who}\nbranch: {branch}\nhead: {head}\n"
        f"after: {after}\nreview: {line}\ntitle: Update {branch}\nbody:\nReviewed.",
        when=when,
    )


class Parsing(unittest.TestCase):
    def test_runner_families_collapse_versions_and_reject_custom_labels(self):
        for label, family in (
            ("ubuntu-latest", "ubuntu"), ("ubuntu-24.04", "ubuntu"),
            ("windows-2022", "windows"), ("windows-latest", "windows"),
            ("macos-14", "macos"), ("macos-latest", "macos"),
            ("self-hosted", None), ("ubuntu-custom", None), ("linux", None),
        ):
            with self.subTest(label=label):
                self.assertEqual(queue.runner_family(label), family)

    def test_runner_footprints_are_exact_and_use_known_families_only(self):
        main = "2" * 40
        proof = queue.parse_runner_footprint(f"work/candidate@{SHA}@{main}=ubuntu,windows")
        self.assertEqual((proof.branch, proof.head, proof.main), ("work/candidate", SHA, main))
        self.assertEqual(proof.families, frozenset({"ubuntu", "windows"}))
        for value in (
            f"work/candidate@{SHA}=ubuntu", f"work/candidate@{SHA}@{main}=self-hosted",
            f"work/candidate@{SHA}@{main}=ubuntu,",
        ):
            with self.subTest(value=value), self.assertRaises(argparse.ArgumentTypeError):
                queue.parse_runner_footprint(value)

    def test_review_verdict_must_be_bound_to_the_full_requested_sha(self):
        stale = "2" * 40
        for verdict, passed in (
            (f"SECURITY REVIEW PASSED at {SHA} — no vulnerabilities found.", True),
            (f"SECURITY REVIEW PASSED at this head ({SHA})", True),
            (f"SECURITY REVIEW PASSED at {stale} (next head {SHA})", False),
            (f"SECURITY REVIEW PASSED at {SHA[:12]}", False),
            ("SECURITY REVIEW PASSED at this heading", False),
            (f"Old verdict: SECURITY REVIEW PASSED at {SHA}", False),
        ):
            with self.subTest(verdict=verdict):
                entry = queue.read_queue([request(1, "work/alpha", SHA, review=verdict)], NOW)
                self.assertEqual(entry.requests["work/alpha"].reviewed(), passed)

    def test_owner_replacement_and_withdrawal(self):
        revised = "2" * 40
        later = "2026-12-29T19:09:05Z"
        stale = request(1, "work/alpha", SHA)
        early = queue.read_queue([
            stale,
            request(2, "work/alpha", revised, when=later),
            comment(3, "queue-withdraw v1\nbranch: work/alpha\nrequester: Alice", owner="NONE"),
            comment(4, "queue-withdraw v1\nbranch: work/alpha\nrequester: Bob"),
        ], NOW)
        entry = early.requests["work/alpha"]
        self.assertEqual((entry.head, entry.first, entry.comment), (revised, STAMP, 2))
        self.assertEqual(early.previous_heads["work/alpha"], {SHA, revised})
        withdrawn = queue.read_queue([
            stale, comment(5, "queue-withdraw v1\nbranch: work/alpha\nrequester: Alice"),
            request(6, "work/alpha", revised, when=later),
        ], NOW)
        self.assertEqual(withdrawn.requests["work/alpha"].first, later)

    def test_non_owner_requests_and_note_text_cannot_spend_a_slot(self):
        outside = request(1, "work/alpha", SHA)
        outside["author_association"] = "CONTRIBUTOR"
        state = queue.read_queue([
            outside, request(2, "work/../bad", SHA),
            comment(0, "A plain discussion comment"),
            comment(3, "coordinator-note v1\n\nReleased: work/today is now #38", owner="NONE"),
            comment(4, "coordinator-note v1\n\nReleased: work/old is now #37"),
            comment(5, "coordinator-note v1\n\nMerged: #37", when="2026-12-29T20:01:00Z"),
        ], NOW)
        self.assertFalse(state.requests)
        self.assertFalse(state.slot_used)
        self.assertEqual(state.releases, {"work/old": 37})

    def test_release_slots_reset_on_utc_twenty_minute_boundaries(self):
        cases = (
            ("2026-12-29T19:59:59Z", datetime(2026, 12, 29, 20, 0, tzinfo=UTC), False),
            ("2026-12-29T20:00:00Z", datetime(2026, 12, 29, 20, 19, 59, tzinfo=UTC), True),
            ("2026-12-29T20:19:59Z", datetime(2026, 12, 29, 20, 19, 59, tzinfo=UTC), True),
            ("2026-12-29T20:20:00Z", datetime(2026, 12, 29, 20, 20, tzinfo=UTC), True),
            ("2026-12-29T20:19:59Z", datetime(2026, 12, 29, 20, 20, tzinfo=UTC), False),
            ("2026-12-29T20:39:59Z", datetime(2026, 12, 29, 20, 40, tzinfo=UTC), False),
            ("2026-12-29T20:20:00+00:00", datetime.fromisoformat("2026-12-29T12:19:59-08:00"), False),
            ("2026-12-29T20:20:00Z", datetime.fromisoformat("2026-12-29T12:20:00-08:00"), True),
        )
        for stamp, now, expected in cases:
            with self.subTest(stamp=stamp, now=now):
                record = comment(
                    1, "coordinator-note v1\n\nReleased: work/alpha is now #38",
                    when=stamp,
                )
                self.assertEqual(queue.read_queue([record], now).slot_used, expected)

    def test_same_turn_correction_line_does_not_reserve_a_tick(self):
        record = comment(
            1,
            "coordinator-note v1\n\n"
            "Same-turn correction: #22188 at 0fc1221f284c0b2e8216a6f6254aad00afb7b7be.",
            when="2026-12-29T20:01:00Z",
        )
        self.assertFalse(queue.read_queue([record], NOW).slot_used)

    def test_same_turn_correction_line_does_not_hide_a_release(self):
        record = comment(
            1,
            "coordinator-note v1\n\n"
            "Same-turn correction: #22188 at 0fc1221f284c0b2e8216a6f6254aad00afb7b7be.\n"
            "Released: work/independent is now #43",
            when="2026-12-29T20:01:00Z",
        )
        self.assertTrue(queue.read_queue([record], NOW).slot_used)

    def test_active_slot_and_previous_releases(self):
        data = queue.read_queue([
            comment(1, "coordinator-note v1\n\nReleased: `work/alpha` is now #38"),
            comment(2, "coordinator-note v1\n\nUpdate-push slot granted for #39.",
                    when="2026-12-29T20:01:00Z"),
        ], NOW)
        self.assertEqual(data.releases, {"work/alpha": 38})
        self.assertEqual(data.update_slots, {39})
        self.assertTrue(data.slot_used)

    def test_markdown_pull_receipt_and_plain_receipts_are_tracked(self):
        state = queue.read_queue([
            comment(
                1,
                "coordinator-note v1\n\n"
                "Released: `claude/cos-epoch-abandon-at-go-22754-1798237056` is now "
                "[#24311](https://github.com/adhithyan15/coding-adventures/pull/24311) "
                "for Chief of Staff",
                when="2026-12-29T20:01:00Z",
            ),
            comment(
                2,
                "coordinator-note v1\n\nReleased: `work/plain` is now #24312",
                when="2026-12-29T20:01:00Z",
            ),
        ], NOW)

        self.assertEqual(
            state.releases,
            {
                "claude/cos-epoch-abandon-at-go-22754-1798237056": 24311,
                "work/plain": 24312,
            },
        )
        self.assertTrue(state.slot_used)

    def test_invalid_markdown_pull_receipts_are_ignored(self):
        state = queue.read_queue([
            comment(
                1,
                "coordinator-note v1\n\n"
                "Released: work/mismatch is now "
                "[#24311](https://github.com/adhithyan15/coding-adventures/pull/24312)",
                when="2026-12-29T20:01:00Z",
            ),
            comment(
                2,
                "coordinator-note v1\n\n"
                "Released: work/other-repo is now "
                "[#24313](https://github.com/elsewhere/project/pull/24313)",
                when="2026-12-29T20:01:00Z",
            ),
        ], NOW)

        self.assertEqual(state.releases, {})
        self.assertFalse(state.slot_used)

    def test_gate_has_all_four_capacity_limits_and_slot(self):
        self.assertEqual(queue.gate_reasons(49, 1, 49, [], False), [])
        reasons = queue.gate_reasons(50, 0, 50, [4], True)
        self.assertEqual(len(reasons), 5)
        self.assertIn("#4", " ".join(reasons))
        self.assertIn("20-minute tick", reasons[-1])
        for checks, waiting in (([], True), ([{"status": "QUEUED"}], True),
                                ([{"state": "PENDING"}], True), ([{"status": "IN_PROGRESS"}], False)):
            self.assertEqual(queue.check_waiting({"statusCheckRollup": checks}), waiting)

    def test_cli_validates_arguments(self):
        self.assertEqual(queue.arguments(["--owner", "38=Alice"]).owner, {38: "Alice"})
        self.assertEqual(queue.arguments(["--main-fix", f"work/alpha@{SHA}"]).main_fix, f"work/alpha@{SHA}")
        self.assertEqual(
            queue.arguments(["--hold", f"work/alpha@{SHA}=known CI failure"]).hold,
            {f"work/alpha@{SHA}": "known CI failure"},
        )
        self.assertEqual(queue.arguments(["--after-merge", f"23720@{queue.ACTIVATION_MERGE[1]}"]).after_merge,
                         queue.ACTIVATION_MERGE)
        self.assertIsNone(queue.arguments([]).after_merge)
        main = "2" * 40
        self.assertEqual(
            queue.arguments(["--runner-footprint", f"work/alpha@{SHA}@{main}=ubuntu"]).runner_footprint,
            [queue.RunnerFootprint("work/alpha", SHA, main, frozenset({"ubuntu"}))],
        )
        for argv in (["--limit", "0"], ["--main-fix", "work/alpha"], ["--owner", "alice"]):
            with self.assertRaises(SystemExit), redirect_stderr(StringIO()):
                queue.arguments(argv)
        for value in ("23720", "0@" + SHA, "23720@short", "23720@" + "A" * 40):
            with self.assertRaises(SystemExit), redirect_stderr(StringIO()):
                queue.arguments(["--after-merge", value])

    def test_merge_trigger_receipts_are_owner_only_and_exact(self):
        event = queue.ACTIVATION_MERGE
        marker = f"Merge-trigger: #{event[0]}@{event[1]}"
        tagged = comment(
            2,
            f"coordinator-note v1\n\nReleased: work/alpha is now #38\n"
            f"Reviewed head {SHA}\n{marker}",
        )
        comments = [request(1, "work/alpha", SHA), tagged]
        self.assertIn(event, queue.read_queue(comments, NOW).merge_triggers)
        tagged["author_association"] = "CONTRIBUTOR"
        self.assertNotIn(event, queue.read_queue(comments, NOW).merge_triggers)
        malformed = comment(
            3,
            f"coordinator-note v1\n\nReleased: work/alpha is now #38\n"
            f"Reviewed head {SHA}\nMerge-trigger: #23720@short",
        )
        with self.assertRaisesRegex(queue.QueueError, "invalid Merge-trigger"):
            queue.read_queue([comments[0], malformed], NOW)
        missing_head = comment(
            4, f"coordinator-note v1\n\nReleased: work/alpha is now #38\n{marker}"
        )
        with self.assertRaisesRegex(queue.QueueError, "reviewed head"):
            queue.read_queue([comments[0], missing_head], NOW)
        tagged["author_association"] = "OWNER"
        duplicate = comment(
            5,
            f"coordinator-note v1\n\nReleased: work/alpha is now #39\n"
            f"Reviewed head {SHA}\n{marker}\n{marker}",
        )
        with self.assertRaisesRegex(queue.QueueError, "one Merge-trigger"):
            queue.read_queue([comments[0], duplicate], NOW)
        conflicting = comment(
            6,
            f"coordinator-note v1\n\nReleased: work/alpha is now #39\n"
            f"Reviewed head {SHA}\nMerge-trigger: #23720@{'2' * 40}",
        )
        with self.assertRaisesRegex(queue.QueueError, "conflicting Merge-trigger SHAs"):
            queue.read_queue([comments[0], tagged, conflicting], NOW)

    def test_one_merge_trigger_cannot_fund_two_distinct_receipts(self):
        event_number, event_sha = queue.ACTIVATION_MERGE
        marker = f"Merge-trigger: #{event_number}@{event_sha}"
        first = comment(
            1,
            f"coordinator-note v1\n\nReleased: work/alpha is now #24317\n"
            f"Reviewed head {SHA}\n{marker}",
        )
        second = comment(
            2,
            f"coordinator-note v1\n\nUpdate-push slot granted for #24318\n"
            f"Reviewed head {'2' * 40}\n{marker}",
        )
        with self.assertRaisesRegex(queue.QueueError, "cannot fund different receipt actions"):
            queue.read_queue([first, second], NOW)

    def test_same_merge_and_pr_cannot_fund_different_reviewed_heads_or_branches(self):
        event_number, event_sha = queue.ACTIVATION_MERGE
        marker = f"Merge-trigger: #{event_number}@{event_sha}"
        first = comment(
            1,
            f"coordinator-note v1\n\nReleased: work/alpha is now #24317\n"
            f"Reviewed head {SHA}\n{marker}",
        )
        variants = (
            f"Released: work/alpha is now #24317\nReviewed head {'2' * 40}",
            f"Released: work/beta is now #24317\nReviewed head {SHA}",
        )
        for index, action in enumerate(variants, start=2):
            with self.subTest(action=action):
                second = comment(index, f"coordinator-note v1\n\n{action}\n{marker}")
                with self.assertRaisesRegex(queue.QueueError, "cannot fund different receipt actions"):
                    queue.read_queue([first, second], NOW)
        case_variants = [
            comment(
                3,
                f"coordinator-note v1\n\nReleased: work/alpha is now #24317\n"
                f"Reviewed head {'A' * 40}\n{marker}",
            ),
            comment(
                4,
                f"coordinator-note v1\n\nReleased: work/alpha is now #24317\n"
                f"Reviewed head {'a' * 40}\n{marker}",
            ),
        ]
        state = queue.read_queue(case_variants, NOW)
        self.assertEqual(state.merge_trigger_actions[(event_number, event_sha)],
                         ("release", 24317, "a" * 40, "work/alpha"))

    def test_cli_holds_require_an_exact_head_and_unambiguous_reason(self):
        for value in (
            "work/alpha=missing SHA",
            f"work/../alpha@{SHA}=bad branch",
            "work/alpha@1234=short SHA",
            f"work/alpha@{SHA}=   ",
            f"work/alpha@{SHA}=first line\nsecond line",
        ):
            with self.subTest(value=value), self.assertRaises(SystemExit), redirect_stderr(StringIO()):
                queue.arguments(["--hold", value])
        with self.assertRaises(SystemExit), redirect_stderr(StringIO()):
            queue.arguments([
                "--hold", f"work/alpha@{SHA}=first reason",
                "--hold", f"work/alpha@{SHA}=second reason",
            ])


class RunnerEvidence(unittest.TestCase):
    def test_actual_exact_check_job_labels_allow_only_disjoint_families(self):
        head = "3" * 40
        details = "https://github.com/adhithyan15/coding-adventures/actions/runs/123/job/456"
        check_url = "https://api.github.com/repos/adhithyan15/coding-adventures/check-runs/789"
        workflow = {
            "id": 123, "head_sha": head, "event": "pull_request", "status": "in_progress",
            "check_suite_id": 790, "run_attempt": 1,
            "pull_requests": [{"number": 7, "head": {"sha": head}, "base": {"ref": "main"}}],
        }
        workflow_row = {**workflow, "name": "CI"}
        runs = [workflow_row]
        check = {
            "id": 789, "url": check_url, "details_url": details, "head_sha": head, "status": "queued",
            "check_suite": {"id": 790}, "app": {"slug": "github-actions"},
        }
        checks = [check]
        job = {
            "id": 456, "run_id": 123, "run_attempt": 1, "head_sha": head,
            "check_run_url": check_url, "status": "queued", "labels": ["windows-2022"],
        }
        jobs = [job]
        workflow_details = {123: workflow}
        jobs_by_run = {123: jobs}

        def run(command):
            endpoint = urlsplit("/" + command[2]).path
            if endpoint.startswith("/repos/adhithyan15/coding-adventures/actions/runs/"):
                run_id = endpoint.split("/")[-1]
                if run_id.isdecimal():
                    return json.dumps(workflow_details.get(int(run_id), {}))
            if endpoint.endswith("actions/runs"):
                return json.dumps({"total_count": len(runs), "workflow_runs": runs})
            if endpoint.endswith(f"commits/{head}/check-runs"):
                return json.dumps({"total_count": len(checks), "check_runs": checks})
            if endpoint.endswith("/jobs"):
                rows = jobs_by_run.get(int(endpoint.split("/")[-2]), [])
                return json.dumps({"total_count": len(rows), "jobs": rows})
            raise AssertionError(command)

        reader = queue.Reader(run)
        pull = {"number": 7, "headRefOid": head, "baseRefName": "main", "statusCheckRollup": [{
            "status": "QUEUED", "detailsUrl": details, "name": "CI",
        }]}
        self.assertEqual(reader.queued_runner_families(pull), frozenset({"windows"}))
        checks.append({
            "id": 790, "url": "https://api.github.com/repos/adhithyan15/coding-adventures/check-runs/790",
            "details_url": "https://github.com/adhithyan15/coding-adventures/actions/runs/123/job/459",
            "head_sha": head, "status": "queued", "check_suite": {"id": 790},
            "app": {"slug": "github-actions"},
        })
        self.assertIsNone(reader.queued_runner_families(pull))
        checks.pop()
        runs.append({
            "id": 124, "head_sha": head, "event": "pull_request", "status": "queued",
            "pull_requests": [{"number": 7, "head": {"sha": head}, "base": {"ref": "main"}}],
        })
        self.assertIsNone(reader.queued_runner_families(pull))
        runs.pop()
        workflow_details[124] = {
            "id": 124, "head_sha": head, "event": "pull_request", "status": "in_progress",
            "check_suite_id": 791, "run_attempt": 1,
            "pull_requests": [{"number": 7, "head": {"sha": head}, "base": {"ref": "main"}}],
        }
        runs.append({**workflow_details[124], "name": "Other CI"})
        jobs_by_run[124] = [{
            "id": 458, "run_id": 124, "run_attempt": 1, "head_sha": head, "status": "in_progress",
        }]
        self.assertEqual(reader.queued_runner_families(pull), frozenset({"windows"}))
        jobs_by_run[124][0]["status"] = None
        self.assertIsNone(reader.queued_runner_families(pull))
        jobs_by_run[124][0]["status"] = "in_progress"
        jobs_by_run[124] = []
        self.assertIsNone(reader.queued_runner_families(pull))
        runs.pop()
        main = "4" * 40
        ubuntu = queue.RunnerFootprint("work/candidate", SHA, main, frozenset({"ubuntu"}))
        windows = queue.RunnerFootprint("work/candidate", SHA, main, frozenset({"windows"}))
        self.assertEqual(queue.candidate_runner_blockers(reader, [pull], {7}, ubuntu, main), [])
        self.assertIn("queued windows", queue.candidate_runner_blockers(reader, [pull], {7}, windows, main)[0])
        global_gate = {
            "waiting_prs": [7],
            "reasons": ["50 or more live queued runs", "queued or unreported checks on #7"],
        }
        self.assertEqual(
            queue.capacity_reasons_for_candidate(
                global_gate, reader, [pull], {7}, ubuntu, "work/candidate", SHA, main
            ),
            ["50 or more live queued runs"],
        )
        self.assertEqual(
            queue.capacity_reasons_for_candidate(
                global_gate, reader, [pull], set(), ubuntu, "work/candidate", SHA, main
            ),
            global_gate["reasons"],
        )
        self.assertIn(
            "does not match", queue.capacity_reasons_for_candidate(
                global_gate, reader, [pull], {7}, ubuntu, "work/other", SHA, main
            )[-1],
        )
        jobs.append({
            "id": 457, "run_id": 123, "run_attempt": 1, "head_sha": head,
            "check_run_url": "https://api.github.com/repos/adhithyan15/coding-adventures/check-runs/791",
            "status": "queued", "labels": ["ubuntu-24.04"],
        })
        self.assertEqual(reader.queued_runner_families(pull), frozenset({"ubuntu", "windows"}))
        jobs[1]["check_run_url"] = None
        self.assertIsNone(reader.queued_runner_families(pull))
        jobs[1]["check_run_url"] = (
            "https://api.github.com/repos/adhithyan15/coding-adventures/check-runs/791"
        )
        workflow["head_sha"] = "9" * 40
        self.assertIsNone(reader.queued_runner_families(pull))
        workflow["head_sha"] = head
        job["run_id"] = 124
        self.assertIsNone(reader.queued_runner_families(pull))
        job["run_id"] = 123
        job["head_sha"] = "9" * 40
        self.assertIsNone(reader.queued_runner_families(pull))
        job["head_sha"] = head
        job["run_attempt"] = 2
        self.assertIsNone(reader.queued_runner_families(pull))
        job["run_attempt"] = 1
        job["check_run_url"] = None
        check["url"] = None
        self.assertIsNone(reader.queued_runner_families(pull))
        check["url"] = check_url
        check["details_url"] = "https://example.invalid/adhithyan15/coding-adventures/actions/runs/123/job/456"
        pull["statusCheckRollup"][0]["detailsUrl"] = check["details_url"]
        job["check_run_url"] = check_url
        self.assertIsNone(reader.queued_runner_families(pull))

    def test_missing_or_unknown_runner_evidence_fails_closed(self):
        head = "3" * 40
        details = "https://github.com/adhithyan15/coding-adventures/actions/runs/123/job/456"

        def missing(command):
            endpoint = urlsplit("/" + command[2]).path
            if endpoint.endswith(f"commits/{head}/check-runs"):
                return json.dumps({"total_count": 1, "check_runs": [{
                    "id": 789, "url": "https://api.github.com/check-runs/789", "details_url": details,
                    "head_sha": head, "status": "queued", "check_suite": {"id": 790},
                    "app": {"slug": "github-actions"},
                }]})
            if endpoint.endswith("actions/runs/123/jobs"):
                return json.dumps({"total_count": 1, "jobs": [{
                    "id": 456, "run_id": 123, "run_attempt": 1, "head_sha": head,
                    "check_run_url": "https://api.github.com/check-runs/other", "status": "queued",
                    "labels": ["self-hosted", "ubuntu-latest"],
                }]})
            raise AssertionError(command)

        reader = queue.Reader(missing)
        pull = {"number": 8, "headRefOid": head, "baseRefName": "main", "statusCheckRollup": [{
            "status": "QUEUED", "detailsUrl": details,
        }]}
        main = "4" * 40
        footprint = queue.RunnerFootprint("work/candidate", SHA, main, frozenset({"ubuntu"}))
        self.assertIsNone(reader.queued_runner_families(pull))
        self.assertIn("unknown", queue.candidate_runner_blockers(reader, [pull], {8}, footprint, main)[0])
        self.assertIn("missing", queue.candidate_runner_blockers(reader, [pull], {8}, None, main)[0])
        self.assertIn("anchored", queue.candidate_runner_blockers(
            reader, [pull], {8}, footprint, "5" * 40
        )[0])


class LivePlan(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="warehouse-queue-test-")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.name", "Queue Test")
        self.git("config", "user.email", "queue@example.invalid")
        self.git("config", "commit.gpgsign", "false")
        self.git("remote", "add", "origin", str(self.root))
        (self.root / "shared").write_text("base\n")
        self.git("add", "shared")
        self.git("commit", "-qm", "base")
        self.base = self.git("rev-parse", "main").strip()
        self.comments = []
        self.pulls = []
        self.histories = {}
        self.merge_events = {
            queue.ACTIVATION_MERGE[0]: {
                "number": queue.ACTIVATION_MERGE[0],
                "merge_commit_sha": queue.ACTIVATION_MERGE[1],
                "merged_at": "2026-12-29T02:50:02Z",
                "base": {"ref": "main", "sha": self.base},
            },
            24316: {
                "number": 24316,
                "merge_commit_sha": "d65dbbe250ab59845da927bf2b9a7f9d8af14d3b",
                "merged_at": "2026-12-29T03:01:54Z",
                "base": {"ref": "main", "sha": self.base},
            },
        }
        self.merge_ancestry = {
            (queue.ACTIVATION_MERGE[1], self.merge_events[24316]["merge_commit_sha"]),
        }
        self.unreachable_merges = set()
        self.queued, self.running = 0, 4
        self.main_ci = []
        self.jobs = []
        self.check_runs_by_sha = {}
        self.jobs_by_run = {}
        self.workflow_runs_by_id = {}
        self.workflow_runs_by_sha = {}
        self.reader = queue.Reader(self.run_command)

    def git(self, *args):
        return subprocess.run(
            ["git", *args], cwd=self.root, check=True, capture_output=True, encoding="utf-8"
        ).stdout

    def branch(self, name, files, parent="main"):
        self.git("switch", "-q", "-c", name, parent)
        for filename, text in files.items():
            (self.root / filename).write_text(text + "\n")
        self.git("add", ".")
        self.git("commit", "-qm", name)
        sha = self.git("rev-parse", "HEAD").strip()
        self.git("switch", "-q", "main")
        return sha

    def run_command(self, command):
        if command[0] == "git":
            if "merge-base" in command and "--is-ancestor" in command:
                candidate_sha, main_sha = command[-2:]
                known_merges = {row["merge_commit_sha"] for row in self.merge_events.values()}
                if candidate_sha in known_merges:
                    if main_sha == self.git("rev-parse", "main").strip():
                        if candidate_sha in self.unreachable_merges:
                            raise subprocess.CalledProcessError(1, command)
                        return ""
                    if (candidate_sha, main_sha) in self.merge_ancestry:
                        return ""
                    if main_sha in known_merges:
                        raise subprocess.CalledProcessError(1, command)
            return self.git(*command[1:])
        if command[1:3] == ["pr", "list"]:
            return json.dumps(self.pulls)
        path = urlsplit("/" + command[2])
        endpoint = path.path.split("/", 4)[-1]
        data = parse_qs(path.query)
        if endpoint.startswith("commits/") and endpoint.endswith("/check-runs"):
            sha = endpoint.split("/")[1]
            rows = self.check_runs_by_sha.get(sha, [])
            return json.dumps({"total_count": len(rows), "check_runs": rows})
        if endpoint.startswith("actions/runs/") and endpoint.split("/")[-1].isdecimal():
            run_id = int(endpoint.split("/")[-1])
            return json.dumps(self.workflow_runs_by_id.get(run_id, {}))
        if endpoint.endswith("/comments"):
            page = int(data["page"][0])
            return json.dumps(self.comments[(page - 1) * 100:page * 100])
        if endpoint.startswith("pulls/") and endpoint.removeprefix("pulls/").isdecimal():
            number = int(endpoint.removeprefix("pulls/"))
            return json.dumps(self.merge_events.get(number))
        if endpoint == "pulls":
            branch = data["head"][0].split(":", 1)[1]
            return json.dumps(self.histories.get(branch, []))
        if endpoint.startswith("git/ref/heads/"):
            branch = endpoint.removeprefix("git/ref/heads/")
            return json.dumps({"object": {"sha": self.git("rev-parse", branch).strip()}})
        if endpoint == "actions/runs":
            if "head_sha" in data:
                if data.get("branch") == ["main"]:
                    return json.dumps({"workflow_runs": self.main_ci})
                rows = self.workflow_runs_by_sha.get(data["head_sha"][0], [])
                return json.dumps({"total_count": len(rows), "workflow_runs": rows})
            if data["status"] == ["queued"]:
                self.assertTrue(data["created"][0].startswith(">=2026-12-28T20:"))
                return json.dumps({"total_count": self.queued})
            return json.dumps({"total_count": self.running})
        if endpoint.endswith("/jobs"):
            run_id = int(endpoint.split("/")[2])
            rows = self.jobs_by_run.get(run_id, self.jobs)
            return json.dumps({"total_count": len(rows), "jobs": rows})
        self.fail(f"unexpected API call: {command}")

    def ready(self, **options):
        options.setdefault("after_merge", queue.ACTIVATION_MERGE)
        return queue.plan(self.reader, NOW, **options)

    def add_candidate_event(self, number=24316, sha=None, merged_at=None):
        row = self.merge_events[number].copy()
        if sha is not None:
            row["merge_commit_sha"] = sha
        if merged_at is not None:
            row["merged_at"] = merged_at
        self.merge_events[number] = row

    def open_pr(self, number, branch, head, status="IN_PROGRESS"):
        self.pulls.append({
            "number": number, "headRefName": branch, "headRefOid": head,
            "baseRefName": "main", "isCrossRepository": False, "statusCheckRollup": [{"status": status}],
        })

    def merge_record(self, branch, squash, head=None):
        self.histories[branch] = [{
            "number": 33, "state": "closed", "merged_at": STAMP, "merge_commit_sha": squash,
            "head": {"sha": head or self.git("rev-parse", branch).strip()}, "base": {"ref": "main"},
        }]

    def test_open_count_then_age_preserves_fairness(self):
        alpha = self.branch("work/alpha", {"alpha": "A"})
        beta = self.branch("work/beta", {"beta": "B"})
        active = self.branch("work/active", {"active": "active"})
        self.comments.extend([
            request(1, "work/alpha", alpha),
            request(2, "work/beta", beta, who="Bob", when="2026-12-29T19:02:00Z"),
            request(3, "work/active", active),
            comment(4, "coordinator-note v1\n\nReleased: work/active is now #39"),
        ])
        self.open_pr(39, "work/active", active)
        result = self.ready()
        self.assertEqual(["work/beta", "work/alpha"], [row["branch"] for row in result["eligible"]])
        self.assertEqual(result["next"]["head"], beta)
        self.pulls[0]["statusCheckRollup"] = [{"status": "QUEUED"}]
        self.assertIsNone(self.ready()["next"])

    def test_runner_wait_does_not_suppress_later_disjoint_fair_candidate(self):
        blocked = self.branch("work/older-windows", {"older": "W"})
        ready = self.branch("work/newer-ubuntu", {"newer": "U"})
        tracked = self.branch("work/tracked", {"tracked": "T"})
        self.comments.extend([
            request(1, "work/older-windows", blocked),
            request(2, "work/newer-ubuntu", ready, when="2026-12-29T19:02:00Z"),
            request(3, "work/tracked", tracked),
            comment(4, "coordinator-note v1\n\nReleased: work/tracked is now #39"),
        ])
        details = "https://github.com/adhithyan15/coding-adventures/actions/runs/700/job/701"
        check_url = "https://api.github.com/repos/adhithyan15/coding-adventures/check-runs/702"
        self.open_pr(39, "work/tracked", tracked, "QUEUED")
        self.pulls[0]["statusCheckRollup"] = [{"status": "QUEUED", "detailsUrl": details, "name": "CI"}]
        self.check_runs_by_sha[tracked] = [{
            "id": 702, "url": check_url, "details_url": details, "head_sha": tracked, "status": "queued",
            "check_suite": {"id": 703}, "app": {"slug": "github-actions"},
        }]
        self.jobs_by_run[700] = [{
            "id": 701, "run_id": 700, "run_attempt": 1, "head_sha": tracked,
            "check_run_url": check_url, "status": "queued", "labels": ["windows-2022"],
        }]
        self.workflow_runs_by_id[700] = {
            "id": 700, "head_sha": tracked, "event": "pull_request", "status": "in_progress",
            "check_suite_id": 703, "run_attempt": 1,
            "pull_requests": [{"number": 39, "head": {"sha": tracked}, "base": {"ref": "main"}}],
        }
        self.workflow_runs_by_sha[tracked] = [self.workflow_runs_by_id[700]]
        main = self.git("rev-parse", "main").strip()
        footprints = [
            queue.RunnerFootprint("work/older-windows", blocked, main, frozenset({"windows"})),
            queue.RunnerFootprint("work/newer-ubuntu", ready, main, frozenset({"ubuntu"})),
        ]
        result = self.ready(runner_footprints=footprints)
        self.assertEqual(result["next"]["branch"], "work/newer-ubuntu")
        self.assertEqual(result["blocked"][0]["branch"], "work/older-windows")
        self.assertIn("queued windows runner work", result["blocked"][0]["reason"])

    def test_runner_exemption_keeps_queued_tracked_head_in_git_independence_set(self):
        tracked = self.branch("work/tracked", {"shared": "tracked"})
        candidate = self.branch("work/candidate", {"shared": "candidate"})
        self.comments.extend([
            request(1, "work/candidate", candidate), request(2, "work/tracked", tracked),
            comment(3, "coordinator-note v1\n\nReleased: work/tracked is now #39"),
        ])
        details = "https://github.com/adhithyan15/coding-adventures/actions/runs/700/job/701"
        check_url = "https://api.github.com/repos/adhithyan15/coding-adventures/check-runs/702"
        self.open_pr(39, "work/tracked", tracked, "QUEUED")
        self.pulls[0]["statusCheckRollup"] = [{"status": "QUEUED", "detailsUrl": details}]
        self.check_runs_by_sha[tracked] = [{
            "id": 702, "url": check_url, "details_url": details, "head_sha": tracked,
            "status": "queued", "check_suite": {"id": 703}, "app": {"slug": "github-actions"},
        }]
        self.jobs_by_run[700] = [{
            "id": 701, "run_id": 700, "run_attempt": 1, "head_sha": tracked,
            "check_run_url": check_url, "status": "queued", "labels": ["windows-2022"],
        }]
        self.workflow_runs_by_id[700] = {
            "id": 700, "head_sha": tracked, "event": "pull_request", "status": "in_progress",
            "check_suite_id": 703, "run_attempt": 1,
            "pull_requests": [{"number": 39, "head": {"sha": tracked}, "base": {"ref": "main"}}],
        }
        self.workflow_runs_by_sha[tracked] = [self.workflow_runs_by_id[700]]
        main = self.git("rev-parse", "main").strip()
        proof = queue.RunnerFootprint("work/candidate", candidate, main, frozenset({"ubuntu"}))
        result = self.ready(runner_footprints=[proof])
        self.assertIsNone(result["next"])
        self.assertTrue(any("parallel work on work/tracked" in row["reason"] for row in result["blocked"]))

    def test_runner_api_read_is_followed_by_owner_ledger_recheck(self):
        tracked = self.branch("work/tracked", {"tracked": "T"})
        candidate = self.branch("work/candidate", {"candidate": "C"})
        self.comments.extend([
            request(1, "work/candidate", candidate), request(2, "work/tracked", tracked),
            comment(3, "coordinator-note v1\n\nReleased: work/tracked is now #39"),
        ])
        details = "https://github.com/adhithyan15/coding-adventures/actions/runs/700/job/701"
        check_url = "https://api.github.com/repos/adhithyan15/coding-adventures/check-runs/702"
        self.open_pr(39, "work/tracked", tracked, "QUEUED")
        self.pulls[0]["statusCheckRollup"] = [{"status": "QUEUED", "detailsUrl": details}]
        self.check_runs_by_sha[tracked] = [{
            "id": 702, "url": check_url, "details_url": details, "head_sha": tracked,
            "status": "queued", "check_suite": {"id": 703}, "app": {"slug": "github-actions"},
        }]
        self.jobs_by_run[700] = [{
            "id": 701, "run_id": 700, "run_attempt": 1, "head_sha": tracked,
            "check_run_url": check_url, "status": "queued", "labels": ["windows-2022"],
        }]
        self.workflow_runs_by_id[700] = {
            "id": 700, "head_sha": tracked, "event": "pull_request", "status": "in_progress",
            "check_suite_id": 703, "run_attempt": 1,
            "pull_requests": [{"number": 39, "head": {"sha": tracked}, "base": {"ref": "main"}}],
        }
        self.workflow_runs_by_sha[tracked] = [self.workflow_runs_by_id[700]]
        calls = 0

        def run(command):
            nonlocal calls
            result = self.run_command(command)
            if "actions/runs/700/jobs" in command[2]:
                calls += 1
                if calls == 2:
                    self.comments.append(comment(
                        4, "coordinator-note v1\n\nUpdate-push slot granted for #42.",
                        when="2026-12-29T20:14:59Z",
                    ))
            return result

        main = self.git("rev-parse", "main").strip()
        proof = queue.RunnerFootprint("work/candidate", candidate, main, frozenset({"ubuntu"}))
        with self.assertRaisesRegex(queue.QueueError, "changed during runner verification"):
            queue.plan(queue.Reader(run), NOW, after_merge=queue.ACTIVATION_MERGE,
                       runner_footprints=[proof])

        self.comments.pop()
        calls = 0

        def capacity_race(command):
            nonlocal calls
            result = self.run_command(command)
            if "actions/runs/700/jobs" in command[2]:
                calls += 1
                if calls == 2:
                    self.queued = 50
            return result

        with self.assertRaisesRegex(queue.QueueError, "global capacity changed"):
            queue.plan(queue.Reader(capacity_race), NOW, after_merge=queue.ACTIVATION_MERGE,
                       runner_footprints=[proof])

    def test_exact_hold_keeps_waiting_fairness_and_other_choices(self):
        held = self.branch("work/alice-held", {"held": "known failure"})
        alice_next = self.branch("work/alice-next", {"alice": "independent"})
        bob_next = self.branch("work/bob-next", {"bob": "also independent"})
        self.comments.extend([
            request(1, "work/alice-held", held, who="Alice", when="2026-12-29T19:01:00Z"),
            request(2, "work/alice-next", alice_next, who="Alice", when="2026-12-29T19:05:00Z"),
            request(3, "work/bob-next", bob_next, who="Bob", when="2026-12-29T19:03:00Z"),
        ])

        result = self.ready(holds={
            f"work/alice-held@{held}": "Forme Windows package lacks MSVC setup",
        })

        self.assertEqual(result["waiting_requests"], 3)
        self.assertEqual(result["unexamined"], 0)
        self.assertEqual(result["blocked"], [{
            "branch": "work/alice-held", "head": held,
            "reason": "Forme Windows package lacks MSVC setup", "held": True,
        }])
        self.assertEqual([row["branch"] for row in result["eligible"]], [
            "work/alice-next", "work/bob-next",
        ])
        self.assertEqual(result["next"]["head"], alice_next)

    def test_hold_does_not_follow_a_new_sha_on_the_same_branch(self):
        old = self.branch("work/held", {"held": "old"})
        self.git("switch", "-q", "work/held")
        (self.root / "held").write_text("new reviewed head\n")
        self.git("add", "held")
        self.git("commit", "-qm", "new reviewed head")
        new = self.git("rev-parse", "HEAD").strip()
        self.git("switch", "-q", "main")
        self.comments.extend([
            request(1, "work/held", old, who="Alice", when="2026-12-29T19:01:00Z"),
            request(2, "work/held", new, who="Alice", when="2026-12-29T19:05:00Z"),
        ])

        result = self.ready(holds={f"work/held@{old}": "old SHA had a known CI failure"})

        self.assertEqual(result["blocked"], [])
        self.assertEqual(result["eligible"][0]["head"], new)
        self.assertEqual(result["next"]["head"], new)

    def test_ranks_emergency_fix_only_on_current_red_main(self):
        normal = self.branch("work/normal", {"normal": "A"})
        repair = self.branch("work/repair", {"repair": "B"})
        self.comments.extend([request(1, "work/normal", normal), request(2, "work/repair", repair)])
        priority = f"work/repair@{repair}"
        with self.assertRaisesRegex(queue.QueueError, "no confirmed failed"):
            self.ready(priority=priority)
        with self.assertRaisesRegex(queue.QueueError, "not a current waiting request"):
            self.ready(priority=f"work/not-requested@{repair}")
        self.main_ci = [{
            "name": "CI", "head_sha": self.base, "status": "pending", "conclusion": None,
        }]
        with self.assertRaisesRegex(queue.QueueError, "no confirmed failed"):
            self.ready(priority=priority)
        self.main_ci = [{"name": "CI", "head_sha": self.base, "conclusion": "failure"}]
        self.assertTrue(self.ready(priority=priority)["next"]["priority"])
        self.main_ci = [{"name": "CI", "head_sha": self.base, "status": "in_progress",
                         "conclusion": None, "id": 12}]
        self.jobs = [{"name": "Repo-wide metadata contracts", "conclusion": "failure"}]
        self.assertEqual(self.ready(priority=priority)["next"]["head"], repair)

    def test_blocks_declared_and_inferred_dependencies(self):
        parent = self.branch("work/parent", {"parent": "P"})
        child = self.branch("work/child", {"child": "C"}, parent="work/parent")
        declared = self.branch("work/declared", {"declared": "D"})
        self.comments.extend([
            request(1, "work/child", child), request(2, "work/parent", parent),
            request(3, "work/declared", declared, after="work/prerequisite"),
        ])
        result = self.ready()
        self.assertEqual(result["next"]["branch"], "work/parent")
        self.assertEqual([item["reason"] for item in result["blocked"]], [
            "contains unmerged history from work/parent", "waiting for work/prerequisite to merge",
        ])

    def test_warehouse_trailer_requires_parent_even_without_a_queue_request(self):
        parent = self.branch("work/parent", {"parent": "P"})
        self.branch("work/child", {"child": "C"}, parent="work/parent")
        self.git("switch", "-q", "work/child")
        self.git("commit", "--amend", "--no-edit", "--trailer", "Warehouse-Branch: work/child",
                 "--trailer", f"Warehouse-Parent: work/parent@{parent}")
        child = self.git("rev-parse", "HEAD").strip()
        self.git("switch", "-q", "main")
        self.comments.append(request(1, "work/child", child))
        self.assertEqual(self.ready()["blocked"][0]["reason"], "waiting for warehouse parent work/parent to merge at the recorded revision")

        self.git("merge", "--squash", "work/parent")
        self.git("commit", "-qm", "squashed predecessor")
        self.merge_record("work/parent", self.git("rev-parse", "main").strip())
        self.assertEqual(self.ready()["blocked"][0]["reason"], "restack onto the squash of work/parent")

        self.git("switch", "-q", "work/child")
        self.git("merge", "--no-edit", "main")
        restacked = self.git("rev-parse", "HEAD").strip()
        self.git("switch", "-q", "main")
        self.comments.append(request(2, "work/child", restacked))
        squash = self.git("rev-parse", "main").strip()
        self.merge_record("work/parent", squash, head=self.base)
        self.assertIn("recorded revision", self.ready()["blocked"][0]["reason"])
        wrong_squash = self.branch("work/other-history", {"elsewhere": "other"})
        self.merge_record("work/parent", wrong_squash)
        self.assertIn("recorded revision", self.ready()["blocked"][0]["reason"])
        self.merge_record("work/parent", squash)
        self.assertEqual(self.ready()["next"]["head"], restacked)

    def test_invalid_and_unknown_trailer_records_only_block_their_request(self):
        for name, parent, why in (
            ("bad", "oops", "invalid Warehouse-Parent"),
            ("missing", f"work/missing@{SHA}", "outside the reviewed history"),
        ):
            branch = f"work/{name}"
            self.branch(branch, {name: "change"})
            self.git("switch", "-q", branch)
            self.git("commit", "--amend", "--no-edit", "--trailer", f"Warehouse-Branch: {branch}",
                     "--trailer", f"Warehouse-Parent: {parent}")
            exact = self.git("rev-parse", "HEAD").strip()
            self.git("switch", "-q", "main")
            self.comments.append(request(len(self.comments) + 1, branch, exact))
            reasons = {r["branch"]: r["reason"] for r in self.ready()["blocked"]}
            self.assertIn(why, reasons[branch])

    def test_removed_parent_history_still_needs_the_squash(self):
        parent = self.branch("work/parent", {"parent": "P"})
        child = self.branch("work/child", {"child": "C"}, parent="work/parent")
        self.git("merge", "--squash", "work/parent")
        self.git("commit", "-qm", "squashed")
        squash = self.git("rev-parse", "main").strip()
        self.assertNotEqual(squash, parent)
        self.merge_record("work/parent", squash)
        self.comments.extend([
            request(1, "work/child", child, after="work/parent"), request(2, "work/parent", parent),
        ])
        why = {row["branch"]: row["reason"] for row in self.ready()["blocked"]}
        self.assertEqual(why["work/child"], "restack onto the squash of work/parent")
        self.assertEqual(why["work/parent"], "branch or head already has a PR")

    def test_independent_alternatives_avoid_conflicts_and_shared_unmerged_history(self):
        root = self.branch("work/root", {"root": "common"})
        left = self.branch("work/left", {"shared": "L"}, parent=root)
        right = self.branch("work/right", {"right": "R"}, parent=root)
        conflict = self.branch("work/conflict", {"shared": "other"})
        clean = self.branch("work/clean", {"clean": "independent"})
        self.comments.extend([
            request(1, "work/left", left), request(2, "work/right", right),
            request(3, "work/conflict", conflict), request(4, "work/clean", clean),
        ])
        result = self.ready()
        self.assertEqual([r["branch"] for r in result["eligible"]], ["work/left", "work/clean"])
        self.assertEqual([r["reason"] for r in result["blocked"]], [
            "shares unreleased history with work/left", "would conflict with parallel work on work/left",
        ])

    def test_moved_unreviewed_conflicting_and_malformed_entries(self):
        stale = self.branch("work/stale", {"stale": "main-side"})
        conflict = self.branch("work/conflict", {"shared": "other"})
        self.git("switch", "-q", "main")
        (self.root / "shared").write_text("main\n")
        self.git("add", ".")
        self.git("commit", "-qm", "main edit")
        self.comments.extend([
            request(1, "work/stale", SHA), request(2, "work/odd", SHA, review="pending"),
            request(3, "work/conflict", conflict), request(4, "work/invalid", SHA, after="work/x,"),
        ])
        self.assertNotEqual(stale, SHA)
        result = self.ready()
        self.assertIsNone(result["next"])
        self.assertIn("merge conflict with main", [item["reason"] for item in result["blocked"]])
        self.assertIn("missing title or exact-head review", [item["reason"] for item in result["blocked"]])

    def test_real_invalid_dependency_and_private_history_are_held(self):
        good_sha = self.branch("work/private", {"private": "P"})
        invalid = self.branch("work/invalid", {"invalid": "I"})
        self.git("notes", "--ref=warehouse-private", "add", "-m", "private", good_sha)
        self.comments.extend([
            request(1, "work/private", good_sha), request(2, "work/invalid", invalid, after="work/x,"),
            request(3, "work/bad-head", "old"), request(4, "main", self.base),
        ])
        reasons = {row["reason"] for row in self.ready()["blocked"]}
        self.assertIn("warehouse history is marked private", reasons)
        self.assertIn("invalid dependency list", reasons)
        self.assertIn("no commits outside main", reasons)

    def test_merged_baseline_is_required_only_for_carried_parent_history(self):
        parent = self.branch("work/parent", {"parent": "P"})
        self.branch("work/child", {"child": "C"}, parent="work/parent")
        self.git("merge", "--squash", "work/parent")
        self.git("commit", "-qm", "squashed from main")
        squash = self.git("rev-parse", "main").strip()
        self.git("switch", "-q", "work/child")
        self.git("merge", "--no-edit", "main")
        child = self.git("rev-parse", "HEAD").strip()
        self.git("switch", "-q", "main")
        self.merge_record("work/parent", squash)
        self.comments.extend([request(1, "work/child", child, after="work/parent"), request(2, "work/parent", parent)])
        result = self.ready(limit=1)
        self.assertEqual(result["next"]["head"], child)
        self.assertEqual(result["unexamined"], 1)

    def test_preview_and_cli_fail_closed(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        self.comments.append(request(1, "work/candidate", head))
        self.running = 0
        stream = StringIO()
        with redirect_stdout(stream):
            self.assertEqual(queue.main([
                "--preview", "--hold", f"work/candidate@{head}=known failure",
            ], run=self.run_command, now=NOW), 0)
        plan = json.loads(stream.getvalue())
        self.assertIsNone(plan["next"])
        self.assertEqual(plan["eligible"], [])
        self.assertEqual(plan["blocked"], [{
            "branch": "work/candidate", "head": head,
            "reason": "known failure", "held": True,
        }])
        self.git("config", "merge.example.driver", "exit 0")
        stream = StringIO()
        with redirect_stdout(stream):
            self.assertEqual(queue.main([], run=self.run_command, now=NOW), 2)
        self.assertIn("external Git merge drivers", stream.getvalue())

    def test_cli_command_boundary_and_missing_capacity(self):
        self.assertEqual(queue.command_output([sys.executable, "-c", "print('ok')"]).strip(), "ok")

        def broken(command):
            if "status=queued" in command[-1]:
                return '{"total_count":true}'
            return self.run_command(command)

        stream = StringIO()
        with redirect_stdout(stream):
            self.assertEqual(queue.main([], run=broken, now=NOW), 2)
        self.assertIn("valid Actions count", stream.getvalue())

    def test_verified_merge_events_activate_admission_without_the_utc_tick(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        self.comments.append(request(1, "work/candidate", head))
        for event in (queue.ACTIVATION_MERGE, (24316, self.merge_events[24316]["merge_commit_sha"])):
            with self.subTest(event=event):
                result = self.ready(after_merge=event, clock=lambda: NOW + timedelta(minutes=20))
                self.assertEqual(result["next"]["head"], head)
                self.assertEqual(result["admission_event"]["pull_request"], event[0])
                self.assertEqual(
                    result["admission_event"]["receipt_marker"],
                    f"Merge-trigger: #{event[0]}@{event[1]}",
                )

    def test_unconfigured_planner_is_a_closed_read_only_preview(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        self.comments.append(request(1, "work/candidate", head))
        result = queue.plan(self.reader, NOW)
        self.assertIsNone(result["next"])
        self.assertEqual(result["eligible"][0]["head"], head)
        self.assertIn("requires --after-merge", result["gate"]["reasons"][-1])

    def test_event_mode_snapshot_ignores_legacy_tick_at_boundary(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        self.comments.append(request(1, "work/candidate", head))
        marker = f"Merge-trigger: #{queue.ACTIVATION_MERGE[0]}@{queue.ACTIVATION_MERGE[1]}"
        boundary = NOW.replace(minute=19, second=59)
        self.comments.append(comment(
            2,
            f"coordinator-note v1\n\nUpdate-push slot granted for #24321\n"
            f"Reviewed head {head}\n{marker}",
            when=boundary.isoformat().replace("+00:00", "Z"),
        ))
        result = queue.plan(
            self.reader,
            boundary,
            after_merge=(24316, self.merge_events[24316]["merge_commit_sha"]),
            clock=lambda: boundary + timedelta(seconds=1),
        )
        self.assertEqual(result["next"]["head"], head)

    def test_missing_incorrect_unmerged_and_pre_activation_events_fail_closed(self):
        with self.assertRaisesRegex(queue.QueueError, "requested merge event"):
            self.reader.merge_event(99999, SHA, self.base)
        with self.assertRaisesRegex(queue.QueueError, "differs from GitHub"):
            self.reader.merge_event(23720, SHA, self.base)
        self.merge_events[23720]["merged_at"] = None
        with self.assertRaisesRegex(queue.QueueError, "not confirmed merged"):
            self.reader.merge_event(*queue.ACTIVATION_MERGE, self.base)
        self.merge_events[23720]["merged_at"] = "2026-12-29T02:50:02Z"
        self.add_candidate_event(merged_at="2026-12-29T02:49:59Z")
        with self.assertRaisesRegex(queue.QueueError, "predates.*activation baseline"):
            queue.verify_admission_event(self.reader, self.base, (24316, self.merge_events[24316]["merge_commit_sha"]))
        self.add_candidate_event(merged_at="2026-12-29T02:50:02Z")
        same_second = queue.verify_admission_event(
            self.reader, self.base, (24316, self.merge_events[24316]["merge_commit_sha"])
        )
        self.assertEqual(same_second.merged_at, datetime(2026, 12, 29, 2, 50, 2, tzinfo=UTC))
        self.add_candidate_event(merged_at="2026-12-29T02:50:03Z")
        self.merge_ancestry.clear()
        with self.assertRaisesRegex(queue.QueueError, "not after.*activation baseline"):
            queue.verify_admission_event(
                self.reader, self.base, (24316, self.merge_events[24316]["merge_commit_sha"])
            )
        self.unreachable_merges.add(self.merge_events[24316]["merge_commit_sha"])
        with self.assertRaisesRegex(queue.QueueError, "not an ancestor"):
            self.reader.merge_event(24316, self.merge_events[24316]["merge_commit_sha"], self.base)
        def unknown_git_result(command):
            if command[:3] == ["git", "merge-base", "--is-ancestor"]:
                raise subprocess.CalledProcessError(128, command)
            return self.run_command(command)

        with self.assertRaises(subprocess.CalledProcessError):
            queue.Reader(unknown_git_result).merge_event(
                *queue.ACTIVATION_MERGE, self.base
            )

    def test_event_credit_ignores_older_receipts_and_blocks_newer_or_duplicate_receipts(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        self.comments.append(request(1, "work/candidate", head))
        event = (24316, self.merge_events[24316]["merge_commit_sha"])
        self.comments.append(comment(
            2, "coordinator-note v1\n\nReleased: work/older is now #24315",
            when="2026-12-29T02:43:00Z",
        ))
        self.assertEqual(self.ready(after_merge=event)["next"]["head"], head)
        self.comments.append(comment(
            3, "coordinator-note v1\n\nReleased: work/newer is now #24317",
            when="2026-12-29T03:02:00Z",
        ))
        spent = self.ready(after_merge=event)
        self.assertIsNone(spent["next"])
        self.assertIn("already funded", spent["gate"]["reasons"][-1])
        self.comments.pop()
        edited_old_receipt = comment(
            4, "coordinator-note v1\n\nReleased: work/edited is now #24318",
            when="2026-12-29T02:43:00Z",
        )
        edited_old_receipt["updated_at"] = "2026-12-29T03:02:00Z"
        self.comments.append(edited_old_receipt)
        self.assertIsNone(self.ready(after_merge=event)["next"])
        self.comments.pop()
        marker = f"Merge-trigger: #{event[0]}@{event[1]}"
        self.comments.append(comment(
            5, f"coordinator-note v1\n\nUpdate-push slot granted for #24319\n"
            f"Reviewed head {head}\n{marker}",
            when="2026-12-29T02:43:00Z",
        ))
        self.assertIsNone(self.ready(after_merge=event)["next"])

    def test_single_wrong_sha_receipt_for_requested_event_fails_closed(self):
        event = (24316, self.merge_events[24316]["merge_commit_sha"])
        wrong_receipt = comment(
            1,
            "coordinator-note v1\n\nUpdate-push slot granted for #24318\n"
            f"Reviewed head {SHA}\nMerge-trigger: #24316@{'0' * 40}",
            when="2026-12-29T02:43:00Z",
        )
        self.comments.append(wrong_receipt)
        with self.assertRaisesRegex(queue.QueueError, "conflicts with the verified GitHub merge"):
            self.ready(after_merge=event)

    def test_claim_receipt_race_aborts_the_fresh_plan(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        self.comments.append(request(1, "work/candidate", head))
        marker = f"Merge-trigger: #{queue.ACTIVATION_MERGE[0]}@{queue.ACTIVATION_MERGE[1]}"

        def race(command):
            if command[0] == "gh" and command[-1].endswith("git/ref/heads/work/candidate"):
                self.comments.append(comment(
                    2, f"coordinator-note v1\n\nUpdate-push slot granted for #24320\n"
                    f"Reviewed head {head}\n{marker}",
                    when="2026-12-29T02:51:00Z",
                ))
            return self.run_command(command)

        with self.assertRaisesRegex(queue.QueueError, "queue or open PRs changed"):
            queue.plan(queue.Reader(race), NOW, after_merge=queue.ACTIVATION_MERGE)

    def test_wrong_sha_claim_race_aborts_the_fresh_plan(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        self.comments.append(request(1, "work/candidate", head))
        event = (24316, self.merge_events[24316]["merge_commit_sha"])

        def race(command):
            if command[0] == "gh" and command[-1].endswith("git/ref/heads/work/candidate"):
                self.comments.append(comment(
                    2,
                    "coordinator-note v1\n\nUpdate-push slot granted for #24320\n"
                    f"Reviewed head {head}\nMerge-trigger: #24316@{'0' * 40}",
                    when="2026-12-29T02:51:00Z",
                ))
            return self.run_command(command)

        with self.assertRaisesRegex(queue.QueueError, "conflicts with the verified GitHub merge"):
            queue.plan(queue.Reader(race), NOW, after_merge=event)

    def test_merge_event_change_during_freshness_check_aborts_the_plan(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        self.comments.append(request(1, "work/candidate", head))
        event = (24316, self.merge_events[24316]["merge_commit_sha"])

        def race(command):
            if command[0] == "gh" and command[-1].endswith("git/ref/heads/work/candidate"):
                self.merge_events[24316]["merged_at"] = "2026-12-29T03:02:01Z"
            return self.run_command(command)

        with self.assertRaisesRegex(queue.QueueError, "admission merge changed during planning"):
            queue.plan(queue.Reader(race), NOW, after_merge=event)

    def test_pagination_and_malformed_reads(self):
        self.comments.extend(comment(i, "unstructured") for i in range(130))
        self.assertEqual(len(self.reader.comments()), 130)
        self.histories["work/large"] = [{} for _ in range(100)]
        with self.assertRaisesRegex(queue.QueueError, "complete PR history"):
            self.reader.history("work/large")
        malformed = queue.Reader(lambda command: "{}" if "api" in command else "invalid\trefs/heads/main\n")
        with self.assertRaisesRegex(queue.QueueError, "comments response"):
            malformed.comments()
        with self.assertRaisesRegex(queue.QueueError, "invalid branch listing"):
            malformed.refs()
        full_page = json.dumps([{}] * 100)
        with self.assertRaisesRegex(queue.QueueError, "every page"):
            queue.Reader(lambda _: full_page).comments()
        with self.assertRaisesRegex(queue.QueueError, "invalid SHA for main"):
            queue.Reader(lambda _: '{"object":{"sha":"bad"}}').github_head("main")
        pull = {"merged_at": STAMP, "base": {"ref": "main"}, "merge_commit_sha": None}
        with self.assertRaisesRegex(queue.QueueError, "no verified squash SHA"):
            queue.merged_dependency([pull], self.reader, self.base)
        pull["merge_commit_sha"] = self.base
        pull["head"] = {"sha": "not a SHA"}
        with self.assertRaisesRegex(queue.QueueError, "no verified head SHA"):
            queue.merged_dependency([pull], self.reader, self.base, {SHA})
        pull["base"] = {"ref": "work/parent"}
        self.assertIsNone(queue.merged_dependency([pull], self.reader, self.base))
        missing = []

        def fetch_recorded(command):
            if command[1] == "rev-parse":
                raise subprocess.CalledProcessError(1, command)
            missing.append(command)
            return ""

        queue.Reader(fetch_recorded).merged_head(33, SHA)
        self.assertEqual(missing[0][-2:], ["origin", "refs/pull/33/head"])
        self.assertEqual(missing[1][-1], f"{SHA}^{{commit}}")

    def test_unexpected_git_result_cannot_look_like_a_conflict(self):
        def run(command):
            self.assertEqual(command[1:4], ["-c", "merge.renormalize=false", "merge-tree"])
            raise subprocess.CalledProcessError(128, command)

        with self.assertRaises(subprocess.CalledProcessError):
            queue.Reader(run).mergeable(SHA, self.base)

    def test_mismatched_origin_and_tracked_heads_hold_the_gate(self):
        def different_origin(command):
            if command[-1].endswith("git/ref/heads/main"):
                return json.dumps({"object": {"sha": SHA}})
            return self.run_command(command)

        with self.assertRaisesRegex(queue.QueueError, "verify main"):
            queue.plan(queue.Reader(different_origin), NOW)
        self.comments.append(
            comment(1, "coordinator-note v1\n\nUpdate-push slot granted for #39.", when=STAMP)
        )
        self.open_pr(39, "work/active", SHA)
        with self.assertRaisesRegex(queue.QueueError, "tracked PR head changed"):
            self.ready()

    def test_races_in_main_and_next_branch_abort_the_plan(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        self.comments.append(request(1, "work/candidate", head))

        def moved_witness(ref, relevant_head):
            def run(command):
                if command[0] == "git" and command[-1] == f"refs/heads/{ref}" and "ls-remote" in command:
                    return f"{SHA}\trefs/heads/{ref}\n"
                return self.run_command(command)

            with self.assertRaisesRegex(queue.QueueError, relevant_head):
                queue.plan(queue.Reader(run), NOW)

        moved_witness("main", "main moved")
        moved_witness("work/candidate", "selected head moved")

    def test_recheck_observes_a_new_slot_changed_pr_and_capacity(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        tracked = self.branch("work/tracked", {"tracked": "active"})
        self.comments.extend([
            request(1, "work/candidate", head),
            comment(2, "coordinator-note v1\n\nUpdate-push slot granted for #42."),
        ])
        self.open_pr(42, "work/tracked", tracked)

        def race(change):
            def run(command):
                if command[-1] == "repos/adhithyan15/coding-adventures/git/ref/heads/work/candidate":
                    change()
                return self.run_command(command)

            return queue.plan(queue.Reader(run), NOW, after_merge=queue.ACTIVATION_MERGE)

        def slot_claimed():
            self.comments.append(comment(3, "coordinator-note v1\n\nUpdate-push slot granted for #43.",
                                         when="2026-12-29T20:15:00Z"))

        with self.assertRaisesRegex(queue.QueueError, "queue or open PRs changed"):
            race(slot_claimed)
        self.comments.pop()
        with self.assertRaisesRegex(queue.QueueError, "queue or open PRs changed"):
            race(lambda: self.open_pr(44, "work/candidate", head))
        self.pulls.pop()
        with self.assertRaisesRegex(queue.QueueError, "queue or open PRs changed"):
            race(lambda: self.pulls[0]["statusCheckRollup"][0].update(status="QUEUED"))
        self.pulls[0]["statusCheckRollup"][0]["status"] = "COMPLETED"
        with self.assertRaisesRegex(queue.QueueError, "queue or open PRs changed"):
            race(lambda: self.pulls[0]["statusCheckRollup"][0].update(status="IN_PROGRESS"))
        self.assertIsNotNone(self.ready(clock=lambda: NOW.replace(minute=19, second=59))["next"])
        self.assertIsNotNone(self.ready(clock=lambda: NOW + timedelta(minutes=20))["next"])

    def test_merge_mode_has_no_tick_change_during_final_recheck(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        self.comments.append(request(1, "work/candidate", head))
        result = queue.plan(
            self.reader,
            NOW,
            after_merge=queue.ACTIVATION_MERGE,
            clock=lambda: NOW + timedelta(minutes=20),
        )
        self.assertEqual(result["next"]["head"], head)

    def test_rechecks_canonical_candidate_ref(self):
        head = self.branch("work/candidate", {"candidate": "ready"})
        self.comments.append(request(1, "work/candidate", head))

        def wrong_fork(command):
            if command[-1].endswith("git/ref/heads/work/candidate"):
                return json.dumps({"object": {"sha": SHA}})
            return self.run_command(command)

        with self.assertRaisesRegex(queue.QueueError, "selected head moved"):
            queue.plan(queue.Reader(wrong_fork), NOW)

    def test_legacy_owner_can_be_recorded_without_guessing(self):
        released = self.branch("work/released", {"released": "L"})
        self.comments.append(comment(1, "coordinator-note v1\n\nReleased: work/released is now #46"))
        self.open_pr(46, "work/released", released)
        with self.assertRaisesRegex(queue.QueueError, "provide the requester"):
            self.ready()
        self.assertIsNone(self.ready(owners={46: "Alice"})["next"])


if __name__ == "__main__":
    unittest.main()
