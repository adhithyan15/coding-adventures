# coding-adventures-github-actions-simulator

A fake GitHub Actions runner for deploy workflows. It reads a workflow's text,
runs its job graph on a virtual clock with faults injected through fakes, and
checks what was published. Nothing real is executed. The model, its limits and
the invariants I1-I10 are specified in
[CI-S25](../../../specs/CI-S25-github-runner-simulator.md).

## Where it fits

It sits beside the repository's workflow policy tests: those read a workflow's
shape, this one runs its behaviour. The scenario suite over the real deploy
workflows is `code/scripts/tests/test_deploy_workflow_simulation.py`.

## Use

```python
from coding_adventures_github_actions_simulator import (
    fault, load_workflow, simulate, verdicts, violations,
)

workflow = load_workflow(text)          # the caller reads the file
trace = simulate(workflow, fault("rerun-old-after-new"))
violations(trace)["I3"]                 # [] once a re-run check guards publish
verdicts(trace)                         # held / violated / unresolved per invariant
```

For your own story, assemble the fakes yourself:

```python
simulator = Simulator(
    ScriptedExecutor((Rule(StepResult("failure"), label="build"),)),
    VirtualClock(), ArtifactStore(), GhPagesRemote(), ConcurrencyController(),
)
simulator.submit(RunRequest("r", workflow))
trace = simulator.run()
```

## The publisher

The publish step is modelled on `code/scripts/deploy_gh_pages.py` and on the
scaffold generator's inline git (`publisher.py`): shallow clone, copy, commit,
atomic push, and up to five attempts. `recognise.py` decides which `run:`
steps are those publishers and which are the stale re-run check; anything that
only looks like one is reported as unresolved.

Scripts are split into lines as bash splits them (`shell.py`), and anything
uncertain there is unresolved. So is a publishing job where another step could
overwrite the publisher, or where `env` could reach it. The repository test compares the
fake with the real script and the real shell, fault by fault.

## Proofs

A proof rests only on exact shapes: the publishing job and the job that builds
what it publishes must be one of the canonical step sequences (`shapes.py`),
with the listed `if:` texts (`conditions.py`), plain concurrency names and
`ubuntu-*` runners. Anything else is unresolved, including seven of the
repository's deploy workflows (the spec lists them and why).
The expression evaluator is used by simulations only.

```python
from coding_adventures_github_actions_simulator.sat import prove
prove(workflow, "I1", solver)   # proved | counterexample | unresolved
```

`solver` is anything with `solve(cnf) -> Sat | Unsat | Unknown`; use
`cdcl.CdclSolver(Solver)` from `coding-adventures-sat-solver`. A proof says what
it covers in `Proof.note`: for I1, I5 and I7 one first-attempt run in which any
step may fail, lose its runner, hit the job time limit or be cancelled; for I4
the permissions of every job. `sat.RERUN` (`"I5r"`) covers a second attempt:
nothing is published unless main's tip was this commit when the publishing job
checked, whether all jobs or only failed ones are re-run.
Concurrency and artifact faults are covered by simulation only.

`publish_sat.prove_publisher(name, solver)` proves properties of the retry loop
itself over every server behaviour in five pushes; the names are
`publish_sat.PROPERTIES`.

An answer of `unresolved` means the workflow uses something the model does not
cover. It is never a pass.

## Dependencies

PyYAML at run time; `coding-adventures-test-bootstrap` for property and fuzz
tests.

## Testing

`BUILD` runs ruff and pytest with line and branch coverage, failing under 95%.
