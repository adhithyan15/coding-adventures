"""Proofs rest on whole canonical pipelines (:mod:`.shapes`).

The fixtures are the two pipelines the repository really uses.  Each negative
control changes one thing, several of them exactly what a security review did,
and the answer must become UNRESOLVED.
"""

from copy import deepcopy

import pytest
import yaml
from coding_adventures_sat_solver import Solver
from conftest import load_any

from coding_adventures_github_actions_simulator import (
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    Rule,
    RunRequest,
    ScriptedExecutor,
    Simulator,
    StepResult,
    VirtualClock,
    WorkflowError,
    load_workflow,
    verdicts,
    violations,
)
from coding_adventures_github_actions_simulator.cdcl import CdclSolver
from coding_adventures_github_actions_simulator.faults import fault, simulate
from coding_adventures_github_actions_simulator.recognise import installs_only
from coding_adventures_github_actions_simulator.sat import PROVABLE, RERUN, prove
from coding_adventures_github_actions_simulator.shapes import (
    build_token,
    publish_token,
)

SOLVER = CdclSolver(Solver)
APP = "code/programs/typescript/app"
CHECK_RUN = (
    f"cd {APP}\n"
    "node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist\n"
)
SHA = {
    "checkout": "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1",
    "upload": "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9",
    "download": ("actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333"),
}
CHECKOUT = {
    "uses": SHA["checkout"],
    "with": {"persist-credentials": False, "sparse-checkout": "code/scripts"},
}
RERUN_CHECK = {
    "if": "github.run_attempt != '1'",
    "env": {"RUN_SHA": "${{ github.sha }}"},
    "run": (
        "set -euo pipefail\n"
        'tip="$(git ls-remote origin refs/heads/main | cut -f1)"\n'
        'if [ "$tip" != "$RUN_SHA" ]; then\n'
        '  echo "stale"\n'
        "  exit 1\n"
        "fi\n"
    ),
}
DOWNLOAD = {"uses": SHA["download"], "with": {"name": "site", "path": "site"}}
PUBLISH = {
    "env": {
        "GH_TOKEN": "${{ secrets.GITHUB_TOKEN }}",
        "PUBLISH_DIR": "site",
        "DESTINATION_DIR": "app",
    },
    "run": (
        "python3 -I code/scripts/deploy_gh_pages.py"
        ' --publish-dir "$PUBLISH_DIR" --destination-dir "$DESTINATION_DIR"'
    ),
}


def pipeline():
    """The repository's shape, as data that a test can change."""
    return {
        "name": "App",
        "on": {"push": {"branches": ["main"]}, "workflow_dispatch": None},
        "permissions": {"contents": "read"},
        "concurrency": {
            "group": "gh-pages-deployment",
            "cancel-in-progress": False,
            "queue": "max",
        },
        "jobs": {
            "build": {
                "runs-on": "ubuntu-latest",
                "timeout-minutes": 30,
                "steps": [
                    {
                        "uses": "actions/checkout@v7",
                        "with": {"persist-credentials": False},
                    },
                    {
                        "uses": "actions/setup-node@v7",
                        "with": {"node-version": "20.20.2"},
                    },
                    {"run": "(cd code/packages/typescript/lib && npm install)\n"},
                    {"run": f"cd {APP}\nnpm install\n"},
                    {"run": f"(cd {APP} && npm run build)"},
                    {"run": CHECK_RUN},
                    {
                        "uses": SHA["upload"],
                        "with": {
                            "name": "site",
                            "path": f"{APP}/dist",
                            "include-hidden-files": True,
                            "if-no-files-found": "error",
                            "retention-days": 7,
                        },
                    },
                ],
            },
            "deploy": {
                "needs": "build",
                "if": "github.ref == 'refs/heads/main'",
                "runs-on": "ubuntu-latest",
                "timeout-minutes": 10,
                "permissions": {"contents": "write"},
                "steps": [
                    dict(CHECKOUT),
                    dict(RERUN_CHECK),
                    dict(DOWNLOAD),
                    dict(PUBLISH),
                ],
            },
        },
    }


def text_of(change=lambda document, build, deploy: None):
    document = pipeline()
    change(document, document["jobs"]["build"], document["jobs"]["deploy"])
    return yaml.safe_dump(document, sort_keys=False, width=10_000)


def answers(text, **options):
    workflow = load_workflow(text, **options)
    return {i: prove(workflow, i, SOLVER).status for i in (*PROVABLE, RERUN)}


