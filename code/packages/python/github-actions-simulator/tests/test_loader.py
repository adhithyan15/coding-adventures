"""The YAML loader and the `if:` parser."""

import pytest
from conftest import DIST, GOOD

from coding_adventures_github_actions_simulator import (
    Unresolved,
    WorkflowError,
    evaluate,
    load_workflow,
    parse,
)
from coding_adventures_github_actions_simulator.simulator import path_matches

MAIN = "refs/heads/main"


def status(*true_names):
    return lambda name: name in true_names


@pytest.mark.parametrize(
    ("text", "ref", "true_names", "expected"),
    [
        ("success()", MAIN, ("success",), True),
        ("failure()", MAIN, ("success",), False),
        ("always()", MAIN, ("always",), True),
        ("cancelled()", MAIN, ("cancelled",), True),
        ("!cancelled()", MAIN, (), True),
        ("${{ github.ref == 'refs/heads/main' }}", MAIN, ("success",), True),
        # No status function: an implicit success() is added.
        ("github.ref == 'refs/heads/main'", MAIN, (), False),
        ("github.ref != 'REFS/HEADS/MAIN'", MAIN, ("success",), False),
        ("always() && (false || true)", MAIN, ("always",), True),
        ("failure() || github.ref == 'it''s'", "it's", (), True),
        ("true", MAIN, ("success",), True),
    ],
)
def test_expression_values(text, ref, true_names, expected):
    assert evaluate(parse(text), ref, status(*true_names)) is expected


@pytest.mark.parametrize(
    "text",
    [
        "",
        "1.5 == 1",
        "github.actor == 'x'",
        "contains(github.ref, 'x')",
        "success( )x",
        "(true",
        "true true",
        "!" * 40 + "true",
        "(" * 40 + "true" + ")" * 40,
        "true" + " && true" * 40,
        "x" * 1001,
        "success(",
        "always",
    ],
)
def test_unknown_syntax_is_unresolved(text):
    with pytest.raises(Unresolved):
        parse(text)


def test_comparing_non_strings_is_unresolved():
    with pytest.raises(Unresolved):
        evaluate(parse("success() == 'x'"), MAIN, status())


def test_good_workflow_is_fully_understood():
    workflow = load_workflow(GOOD)
    assert workflow.unresolved == ()
    assert [job.id for job in workflow.jobs] == ["build", "publish"]
    assert workflow.concurrency.queue_max
    assert workflow.can_write(workflow.job("publish"))
    assert not workflow.can_write(workflow.job("build"))
    assert workflow.ancestors("publish") == {"build"}


def test_job_permissions_replace_the_workflow_permissions():
    text = GOOD.replace("      contents: write\n", "      id-token: write\n")
    workflow = load_workflow(text)
    assert workflow.effective_permissions(workflow.job("publish")) == {
        "id-token": "write"
    }
    assert workflow.holds_any_write(workflow.job("publish"))


@pytest.mark.parametrize("level", ["read-all", "write-all"])
def test_permission_shorthands(level):
    text = GOOD.replace("permissions:\n  contents: read\n", f"permissions: {level}\n")
    workflow = load_workflow(text)
    assert workflow.can_write(workflow.job("build")) is (level == "write-all")


MINIMAL = "on: push\npermissions: {}\njobs:\n  a:\n    steps:\n      - run: x\n"


@pytest.mark.parametrize(
    "text",
    [
        "",
        "[",
        "- 1",
        "jobs: {}",
        "a: &x 1\nb: *x",
        "a: 1\na: 2",
        "a: 2026-99-99",
        "? [1]\n: 2",
        "x" * 200_001,
        "[" * 5000,
        "on: push\njobs: []",
        "on: push\njobs:\n  a: 1",
        MINIMAL.replace("- run: x", "- {}"),
        MINIMAL.replace("- run: x", "- {run: x, uses: y}"),
        MINIMAL.replace("- run: x", "- 1"),
        MINIMAL.replace("    steps:\n      - run: x\n", "    steps: 1\n"),
        MINIMAL + "    needs: b\n",
        MINIMAL + "    needs: a\n",
        MINIMAL + "    needs: [1]\n",
        MINIMAL + "    needs: [" + "a," * 65 + "a]\n",
        MINIMAL + "concurrency: {}\n",
        MINIMAL.replace("on: push", "on: 3"),
        MINIMAL.replace("- run: x", "- {run: x, with: 1}"),
        MINIMAL.replace("on: push", "on: {push: {branches: 3}}"),
    ],
)
def test_malformed_workflows_raise_a_typed_error(text):
    with pytest.raises(WorkflowError):
        load_workflow(text)


