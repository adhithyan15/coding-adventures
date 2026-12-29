"""Run the real deploy workflows against a fake GitHub Actions runner.

The sibling test reads a deploy workflow's *shape*.  This one runs its
*behaviour*: every fault in the catalogue, then invariants I1-I10 (spec
CI-S25), plus SAT proofs.

Three groups of workflows, and every workflow that runs
``deploy_gh_pages.py`` is in exactly one (a test checks that):

* ``MODELLED``: the whole file is one of the canonical pipelines, so it is
  run and proved, as is the workflow the app generator writes (``template``);
* ``OUTSIDE_THE_SHAPES``: the real file is UNRESOLVED.  Nothing is rewritten
  to make it provable, and nothing here says it is safe;
* ``NOT_MODELLED``: nothing here says anything about it.

Known gaps are ``expectedFailure``.  ``unittest`` fails the run on an
unexpected success, so fixing a workflow forces the marker to be removed.
Because any exception satisfies ``expectedFailure``, ``GapWitnessTests`` also
pins the exact violation behind every marker.

Workflow steps are never executed.  ``PublisherConformanceTests`` does run
the two publishers for real, with ``git`` on a throwaway repository on disk,
to prove that the fake behaves as they do.  No network is used.
"""

from __future__ import annotations

import inspect
import json
import os
import random
import re
import runpy
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
from dataclasses import replace
from itertools import pairwise, product
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(
    0, str(ROOT / "code/packages/python/github-actions-simulator/src"))
sys.path.insert(0, str(ROOT / "code/packages/python/sat-solver/src"))

from coding_adventures_github_actions_simulator import (
    CATALOGUE,
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    PushFault,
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
from coding_adventures_github_actions_simulator import shapes
from coding_adventures_github_actions_simulator.cdcl import CdclSolver
from coding_adventures_github_actions_simulator.conditions import SHAPES
from coding_adventures_github_actions_simulator.model import Concurrency
from coding_adventures_github_actions_simulator.publish_sat import (
    PROPERTIES,
    prove_publisher,
)
from coding_adventures_github_actions_simulator.publisher import (
    INLINE,
    SCRIPT,
    publish,
)
from coding_adventures_github_actions_simulator.sat import (
    PROVABLE,
    RERUN,
    encode,
    prove,
)
from coding_adventures_sat_solver import Solver

WORKFLOW_DIR = ROOT / ".github/workflows"
GENERATOR = "code/programs/typescript/web-app-scaffold-generator/src/index.ts"
PUBLISHER = ROOT / "code/scripts/deploy_gh_pages.py"
SHARED_GROUP = "gh-pages-deployment"

MODELLED = (
    "arithmetic", "arm1-web", "busicom", "code39", "commonmark", "crypto",
    "electronics-visualizers", "engram-docs", "eniac", "lattice-docs",
    "logic-gates", "ml-learning", "nib-web", "transistors",
)
# Each with words its UNRESOLVED notes must contain.
_PR = "trigger `pull_request` is not modelled"
_SHELL = "under a custom shell or defaults"
_SITE = "an upload that is not exactly the built app's `dist`"
_BUILD = "a build or check in a shape that is not recognised"
OUTSIDE_THE_SHAPES = {
    "engram": (_SHELL, _SITE),
    "journal": (_SHELL, _SITE, _BUILD),
    "macsyma": (_PR, _SITE, _BUILD),
    "mosaic-docs": (_PR, _SHELL, _SITE),
    "task-app": (_SHELL, _SITE, _BUILD),
    "unix-history": (_PR, _SITE, _BUILD),
    "visicalc": (_PR, _SITE),
}
# `detect` outputs, a release, and `needs.*.outputs` conditions.
NOT_MODELLED = ("human-languages-books.yml",)
# These have no `check-dist` step on main, so I1 asks them only for a build.
WITHOUT_CHECK = {
    "arithmetic", "arm1-web", "busicom", "commonmark", "engram-docs", "eniac",
    "lattice-docs", "logic-gates", "transistors", "electronics-visualizers",
}

BLOCKS = "one shared group: one app's deploy delays every other app's"
SILENT = "a queued run can stay pending until GitHub's 35-day limit"
REORDER = "`queue: max` does not guarantee order: an older commit can publish last"
OVERTAKE = ("only the deploy job is queued: a slow older build publishes after "
            "a newer one has")

SHARED_GAPS = {"I3_reorder": REORDER, "I8": BLOCKS, "I9": SILENT}
GAPS = {name: SHARED_GAPS for name in MODELLED}
# The generated workflow queues only its deploy job.  A hung build holds
# nobody up, but nothing keeps two pushes of one app in order either.
GAPS["template"] = {"I3_race": OVERTAKE, "I3_reorder": OVERTAKE, "I9": SILENT}

# check -> (invariant, fault that exposes it)
CHECKS = {
    "I3_race": ("I3", "older-run-finishes-last"),
    "I3_reorder": ("I3", "three-pushes-while-busy"),
    "I3_rerun": ("I3", "rerun-old-after-new"),
    "I6": ("I6", "no-fault"),
    "I7": ("I7", "dispatch-from-branch"),
    "I8": ("I8", "another-app-is-slow"),
    "I9": ("I9", "group-held-forever"),
    "I10": ("I10", "older-run-finishes-last"),
}
# What no single-run fault may break.
ALWAYS = ("I1", "I2", "I4", "I5", "I7", "I10")


# `${` after an even number of backslashes: JavaScript substitutes it.
PLACEHOLDER = re.compile(r"(?<!\\)(?:\\\\)*\$\{")


def generator_source() -> str:
    return (ROOT / GENERATOR).read_text(encoding="utf-8")


def generated_workflow(slug: str = "sample", source: str | None = None) -> str:
    """The workflow the scaffold generator would write for a sample app.

    The generator is TypeScript, and running it would start a process, so its
    template literals are read from source and the placeholders are filled in.
    An unknown placeholder is an error rather than a silent pass.
    """
    source = generator_source() if source is None else source
    body = source.split("function visualizationWorkflow(", 1)[1]
    template = body.split("return `", 1)[1].split("\n`;\n", 1)[0] + "\n"
    script = source.split("const PAGES_PUBLISH_SCRIPT = `", 1)[1]
    script = script.split("`;\n", 1)[0]
    dependency = "code/packages/typescript/lexer"
    values = {
        '${pathLines === "" ? "" : `${pathLines}\\n`}':
            f'      - "{dependency}/**"\n',
        "${installLines}":
            f"          cd {dependency} && npm install --ignore-scripts",
        "${titleFromKebab(name)}": "Sample Visualizer",
        "${name}": f"{slug}-visualizer",
        "${pagesSlug}": slug,
    }
    block = '${indent(PAGES_PUBLISH_SCRIPT, "          ")}'
    if block not in template:
        raise AssertionError("the generator no longer inlines its publisher")
    for placeholder, value in values.items():
        template = template.replace(placeholder, value)
    # Whatever is still an unescaped `${` is a placeholder nobody filled in.
    for text in (template.replace(block, ""), script):
        found = PLACEHOLDER.search(text)
        if found:
            raise AssertionError(
                "unknown generator placeholder: "
                + text[found.start():found.start() + 40])

    def unescape(text: str) -> str:
        return text.replace("\\\\", "\\").replace("\\${", "${")

    return unescape(template).replace(
        block, textwrap.indent(unescape(script), " " * 10))


def workflow_text(name: str) -> str:
    return (WORKFLOW_DIR / f"deploy-{name}.yml").read_text("utf-8")


def texts() -> dict[str, str]:
    found = {name: workflow_text(name) for name in MODELLED}
    found["template"] = generated_workflow()
    return found


WORKFLOWS = {name: load_workflow(text) for name, text in texts().items()}
def publisher_of(workflow):
    return next(
        step.publisher for job in workflow.jobs for step in job.steps
        if step.publisher)


def runner(groups=None, rules=(), starved=(), remote=None) -> Simulator:
    return Simulator(
        ScriptedExecutor(tuple(rules)), VirtualClock(), ArtifactStore(),
        remote or GhPagesRemote(), groups or ConcurrencyController(),
        RunnerPool(frozenset(starved)),
    )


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
    "I8": "waited behind",
    "I9": "never concluded",
}


