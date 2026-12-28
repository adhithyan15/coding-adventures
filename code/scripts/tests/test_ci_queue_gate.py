"""Tests for `ci_queue_gate.py` (CI-S19, "The gate").

Every collaborator is a fake passed as a parameter: a canned GitHub API, a
fixed clock, a list that collects output lines. Nothing is patched and nothing
touches the network.
"""

from __future__ import annotations

import contextlib
import io
import itertools
import json
import sys
import unittest
from datetime import datetime, timezone
from pathlib import Path
from types import SimpleNamespace
from urllib.parse import parse_qs, urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import ci_queue_gate as gate

NOW = datetime(2030, 1, 2, 12, 0, tzinfo=timezone.utc).timestamp()


IDS = itertools.count(1)


def run(minutes_old: float) -> dict:
    stamp = datetime.fromtimestamp(NOW - minutes_old * 60, timezone.utc)
    return {"id": next(IDS), "created_at": stamp.strftime("%Y-%m-%dT%H:%M:%SZ")}


def check(status: str) -> dict:
    return {"id": next(IDS), "status": status}


def reply(body, date=NOW):
    return gate.Response(body, date)


def pull(number: int, author: str = "someone", sha: str | None = None) -> dict:
    return {
        "number": number,
        "user": {"login": author},
        "head": {"sha": sha or f"{number:040x}"},
    }


class FakeApi:
    """Serves runs, pull requests and checks in pages, like GitHub."""

    def __init__(
        self,
        queued=(),
        in_progress=None,
        pulls=(),
        totals=None,
        runs=None,
        checks=None,
        date=NOW,
    ):
        self.date = date
        self.by_status = {
            "queued": list(queued),
            "in_progress": busy(1) if in_progress is None else list(in_progress),
        }
        self.pulls = list(pulls)
        self.totals = totals or {}
        self.runs_of = runs or {}  # sha -> workflow runs
        self.checks_of = checks or {}  # sha -> check runs
        self.paths: list[str] = []

    def __call__(self, path: str):
        self.paths.append(path)
        return reply(self.body(path), self.date)

    def body(self, path: str):
        parts = urlsplit(path)
        query = parse_qs(parts.query)
        size, page = int(query["per_page"][0]), int(query.get("page", ["1"])[0])

        def cut(items):
            return items[(page - 1) * size : page * size]

        def listing(key, items, total=None):
            return {
                "total_count": len(items) if total is None else total,
                key: cut(items),
            }

        if parts.path == "search/issues":
            total = self.totals.get("pulls", len(self.pulls))
            return {"total_count": total, "incomplete_results": False}
        if parts.path.endswith("/pulls"):
            return cut(self.pulls)
        if parts.path.endswith("/check-runs"):
            sha = parts.path.split("/")[-2]
            return listing("check_runs", self.checks_of.get(sha, []))
        if "head_sha" in query:
            return listing("workflow_runs", self.runs_of.get(query["head_sha"][0], []))
        status = query["status"][0]
        return listing("workflow_runs", self.by_status[status], self.totals.get(status))


def busy(count: int = 8) -> list[dict]:
    return [run(5) for _ in range(count)]


def invoke(argv, api, remote="https://github.com/example/project.git", now=NOW):
    lines: list[str] = []
    status = gate.main(
        argv, api=api, clock=lambda: now, remote_url=lambda: remote, out=lines.append
    )
    assert len(lines) == 1
    return status, lines[0]


def evaluate(api, **who):
    return gate.evaluate(api, lambda: NOW, "example/project", **who)


NONE = ["--prs", ""]
SHA = f"{7:040x}"


