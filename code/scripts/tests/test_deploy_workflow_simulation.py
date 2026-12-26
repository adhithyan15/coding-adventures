"""Run the real deploy workflows against a fake GitHub Actions runner.

The sibling test reads a deploy workflow's *shape*.  This one runs its
*behaviour*: every fault in the catalogue, on every split workflow and on the
workflow the app generator writes, then checks invariants I1-I9 (spec CI-S18).

Known gaps are ``expectedFailure``.  ``unittest`` fails the run on an
unexpected success, so fixing a workflow forces the marker to be removed.
Because any exception satisfies ``expectedFailure``, ``GapWitnessTests`` also
pins the exact violation behind every marker.

Nothing is executed: no process, network or git.
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(
    0, str(ROOT / "code/packages/python/github-actions-simulator/src"))
# The package's test-only solver, until `coding-adventures-sat-solver` lands.
sys.path.insert(
    0, str(ROOT / "code/packages/python/github-actions-simulator/tests"))

from brute_force_solver import BruteForceSolver
from coding_adventures_github_actions_simulator import (
    CATALOGUE,
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    Rule,
    RunRequest,
    ScriptedExecutor,
    Simulator,
    StepResult,
    VirtualClock,
    every_step_fails,
    fault,
    load_workflow,
    simulate,
    violations,
)
from coding_adventures_github_actions_simulator.sat import PROVABLE, encode, prove

SPLIT = ("code39", "crypto", "ml-learning", "nib-web")
GENERATOR = "code/programs/typescript/web-app-scaffold-generator/src/index.ts"
SHARED_GROUP = "gh-pages-deployment"

NO_TIMEOUT = "no job sets timeout-minutes; only GitHub's 360-minute default"
ANY_BRANCH = "workflow_dispatch from any branch publishes that branch"
STALE_RERUN = "re-running an old failed run overwrites a newer site"
NO_GROUP = "no concurrency group: a slow older run overwrites a newer site"
BLOCKS = "one shared group: a slow app delays every other app"
SILENT = "a queued run has no time limit and can stay pending unnoticed"

REAL_GAPS = {
    "I3_rerun": STALE_RERUN,
    "I6": NO_TIMEOUT,
    "I7": ANY_BRANCH,
    "I8": BLOCKS,
    "I9": SILENT,
}
GAPS = {name: REAL_GAPS for name in SPLIT}
GAPS["template"] = {
    "I3_race": NO_GROUP,
    "I3_rerun": STALE_RERUN,
    "I6": NO_TIMEOUT,
    "I7": ANY_BRANCH,
}

# check -> (invariant, fault that exposes it)
CHECKS = {
    "I3_race": ("I3", "older-run-finishes-last"),
    "I3_rerun": ("I3", "rerun-old-after-new"),
    "I6": ("I6", "no-fault"),
    "I7": ("I7", "dispatch-from-branch"),
    "I8": ("I8", "another-app-is-slow"),
    "I9": ("I9", "group-held-forever"),
}


def generated_workflow() -> str:
    """The workflow the scaffold generator would write for a sample app.

    The generator is TypeScript, and running it would start a process, so its
    template literal is read from source and the placeholders are filled in.
    An unknown placeholder is an error rather than a silent pass.
    """
    source = (ROOT / GENERATOR).read_text(encoding="utf-8")
    body = source.split("function visualizationWorkflow(", 1)[1]
    template = body.split("return `", 1)[1].split("\n`;\n", 1)[0] + "\n"
    dependency = "code/packages/typescript/lexer"
    values = {
        '${pathLines === "" ? "" : `${pathLines}\\n`}':
            f'      - "{dependency}/**"\n',
        "${installLines}": f"          (cd {dependency} && npm ci --ignore-scripts)",
        "${titleFromKebab(name)}": "Sample Visualizer",
        "${name}": "sample-visualizer",
        "${pagesSlug}": "sample",
    }
    for placeholder, value in values.items():
        template = template.replace(placeholder, value)
    template = template.replace("\\${{", "${{")
    if "${" in template.replace("${{", ""):
        raise AssertionError("the generator template has a new placeholder")
    return template


def texts() -> dict[str, str]:
    found = {
        name: (ROOT / f".github/workflows/deploy-{name}.yml").read_text("utf-8")
        for name in SPLIT
    }
    found["template"] = generated_workflow()
    return found


WORKFLOWS = {name: load_workflow(text) for name, text in texts().items()}


def broken(name: str, check: str) -> list[str]:
    invariant, fault_name = CHECKS[check]
    return violations(simulate(WORKFLOWS[name], fault(fault_name)))[invariant]


# Words that must appear in the violation each gap marker stands for.
WITNESS = {
    "I3_race": "over a newer commit",
    "I3_rerun": "over a newer commit",
    "I6": "has no timeout-minutes",
    "I7": "from refs/heads/feature",
    "I8": "waited behind",
    "I9": "never concluded",
}


def proof_of(name: str, invariant: str):
    """Include cancellations when the test solver can manage the size."""
    workflow = WORKFLOWS[name]
    with_cancel = len(encode(workflow, invariant).inputs) <= 20
    return prove(workflow, invariant, BruteForceSolver(), with_cancel), with_cancel


class ScenarioBase:
    """The scenarios; one concrete class per workflow is built below."""

    workflow_name = ""

    @property
    def workflow(self):
        return WORKFLOWS[self.workflow_name]

    def test_the_whole_workflow_is_modelled(self) -> None:
        self.assertEqual(self.workflow.unresolved, ())

    def test_a_healthy_push_publishes(self) -> None:
        trace = simulate(self.workflow, fault("no-fault"))
        self.assertEqual(trace.runs["old"].conclusion, "success")
        self.assertEqual(len(trace.publications), 1)

    def test_every_injected_failure_is_red(self) -> None:
        for item in CATALOGUE:
            if item.story != "single" or item.name == "no-fault":
                continue
            with self.subTest(fault=item.name, cwe=item.cwe):
                trace = simulate(self.workflow, item)
                self.assertNotEqual(trace.runs["old"].conclusion, "success")
                found = violations(trace)
                for name in ("I1", "I2", "I4", "I5", "I7"):
                    self.assertEqual(found[name], [], name)
                # Only a lost reply may leave something published behind.
                expected = 1 if item.name == "network-after-push" else 0
                self.assertEqual(len(trace.publications), expected)

    def test_every_step_failing_in_every_way_is_safe(self) -> None:
        for item in every_step_fails(self.workflow):
            with self.subTest(fault=item.name):
                found = violations(simulate(self.workflow, item))
                for name in ("I1", "I2", "I4", "I5", "I7"):
                    self.assertEqual(found[name], [], name)

    def test_platform_failures_are_never_green(self) -> None:
        names = ["platform-fails-run-without-jobs"]
        if self.workflow.concurrency:  # without a group there is no queue
            names.append("queue-full")
        for name in names:
            with self.subTest(fault=name):
                for run in simulate(self.workflow, fault(name)).runs.values():
                    self.assertNotEqual(run.conclusion, "success")

    def test_an_expired_artifact_fails_the_rerun_loudly(self) -> None:
        trace = simulate(self.workflow, fault("rerun-after-expiry"))
        self.assertEqual(trace.runs["old"].conclusion, "failure")
        self.assertEqual(trace.publications, [])
        self.assertTrue(any(e.detail == "artifact expired"
                            for e in trace.of_kind("fault")))


def scenario_class(name: str) -> type:
    """A TestCase for one workflow, with its own expected failures."""
    members: dict[str, object] = {"workflow_name": name}
    for check in CHECKS:

        def test(self, check=check) -> None:
            self.assertEqual(broken(self.workflow_name, check), [], check)

        reason = GAPS[name].get(check)
        if reason:
            test.__doc__ = f"KNOWN GAP: {reason}"
            test = unittest.expectedFailure(test)
        members[f"test_{check}"] = test
    for invariant in PROVABLE:

        def proof_test(self, invariant=invariant) -> None:
            proof, _ = proof_of(self.workflow_name, invariant)
            self.assertEqual(proof.status, "proved", f"{invariant}: {proof.faults}")

        if invariant == "I7":
            proof_test.__doc__ = f"KNOWN GAP: {ANY_BRANCH}"
            proof_test = unittest.expectedFailure(proof_test)
        members[f"test_proof_{invariant}"] = proof_test
    title = "".join(part.title() for part in name.split("-"))
    return type(f"{title}ScenarioTests", (ScenarioBase, unittest.TestCase), members)


for _name in WORKFLOWS:
    _class = scenario_class(_name)
    globals()[_class.__name__] = _class
del _class


class GapWitnessTests(unittest.TestCase):
    """Each marker above hides one specific violation.  Name it."""

    def test_every_gap_fails_for_the_stated_reason(self) -> None:
        for name, gaps in GAPS.items():
            for check in gaps:
                with self.subTest(workflow=name, check=check):
                    found = broken(name, check)
                    self.assertTrue(found)
                    self.assertIn(WITNESS[check], found[0])


class ProofWitnessTests(unittest.TestCase):
    def test_the_i7_counterexample_is_a_branch_dispatch(self) -> None:
        for name in WORKFLOWS:
            with self.subTest(workflow=name):
                proof, _ = proof_of(name, "I7")
                self.assertEqual(
                    (proof.status, proof.faults), ("counterexample", ("ref-main",)))

    def test_cancellations_are_covered_except_where_too_large(self) -> None:
        covered = {name: proof_of(name, "I1")[1] for name in WORKFLOWS}
        self.assertEqual(covered, {
            "code39": True, "crypto": True, "ml-learning": False,
            "nib-web": True, "template": True,
        })


class SharedGroupTests(unittest.TestCase):
    """What the one `gh-pages-deployment` group does across real workflows."""

    def play(self, groups, rules=()):
        return Simulator(
            ScriptedExecutor(tuple(rules)), VirtualClock(), ArtifactStore(),
            GhPagesRemote(), groups,
        )

    def test_the_split_workflows_share_one_group(self) -> None:
        for name in SPLIT:
            setting = WORKFLOWS[name].concurrency
            self.assertEqual((setting.group, setting.queue_max,
                              setting.cancel_in_progress),
                             (SHARED_GROUP, True, False), name)

    def test_one_hung_app_delays_another_by_the_default_six_hours(self) -> None:
        simulator = self.play(
            ConcurrencyController(),
            [Rule(StepResult(status="hang"), label="build", run_id="stuck")])
        simulator.submit(RunRequest("stuck", WORKFLOWS["code39"]))
        simulator.submit(RunRequest("victim", WORKFLOWS["crypto"], at=1))
        trace = simulator.run()
        self.assertGreaterEqual(trace.publications[0].time, 360)
        self.assertEqual(trace.runs["victim"].conclusion, "success")
        self.assertTrue(violations(trace)["I8"])

    def test_the_observed_zero_job_failure(self) -> None:
        """Runs stay pending behind a holder; a later one fails with no jobs."""
        groups = ConcurrencyController(refuse=frozenset({"transistors"}))
        groups.running[SHARED_GROUP] = "a-run-that-never-ends"
        simulator = self.play(groups)
        for number, run_id in enumerate(("eniac-1", "eniac-2", "eniac-3")):
            simulator.submit(RunRequest(run_id, WORKFLOWS["code39"], at=number))
        simulator.submit(RunRequest("transistors", WORKFLOWS["crypto"], at=9))
        trace = simulator.run()
        self.assertEqual(trace.runs["transistors"].conclusion, "failure")
        self.assertEqual(trace.runs["transistors"].jobs, {})
        found = violations(trace)
        self.assertEqual(found["I5"], [])
        self.assertEqual(len(found["I9"]), 3)
        self.assertEqual(trace.publications, [])

    def test_per_app_groups_trade_blocking_for_push_races(self) -> None:
        text = texts()
        apps = {
            name: load_workflow(text[name].replace(SHARED_GROUP, f"pages-{name}"))
            for name in ("code39", "crypto")
        }
        # Both publish at the same moment; the remote moves under one of them.
        simulator = self.play(ConcurrencyController())
        simulator.submit(RunRequest("first", apps["code39"]))
        simulator.submit(RunRequest("second", apps["crypto"]))
        trace = simulator.run()
        self.assertEqual(violations(trace)["I8"], [])
        self.assertEqual(
            sorted(run.conclusion for run in trace.runs.values()),
            ["failure", "success"])
        self.assertTrue(any("non-fast-forward" in e.detail
                            for e in trace.of_kind("fault")))


class TemplateReaderTests(unittest.TestCase):
    def test_the_template_is_the_split_shape(self) -> None:
        workflow = WORKFLOWS["template"]
        self.assertEqual([job.id for job in workflow.jobs], ["build", "publish"])
        self.assertIsNone(workflow.concurrency)


if __name__ == "__main__":
    unittest.main()