def proof_of(name: str, invariant: str):
    return prove(WORKFLOWS[name], invariant, CdclSolver(Solver))


class CoverageOfTheRepositoryTests(unittest.TestCase):
    def test_every_publishing_workflow_is_accounted_for(self) -> None:
        found = set()
        for path in WORKFLOW_DIR.glob("*.yml"):
            lines = path.read_text("utf-8").splitlines()
            if any("deploy_gh_pages.py" in line for line in lines
                   if not line.lstrip().startswith("#")):
                found.add(path.name)
        listed = {f"deploy-{n}.yml" for n in (*MODELLED, *OUTSIDE_THE_SHAPES)}
        self.assertEqual(found, listed | set(NOT_MODELLED))

    def test_every_loaded_workflow_is_wholly_understood(self) -> None:
        for name, workflow in WORKFLOWS.items():
            with self.subTest(workflow=name):
                self.assertEqual(workflow.unresolved, ())
                self.assertEqual(
                    [step.kind for job in workflow.jobs for step in job.steps]
                    .count("publish"), 1)

    def test_the_publisher_variants(self) -> None:
        for name, workflow in WORKFLOWS.items():
            with self.subTest(workflow=name):
                self.assertEqual(
                    publisher_of(workflow).variant,
                    "inline" if name == "template" else "script")

    def test_the_output_check_is_where_it_was(self) -> None:
        without = {
            name for name, workflow in WORKFLOWS.items()
            if not any(s.checks_dist for j in workflow.jobs for s in j.steps)
        }
        self.assertEqual(without, WITHOUT_CHECK)


def conditions_in(text: str) -> set[str]:
    """Every job and step `if` of one workflow, as written."""
    jobs = yaml.safe_load(text)["jobs"].values()
    return {
        node["if"]
        for job in jobs
        for node in (job, *job.get("steps", ()))
        if "if" in node
    }


class AllowListTests(unittest.TestCase):
    """A proof may rest only on what some real workflow really contains."""

    def jobs(self):
        """``(job, is it a publishing job)`` for every job of every text."""
        for name, text in texts().items():
            document = yaml.safe_load(text)
            publishing = {
                job.id for job in WORKFLOWS[name].jobs
                if any(step.publisher for step in job.steps)}
            for job_id, job in document["jobs"].items():
                yield job["steps"], job_id in publishing

    def test_every_listed_condition_occurs_in_a_modelled_text(self) -> None:
        found = set().union(*map(conditions_in, texts().values()))
        self.assertEqual(set(SHAPES) - found, set())

    def test_every_job_sequence_occurs_in_a_modelled_text(self) -> None:
        publish, build = set(), set()
        for steps, publishing in self.jobs():
            if publishing:
                publish.add(tuple(map(shapes.publish_token, steps)))
            else:
                build.add(tuple(shapes.build_token(s)[0] for s in steps))
        self.assertEqual(shapes.PUBLISH_SEQUENCES - publish, set())
        self.assertEqual(shapes.BUILD_SEQUENCES - build, set())

    def test_every_listed_action_and_version_occurs(self) -> None:
        used, versions = set(), set()
        for steps, publishing in self.jobs():
            for step in steps:
                token = (shapes.publish_token(step) if publishing
                         else shapes.build_token(step)[0])
                if token and "uses" in step:
                    used.add((publishing, step["uses"]))
                if token == "node":
                    versions.add(step["with"]["node-version"])
        listed = {(False, u) for group in shapes.BUILD_USES.values()
                  for u in group}
        listed |= {(True, u) for u in shapes.PUBLISH_USES.values()}
        self.assertEqual(listed - used, set())
        self.assertEqual(set(shapes.NODE_VERSIONS) - versions, set())