class GateTest(unittest.TestCase):
    def test_open_when_every_condition_holds(self):
        api = FakeApi([run(3), run(9)], busy(), [pull(7)])
        status, line = invoke(NONE, api)
        self.assertEqual(status, gate.OPEN)
        self.assertEqual(
            line,
            "ghosts_gt24h=0 queued=2 in_progress=8 oldest_queued_age_min=9 "
            "open_prs=1 matched_prs=0 own_prs_queued=none GATE=open",
        )
        self.assertIn("repos/example/project/actions/runs?status=queued", api.paths[0])

    def test_the_queue_limit_is_exclusive(self):
        self.assertEqual(evaluate(FakeApi(busy(49))).gate, "open")
        status, line = invoke(NONE, FakeApi(busy(50)))
        self.assertEqual(status, gate.CLOSED)
        self.assertIn("GATE=closed", line)

    def test_something_must_be_in_progress(self):
        self.assertEqual(evaluate(FakeApi(in_progress=[])).gate, "closed")
        self.assertEqual(evaluate(FakeApi(in_progress=busy(1))).gate, "open")

    def test_a_ghost_in_progress_run_is_not_in_progress(self):
        verdict = evaluate(FakeApi(in_progress=[run(48 * 60)]))
        self.assertEqual((verdict.in_progress, verdict.gate), (0, "closed"))

    def test_ghosts_are_excluded_even_on_later_pages(self):
        ghosts = [run(25 * 60) for _ in range(60)]
        verdict = evaluate(FakeApi(busy(45) + ghosts))
        self.assertEqual((verdict.queued, verdict.ghosts_gt24h), (45, 60))
        self.assertEqual(verdict.oldest_queued_age_min, 5)
        self.assertEqual(verdict.gate, "open")

    def test_exactly_24_hours_is_not_yet_a_ghost(self):
        verdict = evaluate(FakeApi([run(24 * 60)]))
        self.assertEqual((verdict.queued, verdict.ghosts_gt24h), (1, 0))

    def test_the_open_pull_request_limit_is_exclusive(self):
        few = [pull(n) for n in range(1, 50)]
        self.assertEqual(evaluate(FakeApi(pulls=few)).gate, "open")
        verdict = evaluate(FakeApi(pulls=[*few, pull(50)]))
        self.assertEqual((verdict.open_prs, verdict.gate), (50, "closed"))

    def test_pull_requests_are_read_past_the_first_page(self):
        api = FakeApi(pulls=[pull(n) for n in range(1, 151)])
        self.assertEqual(evaluate(api).open_prs, 150)

    def test_queued_checks_on_our_pull_requests_close(self):
        waiting = [check("completed"), check("queued")]
        for source in ("runs", "checks"):
            for who in (["--prs", "7"], ["--pr-author", "Me"]):
                with self.subTest(source=source, who=who):
                    api = FakeApi(pulls=[pull(7, "me")], **{source: {SHA: waiting}})
                    status, line = invoke(who, api)
                    self.assertEqual(status, gate.CLOSED)
                    self.assertIn("own_prs_queued=7 GATE=closed", line)

    def test_every_not_started_state_counts(self):
        for state in sorted(gate.WAITING):
            api = FakeApi(pulls=[pull(7)], checks={SHA: [check(state)]})
            self.assertEqual(evaluate(api, numbers=[7]).gate, "closed", state)

    def test_queued_checks_on_the_second_page_are_seen(self):
        checks = [check("completed") for _ in range(100)] + [check("queued")]
        api = FakeApi(pulls=[pull(7)], checks={SHA: checks})
        self.assertEqual(evaluate(api, numbers=[7]).own_prs_queued, (7,))

    def test_running_checks_and_other_peoples_queues_do_not_close(self):
        api = FakeApi(
            pulls=[pull(7, "me"), pull(8, "other")],
            runs={SHA: [check("in_progress")]},
            checks={f"{8:040x}": [check("queued")]},
        )
        verdict = evaluate(api, authors=["me"], numbers=[999])
        self.assertEqual((verdict.own_prs_queued, verdict.gate), ((), "open"))
        self.assertFalse(any(f"{8:040x}" in p for p in api.paths))

    def test_a_rerun_is_aged_from_its_latest_start(self):
        rerun = run(48 * 60) | {"run_started_at": run(2)["created_at"]}
        self.assertEqual(evaluate(FakeApi([rerun])).ghosts_gt24h, 0)

    def test_json_output(self):
        status, line = invoke(["--json", "--repo", "a/b", *NONE], FakeApi(busy(2)))
        body = json.loads(line)
        self.assertEqual(status, gate.OPEN)
        self.assertEqual(
            (body["gate"], body["queued"], body["own_prs_queued"]), ("open", 2, [])
        )