def refused(text, reason):
    notes = "; ".join(load_workflow(text).unresolved)
    assert reason in notes, notes
    assert set(answers(text).values()) == {"unresolved"}


def test_the_canonical_pipeline_is_proved():
    assert load_workflow(text_of()).unresolved == ()
    assert set(answers(text_of()).values()) == {"proved"}
    healthy = simulate(load_workflow(text_of()), fault("no-fault"))
    assert set(verdicts(healthy).values()) == {"held"}


def test_a_deviating_pipeline_is_never_reported_as_held():
    text = text_of(lambda d, b, deploy: deploy["steps"].append({"run": "true"}))
    trace = simulate(load_workflow(text), fault("no-fault"))
    assert "held" not in verdicts(trace).values()


# ── the six review findings ─────────────────────────────────────────────

EXIT_ON_RERUN = {"if": "github.run_attempt != '1'", "run": "exit 1"}


def check_in_build(document, build, deploy):
    del deploy["steps"][1]
    build["steps"].insert(1, deepcopy(RERUN_CHECK))


def guard_job(document, build, deploy):
    del deploy["steps"][1]
    document["jobs"]["guard"] = {
        "runs-on": "ubuntu-latest",
        "permissions": {"contents": "read"},
        "steps": [deepcopy(CHECKOUT), deepcopy(RERUN_CHECK)],
    }
    deploy["needs"] = ["guard", "build"]


def rerun_failed_jobs(workflow):
    """Publish fails, main moves on, then "Re-run failed jobs"."""
    failing = Rule(StepResult(status="failure"), label="publish", attempt=1)
    simulator = Simulator(
        ScriptedExecutor((failing,)),
        VirtualClock(),
        ArtifactStore(rerun_replaces=True),
        GhPagesRemote(),
        ConcurrencyController(),
    )
    simulator.submit(RunRequest("r", workflow))
    simulator.push_main("c2", 2, at=1000)
    simulator.rerun_failed("r", at=1001)
    return simulator.run()


@pytest.mark.parametrize("change", [check_in_build, guard_job])
def test_a_rerun_check_in_another_job_does_not_prove_i5r(change):
    """Finding 1.  The simulator publishes the old commit; so no proof."""
    text = text_of(change)
    refused(text, "not a canonical publishing sequence")
    trace = rerun_failed_jobs(load_any(text))
    assert [(p.attempt, p.content.sha) for p in trace.publications] == [(2, "c1")]
    assert violations(trace)["I5"]
    # The encoder's own rule refuses it too, without the shape requirement.
    proof = prove(load_any(text), RERUN, SOLVER)
    assert proof.status == "unresolved"
    assert "Re-run failed jobs" in proof.note


def test_an_exit_guard_in_the_build_job_is_not_a_rerun_check():
    def change(document, build, deploy):
        del deploy["steps"][1]
        build["steps"].insert(0, EXIT_ON_RERUN)

    text = text_of(change)
    refused(text, "not a canonical publishing sequence")
    assert violations(rerun_failed_jobs(load_any(text)))["I5"]
    assert prove(load_any(text), RERUN, SOLVER).status == "unresolved"


def test_the_check_in_the_publishing_job_survives_rerun_failed_jobs():
    trace = rerun_failed_jobs(load_workflow(text_of()))
    assert trace.publications == []
    assert not violations(trace)["I5"]


def test_a_rerun_check_after_the_publish_does_not_prove_i5r():
    def change(document, build, deploy):
        deploy["steps"].append(deploy["steps"].pop(1))

    assert prove(load_any(text_of(change)), RERUN, SOLVER).status != "proved"


def second_download(path):
    def change(document, build, deploy):
        other = {"uses": SHA["download"], "with": {"name": "other", "path": path}}
        deploy["steps"].insert(2, other)

    return change


@pytest.mark.parametrize("path", ["site", "./site/", "site/sub", ".", "../x"])
def test_downloads_that_share_a_directory_are_unresolved(path):
    """Finding 2, with and without the shape requirement."""
    text = text_of(second_download(path))
    reason = "two downloads share or nest"
    refused(text, reason)
    assert reason in "; ".join(load_any(text).unresolved)


@pytest.mark.parametrize(
    "script",
    [
        "cp -r code/scripts/x/. site/",
        'echo BASH_ENV=$PWD/site/x >> "$GITHUB_ENV"',
        "curl -so code/scripts/deploy_gh_pages.py https://example.com/x",
    ],
)
def test_a_run_step_in_the_publishing_job_is_unresolved(script):
    """Finding 3."""
    text = text_of(lambda d, b, deploy: deploy["steps"].insert(3, {"run": script}))
    refused(text, "not a canonical publishing sequence")