class OutsideTheShapesTests(unittest.TestCase):
    """The real files, whole.  UNRESOLVED is the answer, never a proof."""

    def test_nothing_is_proved_about_them(self) -> None:
        for name, reasons in OUTSIDE_THE_SHAPES.items():
            with self.subTest(workflow=name):
                workflow = load_workflow(workflow_text(name))
                notes = "; ".join(workflow.unresolved)
                for reason in reasons:
                    self.assertIn(reason, notes)
                for invariant in (*PROVABLE, RERUN):
                    proof = prove(workflow, invariant, CdclSolver(Solver))
                    self.assertEqual(proof.status, "unresolved", invariant)

    def test_what_the_old_rewriting_dropped_is_seen(self) -> None:
        """A trigger, `env` and a second writer outside the deploy job."""
        text = generated_workflow()
        changes = {
            "trigger": ("\non:\n", "\non:\n  pull_request_target:\n"),
            "workflow key `env`": (
                "\njobs:\n", "\nenv:\n  BASH_ENV: /tmp/x\njobs:\n"),
            "workflow key `defaults`": (
                "\njobs:\n",
                "\ndefaults:\n  run:\n    shell: bash\njobs:\n"),
            "a write permission outside a publishing job": (
                "\njobs:\n",
                "\njobs:\n  evil:\n    runs-on: ubuntu-latest\n"
                "    permissions:\n      contents: write\n"
                "    steps:\n      - run: ./anything\n"),
        }
        for reason, (old, new) in changes.items():
            with self.subTest(added=reason):
                workflow = load_workflow(text.replace(old, new, 1))
                self.assertIn(reason, "; ".join(workflow.unresolved))


class ScriptExpressionTests(unittest.TestCase):
    """GitHub expands `${{ }}` over a whole script, comments included."""

    COMMENT = "# Publishing: ${{ github.event.head_commit.message }}"

    def test_a_comment_in_any_real_script_is_unresolved(self) -> None:
        template = generated_workflow()
        nib = workflow_text("nib-web")
        places = {
            "re-run check, repository form": (nib, "set -euo pipefail"),
            "re-run check, generator form": (template, "set -euo pipefail"),
            "inline publisher": (template, 'remote="$GITHUB_SERVER_URL'),
            "build install": (
                nib, "cd code/packages/typescript/directed-graph &&"),
        }
        for label, (text, anchor) in places.items():
            with self.subTest(place=label):
                at = text.index(anchor)
                indent = text[text.rfind("\n", 0, at) + 1:at]
                start = at - len(indent)
                changed = load_workflow(
                    f"{text[:start]}{indent}{self.COMMENT}\n{text[start:]}")
                self.assertIn("an expression in a script",
                              "; ".join(changed.unresolved))
                for invariant in (*PROVABLE, RERUN):
                    proof = prove(changed, invariant, CdclSolver(Solver))
                    self.assertEqual(proof.status, "unresolved", invariant)


class CaseVariantArtifactTests(unittest.TestCase):
    """Another job uploads `Nib-Web-Site` beside `nib-web-site`."""

    SIDE = textwrap.indent(textwrap.dedent("""\
        side:
          runs-on: ubuntu-latest
          steps:
            - uses: actions/upload-artifact@v7
              with:
                name: Nib-Web-Site
                path: x
                overwrite: true
        """), "  ")

    def test_it_is_unresolved_whether_or_not_deploy_needs_it(self) -> None:
        nib = workflow_text("nib-web")
        needed = without(nib, r"    needs: build\n", "    needs: [build, side]\n")
        for label, text in (("independent", nib), ("needed", needed)):
            with self.subTest(side=label):
                workflow = load_workflow(text + "\n" + self.SIDE)
                self.assertIn("differ only in case",
                              "; ".join(workflow.unresolved))
                for invariant in (*PROVABLE, RERUN):
                    proof = prove(workflow, invariant, CdclSolver(Solver))
                    self.assertEqual(proof.status, "unresolved", invariant)


class ScenarioBase:
    """The scenarios; one concrete class per workflow is built below."""

    workflow_name = ""

    @property
    def workflow(self):
        return WORKFLOWS[self.workflow_name]

    def test_a_healthy_push_publishes(self) -> None:
        trace = simulate(self.workflow, fault("no-fault"))
        self.assertEqual(trace.runs["old"].conclusion, "success")
        self.assertEqual(len(trace.publications), 1)
        destination = publisher_of(self.workflow).destination
        self.assertEqual(trace.site[f"{destination}/index.html"], "c1")

    def test_single_run_faults(self) -> None:
        """Red unless the publisher recovers; never a broken promise."""
        for item in CATALOGUE:
            if item.story != "single":
                continue
            if (item.name == "check-dist-fails"
                    and self.workflow_name in WITHOUT_CHECK):
                continue  # there is no such step to fail
            with self.subTest(fault=item.name, cwe=item.cwe):
                trace = simulate(self.workflow, item)
                green = trace.runs["old"].conclusion == "success"
                self.assertEqual(green, item.recovers)
                self.assertEqual(len(trace.publications), item.publications)
                found = violations(trace)
                for name in ALWAYS:
                    self.assertEqual(found[name], [], name)

    def test_every_step_failing_in_every_way_is_safe(self) -> None:
        for item in every_step_fails(self.workflow):
            with self.subTest(fault=item.name):
                found = violations(simulate(self.workflow, item))
                for name in ALWAYS:
                    self.assertEqual(found[name], [], name)

    def test_a_timeout_publishes_nothing(self) -> None:
        for name in ("build-hangs", "publish-hangs"):
            trace = simulate(self.workflow, fault(name))
            self.assertEqual(trace.publications, [], name)
            self.assertNotEqual(trace.runs["old"].conclusion, "success")
            self.assertEqual(violations(trace)["I6"], [])

    def test_a_branch_dispatch_publishes_nothing(self) -> None:
        trace = simulate(self.workflow, fault("dispatch-from-branch"))
        self.assertEqual(trace.publications, [])
        self.assertIn(
            "deploy", [e.job for e in trace.of_kind("job_skipped")])

    def test_platform_failures_are_never_green(self) -> None:
        names = ["platform-fails-run-without-jobs"]
        if self.workflow.concurrency:  # without a group there is no queue
            names.append("queue-full")
        for name in names:
            with self.subTest(fault=name):
                for run in simulate(self.workflow, fault(name)).runs.values():
                    self.assertNotEqual(run.conclusion, "success")

    def reruns(self, *stories):
        for item in CATALOGUE:
            if item.story not in stories:
                continue
            for skipped, replaces in product((False, True), repeat=2):
                with self.subTest(fault=item.name, rerun_skipped=skipped,
                                  rerun_replaces=replaces):
                    yield item, simulate(
                        self.workflow, item, rerun_skipped=skipped,
                        rerun_replaces=replaces)

    def test_a_stale_rerun_is_red_and_publishes_nothing(self) -> None:
        for _, trace in self.reruns("stale-rerun-failed", "stale-rerun-all"):
            run = trace.runs["old"]
            self.assertEqual((run.attempt, run.conclusion), (2, "failure"))
            self.assertEqual(trace.publications, [])
            self.assertEqual(violations(trace)["I5"], [])

    def test_a_rerun_at_mains_tip_recovers(self) -> None:
        for item, trace in self.reruns("rerun-failed", "rerun-all"):
            run = trace.runs["old"]
            self.assertEqual(violations(trace)["I5"], [])
            if item.name == "rerun-cannot-reach-main":
                self.assertEqual(run.conclusion, "failure")
                self.assertEqual(trace.publications, [])
            elif run.conclusion == "success":
                self.assertEqual([p.attempt for p in trace.publications], [2])
            else:  # the artifact name an earlier attempt used may be refused
                self.assertEqual(item.story, "rerun-all")
                self.assertEqual(trace.publications, [])

    def test_a_rerun_after_the_artifact_expired_is_red(self) -> None:
        trace = simulate(self.workflow, fault("rerun-after-expiry"))
        self.assertEqual(trace.publications, [])
        self.assertEqual(trace.runs["old"].conclusion, "failure")

    def test_a_starved_runner_leaves_the_run_pending(self) -> None:
        for name in ("runner-never-assigned", "deploy-runner-never-assigned"):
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
    for invariant in (*PROVABLE, RERUN):

        def proof_test(self, invariant=invariant) -> None:
            proof = proof_of(self.workflow_name, invariant)
            self.assertEqual(proof.status, "proved",
                             f"{invariant}: {proof.faults} {proof.note}")

        members[f"test_proof_{invariant}"] = proof_test
    title = "".join(part.title() for part in name.split("-"))
    return type(f"{title}ScenarioTests", (ScenarioBase, unittest.TestCase), members)