class AuthorTest(unittest.TestCase):
    def test_matched_pull_requests_are_printed(self):
        api = FakeApi(pulls=[pull(7, "me"), pull(8, "me"), pull(9)])
        status, line = invoke(["--pr-author", "me"], api)
        self.assertEqual(status, gate.OPEN)
        self.assertIn("matched_prs=2 ", line)

    def test_an_author_with_no_open_pull_request_closes(self):
        api = FakeApi(pulls=[pull(7, "me")])
        for argv in (["--pr-author", "mee"], ["--pr-author", "me", "--pr-author", "x"]):
            with self.subTest(argv=argv):
                status, line = invoke(argv, api)
                self.assertEqual(status, gate.CLOSED)
                self.assertIn("unmatched_authors=", line)
                self.assertIn("GATE=closed", line)

    def test_it_can_be_declared_that_there_are_none(self):
        status, line = invoke(["--pr-author", "me", "--allow-no-own-prs"], FakeApi())
        self.assertEqual(status, gate.OPEN)
        self.assertIn("matched_prs=0 ", line)

    def test_bot_logins_are_accepted(self):
        api = FakeApi(pulls=[pull(7, "dependabot[bot]")])
        self.assertEqual(invoke(["--pr-author", "dependabot[bot]"], api)[0], 0)

    def test_what_is_not_a_login_is_refused_before_any_request(self):
        api = FakeApi()
        for bad in ("", "-a", "a b", "a_b", "@me", "me\n", "a" * 40, "x[bot]y"):
            with self.subTest(bad=bad):
                status, line = invoke([f"--pr-author={bad}", *NONE], api)
                self.assertEqual(status, gate.UNKNOWN)
                self.assertIn("not a GitHub login", line)
        self.assertEqual(api.paths, [])


class ClockTest(unittest.TestCase):
    def test_a_fast_or_slow_local_clock_closes(self):
        for skew in (301, -301, 25 * 3600, -25 * 3600):
            with self.subTest(skew=skew):
                status, line = invoke(NONE, FakeApi(busy(60)), now=NOW + skew)
                self.assertEqual(status, gate.UNKNOWN)
                self.assertIn("differ", line)

    def test_five_minutes_of_skew_is_allowed(self):
        for skew in (300, -300):
            self.assertEqual(invoke(NONE, FakeApi(), now=NOW + skew)[0], gate.OPEN)

    def test_ghosts_are_judged_by_the_server_date(self):
        # 23h58m old by the server; a local clock 4 minutes fast must not matter.
        api = FakeApi([run(24 * 60 - 2)])
        _, line = invoke(NONE, api, now=NOW + 240)
        self.assertIn("ghosts_gt24h=0 queued=1 ", line)

    def test_a_run_from_the_future_closes(self):
        ahead = run(-6)
        for entry in (ahead, run(1) | {"run_started_at": ahead["created_at"]}):
            status, line = invoke(NONE, FakeApi([entry]))
            self.assertEqual(status, gate.UNKNOWN)
            self.assertIn("future", line)
        self.assertEqual(invoke(NONE, FakeApi([run(-4)]))[0], gate.OPEN)

    def test_an_unusable_server_date_closes(self):
        for date in (float("nan"), None, "today"):
            with self.subTest(date=date):
                self.assertEqual(invoke(NONE, FakeApi(date=date))[0], gate.UNKNOWN)


