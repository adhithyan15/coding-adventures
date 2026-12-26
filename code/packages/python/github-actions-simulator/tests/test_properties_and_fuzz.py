"""Properties over random job graphs, and fuzzing of the two parsers.

Both use the repository's own engines from ``coding-adventures-test-bootstrap``.
"""

import contextlib

import pytest
from coding_adventures_test_bootstrap.fuzz import fuzz_text
from coding_adventures_test_bootstrap.pbt import (
    for_all,
    gen_bool,
    gen_int,
    gen_list,
    gen_tuple,
)
from conftest import BAD, GOOD

from coding_adventures_github_actions_simulator import (
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    Rule,
    RunRequest,
    ScriptedExecutor,
    Simulator,
    StepResult,
    Unresolved,
    VirtualClock,
    WorkflowError,
    load_workflow,
    parse,
)

# PyYAML raises IndexError, AttributeError and friends for these.
HOSTILE_YAML = ('!!int ""', '!!float ""', '!!float "_"', "!!timestamp abc")

CONDITIONS = ("", "always()", "failure()", "github.ref == 'refs/heads/main'")

# Per job: which earlier jobs it needs (bit mask), its `if`, whether its step
# fails, and whether that step is `continue-on-error`.
GRAPHS = gen_list(
    gen_tuple(gen_int(0, 15), gen_int(0, 3), gen_bool(), gen_bool()), 1, 4
)


def build(graph):
    lines = ["on: push", "permissions: {contents: read}", "jobs:"]
    rules = []
    for number, (mask, condition, fails, tolerated) in enumerate(graph):
        needs = [f"j{i}" for i in range(number) if mask >> i & 1]
        lines += [f"  j{number}:", f"    needs: [{', '.join(needs)}]"]
        if CONDITIONS[condition]:
            lines.append(f'    if: "{CONDITIONS[condition]}"')
        lines += ["    steps:", "      - run: work"]
        if tolerated:
            lines.append("        continue-on-error: true")
        if fails:
            rules.append(Rule(StepResult(status="failure"), job=f"j{number}"))
    return load_workflow("\n".join(lines)), tuple(rules)


def play(graph):
    workflow, rules = build(graph)
    simulator = Simulator(
        ScriptedExecutor(rules),
        VirtualClock(),
        ArtifactStore(),
        GhPagesRemote(),
        ConcurrencyController(),
    )
    simulator.submit(RunRequest("r", workflow))
    return workflow, simulator.run()


def check(prop, *generators, count=300):
    result = for_all(prop, *generators, count=count, seed=2026)
    assert result.passed, result


def test_no_job_runs_past_a_failed_upstream_job_unless_it_asks():
    def prop(graph):
        workflow, trace = play(graph)
        results = trace.runs["r"].jobs
        for job in workflow.jobs:
            job_id = job.id
            upstream = [results[a] for a in workflow.ancestors(job_id)]
            asked = CONDITIONS[graph[int(job_id[1:])][1]] in ("always()", "failure()")
            if results[job_id] != "skipped" and "failure" in upstream and not asked:
                return False
        return True

    check(prop, GRAPHS)


def test_a_skipped_upstream_job_skips_by_default():
    def prop(graph):
        workflow, trace = play(graph)
        results = trace.runs["r"].jobs
        for job in workflow.jobs:
            condition = CONDITIONS[graph[int(job.id[1:])][1]]
            if condition in ("", CONDITIONS[3]):
                clean = all(results[a] == "success" for a in workflow.ancestors(job.id))
                if (results[job.id] == "skipped") is clean:
                    return False
        return True

    check(prop, GRAPHS)


def test_every_job_settles_and_the_run_reflects_failures():
    def prop(graph):
        workflow, trace = play(graph)
        run = trace.runs["r"]
        failed = "failure" in run.jobs.values()
        return len(run.jobs) == len(workflow.jobs) and run.conclusion == (
            "failure" if failed else "success"
        )

    check(prop, GRAPHS)


def test_the_same_inputs_give_the_same_trace():
    check(lambda graph: play(graph)[1] == play(graph)[1], GRAPHS)


def typed_only(call):
    def target(text):
        with contextlib.suppress(WorkflowError, Unresolved):
            call(text)

    return target


def test_fuzz_the_workflow_loader():
    report = fuzz_text(
        typed_only(load_workflow),
        seed=2026,
        iterations=1500,
        max_input_bytes=2048,
        initial_corpus=[
            GOOD,
            BAD,
            "a: &x [*x]",
            "on: push\njobs: {a: {steps: []}}",
            *HOSTILE_YAML,
        ],
    )
    assert report.is_clean, report


@pytest.mark.parametrize("value", HOSTILE_YAML)
def test_hostile_tags_raise_a_typed_error(value):
    with pytest.raises(WorkflowError):
        load_workflow(f"on: push\njobs: {value}\n")


def test_fuzz_the_expression_parser():
    report = fuzz_text(
        typed_only(parse),
        seed=2026,
        iterations=4000,
        max_input_bytes=1200,
        initial_corpus=[
            "always()",
            "${{ !cancelled() && github.ref == 'a' }}",
            "((true))",
        ],
    )
    assert report.is_clean, report


def test_mutated_real_workflows_never_crash_the_simulator():
    """Cut a line out of a good workflow, or repeat one, and run what loads."""
    lines = GOOD.splitlines()

    def prop(index, repeat):
        line = lines[index % len(lines)]
        changed = list(lines)
        changed[index % len(lines)] = f"{line}\n{line}" if repeat else ""
        try:
            workflow = load_workflow("\n".join(changed))
        except WorkflowError:
            return True
        simulator = Simulator(
            ScriptedExecutor(),
            VirtualClock(),
            ArtifactStore(),
            GhPagesRemote(),
            ConcurrencyController(),
        )
        simulator.submit(RunRequest("r", workflow))
        simulator.run()
        return True

    check(prop, gen_int(0, 1000), gen_bool())