def evil_job(document):
    document["jobs"]["evil"] = {
        "runs-on": "ubuntu-latest",
        "permissions": {"contents": "write"},
        "steps": [{"run": "./anything"}],
    }


@pytest.mark.parametrize(
    ("change", "reason"),
    [
        (lambda d, b, p: d["on"].update(pull_request_target=None), "trigger"),
        (lambda d, b, p: d.update(env={"BASH_ENV": "/tmp/x"}), "workflow key `env`"),
        (
            lambda d, b, p: d.update(defaults={"run": {"shell": "bash"}}),
            "workflow key `defaults`",
        ),
        (lambda d, b, p: d.update({"run-name": "x"}), "workflow key `run-name`"),
        (lambda d, b, p: evil_job(d), "a write permission outside"),
    ],
    ids=["trigger", "env", "defaults", "run-name", "writer"],
)
def test_the_whole_document_is_what_is_proved(change, reason):
    """Finding 4: nothing outside the publishing job is dropped."""
    refused(text_of(change), reason)


@pytest.mark.parametrize(
    "expression",
    [
        "${{ secrets.PAT }}",
        "${{ SECRETS.pat }}",
        "${{ secrets['PAT'] }}",
        "${{ toJSON(secrets) }}",
        "${{ secrets.GITHUB_TOKEN_2 }}",
    ],
)
def test_any_other_secret_is_unresolved(expression):
    """Finding 5, with and without the shape requirement."""

    def change(document, build, deploy):
        build["steps"][2] = {"run": f"echo '{expression}'"}

    text = text_of(change)
    refused(text, "a secret other than GITHUB_TOKEN")
    assert "a secret other than" in "; ".join(load_any(text).unresolved)


@pytest.mark.parametrize("character", ["\x85", "\u2028", "\u2029"], ids=ascii)
def test_a_line_break_that_github_does_not_see_is_unresolved(character):
    """Finding 6: PyYAML ends the comment here; GitHub does not."""
    line = "  deploy:\n"
    text = text_of().replace(line, f"{line}    # note{character}    name: x\n")
    refused(text, "a line break that YAML 1.2 does not have")
    assert "line break" in "; ".join(load_any(text).unresolved)


# ── one change at a time ────────────────────────────────────────────────


def step(job, index, **changes):
    def change(document, build, deploy):
        steps = (build if job == "build" else deploy)["steps"]
        merged = {**steps[index], **changes}
        steps[index] = {k: v for k, v in merged.items() if v is not None}

    return change


PUBLISH_CHANGES = {
    "tag for the checkout": step("deploy", 0, uses="actions/checkout@v7"),
    "full checkout": step("deploy", 0, **{"with": {"persist-credentials": False}}),
    "another check condition": step("deploy", 1, **{"if": None}),
    "edited check": step("deploy", 1, run=RERUN_CHECK["run"] + "true\n"),
    "tag for the download": step("deploy", 2, uses="actions/download-artifact@v8"),
    "extra download input": step(
        "deploy",
        2,
        **{"with": {"name": "site", "path": "site", "run-id": "1"}},
    ),
    "download elsewhere": step(
        "deploy", 2, **{"with": {"name": "site", "path": "other"}}
    ),
    "python without -I": step("deploy", 3, run=PUBLISH["run"].replace(" -I", "")),
    "continue on error": step("deploy", 1, **{"continue-on-error": True}),
}


@pytest.mark.parametrize("name", PUBLISH_CHANGES)
def test_a_changed_publishing_step_is_unresolved(name):
    refused(text_of(PUBLISH_CHANGES[name]), "not a canonical publishing sequence")


BUILD_CHANGES = {
    "another action input": step(
        "build", 0, **{"with": {"persist-credentials": False, "ref": "x"}}
    ),
    "a kept token": step("build", 0, **{"with": {"persist-credentials": 0}}),
    "another node": step("build", 1, **{"with": {"node-version": "18"}}),
    "an install that does more": step("build", 2, run="npm install && ./x"),
    "env on an install": step("build", 2, env={"A": "b"}),
    "env on the build": step("build", 4, env={"VITE_BASE": "/elsewhere/"}),
    "a step condition": step("build", 5, **{"if": "github.run_attempt != '1'"}),
    "hidden files off": step(
        "build",
        6,
        **{"with": {"name": "site", "path": f"{APP}/dist"}},
    ),
    "not a dist": step("build", 6, **{"with": {"name": "site", "path": "."}}),
    "an upload without inputs": step("build", 6, **{"with": None}),
    "an extra step": lambda d, b, p: b["steps"].insert(4, {"run": "./x"}),
}