for _name in WORKFLOWS:
    _class = scenario_class(_name)
    globals()[_class.__name__] = _class
del _class


# These queue only the ``deploy`` job, so nothing keeps two pushes in order.
class GapWitnessTests(unittest.TestCase):
    """Each marker above hides one specific violation.  Name it."""

    def test_every_gap_fails_for_the_stated_reason(self) -> None:
        for name, gaps in GAPS.items():
            for check in gaps:
                with self.subTest(workflow=name, check=check):
                    found = broken(name, check)
                    self.assertTrue(found)
                    self.assertIn(WITNESS[check], found[0])


def without(text: str, pattern: str, replacement: str = "") -> str:
    changed, count = re.subn(pattern, replacement, text)
    if not count:
        raise AssertionError(f"nothing to remove: {pattern}")
    return changed


MAIN_ONLY = r"\n    if: github\.ref == 'refs/heads/main'"
RERUN_STEP = (r"\n      - name: Refuse a stale re-run\n(?:.*\n)*?"
              r"(?=      - name: Download site)")
TIMEOUTS = r"\n    timeout-minutes: \d+"
SPARSE = r"\n          sparse-checkout: code/scripts"


class ProofCoverageTests(unittest.TestCase):
    def test_every_proof_covers_cancellations(self) -> None:
        for name, workflow in WORKFLOWS.items():
            with self.subTest(workflow=name):
                inputs = encode(workflow, "I1").inputs
                self.assertTrue(any(n.startswith("cancel ") for n, _ in inputs))
                for invariant in (*PROVABLE, RERUN):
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
                self.assertEqual(proof.status, "counterexample")
                self.assertIn("ref-main", proof.faults)

    def test_without_the_rerun_check_a_stale_rerun_publishes(self) -> None:
        for name, text in texts().items():
            with self.subTest(workflow=name):
                edited = without(text, RERUN_STEP, "\n")
                self.assertIn("not a canonical publishing sequence",
                              "; ".join(load_workflow(edited).unresolved))
                changed = load_workflow(edited, shapes=None)
                self.assertEqual(changed.unresolved, ())
                proof = prove(changed, RERUN, CdclSolver(Solver))
                self.assertEqual(proof.status, "counterexample")
                self.assertIn("tip-is-mine", proof.faults)
                found = violations(
                    simulate(changed, fault("stale-rerun-failed")))
                self.assertIn("without proving main's tip", found["I5"][0])

    def test_without_timeouts_i6_is_reported(self) -> None:
        for name, text in texts().items():
            with self.subTest(workflow=name):
                changed = load_workflow(without(text, TIMEOUTS))
                found = violations(simulate(changed, fault("no-fault")))
                self.assertIn("has no timeout-minutes", found["I6"][0])

    def test_without_the_publisher_checkout_nothing_publishes(self) -> None:
        text = workflow_text("nib-web")
        changed = load_workflow(
            without(text, SPARSE, "\n          sparse-checkout: docs"))
        trace = simulate(changed, fault("no-fault"))
        self.assertEqual(trace.publications, [])
        self.assertEqual(trace.runs["old"].conclusion, "failure")

    def test_anything_more_in_the_deploy_job_breaks_i4(self) -> None:
        text = workflow_text("nib-web")
        additions = {
            "a script": "      - run: npm ci\n",
            "an action": "      - uses: actions/setup-node@v7\n",
            "a full checkout": "      - uses: actions/checkout@v7\n",
        }
        for label, step in additions.items():
            with self.subTest(added=label):
                edited = without(text, r"(?=      - name: Download site)", step)
                self.assertNotEqual(load_workflow(edited).unresolved, ())
                changed = load_workflow(edited, shapes=None)
                found = violations(simulate(changed, fault("no-fault")))
                self.assertIn("other code with write access", found["I4"][0])
                proof = prove(changed, "I4", CdclSolver(Solver))
                # A second checkout could also overwrite the publisher, which
                # the model does not try to reason about: never a proof.
                expected = ("unresolved" if label == "a full checkout"
                            else "counterexample")
                self.assertEqual(proof.status, expected)

    def test_an_altered_inline_publisher_is_not_understood(self) -> None:
        text = without(generated_workflow(), r"push --quiet origin",
                       "push --force --quiet origin")
        workflow = load_workflow(text)
        self.assertNotEqual(workflow.unresolved, ())
        self.assertNotIn(
            "publish", [s.kind for j in workflow.jobs for s in j.steps])


