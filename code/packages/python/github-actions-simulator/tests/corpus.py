"""Small workflows that tell GitHub's status rules apart, and how to compare.

Each workflow is chosen so that getting one rule wrong changes a verdict.  The
mutation tests rely on that: they break a rule and expect :func:`disagreements`
to notice.
"""

import functools

from coding_adventures_github_actions_simulator import load_workflow
from coding_adventures_github_actions_simulator.invariants import violations
from coding_adventures_github_actions_simulator.sat import (
    PROVABLE,
    Encoder,
    SolverDisagreement,
    VacuousEncoding,
    outcomes,
    prove,
)

_APP = "code/programs/typescript/app"
BUILD = [f"run: (cd {_APP} && npm run build)"]
CHECK = [
    f'run: "cd {_APP}\\n'
    'node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist"'
]
WORK = "run: work"
_DIST = f"{_APP}/dist"
UPLOAD = ["uses: actions/upload-artifact@v7", f"with: {{name: site, path: {_DIST}}}"]
DOWNLOAD = ["uses: actions/download-artifact@v8", "with: {name: site, path: site}"]
CHECKOUT = [
    "uses: actions/checkout@v7",
    "with: {persist-credentials: false, sparse-checkout: code/scripts}",
]


def publisher(directory):
    """The publish step, from ``directory``."""
    return [
        "env: {GH_TOKEN: '${{ secrets.GITHUB_TOKEN }}'}",
        "run: python3 code/scripts/deploy_gh_pages.py"
        f" --publish-dir {directory} --destination-dir app",
    ]


PUBLISH = publisher("site")


def job(name, steps, needs=(), condition="", write=None):
    lines = [f"  {name}:"]
    if needs:
        lines.append(f"    needs: [{', '.join(needs)}]")
    if condition:
        lines.append(f'    if: "{condition}"')
    publishes = any("deploy_gh_pages" in str(step) for step in steps)
    if publishes if write is None else write:
        lines.append("    permissions: {contents: write}")
    lines.append("    steps:")
    for step in steps:
        body = [step] if isinstance(step, str) else step
        lines.append(f"      - {body[0]}")
        lines += [f"        {line}" for line in body[1:]]
    return "\n".join(lines)


def pipeline(*jobs):
    head = ["on:", "  push: {branches: [main]}", "  workflow_dispatch:"]
    return "\n".join([*head, "permissions: {contents: read}", "jobs:", *jobs, ""])


def _publisher(condition, needs=("build",)):
    return job("publish", [DOWNLOAD, CHECKOUT, PUBLISH], needs, condition)


# The upload happens even when the check failed, so only the *conditions* of
# the jobs that follow keep unchecked output off the site.
_ALWAYS_UPLOADS = [BUILD, CHECK, [*UPLOAD, "if: always()"]]


def _after(condition):
    return pipeline(job("build", _ALWAYS_UPLOADS), _publisher(condition))


def _three(middle):
    return pipeline(
        job("build", _ALWAYS_UPLOADS),
        job("middle", [WORK], ("build",), middle),
        _publisher("", ("middle",)),
    )


def _one_job(*middle, condition=""):
    publish = publisher(f"{_APP}/dist")
    if condition:
        publish = [*publish, f'if: "{condition}"']
    return pipeline(job("build", [CHECKOUT, BUILD, *middle, publish]))


WORKFLOWS = {
    "chain, gated publish": _after(""),
    "job failure()": _after("failure()"),
    "job cancelled()": _after("cancelled()"),
    "job always()": _after("always()"),
    "job !failure && !cancelled": _after("!failure() && !cancelled()"),
    "job success()": _after("success()"),
    "job ref": _after("github.ref == 'refs/heads/main'"),
    "skipped middle job": _three("failure()"),
    "skipped middle, tolerant end": pipeline(
        job("build", _ALWAYS_UPLOADS),
        job("middle", [WORK], ("build",), "failure()"),
        _publisher("!failure() && !cancelled()", ("middle",)),
    ),
    "always() middle job": _three("always()"),
    "step failure()": pipeline(
        job("build", [BUILD, CHECK, [*UPLOAD, "if: failure()"]]),
        _publisher("always()"),
    ),
    "step always()": pipeline(
        job("build", [BUILD, CHECK, [*UPLOAD, "if: always()"]]),
        _publisher("always()"),
    ),
    "implicit success": _one_job(CHECK, condition="github.ref == 'refs/heads/main'"),
    "step success()": _one_job(CHECK, condition="success()"),
}


@functools.cache
def acted_out(text):
    """What really happens, over every run.  Slow, so done once per workflow."""
    broken, published = set(), False
    for trace in outcomes(load_workflow(text)):
        broken |= {name for name, items in violations(trace).items() if items}
        published = published or bool(trace.publications)
    return broken, published


def disagreements(text, solver, encoder=Encoder):
    """Where the encoder's verdicts differ from acting every run out."""
    workflow = load_workflow(text)
    broken, published = acted_out(text)
    wrong = []
    for invariant in PROVABLE:
        try:
            proof = prove(workflow, invariant, solver, encoder=encoder)
        except (SolverDisagreement, VacuousEncoding) as error:
            wrong.append((invariant, type(error).__name__))
            continue
        if proof.status == "counterexample":
            right = invariant in broken
        elif proof.status == "proved":
            right = invariant not in broken and (
                published or invariant not in ("I1", "I7")
            )
        else:
            vacuous = proof.note == "vacuous: publish unreachable"
            parallel = proof.note == "cancellation of parallel jobs is not encoded"
            right = parallel or (vacuous and not published)
        if not right:
            wrong.append((invariant, proof.status))
    return wrong