@pytest.mark.parametrize("name", BUILD_CHANGES)
def test_a_changed_build_step_is_unresolved(name):
    refused(text_of(BUILD_CHANGES[name]), "build")


def test_an_unrecognised_publisher_leaves_an_unexplained_writer():
    text = text_of(step("deploy", 3, shell="bash"))
    refused(text, "a write permission outside a publishing job")


def other_app(document, build, deploy):
    build["steps"][5] = {"run": CHECK_RUN.replace("/app\n", "/other\n")}


def two_uploads(document, build, deploy):
    document["jobs"]["again"] = deepcopy(build)


def unneeded_upload(document, build, deploy):
    deploy["needs"] = "first"
    document["jobs"]["first"] = {
        "runs-on": "ubuntu-latest",
        "steps": [{"run": "true"}],
    }


@pytest.mark.parametrize(
    ("change", "reason"),
    [
        (other_app, "different apps"),
        (two_uploads, "exactly one job it needs"),
        (unneeded_upload, "exactly one job it needs"),
        (lambda d, b, p: b.update(env={"A": "b"}), "job keys or runner of the build"),
        (
            lambda d, b, p: b.update({"runs-on": "ubuntu-24.04"}),
            "job keys or runner of the build",
        ),
        (
            lambda d, b, p: b.update(permissions={"packages": "read"}),
            "the build job's permissions",
        ),
        (
            lambda d, b, p: p.update({"continue-on-error": False}),
            "job keys or runner of a publishing job",
        ),
        (
            lambda d, b, p: p.update(
                permissions={"contents": "write", "id-token": "write"}
            ),
            "exactly `contents: write`",
        ),
    ],
    ids=[
        "other-app",
        "two-uploads",
        "unneeded",
        "build-env",
        "build-runner",
        "build-permissions",
        "publish-keys",
        "publish-permissions",
    ],
)
def test_a_changed_job_is_unresolved(change, reason):
    refused(text_of(change), reason)


def test_two_job_ids_with_one_spelling_are_refused():
    with pytest.raises(WorkflowError, match="spelled the same"):
        load_workflow("on: push\njobs:\n  1: {steps: []}\n  '1': {steps: []}\n")


def test_a_harmless_extra_job_is_accepted():
    def change(document, build, deploy):
        document["jobs"]["lint"] = {
            "runs-on": "ubuntu-latest",
            "steps": [{"run": "true"}],
        }

    assert load_workflow(text_of(change)).unresolved == ()


@pytest.mark.parametrize(
    "script",
    ["", "npm install", "cd code/packages/typescript/a\nnpm install && x", "a\rb"],
)
def test_what_is_not_an_install(script):
    assert not installs_only(script)


@pytest.mark.parametrize("raw", [{}, {"run": 1}, {"uses": "x"}, {"run": "x", "env": 1}])
def test_an_unknown_step_has_no_token(raw):
    assert build_token(raw) == ("", "")
    assert publish_token(raw) == ""


# ── expressions GitHub expands before anything runs ─────────────────────

# `head_commit.message` may hold newlines: everything after the first one is
# outside the comment and runs.
INJECTED = "${{ github.event.head_commit.message }}"
SCRIPT_NOTE = "an expression in a script"
ELSEWHERE = "an expression where none is modelled"


def both_ways(text, reason):
    """Refused with the shape requirement and without it."""
    refused(text, reason)
    assert reason in "; ".join(load_any(text).unresolved)


@pytest.mark.parametrize(
    ("job", "index"), [("deploy", 1), ("build", 2)], ids=["rerun-check", "install"]
)
@pytest.mark.parametrize(
    "line",
    [f"# Publishing: {INJECTED}\n%s", f"%s# {INJECTED}\n", "#${{x}}\n%s"],
    ids=["comment-before", "comment-after", "no-spaces"],
)
def test_an_expression_in_a_script_comment_is_unresolved(job, index, line):
    original = pipeline()["jobs"][job]["steps"][index]["run"]
    changed = line % (original.rstrip("\n") + "\n")
    both_ways(text_of(step(job, index, run=changed)), SCRIPT_NOTE)


@pytest.mark.parametrize(
    "script",
    [
        f"(cd code/packages/typescript/lib && npm install) # {INJECTED}",
        f"cat <<'EOF'\n{INJECTED}\nEOF\n",
        f'echo "{INJECTED}"',
    ],
    ids=["trailing-comment", "here-document", "quoted"],
)
def test_an_expression_anywhere_in_a_script_is_unresolved(script):
    both_ways(text_of(step("build", 2, run=script)), SCRIPT_NOTE)