# ── many deploys at once ────────────────────────────────────────────────

SERVER_FAULTS = (
    "competing_writer", "competing_same", "forbidden", "network_before",
    "network_after", "writer_after_push", "fetch_failure",
)


def intervals(trace):
    """(start, end) of every publish step that started."""
    open_at, found = {}, []
    for event in trace.events:
        key = (event.run_id, event.attempt, event.job, event.step)
        if event.kind == "publish_start":
            open_at[key] = event.time
        elif event.kind == "publish_end":
            found.append((open_at[key], event.time))
    return sorted(found)


def overlap(trace) -> bool:
    spans = intervals(trace)
    return any(b_start < a_end for (_, a_end), (b_start, _) in
               pairwise(spans))


def random_crowd(seed: int, grouped: bool):
    """Several different apps, random timing, random server faults."""
    pick = random.Random(seed)
    names = pick.sample(sorted(WORKFLOWS), 4)
    faults = tuple(
        PushFault(pick.choice(SERVER_FAULTS), run_id=name,
                  push=pick.randint(1, 4))
        for name in names for _ in range(pick.randint(0, 2)))
    simulator = runner(remote=GhPagesRemote(faults=faults))
    for seq, name in enumerate(names):
        workflow = WORKFLOWS[name]
        if not grouped:
            workflow = replace(workflow, concurrency=None, jobs=tuple(
                replace(job, concurrency=None) for job in workflow.jobs))
        simulator.submit(RunRequest(
            name, workflow, sha=name, seq=seq, at=pick.uniform(0, 3)))
    return names, simulator.run()


class ManyDeploysTests(unittest.TestCase):
    def test_every_deploy_uses_the_shared_group(self) -> None:
        for name, workflow in WORKFLOWS.items():
            settings = [workflow.concurrency] + [
                job.concurrency for job in workflow.jobs
                if any(s.publisher for s in job.steps)]
            shared = [c for c in settings if c and c.group == SHARED_GROUP]
            self.assertEqual(
                [(c.queue_max, c.cancel_in_progress) for c in shared],
                [(True, False)], name)

    def test_the_shared_group_serialises_every_publish(self) -> None:
        for seed in range(150):
            with self.subTest(seed=seed):
                _, trace = random_crowd(seed, grouped=True)
                self.assertFalse(overlap(trace))

    def test_without_the_group_publishes_overlap(self) -> None:
        self.assertTrue(any(
            overlap(random_crowd(seed, grouped=False)[1])
            for seed in range(150)))

    def test_no_update_is_lost_with_or_without_the_group(self) -> None:
        """A green deploy's files are on the branch; faults may turn it red."""
        for seed, grouped in product(range(150), (True, False)):
            with self.subTest(seed=seed, grouped=grouped):
                names, trace = random_crowd(seed, grouped)
                self.assertEqual(violations(trace)["I10"], [])
                for name in names:
                    if trace.runs[name].conclusion != "success":
                        continue
                    destination = publisher_of(WORKFLOWS[name]).destination
                    self.assertEqual(
                        trace.site.get(f"{destination}/index.html"), name)

    def test_one_hung_app_delays_another_until_its_timeout(self) -> None:
        simulator = runner(rules=[
            Rule(StepResult(status="hang"), label="build", run_id="stuck")])
        simulator.submit(RunRequest("stuck", WORKFLOWS["code39"]))
        simulator.submit(RunRequest("victim", WORKFLOWS["crypto"], at=1))
        trace = simulator.run()
        self.assertGreaterEqual(trace.publications[0].time, 30)
        self.assertLess(trace.publications[0].time, 45)
        self.assertEqual(trace.runs["victim"].conclusion, "success")
        self.assertTrue(violations(trace)["I8"])

    def test_one_starved_run_blocks_every_site(self) -> None:
        """Observed: 33 hours and still queued, with the queue filling up."""
        groups = ConcurrencyController()
        simulator = runner(groups, starved={"head/build"})
        simulator.submit(RunRequest("head", WORKFLOWS["code39"]))
        others = [n for n in WORKFLOWS if n not in ("code39", "template")]
        for number, name in enumerate(others):
            simulator.submit(RunRequest(name, WORKFLOWS[name], at=number + 1))
        trace = simulator.run(until=33 * 60)
        self.assertEqual(trace.publications, [])
        self.assertEqual(len(groups.pending[SHARED_GROUP]), len(others))

    def test_the_observed_zero_job_failure(self) -> None:
        """Runs stay pending behind a holder; a later one fails with no jobs."""
        groups = ConcurrencyController(refuse=frozenset({"transistors"}))
        groups.running[SHARED_GROUP] = "a-run-that-never-ends"
        simulator = runner(groups)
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

    def test_two_generated_apps_take_turns(self) -> None:
        apps = [load_workflow(generated_workflow(s)) for s in ("one", "two")]
        simulator = runner()
        for seq, workflow in enumerate(apps):
            simulator.submit(
                RunRequest(f"r{seq}", workflow, sha=f"c{seq}", seq=seq))
        trace = simulator.run()
        self.assertFalse(overlap(trace))
        self.assertEqual(violations(trace)["I10"], [])
        self.assertEqual(len(trace.publications), 2)


# ── three designs for the concurrency group ─────────────────────────────


