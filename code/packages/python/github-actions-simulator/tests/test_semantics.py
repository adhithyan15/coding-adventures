"""One test per GitHub behaviour in the spec, and per fake."""

from dataclasses import replace

import pytest
from conftest import CHECK_STEP, DIST, GOOD

from coding_adventures_github_actions_simulator import (
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    PushFault,
    Rule,
    RunRequest,
    ScriptedExecutor,
    Simulator,
    StepResult,
    VirtualClock,
    load_workflow,
    violations,
)
from coding_adventures_github_actions_simulator.fakes import Content


def make(rules=(), groups=None, pushes=()):
    return Simulator(
        ScriptedExecutor(tuple(rules)),
        VirtualClock(),
        ArtifactStore(),
        GhPagesRemote(faults=tuple(pushes)),
        groups or ConcurrencyController(),
    )


def play(text, rules=(), **request):
    simulator = make(rules)
    simulator.submit(RunRequest("r", load_workflow(text), **request))
    return simulator.run()


def fail(label, status="failure", **extra):
    return Rule(StepResult(status=status, **extra), label=label)


def ran(trace):
    return [(e.job, e.step, e.detail) for e in trace.of_kind("step_end")]


def test_a_healthy_run_publishes_the_checked_build():
    trace = play(GOOD)
    assert trace.runs["r"].conclusion == "success"
    assert [p.content.sha for p in trace.publications] == ["c1"]
    assert not any(violations(trace).values())


@pytest.mark.parametrize(
    "request_",
    [
        {"ref": "refs/heads/other"},
        {"changed": ("docs/x.md",)},
        {"event": "workflow_dispatch"},
        {"event": "schedule"},
    ],
)
def test_events_that_start_no_run(request_):
    assert play(GOOD, **request_).runs == {}


def test_a_matching_path_starts_a_run():
    assert "r" in play(GOOD, changed=("app/x",)).runs


def test_a_failed_job_skips_its_dependents():
    trace = play(GOOD, [fail("install")])
    assert trace.runs["r"].jobs == {"build": "failure", "publish": "skipped"}


@pytest.mark.parametrize(
    ("condition", "publish"),
    [("always()", "failure"), ("failure()", "failure"), ("cancelled()", "skipped")],
)
def test_status_functions_override_the_skip(condition, publish):
    text = GOOD.replace(
        "    needs: build\n", f"    needs: build\n    if: {condition}\n"
    )
    # publish runs, then fails because there is no artifact
    assert play(text, [fail("install")]).runs["r"].jobs["publish"] == publish


def test_step_continue_on_error_hides_the_failure_from_later_steps():
    text = GOOD.replace(
        "      - name: Install\n",
        "      - name: Install\n        continue-on-error: true\n",
    )
    trace = play(text, [fail("install")])
    assert trace.runs["r"].conclusion == "success"
    assert violations(trace)["I5"]


def test_job_continue_on_error_keeps_the_run_green():
    text = GOOD.replace(
        "    needs: build\n", "    needs: build\n    continue-on-error: true\n"
    )
    trace = play(text, [fail("publish")])
    assert trace.runs["r"].conclusion == "success"
    assert violations(trace)["I5"]


def test_step_if_after_a_failure():
    text = GOOD.replace(
        "      - name: Check\n", "      - name: Check\n        if: failure()\n"
    )
    trace = play(text, [fail("build")])
    assert ("build", 3, "success") in ran(trace)
    # The partial output passes the check but is still not a successful build.
    assert not trace.publications


def test_job_timeout_cancels_and_gives_always_steps_a_grace():
    text = GOOD.replace(
        "      - name: Check\n", "      - name: Check\n        if: always()\n"
    )
    trace = play(text, [fail("build", "hang")])
    assert trace.runs["r"].jobs["build"] == "cancelled"
    assert trace.runs["r"].conclusion == "cancelled"
    assert ("build", 3, "success") in ran(trace)
    assert not violations(trace)["I6"]


def test_step_timeout_is_a_step_failure():
    text = GOOD.replace(
        "        id: build\n", "        id: build\n        timeout-minutes: 2\n"
    )
    trace = play(text, [fail("build", "success", minutes=5)])
    assert trace.runs["r"].jobs["build"] == "failure"
    assert trace.of_kind("fault")[0].detail == "step timeout"


def test_runner_loss_runs_nothing_else_even_always_steps():
    text = GOOD.replace(
        "      - name: Check\n", "      - name: Check\n        if: always()\n"
    )
    trace = play(text, [fail("build", "runner_lost")])
    assert [step for _, step, _ in ran(trace)] == [0, 1, 2]


