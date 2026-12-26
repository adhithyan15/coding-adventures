# coding-adventures-github-actions-simulator

A fake GitHub Actions runner for deploy workflows. It reads a workflow's text,
runs its job graph on a virtual clock with faults injected through fakes, and
checks what was published. Nothing real is executed. The model, its limits and
the invariants I1-I9 are specified in
[CI-S18](../../../specs/CI-S18-github-runner-simulator.md).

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
violations(trace)["I3"]                 # ['old published c1 over a newer commit']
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

## Proofs

```python
from coding_adventures_github_actions_simulator.sat import prove
prove(workflow, "I1", solver)   # proved | counterexample | unresolved
```

`solver` is anything with `solve(cnf) -> Sat | Unsat | Unknown`; use
`cdcl.CdclSolver(Solver)` from `coding-adventures-sat-solver`. A proof says what
it covers in `Proof.note`: for I1, I5 and I7 one first-attempt run in which any
step may fail, lose its runner, hit the job time limit or be cancelled; for I4
the permissions of every job. Concurrency, remote and artifact faults are
covered by simulation only.

An answer of `unresolved` means the workflow uses something the model does not
cover. It is never a pass.

## Dependencies

PyYAML at run time; `coding-adventures-test-bootstrap` for property and fuzz
tests.

## Testing

`BUILD` runs ruff and pytest with line and branch coverage, failing under 95%.
