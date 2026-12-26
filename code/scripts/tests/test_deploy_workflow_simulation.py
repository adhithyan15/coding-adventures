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

import re
import sys
import unittest
from dataclasses import replace
from itertools import product
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(
    0, str(ROOT / "code/packages/python/github-actions-simulator/src"))
sys.path.insert(0, str(ROOT / "code/packages/python/sat-solver/src"))

from coding_adventures_github_actions_simulator import (
    CATALOGUE,
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    Rule,
    RunnerPool,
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
from coding_adventures_github_actions_simulator.cdcl import CdclSolver
from coding_adventures_github_actions_simulator.model import Concurrency
from coding_adventures_github_actions_simulator.sat import PROVABLE, encode, prove
from coding_adventures_sat_solver import Solver

SPLIT = ("code39", "crypto", "ml-learning", "nib-web", "arithmetic", "eniac",
         "logic-gates", "transistors", "electronics-visualizers")
GENERATOR = "code/programs/typescript/web-app-scaffold-generator/src/index.ts"
# One name, so one lock: the exempt workflows hold it for a whole run, the
# split ones only for their publish job.
SHARED_GROUP = "gh-pages-deployment"
# Publishing workflows that are not split yet and load cleanly.
EXEMPT = {  # workflow name: the app it builds
    "arm1-web": "arm1-web",
    "busicom": "busicom-calculator",
    "commonmark": "commonmark-demo",
    "lattice-docs": "lattice-docs",
}

SILENT = "a run behind a stuck run of its own app can stay pending for 35 days"

# Per-app groups closed I8 and the out-of-order I3.  One app can still be stuck
# behind itself.
GAPS = {name: {"I9": SILENT} for name in (*SPLIT, "template")}

# check -> (invariant, fault that exposes it)
CHECKS = {
    "I3_race": ("I3", "older-run-finishes-last"),
    "I3_reorder": ("I3", "three-pushes-while-busy"),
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


def exempt(name: str):
    """An exempt workflow, its build rewritten into the one understood shape.

    The simulator only believes the build the deploy checker requires.  These
    four still say `cd` then `npm run build`; what is asked of them here is how
    their pushes queue, so the two lines become the canonical one.
    """
    app = f"code/programs/typescript/{EXEMPT[name]}"
    text = (ROOT / f".github/workflows/deploy-{name}.yml").read_text("utf-8")
    old = f"run: |\n          cd {app}\n          npm run build\n"
    assert old in text, name
    return load_workflow(text.replace(old, f"run: (cd {app} && npm run build)\n"))


def broken(name: str, check: str) -> list[str]:
    invariant, fault_name = CHECKS[check]
    trace = simulate(
        WORKFLOWS[name], fault(fault_name), newest_first=check == "I3_reorder"
    )
    return violations(trace)[invariant]


# Words that must appear in the violation each gap marker stands for.
WITNESS = {
    "I3_race": "over a newer commit",
    "I3_reorder": "over a newer commit",
    "I3_rerun": "over a newer commit",
    "I6": "has no timeout-minutes",
    "I7": "from refs/heads/feature",
    "I8": "waited behind",
    "I9": "never concluded",
}


def proof_of(name: str, invariant: str):
    """Every step may fail or cancel the run; the SAT solver covers them all."""
    return prove(WORKFLOWS[name], invariant, CdclSolver(Solver))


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

    def test_every_rerun_is_red_and_publishes_nothing(self) -> None:
        """Both kinds, after a failed build and after a failed publish.

        The two undocumented questions are tried both ways: is the skipped
        `refuse-rerun` job re-evaluated, and may an artifact name be reused?
        """
        for item in CATALOGUE:
            if item.story not in ("rerun-failed", "rerun-all"):
                continue
            for skipped, replaces in product((False, True), repeat=2):
                with self.subTest(fault=item.name, rerun_skipped=skipped,
                                  rerun_replaces=replaces):
                    trace = simulate(self.workflow, item, rerun_skipped=skipped,
                                     rerun_replaces=replaces)
                    run = trace.runs["old"]
                    self.assertEqual((run.attempt, run.conclusion), (2, "failure"))
                    self.assertEqual(trace.publications, [])
                    self.assertEqual(violations(trace)["I5"], [])

    def test_a_rerun_of_a_green_run_is_refused(self) -> None:
        trace = simulate(self.workflow, fault("rerun-after-expiry"))
        self.assertEqual(trace.publications, [])
        simulator = runner()
        simulator.submit(RunRequest("done", self.workflow))
        simulator.rerun_all("done", at=60)
        trace = simulator.run()
        self.assertEqual(trace.runs["done"].conclusion, "failure")
        self.assertEqual([p.attempt for p in trace.publications], [1])

    def test_another_apps_starved_build_does_not_hold_this_one(self) -> None:
        other = next(n for n in SPLIT if n != self.workflow_name)
        simulator = runner(starved={"stuck/build"})
        simulator.submit(RunRequest("stuck", WORKFLOWS[other]))
        simulator.submit(RunRequest("mine", self.workflow, at=1))
        trace = simulator.run(until=60)
        self.assertEqual(trace.runs["mine"].conclusion, "success")
        found = violations(trace)
        self.assertEqual(found["I8"], [])
        self.assertFalse([m for m in found["I9"] if m.startswith("mine")])

    def test_a_starved_runner_leaves_the_run_pending(self) -> None:
        for name in ("runner-never-assigned", "publish-runner-never-assigned"):
            with self.subTest(fault=name):
                found = violations(simulate(self.workflow, fault(name)))
                self.assertIn("35-day limit", found["I9"][0])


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
            proof = proof_of(self.workflow_name, invariant)
            self.assertEqual(proof.status, "proved", f"{invariant}: {proof.faults}")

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


def without(text: str, pattern: str) -> str:
    changed, count = re.subn(pattern, "", text)
    if not count:
        raise AssertionError(f"nothing to remove: {pattern}")
    return changed


MAIN_ONLY = r"\n    if: github\.ref == 'refs/heads/main'"
RERUN_STEP = r"\n      - run: \|\n          if \[ \"\$\{\{ github\.run_attempt.*"
TIMEOUTS = r"\n    timeout-minutes: \d+"


class ProofCoverageTests(unittest.TestCase):
    def test_every_proof_covers_cancellations(self) -> None:
        for name, workflow in WORKFLOWS.items():
            with self.subTest(workflow=name):
                inputs = encode(workflow, "I1").inputs
                self.assertTrue(any(n.startswith("cancel ") for n, _ in inputs))
                for invariant in PROVABLE:
                    note = proof_of(name, invariant).note
                    if invariant == "I4":
                        self.assertTrue(note.startswith("static"), note)
                    else:
                        self.assertIn("or the run be cancelled during it", note)


class GuardControlTests(unittest.TestCase):
    """Take one guard out of each real workflow: it must be noticed."""

    def test_without_the_main_condition_i7_has_a_counterexample(self) -> None:
        for name, text in texts().items():
            with self.subTest(workflow=name):
                changed = load_workflow(without(text, MAIN_ONLY))
                proof = prove(changed, "I7", CdclSolver(Solver))
                self.assertEqual(
                    (proof.status, proof.faults), ("counterexample", ("ref-main",)))

    def test_without_the_step_guard_a_rerun_publishes(self) -> None:
        for name, text in texts().items():
            with self.subTest(workflow=name):
                changed = load_workflow(without(text, RERUN_STEP))
                found = violations(simulate(changed, fault("rerun-old-after-new")))
                self.assertIn("old: a re-run published", found["I5"])
                self.assertIn("over a newer commit", found["I3"][0])

    def test_without_timeouts_i6_is_reported(self) -> None:
        for name, text in texts().items():
            with self.subTest(workflow=name):
                changed = load_workflow(without(text, TIMEOUTS))
                found = violations(simulate(changed, fault("no-fault")))
                self.assertIn("has no timeout-minutes", found["I6"][0])


def runner(groups=None, rules=(), starved=()) -> Simulator:
    return Simulator(
        ScriptedExecutor(tuple(rules)), VirtualClock(), ArtifactStore(),
        GhPagesRemote(), groups or ConcurrencyController(),
        RunnerPool(frozenset(starved)),
    )


class ConcurrencyTests(unittest.TestCase):
    """What the per-app groups and the publish queue do across real files."""

    def test_each_workflow_queues_as_its_own_file_name(self) -> None:
        for name in SPLIT:
            with self.subTest(workflow=name):
                workflow = WORKFLOWS[name]
                self.assertEqual(
                    workflow.concurrency,
                    Concurrency(f"deploy-{name}", False, False))
                self.assertEqual(
                    {job.id: job.concurrency for job in workflow.jobs
                     if job.concurrency},
                    {"publish": Concurrency(SHARED_GROUP, False, True)})

    def test_a_hung_build_delays_only_its_own_app(self) -> None:
        simulator = runner(
            rules=[Rule(StepResult(status="hang"), label="build", run_id="stuck")])
        simulator.submit(RunRequest("stuck", WORKFLOWS["code39"]))
        simulator.submit(RunRequest("other", WORKFLOWS["crypto"], at=1))
        trace = simulator.run()
        self.assertEqual([p.run_id for p in trace.publications], ["other"])
        self.assertLess(trace.publications[0].time, 30)
        self.assertEqual(violations(trace)["I8"], [])

    def test_one_starved_build_no_longer_blocks_every_site(self) -> None:
        simulator = runner(starved={"head/build"})
        simulator.submit(RunRequest("head", WORKFLOWS["code39"]))
        others = [name for name in SPLIT if name != "code39"]
        for number, name in enumerate(others):
            simulator.submit(RunRequest(name, WORKFLOWS[name], at=number * 0.1))
        trace = simulator.run(until=33 * 60)
        self.assertEqual(sorted(p.run_id for p in trace.publications),
                         sorted(others))

    def test_a_starved_publish_still_blocks_every_publish(self) -> None:
        """The remaining weak point.  Assumes a waiting job holds its group."""
        simulator = runner(starved={"head/publish"})
        simulator.submit(RunRequest("head", WORKFLOWS["code39"]))
        simulator.submit(RunRequest("other", WORKFLOWS["crypto"], at=20))
        trace = simulator.run(until=33 * 60)
        self.assertEqual(trace.publications, [])
        self.assertTrue(any("holds its concurrency group" in n
                            for n in trace.unresolved))

    def test_a_newer_run_of_any_ref_replaces_a_pending_deploy(self) -> None:
        """Without `queue`, a branch dispatch displaces a waiting `main` push.

        The branch run publishes nothing, so the pushed commit stays unpublished
        until another run.  It shows as cancelled, never green.
        """
        workflow = WORKFLOWS["code39"]
        simulator = runner()
        simulator.submit(RunRequest("running", workflow, sha="c1", seq=1))
        simulator.submit(RunRequest("waiting", workflow, sha="c2", seq=2, at=0.1))
        simulator.submit(RunRequest(
            "branch", workflow, event="workflow_dispatch",
            ref="refs/heads/feature", sha="f", seq=3, at=0.2))
        trace = simulator.run()
        self.assertEqual(trace.runs["waiting"].conclusion, "cancelled")
        self.assertEqual(trace.runs["branch"].conclusion, "success")
        self.assertEqual([p.run_id for p in trace.publications], ["running"])

    def test_an_exempt_workflow_takes_turns_with_a_split_publish(self) -> None:
        """One group name, one lock, although one holds it per run."""
        for name in EXEMPT:
            for first, second in (("split", "exempt"), ("exempt", "split")):
                with self.subTest(exempt=name, first=first):
                    flows = {"split": WORKFLOWS["code39"], "exempt": exempt(name)}
                    simulator = runner(rules=[
                        Rule(StepResult(minutes=6), label="publish", run_id=first)])
                    simulator.submit(RunRequest(first, flows[first]))
                    simulator.submit(RunRequest(second, flows[second], at=0.1))
                    trace = simulator.run()
                    self.assertEqual(
                        [trace.runs[r].conclusion for r in (first, second)],
                        ["success", "success"])
                    self.assertEqual(len(trace.publications), 2)
                    self.assertFalse(any("non-fast-forward" in e.detail
                                         for e in trace.of_kind("fault")))

    def test_two_locks_would_let_an_exempt_workflow_race(self) -> None:
        """Negative control: the same story with the publish group renamed."""
        split = WORKFLOWS["code39"]
        renamed = replace(split, jobs=tuple(
            replace(job, concurrency=Concurrency("elsewhere", False, True))
            if job.id == "publish" else job for job in split.jobs))
        slow = 6.0  # minutes; the publish job has 10

        def push_time(workflow, rules=()) -> float:
            simulator = runner(rules=rules)
            simulator.submit(RunRequest("alone", workflow))
            return simulator.run().publications[0].time

        lone = Rule(StepResult(minutes=slow), label="publish", run_id="alone")
        end = push_time(renamed, [lone])
        # The exempt run pushes in the middle of the split run's push.
        start = 100 + end - slow / 2 - push_time(exempt("arm1-web"))
        simulator = runner(rules=[
            Rule(StepResult(minutes=slow), label="publish", run_id="split")])
        simulator.submit(RunRequest("split", renamed, at=100))
        simulator.submit(RunRequest("exempt", exempt("arm1-web"), at=start))
        trace = simulator.run()
        self.assertEqual(trace.runs["split"].conclusion, "failure")
        self.assertTrue(any("non-fast-forward" in e.detail
                            for e in trace.of_kind("fault")))

    def test_an_exempt_build_holds_up_every_split_publish(self) -> None:
        """The price of one lock: an exempt run holds it while it builds."""
        simulator = runner(starved={"old/build-and-deploy"})
        simulator.submit(RunRequest("old", exempt("arm1-web")))
        simulator.submit(RunRequest("split", WORKFLOWS["code39"], at=1))
        trace = simulator.run(until=33 * 60)
        self.assertEqual(trace.publications, [])

    def test_an_old_queued_run_can_publish_stale_after_the_move(self) -> None:
        """Why the change waits for the old queue to drain (the gate script).

        One lock in first-come order would save us, but GitHub says of that
        order that it "is not guaranteed".
        """
        for newest_first, order, stale in (
            (False, ["blocker", "old", "new"], False),
            (True, ["blocker", "new", "old"], True),
        ):
            with self.subTest(newest_first=newest_first):
                simulator = runner(
                    ConcurrencyController(newest_first=newest_first))
                simulator.submit(RunRequest(
                    "blocker", shaped("crypto", "A"), sha="z", seq=0))
                simulator.submit(RunRequest(
                    "old", shaped("code39", "A"), sha="c1", seq=1, at=1))
                simulator.submit(RunRequest(
                    "new", WORKFLOWS["code39"], sha="c2", seq=2, at=2))
                trace = simulator.run()
                self.assertEqual(
                    [p.run_id for p in trace.publications], order)
                self.assertEqual(
                    "old published c1 over a newer commit"
                    in violations(trace)["I3"], stale)

    def test_the_observed_queue_under_the_old_shared_group(self) -> None:
        """What happened on `main`, replayed with the group as it was."""
        groups = ConcurrencyController(refuse=frozenset({"transistors"}))
        groups.running[SHARED_GROUP] = "a-run-that-never-ends"
        simulator = runner(groups)
        for number, run_id in enumerate(("eniac-1", "eniac-2", "eniac-3")):
            simulator.submit(RunRequest(run_id, shaped("code39", "A"), at=number))
        simulator.submit(RunRequest("transistors", shaped("crypto", "A"), at=9))
        trace = simulator.run()
        self.assertEqual(trace.runs["transistors"].conclusion, "failure")
        self.assertEqual(trace.runs["transistors"].jobs, {})
        found = violations(trace)
        self.assertEqual(found["I5"], [])
        self.assertEqual(len(found["I9"]), 3)
        self.assertEqual(trace.publications, [])


# ── three designs for the concurrency group ─────────────────────────────

DESIGN_APPS = ("code39", "crypto", "nib-web")


def shaped(name: str, design: str):
    """"B-queued" is the files as written; the others undo part of it.

    A: the old shared group.  B: the publish group without `queue`.  C: no
    publish group.
    """
    workflow = WORKFLOWS[name]
    if design == "B-queued":
        return workflow
    publish = Concurrency(SHARED_GROUP, False, False) if design == "B" else None
    workflow = replace(workflow, jobs=tuple(
        replace(job, concurrency=publish) if job.id == "publish" else job
        for job in workflow.jobs))
    if design == "A":
        shared = Concurrency(SHARED_GROUP, False, True)
        return replace(workflow, concurrency=shared)
    return workflow


def compare(design, submits, starved=(), newest_first=False):
    simulator = runner(
        ConcurrencyController(newest_first=newest_first), starved=starved)
    for seq, (run_id, name, at) in enumerate(submits):
        simulator.submit(RunRequest(
            run_id, shaped(name, design), sha=run_id, seq=seq, at=at))
    trace = simulator.run()
    found = violations(trace)
    races = sum("non-fast-forward" in e.detail for e in trace.of_kind("fault"))
    broke = {name for name in ("I3", "I5", "I8", "I9") if found[name]}
    return broke, races, trace


TOGETHER = [("x", "code39", 0), ("y", "crypto", 0), ("z", "nib-web", 0)]
REORDERED = [("a", "code39", 0), ("b", "code39", 0.1), ("c", "code39", 0.2)]
STARVED_BUILD = [("x", "code39", 0), ("y", "crypto", 2), ("x2", "code39", 4)]
STARVED_PUBLISH = [("x", "code39", 0), ("y", "crypto", 10), ("z", "nib-web", 20)]

# story -> design -> (invariants broken, publishes lost to the push race)
TABLE = {
    "same-app reordering": (
        {"submits": REORDERED, "newest_first": True},
        {"A": ({"I3"}, 0), "B": (set(), 0), "B-queued": (set(), 0),
         "C": (set(), 0)}),
    "two apps at once": (
        {"submits": TOGETHER[:2]},
        {"A": ({"I8"}, 0), "B": ({"I8"}, 0), "B-queued": ({"I8"}, 0),
         "C": (set(), 1)}),
    "three apps at once": (
        {"submits": TOGETHER},
        {"A": ({"I8"}, 0), "B": ({"I8"}, 0), "B-queued": ({"I8"}, 0),
         "C": (set(), 2)}),
    "starved build": (
        {"submits": STARVED_BUILD, "starved": {"x/build"}},
        {"A": ({"I8", "I9"}, 0), "B": ({"I9"}, 0), "B-queued": ({"I9"}, 0),
         "C": ({"I9"}, 0)}),
    "starved publish": (
        {"submits": STARVED_PUBLISH, "starved": {"x/publish"}},
        {"A": ({"I8", "I9"}, 0), "B": ({"I8", "I9"}, 0),
         "B-queued": ({"I8", "I9"}, 0), "C": ({"I9"}, 0)}),
}


class DesignComparisonTests(unittest.TestCase):
    def test_the_comparison_table(self) -> None:
        for story, (setup, rows) in TABLE.items():
            for design, expected in rows.items():
                with self.subTest(story=story, design=design):
                    broke, races, _ = compare(design, **setup)
                    self.assertEqual((broke, races), expected)

    def test_the_unqueued_publish_group_cancels_a_third_app(self) -> None:
        trace = compare("B", TOGETHER)[2]
        self.assertEqual(trace.runs["y"].conclusion, "cancelled")
        self.assertTrue(any("cancelled by" in m for m in violations(trace)["I8"]))
        self.assertEqual(len(compare("B-queued", TOGETHER)[2].publications), 3)

    def test_one_commit_that_triggers_every_deploy(self) -> None:
        """A shared package is in many `paths` filters, so this is ordinary."""
        everyone = [(name, name, 0) for name in (*SPLIT,)]
        published = {
            design: len(compare(design, everyone)[2].publications)
            for design in ("A", "B", "B-queued", "C")
        }
        self.assertEqual(published, {"A": 9, "B": 3, "B-queued": 9, "C": 2})

    def test_the_push_race_loser_recovers_by_dispatch(self) -> None:
        simulator = runner()
        simulator.submit(RunRequest("x", shaped("code39", "C"), sha="x"))
        simulator.submit(RunRequest("y", shaped("crypto", "C"), sha="y"))
        simulator.submit(RunRequest(
            "again", shaped("crypto", "C"), event="workflow_dispatch",
            sha="y", at=60))
        trace = simulator.run()
        self.assertEqual(trace.runs["y"].conclusion, "failure")
        self.assertEqual(trace.runs["again"].conclusion, "success")


class TemplateReaderTests(unittest.TestCase):
    def test_the_template_is_the_split_shape(self) -> None:
        workflow = WORKFLOWS["template"]
        self.assertEqual([job.id for job in workflow.jobs],
                         ["refuse-rerun", "build", "publish"])
        self.assertEqual(workflow.concurrency,
                         Concurrency("deploy-sample", False, False))
        self.assertEqual(workflow.job("publish").concurrency,
                         Concurrency(SHARED_GROUP, False, True))


if __name__ == "__main__":
    unittest.main()