def test_non_text_is_refused():
    with pytest.raises(WorkflowError):
        load_workflow(None)


@pytest.mark.parametrize(
    ("old", "new", "expected"),
    [
        ("jobs:\n", "surprise: 1\njobs:\n", "workflow key"),
        ("jobs:\n", "env:\n  A: ${{ vars.X }}\njobs:\n", "`env`"),
        ("    timeout-minutes: 60\n", "    environment: prod\n", "job key"),
        ("    timeout-minutes: 60\n", "    timeout-minutes: ${{ 1 }}\n", "timeout"),
        ("        id: build\n", "        background: true\n", "step key"),
        ("        id: build\n", "        if: hashFiles('x')\n", "unknown term"),
        ("        id: build\n", "        continue-on-error: ${{ x }}\n", "literal"),
        ("actions/checkout@v7", "evil/push-things@v1", "not modelled"),
        (
            f"name: site\n          path: {DIST}",
            "name: ${{ github.sha }}\n          path: " + DIST,
            "expression in input",
        ),
        ("--destination-dir app", "--destination-dir ../app", "not recognised"),
        ("    branches: [main]\n", "    branches: ['!x']\n", "negated"),
        ("    branches: [main]\n", "    tags: [v1]\n", "on.push.tags"),
        ("  push:\n", "  schedule: []\n  push:\n", "trigger"),
        ("group: app-pages", "group: ${{ github.run_id }}", "concurrency group is not"),
        ("group: app-pages", "group: a\n  extra: 1", "concurrency.extra"),
        (
            "cancel-in-progress: false",
            "cancel-in-progress: ${{ x }}",
            "literal boolean",
        ),
        ("queue: max", "queue: huge", "not documented"),
        ("permissions:\n  contents: read\n", "", "default permissions"),
        (
            "    needs: build\n",
            "    needs: build\n    continue-on-error: false\n",
            None,
        ),
    ],
)
def test_what_is_not_modelled_is_recorded(old, new, expected):
    assert old in GOOD
    notes = load_workflow(GOOD.replace(old, new, 1)).unresolved
    if expected is None:
        assert notes == ()
    else:
        assert any(expected in note for note in notes), notes


def test_dependents_of_continue_on_error_are_unresolved():
    text = GOOD.replace("    timeout-minutes: 60\n", "    continue-on-error: true\n")
    assert any("dependents" in n for n in load_workflow(text).unresolved)


def test_short_trigger_and_concurrency_forms():
    workflow = load_workflow(
        MINIMAL.replace("on: push", "on: [push]") + "concurrency: g\n"
    )
    assert workflow.triggers.push and workflow.concurrency.group == "g"


@pytest.mark.parametrize(
    ("pattern", "path", "expected"),
    [
        ("app/**", "app/a/b.ts", True),
        ("app/*", "app/a/b.ts", False),
        ("lib/?.ts", "lib/a.ts", True),
        ("lib/*.ts", "lib/a.js", False),
    ],
)
def test_path_filters(pattern, path, expected):
    assert path_matches(pattern, path) is expected


def test_a_pathological_path_pattern_is_unresolved():
    with pytest.raises(Unresolved):
        path_matches("*" * 501, "x")


@pytest.mark.parametrize(
    "triggers",
    [
        "on: push\ntrue: {workflow_dispatch: null}",
        "on: push\nyes: {workflow_dispatch: null}",
        "yes: push\non: {workflow_dispatch: null}",
        '"on": push\non: {workflow_dispatch: null}',
        "on: push\n<<: {on: {workflow_dispatch: null}}",
    ],
)
def test_two_spellings_of_one_key_are_refused(triggers):
    text = f"{triggers}\njobs:\n  a: {{steps: [{{run: a}}]}}\n"
    with pytest.raises(WorkflowError, match="duplicate key|merge keys"):
        load_workflow(text)


@pytest.mark.parametrize("key", ["[a, b]", "{a: b}"])
def test_an_unhashable_key_is_refused(key):
    with pytest.raises(WorkflowError, match="plain value"):
        load_workflow(f"? {key}\n: x\n")