class TruncationTest(unittest.TestCase):
    def assert_truncated(self, argv, api):
        status, line = invoke(argv, api)
        self.assertEqual(status, gate.UNKNOWN)
        self.assertIn("truncated", line)

    def test_run_listings(self):
        for status in ("queued", "in_progress"):
            with self.subTest(status):
                self.assert_truncated(NONE, FakeApi(totals={status: 5}))

    def test_the_page_cap(self):
        api = FakeApi(busy(1500))
        self.assert_truncated(NONE, api)
        calls = [p for p in api.paths if "status=queued" in p]
        self.assertEqual(len(calls), gate.MAX_PAGES)

    def test_repeated_entries_do_not_fill_the_total(self):
        same = run(1)
        self.assert_truncated(NONE, FakeApi([same, same]))

    def test_the_pull_request_listing(self):
        self.assert_truncated(NONE, FakeApi(totals={"pulls": 3}))
        api = FakeApi(pulls=[pull(n) for n in range(1, 101)], totals={"pulls": 120})
        self.assert_truncated(NONE, api)

    def test_the_listings_of_one_commit(self):
        for marker, key in (
            ("head_sha=", "workflow_runs"),
            ("check-runs", "check_runs"),
        ):

            def cut(path, marker=marker, key=key):
                if marker in path:
                    return reply({"total_count": 5, key: []})
                return FakeApi(pulls=[pull(7)])(path)

            with self.subTest(key):
                self.assert_truncated(["--prs", "7"], cut)

    def test_an_unusable_pull_request_count(self):
        for body in (
            None,
            {"total_count": 0},
            {"total_count": 0, "incomplete_results": True},
            {"total_count": "0", "incomplete_results": False},
        ):

            def api(path, body=body):
                return reply(body) if path.startswith("search/") else FakeApi()(path)

            with self.subTest(body=body):
                self.assertEqual(invoke(NONE, api)[0], gate.UNKNOWN)


class FailClosedTest(unittest.TestCase):
    def assert_closed(self, argv, api, **kwargs):
        status, line = invoke(argv, api, **kwargs)
        self.assertEqual(status, gate.UNKNOWN)
        self.assertIn("closed", line)
        self.assertNotIn("GATE=open", line)
        return line

    def test_an_api_error(self):
        def broken(path):
            raise gate.GateError("gh failed: CalledProcessError")

        self.assertIn("gh failed", self.assert_closed(NONE, broken))
        body = json.loads(self.assert_closed(["--json", *NONE], broken))
        self.assertEqual(body["gate"], "closed")

    def test_an_answer_that_is_not_a_response(self):
        line = self.assert_closed(NONE, lambda path: {"total_count": 0})
        self.assertIn("not a response", line)

    def test_an_unexpected_exception(self):
        def explode(path):
            raise OSError("network")

        self.assert_closed(NONE, explode)

    def test_an_error_in_any_one_request(self):
        for marker in ("status=in_progress", "/pulls?", "head_sha=", "check-runs"):

            def partial(path, marker=marker):
                if marker in path:
                    raise OSError("boom")
                return FakeApi(pulls=[pull(7)])(path)

            with self.subTest(marker):
                self.assert_closed(["--prs", "7"], partial)

    def test_wrong_shaped_run_listings(self):
        def listing(total, runs):
            return {"total_count": total, "workflow_runs": runs}

        good = run(1)
        for body in (
            None,
            [],
            {"message": "rate limited"},
            listing(0, {}),
            listing(0, None),
            listing(-1, []),
            listing("0", []),
            listing(False, []),
            {"workflow_runs": []},
            listing(1, ["run"]),
            listing(1, [{}]),
            listing(1, [good | {"id": "1"}]),
            listing(1, [good | {"created_at": 5}]),
            listing(1, [good | {"run_started_at": 0}]),
            listing(1, [good | {"created_at": "yesterday"}]),
            listing(1, [good | {"created_at": "2030-01-02T11:00:00"}]),
        ):
            with self.subTest(body=body):
                self.assert_closed(NONE, lambda path, body=body: reply(body))

    def test_wrong_shaped_pull_requests(self):
        good = pull(7)
        for body in (
            None,
            {"message": "Not Found"},
            ["pr"],
            [good | {"number": "7"}],
            [good | {"user": None}],
            [good | {"head": None}],
            [good | {"head": {"sha": "../x"}}],
        ):

            def api(path, body=body):
                return reply(body) if "/pulls?" in path else FakeApi()(path)

            with self.subTest(body=body):
                self.assert_closed(NONE, api)

    def test_wrong_shaped_checks(self):
        for entry in ("x", {}, {"id": 1}, {"id": 1, "status": None}):
            with self.subTest(entry=entry):
                api = FakeApi(pulls=[pull(7)], checks={SHA: [entry]})
                self.assert_closed(["--prs", "7"], api)

    def test_listings_that_never_end(self):
        done = [check("completed") for _ in range(100 * gate.MAX_PAGES)]
        api = FakeApi(pulls=[pull(7)], checks={SHA: done})
        self.assertIn("too many", self.assert_closed(["--prs", "7"], api))
        many = [pull(n) for n in range(1, 100 * gate.MAX_PAGES + 1)]
        self.assertIn("too many", self.assert_closed(NONE, FakeApi(pulls=many)))

    def test_our_pull_requests_must_be_named(self):
        api = FakeApi()
        self.assertIn("--pr-author", self.assert_closed([], api))
        self.assert_closed(["--pr-author", ""], api)
        self.assertEqual(api.paths, [])

    def test_bad_numbers_are_a_usage_error(self):
        quiet = contextlib.redirect_stderr(io.StringIO())
        with quiet, self.assertRaises(SystemExit) as caught:
            invoke(["--prs", "seven"], FakeApi())
        self.assertEqual(caught.exception.code, 2)

    def test_paging_stops_only_on_a_short_page(self):
        # A total that understates the listing must not hide later pages.
        api = FakeApi(busy(150), totals={"queued": 1})
        self.assertEqual(evaluate(api).queued, 150)

    def test_a_bad_repository(self):
        api = FakeApi()
        for bad in ("a/b/c", "a/..", "a/b?x=1", "nope"):
            self.assert_closed(["--repo", bad, *NONE], api)
        self.assert_closed(NONE, api, remote="not a url")
        self.assertEqual(api.paths, [])