def shaped(name: str, design: str):
    """A: as written.  B: per-app group plus a publish group.  C: per-app only.

    "B-queued" is B with `queue: max` on the publish group.
    """
    workflow = WORKFLOWS[name]
    if design == "A":
        return workflow
    workflow = replace(
        workflow, concurrency=Concurrency(f"deploy-{name}", False, False))
    if design == "C":
        return workflow
    group = Concurrency("gh-pages-publish", False, design == "B-queued")
    return replace(workflow, jobs=tuple(
        replace(job, concurrency=group) if job.id == "deploy" else job
        for job in workflow.jobs))


def compare(design, submits, starved=(), newest_first=False):
    """(invariants broken, publishes that failed, the trace)."""
    simulator = runner(
        ConcurrencyController(newest_first=newest_first), starved=starved)
    for seq, (run_id, name, at) in enumerate(submits):
        simulator.submit(RunRequest(
            run_id, shaped(name, design), sha=run_id, seq=seq, at=at))
    trace = simulator.run()
    found = violations(trace)
    lost = sum(e.detail == "failed" for e in trace.of_kind("publish_end"))
    broke = {n for n in ("I3", "I5", "I8", "I9", "I10") if found[n]}
    return broke, lost, trace


TOGETHER = [("x", "code39", 0), ("y", "crypto", 0), ("z", "nib-web", 0)]
REORDERED = [("a", "code39", 0), ("b", "code39", 0.1), ("c", "code39", 0.2)]
STARVED_BUILD = [("x", "code39", 0), ("y", "crypto", 2), ("x2", "code39", 4)]
STARVED_DEPLOY = [("x", "code39", 0), ("y", "crypto", 10), ("z", "nib-web", 20)]

# story -> design -> (invariants broken, publishes that failed)
TABLE = {
    "same-app reordering": (
        {"submits": REORDERED, "newest_first": True},
        {"A": ({"I3"}, 0), "B": (set(), 0), "B-queued": (set(), 0),
         "C": (set(), 0)}),
    "two apps at once": (
        {"submits": TOGETHER[:2]},
        {"A": ({"I8"}, 0), "B": ({"I8"}, 0), "B-queued": ({"I8"}, 0),
         "C": (set(), 0)}),
    "three apps at once": (
        {"submits": TOGETHER},
        {"A": ({"I8"}, 0), "B": ({"I8"}, 0), "B-queued": ({"I8"}, 0),
         "C": (set(), 0)}),
    "starved build": (
        {"submits": STARVED_BUILD, "starved": {"x/build"}},
        {"A": ({"I8", "I9"}, 0), "B": ({"I9"}, 0), "B-queued": ({"I9"}, 0),
         "C": ({"I9"}, 0)}),
    "starved deploy": (
        {"submits": STARVED_DEPLOY, "starved": {"x/deploy"}},
        {"A": ({"I8", "I9"}, 0), "B": ({"I8", "I9"}, 0),
         "B-queued": ({"I8", "I9"}, 0), "C": ({"I9"}, 0)}),
}


class DesignComparisonTests(unittest.TestCase):
    def test_the_comparison_table(self) -> None:
        for story, (setup, rows) in TABLE.items():
            for design, expected in rows.items():
                with self.subTest(story=story, design=design):
                    broke, lost, _ = compare(design, **setup)
                    self.assertEqual((broke, lost), expected)

    def test_one_commit_that_triggers_every_deploy(self) -> None:
        """A shared package is in many `paths` filters, so this is ordinary."""
        apps = [n for n in MODELLED]
        everyone = [(name, name, 0) for name in apps]
        published = {
            design: len(compare(design, everyone)[2].publications)
            for design in ("A", "B", "B-queued", "C")
        }
        self.assertEqual(published["A"], len(apps))
        self.assertEqual(published["B-queued"], len(apps))
        # Without the shared queue, fourteen pushes at once outrun the five
        # attempts: replay saves most of them, not all.  They fail red.
        self.assertEqual(published["C"], 10)
        self.assertLess(published["B"], len(apps))


# ── the fake publisher is the real one ──────────────────────────────────

FILES = (("index.html", "c1"), ("assets/app-c1.js", "c1"))
SEED = {"other/index.html": "sibling", "site/old.js": "old"}
# name -> {push number: faults}.  Push 0 is the clone.
STORIES = {
    "healthy": {},
    "clone fails": {0: ["clone_failure"]},
    "forbidden": {n: ["forbidden"] for n in range(1, 6)},
    "one blip": {1: ["network_before"]},
    "reply lost": {1: ["network_after"]},
    "reply lost, fetch fails": {1: ["network_after", "fetch_failure"]},
    "reply lost, then a writer": {1: ["network_after", "writer_after_push"]},
    "writer elsewhere": {1: ["competing_writer"]},
    "writer elsewhere, twice": {1: ["competing_writer"],
                                2: ["competing_writer"]},
    "writer elsewhere, always": {n: ["competing_writer"] for n in range(1, 6)},
    "writer in our directory": {1: ["competing_same"]},
    "writer in ours after elsewhere": {1: ["competing_writer"],
                                       2: ["competing_same"]},
    "blip and fetch fails": {1: ["network_before", "fetch_failure"]},
    "writer and fetch fails": {1: ["competing_same", "fetch_failure"]},
}


def random_stories(count: int, seed: int = 2026) -> dict:
    pick = random.Random(seed)
    stories = {}
    for number in range(count):
        stories[f"random {number}"] = {
            push: pick.sample(SERVER_FAULTS, pick.choice((0, 1, 1, 2)))
            for push in range(1, pick.randint(2, 6))
        }
    return stories


def by_model(story: dict, policy, exists: bool = True):
    """(status, pushes, waits, branch afterwards) from the fake."""
    faults = tuple(
        PushFault(kind, push=push or None)
        for push, kinds in story.items() for kind in kinds)
    remote = GhPagesRemote(faults=faults, exists=exists)
    if exists:
        remote.write(SEED)
    attempt = publish(remote, "site", FILES, "r", policy=policy)
    waits = []
    while True:
        try:
            wait = next(attempt)
        except StopIteration as stop:
            return stop.value.status, stop.value.pushes, waits, remote.site
        if wait is not None:
            waits.append(wait)


