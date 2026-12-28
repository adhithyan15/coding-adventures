"""What a "proved" answer is allowed to rest on.

Each test here is a way a proof could be quietly wrong: a job left out, a
rule encoded as "never", a promise that holds only because nothing can be
published, a command that merely *mentions* the check.
"""

import time

import pytest
from brute_force_solver import BruteForceSolver
from coding_adventures_test_bootstrap.pbt import for_all, gen_int, gen_list
from corpus import (
    BUILD,
    CHECK,
    CHECKOUT,
    DOWNLOAD,
    PUBLISH,
    UPLOAD,
    WORK,
    WORKFLOWS,
    disagreements,
    job,
    pipeline,
    publisher,
)

from coding_adventures_github_actions_simulator import (
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    RunRequest,
    ScriptedExecutor,
    Simulator,
    Unresolved,
    VirtualClock,
    load_workflow,
)
from coding_adventures_github_actions_simulator.invariants import verdicts
from coding_adventures_github_actions_simulator.sat import PROVABLE, encode, prove
from coding_adventures_github_actions_simulator.simulator import path_matches

SOLVER = BruteForceSolver()
# A check step that never runs: I1 then asks for checked output, and none is.
NEVER_CHECKS = [CHECK[0], "if: false"]


def test_a_job_that_only_a_rerun_runs_still_counts_for_the_token():
    workflow = load_workflow(
        pipeline(
            job("build", [BUILD, CHECK]),
            job(
                "only-rerun",
                ["uses: actions/checkout@v7", "run: npm ci"],
                condition="github.run_attempt != 1",
                write=True,
            ),
        )
    )
    proof = prove(workflow, "I4", SOLVER)
    assert proof.status == "counterexample"


@pytest.mark.parametrize("name", sorted(WORKFLOWS))
def test_solver_and_enumeration_agree_on_job_conditions(name):
    assert disagreements(WORKFLOWS[name], SOLVER) == []


@pytest.mark.parametrize("invariant", ["I1", "I7"])
def test_a_promise_about_an_impossible_publish_is_not_proved(invariant):
    text = pipeline(
        job("build", [BUILD, CHECK, UPLOAD]),
        job(
            "publish", [DOWNLOAD, CHECKOUT, PUBLISH], needs=["build"], condition="false"
        ),
    )
    proof = prove(load_workflow(text), invariant, SOLVER)
    assert (proof.status, proof.note) == ("unresolved", "vacuous: publish unreachable")


def test_a_lost_runner_is_not_forgiven_by_continue_on_error():
    """Only a lost runner can fail this build, and then the publish runs."""
    text = pipeline(
        job("build", [BUILD, UPLOAD, [WORK, "continue-on-error: true"]]),
        job(
            "publish",
            [DOWNLOAD, CHECKOUT, PUBLISH, NEVER_CHECKS],
            needs=["build"],
            condition="failure()",
        ),
    )
    workflow = load_workflow(text)
    proof = prove(workflow, "I1", SOLVER)
    assert proof.status == "counterexample"
    assert any(name.startswith("lose ") for name in proof.faults), proof.faults
    assert disagreements(text, SOLVER) == []


def test_a_job_timeout_can_leave_unchecked_output_to_a_cancelled_step():
    """`cancelled()` is true after a time-out, so this publishes what it has."""
    here = publisher("code/programs/typescript/app/dist")
    last = [*here, "if: cancelled()"]
    text = pipeline(job("build", [CHECKOUT, BUILD, WORK, last, NEVER_CHECKS]))
    workflow = load_workflow(text)
    encoded = prove(workflow, "I1", SOLVER, with_cancel=False)
    assert encoded.status == "counterexample"
    assert any(name.startswith("timeout ") for name in encoded.faults), encoded.faults
    assert disagreements(text, SOLVER) == []


def test_the_note_says_what_was_and_was_not_covered():
    workflow = load_workflow(WORKFLOWS["chain, gated publish"])
    note = prove(workflow, "I1", SOLVER).note
    for phrase in ("first attempt", "lose its runner", "time limit", "cancelled"):
        assert phrase in note
    assert "Not covered: empty build output" in note
    assert "Assumed: the build writes only its app's dist" in note
    names = {name.split(" ")[0] for name, _ in encode(workflow, "I5").inputs}
    assert names == {"fail", "lose", "timeout", "cancel", "ref-main"}


@pytest.mark.parametrize(
    "script",
    [
        f"{BUILD[0][5:]} || true",
        "npm run build",
        "echo skipping check-dist",
        "cd code/programs/typescript/app && echo skipping check-dist",
        "node check-dist-cli.mjs dist || true",
    ],
)
def test_only_the_canonical_build_and_check_are_believed(script):
    text = pipeline(job("build", [[f"run: {script}"]]))
    workflow = load_workflow(text)
    step = workflow.job("build").steps[0]
    assert not step.builds and not step.checks_dist
    assert prove(workflow, "I1", SOLVER).status == "unresolved"


def test_checking_another_app_is_not_a_check():
    other = [CHECK[0].replace("typescript/app", "typescript/other")]
    text = pipeline(job("build", [BUILD, other]))
    assert any("more than one app" in n for n in load_workflow(text).unresolved)