def test_cancellation_stops_the_run_but_not_always_steps():
    text = GOOD.replace(
        "      - name: Check\n", "      - name: Check\n        if: cancelled()\n"
    )
    trace = play(text, [fail("build", "cancel_run")])
    assert trace.runs["r"].conclusion == "cancelled"
    assert ("build", 3, "success") in ran(trace)
    assert trace.runs["r"].jobs["publish"] == "skipped"


PARALLEL = """
on: push
permissions: {contents: read}
jobs:
  a:
    timeout-minutes: 90
    steps: [{run: a}, {run: a2}]
  b:
    timeout-minutes: 90
    steps: [{run: b}]
  c:
    needs: [a, b]
    if: always()
    timeout-minutes: 9
    steps: [{run: c}]
"""


def test_cancellation_interrupts_parallel_jobs():
    trace = play(
        PARALLEL,
        [
            Rule(StepResult(minutes=50), job="a"),
            Rule(StepResult(status="cancel_run", minutes=2), job="b"),
        ],
    )
    assert trace.runs["r"].jobs == {"a": "cancelled", "b": "cancelled", "c": "success"}
    assert trace.runs["r"].conclusion == "cancelled"
    assert max(e.time for e in trace.events) < 10
    assert trace.unresolved  # `c` started after the cancellation


def test_a_read_only_token_cannot_write():
    trace = play(GOOD, [fail("build", "success", wants_write=True)])
    assert trace.runs["r"].conclusion == "failure"
    assert not trace.of_kind("wrote")


def test_a_write_token_in_a_build_job_is_seen():
    text = GOOD.replace(
        "    timeout-minutes: 60\n",
        "    timeout-minutes: 60\n    permissions: {contents: write}\n",
    )
    trace = play(text, [fail("build", "success", wants_write=True)])
    assert any("wrote" in item for item in violations(trace)["I4"])


def test_publishing_without_write_access_is_a_403():
    text = GOOD.replace("      contents: write\n", "      contents: read\n")
    trace = play(text)
    assert trace.runs["r"].conclusion == "failure" and not trace.publications


@pytest.mark.parametrize(
    ("old", "new", "conclusion"),
    [
        (
            DIST + "\n          if-no-files-found: error",
            DIST + "\n          if-no-files-found: warn",
            "failure",
        ),
        ("retention-days: 1", "retention-days: soon", "failure"),
        (
            "          name: site\n          path: site\n",
            "          path: site\n",
            "failure",
        ),
        ("--publish-dir site", "--publish-dir nowhere", "failure"),
        ("sparse-checkout: code/scripts", "sparse-checkout: docs", "failure"),
    ],
)
def test_artifact_and_publish_mistakes_fail_the_run(old, new, conclusion):
    rules = [fail("build", "success", empty_output=True)] if "warn" in new else []
    text = GOOD.replace(CHECK_STEP, "") if "warn" in new else GOOD
    assert play(text.replace(old, new), rules).runs["r"].conclusion == conclusion


def test_publishing_straight_from_dist():
    text = GOOD.replace("--publish-dir site", "--publish-dir " + DIST)
    assert play(text).runs["r"].conclusion == "failure"  # dist is in another job


def test_part_of_a_site_published_then_a_failure_breaks_all_or_nothing():
    second = """      - name: Second
        env:
          GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}
        run: >-
          python3 code/scripts/deploy_gh_pages.py
          --publish-dir site --destination-dir other
"""
    trace = play(GOOD + second, [fail("Second")])
    assert violations(trace)["I2"]


@pytest.mark.parametrize(
    ("kinds", "conclusion"),
    [
        (("network_after",), "success"),  # the fetch finds our commit at the tip
        (("network_after", "writer_after_push"), "failure"),  # it cannot tell
    ],
)
def test_a_lost_reply_after_the_push_leaves_the_site_complete(kinds, conclusion):
    simulator = make(pushes=[PushFault(kind, push=1) for kind in kinds])
    simulator.submit(RunRequest("r", load_workflow(GOOD)))
    trace = simulator.run()
    assert trace.runs["r"].conclusion == conclusion
    assert len(trace.publications) == 1 and not violations(trace)["I2"]


def test_rerun_reuses_the_runs_artifact():
    simulator = make([Rule(StepResult(status="failure"), label="publish", attempt=1)])
    workflow = load_workflow(GOOD)
    simulator.submit(RunRequest("r", workflow))
    simulator.rerun_failed("r", at=10)
    simulator.rerun_failed("r", at=20)  # already green: nothing to do
    simulator.rerun_failed("unknown", at=20)
    trace = simulator.run()
    assert trace.runs["r"].attempt == 2 and trace.runs["r"].conclusion == "success"
    assert [e.attempt for e in trace.of_kind("job_start") if e.job == "build"] == [1]