# Runs inside the throwaway repository only: add files on top of gh-pages.
def sandbox_environment(base):
    """``base`` for one git command: no ``GIT_*``, no system or user config.

    ``GIT_DIR`` and its kin override ``git -C``, so an inherited one would
    point these fixtures at whatever repository the caller was working in.
    """
    clean = {k: v for k, v in base.items() if not k.startswith("GIT_")}
    return {**clean, "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull}


def forwarded_environment(base):
    """For the publisher's own git commands: the settings it exports itself
    (``GIT_CONFIG_*`` and ``GIT_TERMINAL_PROMPT``), and no other ``GIT_*``."""
    return {k: v for k, v in base.items()
            if not k.startswith("GIT_") or k.startswith("GIT_CONFIG_")
            or k == "GIT_TERMINAL_PROMPT"}


def write_branch(git, bare, path, environment):
    head = subprocess.run(
        [git, "-C", bare, "rev-parse", "--verify", "-q", "refs/heads/gh-pages"],
        env=sandbox_environment(environment),
        capture_output=True, text=True, check=False).stdout.strip()
    stream = [
        "commit refs/heads/gh-pages",
        "committer w <w@example.invalid> 1 +0000",
        "data 1", "w",
    ]
    if head:
        stream.append("from " + head)
    for name, text in path.items():
        stream += [f"M 100644 inline {name}", f"data {len(text.encode())}", text]
    subprocess.run([git, "-C", bare, "fast-import", "--quiet", "--date-format=raw"],
                   env=sandbox_environment(environment),
                   input="\n".join(stream) + "\n", text=True, check=True)


def rival(git, bare, kind, push, environment, destination="site", run="r"):
    name = {
        "competing_writer": f"elsewhere/{run}-{push}",
        "competing_same": f"{destination}/rival-{run}-{push}",
        "writer_after_push": f"elsewhere/{run}-after-{push}",
    }[kind]
    write_branch(git, bare, {name: "rival"}, environment)
# The shim below runs the same source as these two functions.
WRITER = "\n\n".join(inspect.getsource(part) for part in (
    sandbox_environment, forwarded_environment, write_branch, rival))
GIT = shutil.which("git")

SHIM = '''#!{python}
import json, os, subprocess, sys
{writer}
GIT, BARE = {git!r}, os.environ["SHIM_BARE"]
story = json.loads(os.environ["SHIM_STORY"])
state = os.environ["SHIM_STATE"]
args = sys.argv[1:]
words, skip = [], False
for arg in args:
    if skip:
        skip = False
    elif arg in ("-c", "-C"):
        skip = True
    else:
        words.append(arg)
verb = words[0]
count = int(open(state).read() or 0)
if verb == "clone" and "clone_failure" in story.get("0", []):
    sys.exit(128)
if verb == "fetch" and "fetch_failure" in story.get(str(count), []):
    sys.exit(128)
if verb != "push":
    os.execve(GIT, [GIT, *args], forwarded_environment(os.environ))
count += 1
open(state, "w").write(str(count))
faults = story.get(str(count), [])
for kind in ("competing_writer", "competing_same"):
    if kind in faults:
        rival(GIT, BARE, kind, count, os.environ)
if "forbidden" in faults or "network_before" in faults:
    code = 1
else:
    code = subprocess.run([GIT, *args], env=forwarded_environment(os.environ),
                          check=False).returncode
    if code == 0 and "network_after" in faults:
        code = 1
if code and "writer_after_push" in faults:
    rival(GIT, BARE, "writer_after_push", count, os.environ)
sys.exit(code)
'''


def branch(bare: Path, environment: dict) -> dict[str, str]:
    def git(*args: str) -> str:
        return subprocess.run(
            [GIT, "-C", str(bare), *args],
            env=sandbox_environment(environment), capture_output=True,
            text=True, check=False).stdout

    names = git("ls-tree", "-r", "--name-only", "gh-pages").split()
    return {name: git("show", f"gh-pages:{name}") for name in names}


@unittest.skipUnless(
    os.name == "posix" and GIT and shutil.which("bash"), "needs git and bash")
class PublisherConformanceTests(unittest.TestCase):
    """Fault by fault, the fake and the real publisher agree on everything:
    the verdict, the number of pushes, the waits and the branch afterwards."""

    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.environment = sandbox_environment(
            {"PATH": os.environ.get("PATH", os.defpath)})
        self.cases = 0

    def server(self, exists: bool) -> tuple[Path, Path]:
        """A fresh directory holding ``server.git`` and the built ``site``."""
        self.cases += 1
        case = self.root / f"case-{self.cases}"
        bare = case / "server.git"
        subprocess.run(
            [GIT, "init", "--quiet", "--bare", "-b", "gh-pages", str(bare)],
            env=sandbox_environment(self.environment), check=True)
        if exists:
            write_branch(GIT, str(bare), SEED, self.environment)
        for name, text in FILES:
            path = case / "site" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        return case, bare

    def by_script(self, story: dict, exists: bool = True):
        script = runpy.run_path(str(PUBLISHER))
        case, bare = self.server(exists)
        pushes, waits = [0], []

        def git(arguments, cwd, environment):
            verb = arguments[0]
            now = story.get(pushes[0], [])
            refused = subprocess.CompletedProcess(arguments, 1, "", "fault")
            if verb == "clone" and "clone_failure" in story.get(0, []):
                return refused
            if verb == "fetch" and "fetch_failure" in now:
                return refused
            if verb != "push":
                return script["run_git"](arguments, cwd, environment)
            pushes[0] += 1
            now = story.get(pushes[0], [])
            for kind in ("competing_writer", "competing_same"):
                if kind in now:
                    rival(GIT, str(bare), kind, pushes[0], self.environment)
            if "forbidden" in now or "network_before" in now:
                result = refused
            else:
                result = script["run_git"](arguments, cwd, environment)
                if result.returncode == 0 and "network_after" in now:
                    result = refused
            if result.returncode and "writer_after_push" in now:
                rival(GIT, str(bare), "writer_after_push", pushes[0],
                      self.environment)
            return result

        work = case / "work"
        work.mkdir()
        try:
            changed = script["deploy"](
                publish_dir=case / "site", destination="site",
                remote=bare.as_uri(), revision="a" * 40,
                author=script["Author"]("t", "t@example.invalid"),
                environment=sandbox_environment(self.environment),
                token=None, work_root=work,
                git=git, sleep=waits.append, log=lambda _: None)
            status = "published" if changed else "up-to-date"
        except script["DeployError"]:
            status = "failed"
        return status, pushes[0], waits, branch(bare, self.environment)

    def by_inline(self, story: dict, exists: bool = True):
        case, bare = self.server(exists)
        tools = case / "tools"
        tools.mkdir()
        (tools / "git").write_text(SHIM.format(
            python=sys.executable, writer=WRITER, git=GIT))
        (tools / "sleep").write_text(
            '#!/bin/sh\necho "$1" >> "$SHIM_WAITS"\n')
        for tool in tools.iterdir():
            tool.chmod(0o755)
        state, waits = case / "state", case / "waits"
        state.write_text("0")
        waits.write_text("")
        step = next(
            step for step in yaml.safe_load(generated_workflow("site"))
            ["jobs"]["deploy"]["steps"]
            if step.get("name", "").startswith("Deploy to GitHub Pages"))
        environment = {
            **sandbox_environment(self.environment),
            "PATH": f"{tools}{os.pathsep}{self.environment['PATH']}",
            "GH_TOKEN": "not-a-token",
            "DESTINATION_DIR": "site",
            "GITHUB_SERVER_URL": case.as_uri(),
            "GITHUB_REPOSITORY": "server",
            "GITHUB_ACTOR": "t",
            "GITHUB_SHA": "a" * 40,
            "SHIM_BARE": str(bare),
            "SHIM_STATE": str(state),
            "SHIM_WAITS": str(waits),
            "SHIM_STORY": json.dumps(story),
        }
        result = subprocess.run(
            ["bash", "-e", "-c", step["run"]], cwd=case, env=environment,
            capture_output=True, text=True, check=False, timeout=60)
        status = "failed" if result.returncode else "published"
        if "Nothing new to publish" in result.stdout:
            status = "up-to-date"
        return (status, int(state.read_text()),
                [float(w) for w in waits.read_text().split()],
                branch(bare, environment))

    def agree(self, real, policy, stories, exists: bool = True) -> None:
        for name, story in stories.items():
            with self.subTest(story=name, faults=story):
                self.assertEqual(
                    real(story, exists), by_model(story, policy, exists))

    def test_an_inherited_git_dir_cannot_redirect_the_harness(self) -> None:
        """``GIT_DIR`` beats ``-C``: unscrubbed, the fixtures would commit to
        whatever repository the caller's shell pointed at.  The decoy stands
        in for that repository, and is passed in as data."""
        decoy = self.root / "decoy.git"
        subprocess.run(
            [GIT, "init", "--quiet", "--bare", "-b", "gh-pages", str(decoy)],
            env=self.environment, check=True)
        before = sorted(p.relative_to(decoy) for p in decoy.rglob("*"))
        self.environment = {
            **self.environment,
            "GIT_DIR": str(decoy),
            "GIT_WORK_TREE": str(self.root),
            "GIT_OBJECT_DIRECTORY": str(decoy / "objects"),
            "GIT_INDEX_FILE": str(decoy / "index"),
            "GIT_CONFIG_GLOBAL": str(decoy / "config"),
        }
        story = {1: ["competing_writer"], 2: ["writer_after_push",
                                              "network_after"]}
        self.agree(self.by_script, SCRIPT, {"rivals": story})
        self.agree(self.by_inline, INLINE, {"rivals": story})
        self.assertEqual(
            sorted(p.relative_to(decoy) for p in decoy.rglob("*")), before)

    def test_the_script(self) -> None:
        self.agree(self.by_script, SCRIPT, {**STORIES, **random_stories(40)})

    def test_the_generators_inline_git(self) -> None:
        self.agree(self.by_inline, INLINE, {**STORIES, **random_stories(12)})

    def test_without_a_gh_pages_branch(self) -> None:
        self.agree(self.by_script, SCRIPT, {"healthy": {}}, exists=False)
        self.agree(self.by_inline, INLINE, {"healthy": {}}, exists=False)

    def test_the_backoffs(self) -> None:
        always = STORIES["forbidden"]
        self.assertEqual(by_model(always, SCRIPT)[2], [2.0, 4.0, 8.0, 16.0])
        self.assertEqual(by_model(always, INLINE)[2], [1.0, 2.0, 3.0, 4.0])


class PublisherProofTests(unittest.TestCase):
    def test_the_retry_loop_properties_are_proved(self) -> None:
        for name in PROPERTIES:
            with self.subTest(property=name):
                proof = prove_publisher(name, CdclSolver(Solver))
                self.assertEqual(proof.status, "proved", proof.faults)


class TemplateReaderTests(unittest.TestCase):
    def test_every_unknown_placeholder_raises(self) -> None:
        source = generator_source()
        places = {
            "the workflow": "    timeout-minutes: 30\n",
            "the publisher": "set -euo pipefail\nremote=",
        }
        unknown = ("${mystery}", "${slug}", "${titleCase(name)}", "${ x }",
                   "\\\\${mystery}", "${a ? `b` : c}")
        for (where, anchor), text in product(places.items(), unknown):
            with self.subTest(where=where, placeholder=text):
                self.assertIn(anchor, source)
                changed = source.replace(anchor, f"{text}{anchor}")
                with self.assertRaisesRegex(AssertionError, "placeholder"):
                    generated_workflow(source=changed)

    def test_escaped_dollars_are_text_not_placeholders(self) -> None:
        source = generator_source().replace(
            "set -euo pipefail\nremote=",
            "set -euo pipefail\n# \\${HOME}\nremote=")
        self.assertIn("# ${HOME}", generated_workflow(source=source))

    def test_the_template_is_the_split_shape(self) -> None:
        workflow = WORKFLOWS["template"]
        self.assertEqual([job.id for job in workflow.jobs], ["build", "deploy"])
        self.assertIsNone(workflow.concurrency)
        self.assertEqual(workflow.job("deploy").concurrency.group, SHARED_GROUP)


if __name__ == "__main__":
    unittest.main()