@pytest.mark.parametrize(
    "where", ["step", "job defaults", "workflow defaults", "working-directory"]
)
def test_a_custom_shell_is_not_understood(where):
    text = pipeline(job("build", [BUILD, CHECK]))
    if where == "step":
        text = text.replace("      - run:", "      - shell: true {0}\n        run:", 1)
    elif where == "job defaults":
        text = text.replace(
            "  build:\n", "  build:\n    defaults: {run: {shell: 'true {0}'}}\n"
        )
    elif where == "workflow defaults":
        text = "defaults: {run: {shell: 'true {0}'}}\n" + text
    else:
        text = text.replace(
            "      - run:", "      - working-directory: x\n        run:", 1
        )
    workflow = load_workflow(text)
    assert workflow.unresolved
    assert prove(workflow, "I1", SOLVER).status == "unresolved"


# ── path filters ────────────────────────────────────────────────────────

PIECES = ("a", "b", "/", "*", "**", "?", ".")


def recursive_matches(pattern, path):
    """The obvious definition: slow, and easy to believe."""
    if not pattern:
        return not path
    if pattern.startswith("**"):
        ends = range(len(path) + 1)
        return any(recursive_matches(pattern[2:], path[i:]) for i in ends)
    if pattern[0] == "*":
        limit = len(path.split("/")[0])
        return any(recursive_matches(pattern[1:], path[i:]) for i in range(limit + 1))
    if not path:
        return False
    if pattern[0] != path[0] and (pattern[0] != "?" or path[0] == "/"):
        return False
    return recursive_matches(pattern[1:], path[1:])


def test_path_filters_agree_with_the_recursive_definition():
    def prop(pattern, path):
        glob = "".join(PIECES[i] for i in pattern)
        name = "".join(("a", "b", "/", ".", "\n")[i] for i in path)
        return path_matches(glob, name) is recursive_matches(glob, name)

    result = for_all(
        prop,
        gen_list(gen_int(0, len(PIECES) - 1), 0, 6),
        gen_list(gen_int(0, 4), 0, 7),
        count=2000,
        seed=2026,
    )
    assert result.passed, result


def test_a_hostile_path_pattern_finishes_quickly():
    started = time.monotonic()
    assert not path_matches("*a*a*a*a*a*a*a*a*a*ab", "a" * 10_000)
    # Backtracking would need about 10^30 steps here; this needs about 10^5.
    assert time.monotonic() - started < 5.0


def test_an_enormous_pattern_is_unresolved():
    with pytest.raises(Unresolved):
        path_matches("a" * 501, "a")


# ── output the check never saw ──────────────────────────────────────────

_APP = "code/programs/typescript/app"
_WIDE = [UPLOAD[0], "with: {name: site, path: .}"]
_PACKAGE = "run: (cd code/packages/typescript/lib && npm run build)"
_OTHER = [BUILD[0].replace("typescript/app", "typescript/other")]


@pytest.mark.parametrize(
    ("steps", "reason"),
    [
        ([BUILD, CHECK, _WIDE], "not exactly the built app's `dist`"),
        ([BUILD, CHECK, WORK, UPLOAD], "after the check"),
        ([BUILD, CHECK, _PACKAGE, UPLOAD], "after the check"),
        ([_OTHER, BUILD, CHECK, UPLOAD], "more than one app"),
        ([UPLOAD], "not exactly the built app's `dist`"),
        ([BUILD, CHECK, [PUBLISH[0], PUBLISH[1].replace("site}", ".}")]], "neither"),
    ],
)
def test_output_the_check_never_saw_is_never_proved(steps, reason):
    workflow = load_workflow(pipeline(job("build", steps)))
    assert any(reason in note for note in workflow.unresolved), workflow.unresolved
    for invariant in PROVABLE:
        assert prove(workflow, invariant, SOLVER).status == "unresolved"
    # The simulator says the same: nothing is reported as holding.
    simulator = Simulator(
        ScriptedExecutor(),
        VirtualClock(),
        ArtifactStore(),
        GhPagesRemote(),
        ConcurrencyController(),
    )
    simulator.submit(RunRequest("r", workflow))
    assert "held" not in verdicts(simulator.run()).values()


def test_a_guard_after_the_check_is_fine():
    guard = 'run: echo "no" && exit 1'
    workflow = load_workflow(pipeline(job("build", [BUILD, CHECK, guard, UPLOAD])))
    assert workflow.unresolved == ()


@pytest.mark.parametrize(
    ("path", "touches"),
    [
        (f"{_APP}/dist", True),
        (f"./{_APP}/dist/", True),
        (f"{_APP}/dist/assets", True),
        (_APP, True),
        (".", True),
        ("../elsewhere", True),
        ("site", False),
        (f"{_APP}/distant", False),
    ],
)
def test_a_download_after_the_check_must_not_reach_dist(path, touches):
    """The reviewer's case: an unchecked build is pulled over the checked one."""
    raw = [UPLOAD[0], UPLOAD[1].replace("name: site", "name: raw")]
    pull = [DOWNLOAD[0], f"with: {{name: raw, path: {path}}}"]
    text = pipeline(
        job("unchecked", [BUILD, raw]),
        job("build", [BUILD, CHECK, pull, UPLOAD], needs=["unchecked"]),
    )
    workflow = load_workflow(text)
    assert any("download after the check" in n for n in workflow.unresolved) is touches
    proof = prove(workflow, "I1", SOLVER)
    simulator = Simulator(
        ScriptedExecutor(),
        VirtualClock(),
        ArtifactStore(),
        GhPagesRemote(),
        ConcurrencyController(),
    )
    simulator.submit(RunRequest("r", workflow))
    verdict = verdicts(simulator.run())["I1"]
    if touches:
        assert proof.status == verdict == "unresolved"
    else:
        assert workflow.unresolved == ()