def test_rerunning_a_failed_build_reruns_dependents():
    simulator = make([Rule(StepResult(status="failure"), label="build", attempt=1)])
    simulator.submit(RunRequest("r", load_workflow(GOOD)))
    simulator.rerun_failed("r", at=10)
    assert simulator.run().runs["r"].conclusion == "success"


def test_a_run_id_is_used_once():
    simulator = make()
    workflow = load_workflow(GOOD)
    simulator.submit(RunRequest("r", workflow))
    simulator.submit(RunRequest("r", workflow))
    with pytest.raises(ValueError):
        simulator.run()


def pushes(simulator, workflow, count):
    for n in range(count):
        simulator.submit(RunRequest(f"r{n}", workflow, sha=f"c{n}", seq=n, at=n * 0.1))
    return simulator.run()


def test_single_queue_replaces_the_pending_run():
    workflow = load_workflow(GOOD.replace("  queue: max\n", ""))
    trace = pushes(make(), workflow, 3)
    assert [r.conclusion for r in trace.runs.values()] == [
        "success",
        "cancelled",
        "success",
    ]
    assert trace.of_kind("dropped") and not violations(trace)["I9"]


def test_cancel_in_progress_cancels_the_running_run():
    text = GOOD.replace("cancel-in-progress: false", "cancel-in-progress: true")
    trace = pushes(make(), load_workflow(text.replace("  queue: max\n", "")), 2)
    assert [r.conclusion for r in trace.runs.values()] == ["cancelled", "success"]
    assert [p.content.sha for p in trace.publications] == ["c1"]


def test_queue_max_runs_everything_in_order():
    trace = pushes(make(), load_workflow(GOOD), 3)
    assert [p.content.sha for p in trace.publications] == ["c0", "c1", "c2"]


def test_newest_first_would_break_ordering():
    groups = ConcurrencyController(newest_first=True)
    trace = pushes(make(groups=groups), load_workflow(GOOD), 3)
    assert violations(trace)["I3"]


def test_group_may_use_the_ref():
    text = GOOD.replace("group: app-pages", "group: g-${{ github.ref }}")
    trace = pushes(make(), load_workflow(text), 1)
    assert trace.runs["r0"].group == "g-refs/heads/main"


def test_a_full_queue_rejects_and_says_so():
    groups = ConcurrencyController()
    workflow = load_workflow(GOOD)
    groups.running["app-pages"] = "ghost"
    simulator = make(groups=groups)
    for n in range(101):
        simulator.submit(RunRequest(f"r{n}", workflow, seq=n, at=n * 0.1))
    trace = simulator.run(until=60)
    assert trace.runs["r100"].conclusion == "failure"
    assert trace.runs["r100"].jobs == {}
    assert trace.runs["r99"].conclusion == "pending"
    assert not trace.unresolved


def test_controller_forgets_a_waiting_run_that_finishes():
    groups = ConcurrencyController()
    groups.submit("g", "a", False, True)
    groups.submit("g", "b", False, True)
    assert groups.finish("g", "b") == ""
    assert groups.finish("g", "a") == ""


def test_without_concurrency_a_slow_older_run_wins():
    workflow = load_workflow(GOOD)
    workflow = replace(workflow, concurrency=None)
    simulator = make([Rule(StepResult(minutes=20), label="build", run_id="r0")])
    assert violations(pushes(simulator, workflow, 2))["I3"]


def test_unparsable_condition_never_passes():
    text = GOOD.replace("    needs: build\n", "    needs: build\n    if: env.X\n")
    trace = play(text)
    assert trace.unresolved and trace.runs["r"].jobs["publish"] == "skipped"


def test_evaluation_problem_never_passes():
    text = GOOD.replace(
        "    needs: build\n", "    needs: build\n    if: success() == 'x'\n"
    )
    assert play(text).unresolved


@pytest.mark.parametrize(
    "bad",
    [
        lambda: StepResult(status="meh"),
        lambda: StepResult(minutes=-1),
        lambda: PushFault("meh"),
    ],
)
def test_fakes_validate_their_settings(bad):
    with pytest.raises(ValueError):
        bad()


def test_artifact_store_expiry_and_conflicts():
    store = ArtifactStore()
    content = Content("c", 1, "refs/heads/main", "r", True, True, False)
    assert store.upload("r", "s", content, 0, 1) == ""
    assert store.upload("r", "s", content, 0, 1)
    assert store.upload("r", "s", content, 0, 1, overwrite=True) == ""
    assert store.download("r", "s", 10) == (content, "")
    assert store.download("r", "s", 2000)[1] == "artifact expired"
    assert store.download("other", "s", 10)[1] == "artifact not found"


def test_the_clock_never_goes_backwards():
    clock = VirtualClock()
    clock.advance_to(5)
    clock.advance_to(1)
    assert clock.now == 5