class RepositoryTest(unittest.TestCase):
    def test_remote_url_forms(self):
        for url in (
            "https://github.com/example/project\n",
            "https://github.com/example/project.git",
            "git@github.com:example/project.git",
            "ssh://git@github.com/example/project/",
            "http://user@127.0.0.1:8080/git/example/project",
        ):
            self.assertEqual(gate.parse_repository(url), "example/project", url)

    def test_refused_urls_are_not_echoed(self):
        with self.assertRaises(gate.GateError) as caught:
            gate.parse_repository("https://token-value@host/only$")
        self.assertNotIn("token-value", str(caught.exception))


HEADERS = "HTTP/2.0 200 OK\nContent-Type: application/json\r\n"
DATE = "Date: Wed, 02 Jan 2030 12:00:00 GMT\r\n"


class AdapterTest(unittest.TestCase):
    def setUp(self):
        self.calls = []

    def runner(self, stdout):
        def fake(argv, **options):
            self.calls.append((argv, options))
            if isinstance(stdout, Exception):
                raise stdout
            return SimpleNamespace(stdout=stdout)

        return fake

    def test_gh_api_is_a_get_that_keeps_the_date(self):
        out = HEADERS + DATE + '\r\n{"a": 1}'
        got = gate.gh_api(self.runner(out))("repos/x/y")
        self.assertEqual(got, gate.Response({"a": 1}, NOW))
        argv, options = self.calls[0]
        self.assertEqual(argv, ["gh", "api", "-i", "--method", "GET", "repos/x/y"])
        self.assertNotIn("shell", options)
        self.assertTrue(options["check"])

    def test_origin_url(self):
        self.assertEqual(gate.origin_url(self.runner("u\n"))(), "u\n")
        self.assertEqual(self.calls[0][0], ["git", "remote", "get-url", "origin"])

    def test_failures_become_gate_errors(self):
        for stdout in (
            FileNotFoundError(),
            "<html>",
            '{"a": 1}',
            "HTTP/2.0 500 Error\n" + DATE + "\n{}",
            HEADERS + "\n{}",
            HEADERS + DATE + DATE + "\n{}",
            HEADERS + "Date: yesterday\n\n{}",
            HEADERS + "Date: Wed, 02 Jan 2030 12:00:00\n\n{}",
            HEADERS + DATE + "\n<html>",
        ):
            with self.subTest(stdout=stdout), self.assertRaises(gate.GateError):
                gate.gh_api(self.runner(stdout))("p")


if __name__ == "__main__":
    unittest.main()