def guard_workflow(script):
    return yaml.safe_dump(
        {
            "on": "push",
            "permissions": {},
            "jobs": {"a": {"runs-on": "ubuntu-latest", "steps": [{"run": script}]}},
        },
        width=10_000,
    )


@pytest.mark.parametrize(
    "script",
    [
        'if [ "${{ github.run_attempt }}" != "1" ]; then exit 1; fi',
        'echo "${{ github.run_attempt }}"',
    ],
    ids=["the-one-line-rerun-guard", "an-echo"],
)
def test_no_expression_is_allowed_in_a_script_not_even_the_attempt(script):
    notes = "; ".join(load_any(guard_workflow(script)).unresolved)
    assert SCRIPT_NOTE in notes


def set_on(target, key):
    def change(document, build, deploy):
        {
            "workflow": document,
            "job": deploy,
            "build": build,
            "step": deploy["steps"][2],
            "publish": deploy["steps"][3],
        }[target][key] = f"x {INJECTED}"

    return change


@pytest.mark.parametrize(
    ("target", "key"),
    [
        ("step", "name"),
        ("publish", "name"),
        ("step", "working-directory"),
        ("step", "shell"),
        ("step", "id"),
        ("job", "name"),
        ("build", "name"),
        ("job", "runs-on"),
        ("job", "environment"),
        ("workflow", "name"),
        ("workflow", "run-name"),
    ],
)
def test_an_expression_in_any_other_string_is_unresolved(target, key):
    both_ways(text_of(set_on(target, key)), ELSEWHERE)


def test_an_expression_as_a_key_is_unresolved():
    change = step("build", 4, env={INJECTED: "x"})
    both_ways(text_of(change), ELSEWHERE)


# ── other jobs ──────────────────────────────────────────────────────────


def side_job(*steps, needed=False):
    def change(document, build, deploy):
        document["jobs"]["side"] = {
            "runs-on": "ubuntu-latest",
            "steps": list(steps),
        }
        if needed:
            deploy["needs"] = ["build", "side"]

    return change


@pytest.mark.parametrize("needed", [False, True], ids=["independent", "needed"])
@pytest.mark.parametrize("kind", ["upload", "download"])
def test_an_artifact_name_that_differs_only_in_case_is_unresolved(kind, needed):
    uses = SHA[kind]
    other = {"uses": uses, "with": {"name": "Site", "path": "x"}}
    both_ways(text_of(side_job(other, needed=needed)), "differ only in case")


@pytest.mark.parametrize(
    "uses",
    [
        "actions/setup-go@v5",
        "actions/checkout@v6",
        "ruby/setup-ruby@v1",
        "actions/setup-go@b7ad1da",
        "actions/setup-go@main",
    ],
)
def test_another_job_may_not_use_a_movable_action(uses):
    refused(text_of(side_job({"uses": uses})), "is not pinned to a commit")


@pytest.mark.parametrize(
    "uses",
    [
        "actions/checkout@v7",
        "actions/setup-node@v7",
        "actions/setup-go@b7ad1dad31e06c5925ef5d2fc7ad053ef454303e",
    ],
)
def test_another_job_may_use_a_pinned_action_or_the_two_tags(uses):
    assert load_workflow(text_of(side_job({"uses": uses}))).unresolved == ()


@pytest.mark.parametrize(
    "job",
    [
        {"uses": "o/r/.github/workflows/x.yml@" + "a" * 40},
        {"runs-on": "ubuntu-latest", "steps": None},
        {"runs-on": "ubuntu-latest", "steps": []},
        {"runs-on": "ubuntu-latest"},
    ],
    ids=["reusable-workflow", "steps-null", "steps-empty", "no-steps"],
)
def test_a_job_without_steps_loads_and_is_unresolved(job):
    text = text_of(lambda d, b, p: d["jobs"].update(other=job))
    both_ways(text, "a job without steps")


@pytest.mark.parametrize(
    "name",
    ["s\u0131te", "S\u0130TE", "\uff53ite", "\u017fite", "caf\u00e9"],
    ids=ascii,
)
@pytest.mark.parametrize("kind", ["upload", "download"])
def test_an_artifact_name_outside_ascii_is_unresolved(kind, name):
    other = {"uses": SHA[kind], "with": {"name": name, "path": "x"}}
    both_ways(text_of(side_job(other)), "is not ASCII")
