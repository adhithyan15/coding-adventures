"""Deploy workflows must not leave a write token in the checkout.

`actions/checkout` stores the job's GITHUB_TOKEN in `.git/config` unless told
`persist-credentials: false`. The Pages deploy workflows run with
`contents: write` -- the token can push to any branch -- and between the
checkout and the publish step they run third-party build code: `npm install`
or `npm ci` of hundreds of packages, Vite, Rust build scripts. Any of it can
read `.git/config`.

None of them needs the stored token. Every one publishes through
`code/scripts/deploy_gh_pages.py`, which is given the token in `GH_TOKEN` and
clones `gh-pages` into its own directory. So the checkout drops it, and the
job that does hold the token runs no build:

    build job   (contents: read)   checkout -> build -> upload artifact
    deploy job  (contents: write)  checkout script -> download -> publish

This test fails when a workflow that publishes to Pages has a checkout that
keeps its credentials, or runs the publisher in a job that also runs a build
tool, so a new deploy workflow copied from an old template cannot quietly
reintroduce the exposure.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path
from typing import NamedTuple

WORKFLOWS = Path(__file__).resolve().parents[3] / ".github" / "workflows"
# The shared script, or the inline `git push` a scaffolded workflow carries.
# Any mention outside a comment counts, however the command line is wrapped.
PUBLISHER = re.compile(r"deploy_gh_pages\.py|HEAD:(?:refs/heads/)?gh-pages")
# What must never share a job with the publisher.
BUILD_TOOLS = re.compile(r"\b(npm|npx|yarn|pnpm|cargo|pip|bundle exec|make)\b")


# Any spelling GitHub accepts: quoted or not, extra spaces, any letter case
# (owner/repo names resolve case-insensitively).
CHECKOUT = re.compile(
    r"^(?P<indent>\s*)(?P<dash>-\s+)?uses:\s*[\"']?actions/checkout@", re.IGNORECASE
)
# The setting only counts inside the step's `with:` block.
WITH_DROPS_CREDENTIALS = re.compile(
    r"(?ms)^\s+with:\s*$.*?^\s+persist-credentials:\s*false\s*$"
)


def workflow_files() -> list[Path]:
    return sorted([*WORKFLOWS.glob("*.yml"), *WORKFLOWS.glob("*.yaml")])


JOB_ID = re.compile(r"  [A-Za-z0-9_-]+:[ \t]*(?:#.*)?")


def job_blocks(text: str) -> list[str]:
    """What stands under ``jobs:``, then the text of each job.

    A job the splitter missed would be checked by nothing, so any layout it
    does not account for is an error: job ids are plain, at two spaces, and
    their keys start at four.
    """
    _, found, jobs = text.partition("\njobs:\n")
    if not found:
        raise ValueError("no `jobs:` line, so no job can be read")
    starts = []
    awaiting = False  # a job id whose first key has not been seen
    ended = False  # a later top-level key
    offset = 0
    for line in jobs.split("\n"):
        indent = len(line) - len(line.lstrip(" "))
        if line.strip() and not line.lstrip().startswith("#") and not ended:
            if indent == 0 and starts and re.match(r"[A-Za-z_-]+:", line):
                ended = True
            elif JOB_ID.fullmatch(line) and not awaiting:
                starts.append(offset)
                awaiting = True
            elif not starts or indent < 4 or (awaiting and indent != 4):
                raise ValueError(f"a line under `jobs:` is not accounted for: {line!r}")
            else:
                awaiting = False
        offset += len(line) + 1
    if not starts or awaiting:
        raise ValueError("`jobs:` yields no job, or an empty one")
    ends = [*starts[1:], len(jobs)]
    return [jobs[: starts[0]], *(jobs[i:j] for i, j in zip(starts, ends))]


def code_of(text: str) -> str:
    """``text`` without its whole-line comments."""
    return "\n".join(
        line for line in text.splitlines() if not line.lstrip().startswith("#")
    )


def publishes(text: str) -> bool:
    return PUBLISHER.search(code_of(text)) is not None


def checkout_steps(text: str):
    """Yield (line number, step text) for each `actions/checkout` step.

    Read as text rather than parsed as YAML, so the test needs nothing beyond
    the standard library. A step runs from its `uses:` line until a line
    indented less than the step's keys, or the next `- ` item at the step's
    own level.
    """
    lines = text.splitlines()
    for number, line in enumerate(lines):
        match = CHECKOUT.match(line)
        if not match:
            continue
        key_indent = len(match["indent"]) + len(match["dash"] or "")
        block = [line]
        for following in lines[number + 1 :]:
            stripped = following.strip()
            indent = len(following) - len(following.lstrip())
            if stripped and (
                indent < key_indent
                or (indent == key_indent - 2 and stripped.startswith("- "))
            ):
                break
            block.append(following)
        yield number + 1, "\n".join(block)


def kept_credentials(text: str) -> list[int]:
    """Lines of checkouts that leave the token in ``.git/config``."""
    return [
        line
        for line, step in checkout_steps(text)
        if not WITH_DROPS_CREDENTIALS.search(step)
    ]


def unsafe_publisher_jobs(text: str) -> list[str]:
    """Publishing jobs that lack the write permission block or run a build."""
    return [
        job.split(":", 1)[0].strip()
        for job in job_blocks(text)
        if publishes(job)
        and (
            not re.search(r"(?m)^      contents: write$", code_of(job))
            or BUILD_TOOLS.search(code_of(job))
        )
    ]


class DeployWorkflowsDropCheckoutCredentialsTests(unittest.TestCase):
    def test_publishing_workflows_exist(self) -> None:
        # Guards the test itself: if the publisher were renamed, every check
        # below would pass vacuously.
        publishing = [
            path
            for path in workflow_files()
            if publishes(path.read_text(encoding="utf-8"))
        ]
        self.assertGreaterEqual(len(publishing), 10)

    def test_checkouts_in_publishing_workflows_drop_credentials(self) -> None:
        for path in workflow_files():
            text = path.read_text(encoding="utf-8")
            if publishes(text):
                with self.subTest(workflow=path.name):
                    self.assertEqual(
                        kept_credentials(text),
                        [],
                        "add `persist-credentials: false` to these checkouts",
                    )

    def test_publisher_jobs_run_no_build(self) -> None:
        for path in workflow_files():
            text = path.read_text(encoding="utf-8")
            if publishes(text):
                with self.subTest(workflow=path.name):
                    self.assertEqual(unsafe_publisher_jobs(text), [])

    def test_every_way_of_writing_the_command_is_caught(self) -> None:
        script = "python3 -I code/scripts/deploy_gh_pages.py"
        forms = {
            "one line": f"      - run: {script} --publish-dir site\n",
            "backslash": (
                "      - run: |\n"
                f"          {script} \\\n"
                "            --publish-dir site\n"
            ),
        }
        for name, command in forms.items():
            text = (
                "on: push\n"
                "jobs:\n"
                "  deploy:\n"
                "    permissions:\n"
                "      contents: write\n"
                "    steps:\n"
                "      - uses: actions/checkout@v7\n"
                "      - run: npm ci\n"
                f"{command}"
            )
            with self.subTest(form=name):
                self.assertTrue(publishes(text))
                self.assertEqual(kept_credentials(text), [7])
                self.assertEqual(unsafe_publisher_jobs(text), ["deploy"])

    def test_a_comment_alone_does_not_publish(self) -> None:
        self.assertFalse(publishes("# see code/scripts/deploy_gh_pages.py\n"))

    def test_step_reader_sees_both_step_shapes(self) -> None:
        text = (
            "    steps:\n"
            "      - uses: actions/checkout@v7\n"
            "        with:\n"
            "          persist-credentials: false\n"
            "      - name: Checkout again\n"
            "        uses: actions/checkout@v7\n"
            "      - run: echo persist-credentials: false\n"
        )
        steps = list(checkout_steps(text))
        self.assertEqual([line for line, _ in steps], [2, 6])
        self.assertIn("persist-credentials: false", steps[0][1])
        self.assertNotIn("persist-credentials", steps[1][1])

    def test_step_reader_sees_unusual_spellings(self) -> None:
        text = (
            "    steps:\n"
            '      -   uses:  "Actions/Checkout@v7"\n'
            "          env:\n"
            "            persist-credentials: false\n"
        )
        steps = list(checkout_steps(text))
        self.assertEqual(len(steps), 1)
        # Under `env:` it does nothing, so it must not count.
        self.assertNotRegex(steps[0][1], WITH_DROPS_CREDENTIALS)


# ---------------------------------------------------------------------------
# Deploy guards: main only, no stale re-runs, time limits, one publishing lane
# ---------------------------------------------------------------------------
#
# The checkout rules above are about who can read the token. These are about
# what the token is used to publish:
#
#   * only from main (a dispatched branch must not replace the live site);
#   * never an older commit: "Re-run jobs" keeps the original `github.sha`, so
#     a re-run must first prove that main still points at it;
#   * no job may sit until GitHub's six-hour default;
#   * every gh-pages writer waits in the same queue, so none overwrites another.
#
# A "writer job" is any job with `contents: write` in a Pages workflow. That is
# read from the permission, not from the command it runs, because the blog,
# root and products sites publish through `npm run deploy`.

MAIN_ONLY = "github.ref == 'refs/heads/main'"
# The step every deploy job runs straight after its checkout, comments removed.
STALE_RERUN_STEP = """\
      - name: Refuse a stale re-run
        if: github.run_attempt != '1'
        env:
          RUN_SHA: ${{ github.sha }}
        run: |
          set -euo pipefail
          tip="$(git ls-remote origin refs/heads/main | cut -f1)"
          if [ "$tip" != "$RUN_SHA" ]; then
            echo "::error::This re-run would publish ${RUN_SHA}, but main has moved on to ${tip}. A re-run may only republish main's current commit. The next run from main publishes the current site: dispatch the workflow from main where it allows that, or wait for the next push to main that touches its paths."
            exit 1
          fi
"""
SHARED_LANE = (
    "group: gh-pages-deployment",
    "cancel-in-progress: false",
    "queue: max",
)


def is_pages_workflow(name: str, text: str) -> bool:
    return (
        name.startswith("deploy-")
        or publishes(text)
        or "gh-pages-deployment" in code_of(text)
    )


def pages_workflows() -> dict[str, str]:
    texts = {p.name: p.read_text(encoding="utf-8") for p in workflow_files()}
    return {n: t for n, t in texts.items() if is_pages_workflow(n, t)}


def jobs_of(text: str) -> dict[str, str]:
    """Job name to job text, comments removed."""
    return {
        block.split(":", 1)[0].strip(): code_of(block) + "\n"
        for block in job_blocks(code_of(text))
        if re.match(r"  [A-Za-z0-9_-]+:", block)
    }


def mapping_at(block: str, key: str, indent: int) -> str:
    """The value of ``key`` at ``indent``: its line and everything nested."""
    pad = " " * indent
    found = re.search(rf"(?m)^{pad}{key}:(.*\n(?:(?:{pad} .*)?\n)*)", block)
    return found[1] if found else ""


def unquoted(text: str) -> str:
    """``contents: "write"`` and ``contents: write`` are the same YAML."""
    return text.replace('"', "").replace("'", "")


def writer_jobs(text: str) -> dict[str, str]:
    workflow_wide = "contents: write" in unquoted(mapping_at(text, "permissions", 0))
    return {
        name: job
        for name, job in jobs_of(text).items()
        if workflow_wide
        or "contents: write" in unquoted(mapping_at(job, "permissions", 4))
    }


def not_main_only(text: str) -> list[str]:
    """Writer jobs whose `if:` does not require main as a plain conjunct."""
    bad = []
    for name, job in writer_jobs(text).items():
        condition = " ".join(mapping_at(job, "if", 4).split())
        condition = condition.removeprefix(">-").strip()
        # An `||` or a negation could widen or invert the main test.
        conjuncts = [part.strip() for part in condition.split("&&")]
        outside_parentheses = re.sub(r"\([^()]*\)", "", condition)
        if MAIN_ONLY not in conjuncts or "||" in outside_parentheses:
            bad.append(name)
    return bad


def missing_rerun_check(text: str) -> list[str]:
    """Deploy jobs that do not check for a stale re-run right after checkout.

    A deploy job is a writer job that uses an action: it brings in content to
    publish. A job made only of `run:` steps (retiring a directory) publishes
    no commit, so re-running it cannot put an older one back.
    """
    bad = []
    for name, job in writer_jobs(text).items():
        if "uses:" not in job:
            continue
        steps = mapping_at(job, "steps", 4)
        found = [s for s in re.split(r"(?m)^(?=      - )", steps) if s.strip()]
        if not (
            len(found) > 1
            and "uses: actions/checkout@" in found[0]
            and found[1].rstrip() == STALE_RERUN_STEP.rstrip()
        ):
            bad.append(name)
    return bad


def missing_timeout(text: str) -> list[str]:
    return [
        name
        for name, job in jobs_of(text).items()
        if not re.search(r"(?m)^    timeout-minutes: [1-9][0-9]*$", job)
    ]


def outside_shared_lane(text: str) -> list[str]:
    bad = []
    for name, job in writer_jobs(text).items():
        lane = mapping_at(job, "concurrency", 4) or mapping_at(text, "concurrency", 0)
        lines = {line.strip() for line in lane.splitlines()}
        if not lines.issuperset(SHARED_LANE):
            bad.append(name)
    return bad


class DeployWorkflowGuardsTests(unittest.TestCase):
    def check_all(self, problem, message: str) -> None:
        for name, text in pages_workflows().items():
            with self.subTest(workflow=name):
                self.assertEqual(problem(text), [], message)

    def test_guards_look_at_the_real_writers(self) -> None:
        # Otherwise every check below could pass by matching nothing.
        found = {n for n, t in pages_workflows().items() if writer_jobs(t)}
        self.assertLessEqual(
            {
                "deploy-arithmetic.yml",
                "deploy-blog.yml",
                "deploy-mosaic-docs.yml",
                "deploy-products.yml",
                "deploy-root.yml",
                "human-languages-books.yml",
                "retire-language-ladder.yml",
            },
            found,
        )
        self.assertGreaterEqual(len(found), 26)

    def test_every_writer_job_runs_only_on_main(self) -> None:
        self.check_all(not_main_only, f"add `{MAIN_ONLY}` to the job's `if:`")

    def test_every_deploy_job_refuses_a_stale_rerun_first(self) -> None:
        self.check_all(
            missing_rerun_check, "copy the step in, straight after the checkout"
        )

    def test_every_job_has_a_time_limit(self) -> None:
        self.check_all(missing_timeout, "add `timeout-minutes:`")

    def test_every_writer_job_waits_in_the_shared_lane(self) -> None:
        self.check_all(outside_shared_lane, f"use {SHARED_LANE}")


@unittest.skipUnless(os.name == "posix" and shutil.which("bash"), "needs bash")
class StaleRerunStepRunsTests(unittest.TestCase):
    """Run the step's script against a local repository."""

    def test_passes_at_the_tip_and_fails_once_main_has_moved(self) -> None:
        script = textwrap.dedent(STALE_RERUN_STEP.split("run: |\n", 1)[1])
        with tempfile.TemporaryDirectory() as root:
            env = {
                "PATH": os.environ["PATH"],
                "GIT_CONFIG_NOSYSTEM": "1",
                "GIT_CONFIG_GLOBAL": os.devnull,
            }
            bare = os.path.join(root, "r.git")

            def git(*args: str) -> str:
                run = subprocess.run(
                    ["git", "-c", "user.name=a", "-c", "user.email=a@x", *args],
                    env=env,
                    input="",
                    text=True,
                    capture_output=True,
                    check=True,
                )
                return run.stdout.strip()

            git("init", "--quiet", "--bare", bare)
            tree = git("-C", bare, "mktree")
            tip = git("-C", bare, "commit-tree", "-m", "m", tree)
            git("-C", bare, "update-ref", "refs/heads/main", tip)

            clone = os.path.join(root, "checkout")
            git("clone", "--quiet", "--no-checkout", bare, clone)

            def step(sha: str) -> subprocess.CompletedProcess:
                return subprocess.run(
                    ["bash", "-c", script],
                    cwd=clone,
                    env={**env, "RUN_SHA": sha},
                    text=True,
                    capture_output=True,
                    check=False,
                )

            self.assertEqual(step(tip).returncode, 0)
            stale = step("0" * 40)
            self.assertEqual(stale.returncode, 1)
            self.assertIn(
                f"This re-run would publish {'0' * 40}, but main has moved on to {tip}.",
                stale.stdout,
            )
            self.assertIn("wait for the next push to main", stale.stdout)
            # A server that cannot be asked is not a pass.
            git("-C", clone, "remote", "set-url", "origin", os.path.join(root, "no"))
            self.assertNotEqual(step(tip).returncode, 0)


class DeployWorkflowGuardsNegativeControls(unittest.TestCase):
    """Break an in-memory copy of a real workflow; each check must notice."""

    def assert_caught(self, check, workflow: str, old: str, new: str, job: str):
        text = (WORKFLOWS / workflow).read_text(encoding="utf-8")
        self.assertEqual(check(text), [])
        self.assertIn(old, text)
        self.assertIn(job, check(text.replace(old, new)))

    def test_main_only(self) -> None:
        line = f"    if: {MAIN_ONLY}\n"
        both = f"github.event_name != 'pull_request' && {MAIN_ONLY}"
        for workflow, old, new in (
            ("deploy-arithmetic.yml", line, ""),
            (
                "deploy-arithmetic.yml",
                line,
                "    if: github.ref != 'refs/heads/main'\n",
            ),
            ("deploy-arithmetic.yml", line, f"    if: {MAIN_ONLY} || always()\n"),
            ("deploy-macsyma.yml", both, "github.event_name != 'pull_request'"),
        ):
            with self.subTest(workflow=workflow, new=new):
                self.assert_caught(not_main_only, workflow, old, new, "deploy")

    def test_rerun_check(self) -> None:
        for old, new in (
            (
                "      - name: Refuse a stale re-run\n",
                "      - run: true\n      - name: x\n",
            ),
            ("if: github.run_attempt != '1'", "if: github.run_attempt == '1'"),
            ('[ "$tip" != "$RUN_SHA" ]', "false"),
            ("            exit 1\n          fi\n", "          fi\n"),
            ("RUN_SHA: ${{ github.sha }}", "RUN_SHA: ''"),
            ("      - name: Refuse", "      - run: true\n      - name: Refuse"),
        ):
            with self.subTest(old=old):
                self.assert_caught(
                    missing_rerun_check, "deploy-arithmetic.yml", old, new, "deploy"
                )

    def test_time_limit(self) -> None:
        self.assert_caught(
            missing_timeout,
            "deploy-arithmetic.yml",
            "    timeout-minutes: 30\n",
            "",
            "build",
        )

    def test_shared_lane(self) -> None:
        for workflow in ("deploy-arithmetic.yml", "deploy-macsyma.yml"):
            for old, new in (
                ("group: gh-pages-deployment", "group: mine"),
                ("queue: max", "queue: single"),
                ("cancel-in-progress: false", "cancel-in-progress: true"),
            ):
                with self.subTest(workflow=workflow, new=new):
                    self.assert_caught(
                        outside_shared_lane, workflow, old, new, "deploy"
                    )


# ---------------------------------------------------------------------------
# One order from build to publish, pinned actions, locked installs
# ---------------------------------------------------------------------------
#
# The shared lane stops two publishers writing gh-pages at once. It does not
# order builds: with only the deploy job in the lane, an older run whose build
# is slow reaches the lane last and publishes over a newer one. So a workflow
# that builds and then publishes must also hold a group for the whole run, in
# one of two shapes:
#
#   workflow level          workflow level           deploy job level
#   --------------------    ---------------------    ----------------
#   the shared lane         (nothing: a second use of the same name would
#                           deadlock the run)
#   a group per ref, for    cancels pull requests    the shared lane
#   pull_request triggers   only, never main
#
# What the build job produces is what gets published, so it also runs only
# actions fixed to a commit, and installs only what a lock file names, with no
# dependency's install script. `npm rebuild <package>` is how a build would
# run one script it truly needs; none does today.
#
# `npm run bootstrap` (blog, root and products sites) is an install too and is
# checked further down. Not seen here: installs made inside other scripts (the
# mosaic web build scripts).

# The only installs without a lock file, per workflow. Shrink, do not grow.
UNLOCKED_ALLOWED = {"deploy-commonmark.yml": ["npm install"]}
UNLOCKED_PROJECT = "code/programs/typescript/commonmark-demo"

PINNED_USE = re.compile(r"uses: [A-Za-z0-9_./-]+@[0-9a-f]{40} # \S.*")
INSTALL = re.compile(
    r"\b(?:npm|pnpm|yarn)(?:\s+-\S+)*\s+"
    r"(?:install|i|ci|cit|it|add|rebuild|install-test|install-ci-test)\b"
    r"(?:(?!&&|\|\||;|\)).)*"
)
LOCKED = re.compile(r"npm ci\b(?=.*\s--ignore-scripts(?:=true)?(?:\s|$))")


def unpinned_uses(text: str) -> list[str]:
    """``uses:`` entries not fixed to a full commit SHA with a version note."""
    found = []
    for line in code_of(text).splitlines():
        start = re.search(r"\buses\s*:", line)
        if start and not PINNED_USE.fullmatch(line[start.start() :].rstrip()):
            found.append(line.strip())
    return found


def unlocked_installs(text: str) -> list[str]:
    """Installs that are not ``npm ci --ignore-scripts``."""
    joined = re.sub(r"\\\n\s*", " ", code_of(text))
    commands = [
        found.group().strip()
        for line in joined.splitlines()
        for found in INSTALL.finditer(line)
    ]
    return [
        command
        for command in commands
        if not LOCKED.match(command) or "--ignore-scripts=false" in command
    ]


def unserialised(text: str) -> list[str]:
    """Why a build-and-publish workflow could publish out of order."""
    writers = writer_jobs(text)
    jobs = jobs_of(text)
    if not writers or len(writers) == len(jobs):
        return []  # nothing publishes, or nothing is built first
    lines = {line.strip() for line in mapping_at(text, "concurrency", 0).splitlines()}
    if not lines:
        return ["no workflow-level concurrency: the build is not ordered"]
    job_lanes = {name: mapping_at(job, "concurrency", 4) for name, job in jobs.items()}
    if lines.issuperset(SHARED_LANE):
        return [
            f"{name}: a job group inside the workflow's lane"
            for name, lane in job_lanes.items()
            if "gh-pages-deployment" in lane
        ]
    problems = []
    group = next((line for line in lines if line.startswith("group:")), "")
    if "github.ref" not in group or re.search(r"github\.(sha|run_)", group):
        problems.append("the workflow group does not hold one ref in one lane")
    if not lines & {
        "cancel-in-progress: false",
        "cancel-in-progress: ${{ github.event_name == 'pull_request' }}",
        "cancel-in-progress: ${{ github.ref != 'refs/heads/main' }}",
    }:
        problems.append("a run on main can be cancelled part way")
    problems += [
        f"{name}: not in the shared lane"
        for name in writers
        if not {l.strip() for l in job_lanes[name].splitlines()}.issuperset(SHARED_LANE)
    ]
    return problems


class DeployBuildGuardsTests(unittest.TestCase):
    def test_every_deploy_workflow_orders_build_and_publish(self) -> None:
        for name, text in pages_workflows().items():
            with self.subTest(workflow=name):
                self.assertEqual(unserialised(text), [])

    def test_every_action_is_pinned_to_a_commit(self) -> None:
        for name, text in pages_workflows().items():
            with self.subTest(workflow=name):
                self.assertEqual(unpinned_uses(text), [])

    def test_every_install_is_locked_and_runs_no_scripts(self) -> None:
        seen = 0
        for name, text in pages_workflows().items():
            seen += len(INSTALL.findall(code_of(text)))
            with self.subTest(workflow=name):
                self.assertEqual(
                    unlocked_installs(text), UNLOCKED_ALLOWED.get(name, [])
                )
        self.assertGreater(seen, 100)  # the reader finds the real installs

    def test_the_exception_still_has_no_lock_file(self) -> None:
        lock = WORKFLOWS.parents[1] / UNLOCKED_PROJECT / "package-lock.json"
        self.assertFalse(
            lock.exists(), "use `npm ci --ignore-scripts` and drop the exception"
        )


class DeployBuildGuardsNegativeControls(unittest.TestCase):
    """Break an in-memory copy of a real workflow; each check must notice."""

    def changed(self, workflow: str, old: str, new: str) -> str:
        text = (WORKFLOWS / workflow).read_text(encoding="utf-8")
        self.assertIn(old, text)
        return text.replace(old, new, 1)

    def assert_caught(self, check, workflow: str, old: str, new: str) -> None:
        text = (WORKFLOWS / workflow).read_text(encoding="utf-8")
        before = check(text)
        self.assertNotEqual(check(self.changed(workflow, old, new)), before)

    def test_order(self) -> None:
        shared = (
            "concurrency:\n  group: gh-pages-deployment\n"
            "  cancel-in-progress: false\n  queue: max\n"
        )
        for workflow, old, new in (
            ("deploy-arithmetic.yml", shared, ""),
            (
                "deploy-arithmetic.yml",
                "  deploy:\n",
                "  deploy:\n    concurrency:\n      group: gh-pages-deployment\n",
            ),
            ("deploy-macsyma.yml", "\nconcurrency:\n", "\nx-unused:\n"),
            ("deploy-macsyma.yml", "github.ref)", "github.sha)"),
            (
                "deploy-unix-history.yml",
                "cancel-in-progress: false\n\n",
                "cancel-in-progress: true\n\n",
            ),
            (
                "deploy-visicalc.yml",
                "      group: gh-pages-deployment",
                "      group: mine",
            ),
        ):
            with self.subTest(workflow=workflow, new=new):
                self.assert_caught(unserialised, workflow, old, new)

    def test_pins(self) -> None:
        pinned = "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1"
        for new in (
            "actions/checkout@v7",
            "actions/checkout@3d3c42e # v7.0.1",
            pinned.split(" #")[0],
        ):
            with self.subTest(new=new):
                self.assert_caught(unpinned_uses, "deploy-macsyma.yml", pinned, new)

    def test_installs(self) -> None:
        for new in (
            "npm install --ignore-scripts",
            "npm ci",
            "npm ci --ignore-scripts=false",
            "npm --silent i",
            "npm ci \\\n          && true --ignore-scripts",
            "npm ci --ignore-scripts && npm rebuild esbuild",
        ):
            with self.subTest(new=new):
                self.assert_caught(
                    unlocked_installs,
                    "deploy-arithmetic.yml",
                    "npm ci --ignore-scripts",
                    new,
                )


# ---------------------------------------------------------------------------
# Installs beside a write token
# ---------------------------------------------------------------------------
#
# `npm run bootstrap` runs forme-cli/bin/bootstrap.mjs, which installs the whole
# `file:` graph of a site. It has two modes:
#
#   bootstrap            npm install --package-lock=false   unlocked, and every
#                                                           install script runs
#   bootstrap --frozen   npm ci --ignore-scripts            lock file only, no
#                                                           install scripts
#
# So a workflow line that looks like "run a script" is an install. A job whose
# token can write anything must use only the second. The same goes for every job
# of a Pages workflow: what a read-only job installs ends up in the artifact.
#
# A job with no `permissions:` anywhere gets the repository's default token,
# which may write, so it counts as a writer.

SITES = ("blog", "landing-page", "products")

# THREAT MODEL. This is a regression guard: it catches a publishing workflow
# that gains, by accident or by copying an old one,
#
#   - a Node package-manager command that is not one of the exact forms below;
#   - an install by name with pip (`pip`, `pip3`, `-m pip`, `-m ensurepip`),
#     pipx, `uv pip` or `uv tool`, `cargo install` or `binstall`, `go install`
#     or `get`, `gem install`, `bundle install`, `gh extension install`,
#     `apt` or `apt-get install`, or `brew install`;
#   - a shell, which covers `curl ... | sh`.
#
# Other ways of fetching code (`go run pkg@version`, `rustup`, a download that
# is then run by an allowed program) are not looked for. It is not a sandbox
# against a hostile workflow author. Bash is too expressive for that; review
# and CODEOWNERS cover it.
#
# Out of scope:
#
#   - code run by an allowed program's own subcommands and flags: git aliases,
#     `-c` and hooks, `git submodule foreach`, `git rebase -x`, `sed e`,
#     `tar --to-command`, `--checkpoint-action` or `-I`, `rustup run`,
#     `compgen -W`, `python3 -c`, `node -e`;
#   - data later evaluated by bash, for example through `$((x))`, `${!x}` or
#     `${x@P}`, including a quoted here-document read into a variable;
#   - flags built by expansion;
#   - scripts a step calls (a file in the repository, a `package.json` script);
#   - actions and their inputs;
#   - `env:` and `$GITHUB_ENV`.
#
# The model, for the `run:` steps of writer jobs and Pages deploy jobs:
#
#   - every command starts with a plain word from ALLOWED_COMMANDS: no path, no
#     quoting, no expansion;
#   - a command naming a package manager is one of the exact forms below, word
#     for word, and no other word is a path to one;
#   - no shell, wrapper (`env`, `sudo`, `xargs`, ...), `find -exec`, process
#     substitution, `<<<`, `$'`, `$"`, `IFS`, here-document naming a tool,
#     function definition, assignment to PROTECTED names, `$(` or backtick in
#     quoted text, or `shell:` but bash;
#   - the YAML and shell readers understand only part of each language, and
#     what they know to be outside that part is reported;
#   - an exception is an exact line in ALLOWED_WRAPPED, for one job of one
#     workflow, never a pattern.
PACKAGE_TOOLS = {
    "npm",
    "npx",
    "yarn",
    "yarnpkg",
    "pnpm",
    "pnpx",
    "bun",
    "bunx",
    "corepack",
    "npm-cli.js",
    "npx-cli.js",
}
BOOTSTRAP_FORMS = {
    ("npm", "run", "bootstrap", "--", "--frozen"),
    ("npm", "run", "bootstrap", "--", "--frozen", "--required-builds-only"),
}
# `npm ci --ignore-scripts`, plus only these flags.
CI_FLAGS = {"--ignore-scripts", "--quiet", "--omit=dev", "--no-audit", "--no-fund"}
NPX_FORMS = {
    ("npx", "--no-install", "vitest", "run", "responsive-audit.fixtures.test.ts"),
    ("npx", "--no-install", "tsx", "route-preservation.ts", "urls"),
}
# What a job holding a write token also runs: the two publish commands.
WRITER_FORMS = {
    ("npm", "run", "deploy"),
    (
        "node",
        "$RUNNER_TEMP/npm/package/bin/npm-cli.js",
        "publish",
        "./judged/$ARTIFACT_FILE",
        "--provenance",
        "--access",
        "public",
        "--ignore-scripts",
    ),
}
# Scripts a read-only Pages job may run. A script's arguments follow `--`.
BUILD_SCRIPTS = {
    "build",
    "clean",
    "deploy:dry-run",
    "deploy:check-plan",
    "quality:products",
    "quality:responsive",
    "report",
    "check:figures",
    "check:books",
    "check:progress",
    "check:gentle-snapshots",
    "check:modality",
    "check:narration",
    "check:shards",
    "check:script-owner-evidence",
    "check:doc-shards",
    "check:root-slug-splits",
    "check:assessment-artifacts",
}

# The programs and builtins those jobs use. Shell syntax is in RESERVED, plus
# `for` and `case`; functions are in ALLOWED_FUNCTIONS.
ALLOWED_COMMANDS = frozenset(
    [
        "[",
        "[[",
        "base64",
        "basename",
        "break",
        "cargo",
        "cat",
        "cd",
        "cmp",
        "compgen",
        "continue",
        "cp",
        "curl",
        "cut",
        "date",
        "diff",
        "dirname",
        "dpkg-query",
        "du",
        "echo",
        "exit",
        "export",
        "fc-match",
        "find",
        "gh",
        "git",
        "go",
        "grep",
        "head",
        "jq",
        "kpsewhich",
        "ls",
        "mapfile",
        "mkdir",
        "mv",
        "node",
        "npm",
        "npx",
        "printf",
        "python",
        "python3",
        "read",
        "rm",
        "rustup",
        "sed",
        "set",
        "sha256sum",
        "sha512sum",
        "sleep",
        "sort",
        "stat",
        "tar",
        "test",
        "touch",
        "true",
        "wc",
    ]
)
# Whole lines, as the workflows write them (indentation aside), that use
# something the model otherwise refuses.
ALLOWED_WRAPPED: dict[tuple[str, str], frozenset[str]] = {
    ("codeql.yml", "analyze-go"): frozenset(
        {
            "./build-tool -root . -plan-file build-plan.json -validate-build-files -language go",
        }
    ),
    ("deploy-blog.yml", "build"): frozenset(
        {
            "APT_PRUNE_ONLY=1 bash code/scripts/ci/apt-install.sh",
            'sudo install -o root -g root -m 0755 "$sandbox_source" "$sandbox_target"',
            'sudo chmod 4755 "$sandbox_target"',
            "find . -type f ! -name CHECKSUMS.sha256 -print0 | sort -z | xargs -0 sha256sum > CHECKSUMS.sha256",
        }
    ),
    ("deploy-engram.yml", "build"): frozenset(
        {
            "bash code/scripts/ci/apt-install.sh libcairo2-dev",
            'bash code/programs/mosaic/engram-app/scripts/build-web.sh \\\n--output "$RUNNER_TEMP/engram-web" --build',
        }
    ),
    ("deploy-journal.yml", "build"): frozenset(
        {
            "bash code/scripts/ci/apt-install.sh libcairo2-dev",
        }
    ),
    ("deploy-mosaic-docs.yml", "validate"): frozenset(
        {
            "bash code/scripts/ci/apt-install.sh libcairo2-dev",
        }
    ),
    ("deploy-products.yml", "build"): frozenset(
        {
            "APT_PRUNE_ONLY=1 bash code/scripts/ci/apt-install.sh",
            'sudo install -o root -g root -m 0755 "$sandbox_source" "$sandbox_target"',
            'sudo chmod 4755 "$sandbox_target"',
            "find . -type f ! -name CHECKSUMS.sha256 -print0 | sort -z | xargs -0 sha256sum > CHECKSUMS.sha256",
        }
    ),
    ("deploy-products.yml", "deploy"): frozenset(
        {
            "while IFS= read -r url; do",
        }
    ),
    ("deploy-root.yml", "build"): frozenset(
        {
            "APT_PRUNE_ONLY=1 bash code/scripts/ci/apt-install.sh",
            'sudo install -o root -g root -m 0755 "$sandbox_source" "$sandbox_target"',
            'sudo chmod 4755 "$sandbox_target"',
            "find . -type f ! -name CHECKSUMS.sha256 -print0 | sort -z | xargs -0 sha256sum > CHECKSUMS.sha256",
        }
    ),
    ("deploy-task-app.yml", "build"): frozenset(
        {
            "bash code/scripts/ci/apt-install.sh libcairo2-dev",
            "bash code/programs/mosaic/task-app/scripts/build-web.sh",
        }
    ),
    ("deploy-visicalc.yml", "build"): frozenset(
        {
            "bash code/programs/typescript/visicalc-html/scripts/bundle-wasm-engine.sh",
        }
    ),
    ("human-languages-books.yml", "bash_compat"): frozenset(
        {
            "bash code/scripts/tests/test-check-book-compile-bash-compat.sh",
        }
    ),
    ("human-languages-books.yml", "build"): frozenset(
        {
            'APT_DEB_CACHE="$HOME/.cache/tex-debs" \\\nbash code/scripts/ci/apt-install.sh --no-install-recommends \\\nbubblewrap fontconfig latexmk lmodern poppler-utils texlive-fonts-recommended \\\nlibrsvg2-bin texlive-lang-arabic texlive-xetex',
            'command -v "$executable"',
            "bash code/scripts/tests/test-check-book-compile-guards.sh",
            'bash code/scripts/check-book-compile.sh --strict \\\n--manifest="$RUNNER_TEMP/compiled-books.txt"',
            "while IFS= read -r book_dir; do",
        }
    ),
    ("publish.yml", "publish-crates"): frozenset(
        {
            '(cd "$PKG_DIR" && env -u ACTIONS_ID_TOKEN_REQUEST_URL -u ACTIONS_ID_TOKEN_REQUEST_TOKEN \\\n-u ACTIONS_RUNTIME_TOKEN cargo package -p "$CRATE" --no-verify)',
        }
    ),
    ("publish.yml", "publish-npm"): frozenset(
        {
            'mkdir "$RUNNER_TEMP/npm"',
            'tar -xzf "$RUNNER_TEMP/npm.tgz" -C "$RUNNER_TEMP/npm"',
        }
    ),
    ("release-engram.yml", "publish"): frozenset(
        {
            'diff <(echo "$expected") <(echo "$actual") >&2 || true',
        }
    ),
    ("release-journal.yml", "publish"): frozenset(
        {
            "digest=\"$(find . -mindepth 1 -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1)\"",
            "mapfile -t assets < <(find release-assets -maxdepth 1 -type f -print | sort)",
        }
    ),
    ("release-task-app.yml", "publish"): frozenset(
        {
            "digest=\"$(find . -mindepth 1 -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1)\"",
            "mapfile -t assets < <(find release-assets -maxdepth 1 -type f -print | sort)",
        }
    ),
    ("vos-capacity-full.yml", "report"): frozenset(
        {
            "if printf '%s' \"${RETRIED:-[]}\" | grep -Eq '^\\[([0-9]+(,[0-9]+)*)?\\]$'; then",
            "if printf '%s' \"${FLAKES:-}\" | grep -Eq '^([0-9]+(,[0-9]+)*)?$'; then",
            'body="$body"$\'\\n\'"Record mode: log this run as discarded under VOS30 9.12.1 BEFORE any re-dispatch, and do not open its row artifacts, unless validate exited 1 (a row finding: the joined file is kept and blocks commit B)."',
            'body="$body"$\'\\n\'"Verify mode: shards retried once (indices): $retried"$\'\\n\'"Shards rescued by their retry (indices): $flakes"$\'\\n\'"A red verify means the edit is fixed or the file is wholesale re-recorded; rows and recorded ids are never edited (VOS30 9.12.1)."',
        }
    ),
}
ALLOWED_FUNCTIONS = {("vos-capacity-full.yml", "report"): frozenset({"post"})}
# Names that decide what a later command runs, or how.
PROTECTED = r"(?:PATH|BASH_ENV|ENV|BASH_\w*|GIT_\w*|PS4|PROMPT_COMMAND|IFS)"
PROTECTED_ASSIGNMENT = re.compile(rf"{PROTECTED}(?:\[[^\]]*\])?\+?=.*", re.DOTALL)
PROTECTED_DEFAULT = re.compile(rf"\$\{{{PROTECTED}:?=")
# Builtins that assign to a name given as a word.
ASSIGNS_NAMES = {"read", "printf", "mapfile", "declare", "for"}
# Such a name alone, or attached to its option as in `printf -vPATH`.
PROTECTED_TARGET = re.compile(rf"(?:-[A-Za-z]*?[va])?{PROTECTED}(?:\[.*\])?", re.DOTALL)
ODD_BREAKS = re.compile("[\u2028\u2029\x85\r\v\f]")
# Looked for anywhere in a script, comments and quoted text included.
FORBIDDEN_TEXT = ("<(", ">(", "<<<", "$'", '$"', "IFS")
# Arguments with which an allowed program runs another one.
RUNS_ANOTHER = {
    "find": re.compile(r"-(?:exec|execdir|ok|okdir)"),
    "mapfile": re.compile(r"-[A-Za-z]*C.*", re.DOTALL),
    "compgen": re.compile(r"-[A-Za-z]*C.*", re.DOTALL),
}
# Any spelling of a `run` key: quoted or not, in a block or a flow mapping.
RUN_KEY = re.compile(
    r"""(?m)(?:^[ \t]*(?:-[ \t]+)?|[{,][ \t]*)(["']?)run\1[ \t]*:(?=\s|$)"""
)
RUN_LINE = re.compile(r"""^([ \t]*(?:-[ \t]+)?)(["']?)run\2[ \t]*:(?:[ \t]+(.*))?$""")
# A whole quoted YAML scalar, with nothing but a comment after it.
DOUBLE_QUOTED = re.compile(r""""((?:[^"\\]|\\.)*)"(?:\s+#.*)?""", re.DOTALL)
SINGLE_QUOTED = re.compile(r"'((?:[^']|'')*)'(?:\s+#.*)?", re.DOTALL)
YAML_ESCAPE = re.compile(
    r"\\(?:x([0-9A-Fa-f]{2})|u([0-9A-Fa-f]{4})|U([0-9A-Fa-f]{8})|(.))", re.DOTALL
)
YAML_ESCAPES = {
    "0": "\0",
    "a": "\a",
    "b": "\b",
    "t": "\t",
    "\t": "\t",
    "n": "\n",
    "v": "\v",
    "f": "\f",
    "r": "\r",
    "e": "\x1b",
    " ": " ",
    '"': '"',
    "/": "/",
    "\\": "\\",
    "N": "\x85",
    "_": "\xa0",
    "L": "\u2028",
    "P": "\u2029",
}
# A value YAML would not hand over as written: an anchor, alias, tag or flow
# collection.
YAML_INDIRECT = ("&", "*", "!", "{", "[")


def decoded_scalar(text: str) -> str | None:
    """The value of a plain or quoted YAML scalar, or None if unreadable.

    ``"n\\x70m install"`` reaches the shell as ``npm install``, so the escapes
    have to be undone before the shell's rules are applied. This test needs
    only the standard library, hence no YAML parser.
    """

    def escape(found: re.Match[str]) -> str:
        code = found[1] or found[2] or found[3]
        return chr(int(code, 16)) if code else YAML_ESCAPES[found[4]]

    if text.startswith(YAML_INDIRECT):
        return None
    if text.startswith("'"):
        found = SINGLE_QUOTED.fullmatch(text)
        return found[1].replace("''", "'") if found else None
    if text.startswith('"'):
        found = DOUBLE_QUOTED.fullmatch(text)
        if not found:
            return None
        try:
            return YAML_ESCAPE.sub(escape, found[1])
        except (KeyError, ValueError, OverflowError):
            return None
    return text


def run_scripts(job: str) -> list[str]:
    """The shell text of every ``run:`` in a job, as the shell receives it.

    A value that cannot be decoded exactly is left out, so that
    ``risky_installs`` finds fewer scripts than ``run`` keys and reports it.
    Give this the job with its comments: inside a value, a ``#`` line is text.
    """
    lines = job.split("\n")
    scripts = []
    for number, line in enumerate(lines):
        found = RUN_LINE.match(line)
        if not found:
            continue
        indent = len(found[1])
        value = (found[3] or "").strip()
        if value.startswith("#"):  # a comment: the value is on later lines
            value = ""
        if re.match(r"[|>][+-]?[0-9]", value):
            continue  # an explicit indentation indicator
        literal = value.startswith("|")
        folding = value.startswith(">")
        nested = []
        for following in lines[number + 1 :]:
            # Around a plain or quoted value a comment line is only a comment.
            if not (literal or folding) and following.lstrip().startswith("#"):
                continue
            if following.strip() and len(following) - len(following.lstrip()) <= indent:
                break
            nested.append(following)
        body = textwrap.dedent("\n".join(nested)).strip("\n")
        if literal:
            scripts.append(body)
            continue
        if folding:
            # A more-indented line keeps its line breaks, which is not
            # reproduced here.
            if re.search(r"(?m)^[ \t]+\S", body):
                continue
        else:
            body = f"{value}\n{body}".strip() if body else value
            # Nor is the folding of a quoted value over several lines.
            if body.startswith(("'", '"', "|", ">")) and "\n" in body:
                continue
        # A line break folds to a space; a blank line stays a line break.
        folded = re.sub(r"(?<!\n)\n(?!\n)", " ", body).strip()
        decoded = folded if folding else decoded_scalar(folded)
        if decoded is not None:
            scripts.append(decoded)
    return scripts


TOOL_NAMES = "|".join(re.escape(tool) for tool in sorted(PACKAGE_TOOLS))


def names_a_tool(text: str) -> bool:
    return re.search(rf"(?<![\w.-])(?:{TOOL_NAMES})(?![\w.-])", text) is not None


# Words the shell reads as syntax: a command may follow them on the same line.
RESERVED = {
    "if",
    "then",
    "else",
    "elif",
    "fi",
    "do",
    "done",
    "while",
    "until",
    "esac",
    "!",
    "{",
    "}",
}
ASSIGNMENT = re.compile(r"[A-Za-z_]\w*(?:\[[^\]]*\])?\+?=")
HEREDOC = re.compile(r"<<(-?)[ \t]*([\"']?)([\w.-]+)\2(?=[\s;&|<>()]|$)")
CASE_WORD = r"""(?:'[^'\n]*'|"[^"$`\\\n]*"|\\.|[^()'"`$;&<>|\\\s])+"""
CASE_PATTERN = re.compile(
    rf"\(?[ \t]*{CASE_WORD}(?:[ \t]*\|[ \t]*{CASE_WORD})*[ \t]*\)"
)
ANSI_C = re.compile(r"\$'((?:\\.|[^'\\])*)'", re.DOTALL)
# The `()` of `name() { ...; }`.
EMPTY_PARENTHESES = re.compile(r"\((?:[ \t]|\\\n)*\)")
# `$(( ))` holding only arithmetic; a `$( )` inside it is read as commands.
ARITHMETIC = re.compile(r"\$\(\((?:[\w \t+\-*/%]|\$\w+|\$\([^()`]*\))*\)\)")


def continues(line: str) -> bool:
    """Whether the newline after ``line`` is escaped: an odd run of ``\\``."""
    return (len(line) - len(line.rstrip("\\"))) % 2 == 1


def logical_lines(script: str) -> list[str]:
    """The script's lines, each with its continuations."""
    lines: list[str] = []
    for line in script.split("\n"):
        if lines and continues(lines[-1]):
            lines[-1] += "\n" + line
        else:
            lines.append(line)
    return lines


class Expanded(str):
    """Part of a word the shell expands, as opposed to literal text."""


class Command(NamedTuple):
    words: list[str]  # quotes removed, leading reserved words dropped
    program: str | None  # the command word, past any assignments
    plain: bool  # it is written with no quoting or expansion
    source: str  # the whole lines the command is written on


def source_lines(script: str, start: int, end: int) -> str:
    """The lines from ``start`` to ``end``, with ``\\`` continuations."""
    first = script.rfind("\n", 0, start) + 1
    while first and continues(script[: first - 1]):
        first = script.rfind("\n", 0, first - 1) + 1
    last = script.find("\n", end)
    while last >= 0 and continues(script[:last]):
        last = script.find("\n", last + 1)
    lines = script[first : len(script) if last < 0 else last].split("\n")
    return "\n".join(lines)


class ShellReader:
    """Read a script into simple commands, by a subset of the shell's rules.

    Whatever is outside the subset is noted in ``problems``, which is as bad
    as a forbidden command.
    """

    def __init__(self, script: str) -> None:
        self.script = script
        self.commands: list[Command] = []
        self.problems: list[str] = []
        self.functions: list[str] = []
        # The lines of quoted or escaped text holding `$(` or a backtick.
        self.quoted: list[str] = []
        if re.search(r"\$(?:\\\n)+[({]", script):
            self.problems.append("a `$(` split over lines")
        end = self.read(0, "")
        if end < len(script):
            self.problems.append("text left unread")

    def read(self, at: int, closer: str, data: bool = False) -> int:
        """Read commands up to an unmatched ``closer``; return where it ends.

        ``data`` is the inside of an array: words, not commands.
        """
        script = self.script
        words: list[tuple[str, str]] = []  # (value, as written)
        value: list[str] = []
        begun: int | None = None  # where the current word starts
        first = 0  # where the current command starts
        redirected = testing = False
        redirection = False  # the command has had one, so no keyword follows
        depth = cases = 0
        pattern = False  # a `case` pattern comes next
        heredocs: list[tuple[str, bool, bool]] = []

        def start_word() -> None:
            nonlocal begun
            if begun is None:
                begun = at

        def end_word() -> None:
            nonlocal begun, redirected, first, testing, pattern, cases
            if begun is None:
                return
            word = ("".join(value), script[begun:at])
            self.note_literal(value, begun, at - 1)
            value.clear()
            if redirected:
                redirected, begun = False, None
                return
            if not words:
                first = begun
            begun = None
            words.append(word)
            leading = [raw for _, raw in words[:-1]]
            if data:
                return
            keyword = not redirection and all(raw in RESERVED for raw in leading)
            if word[1] == "[[" and keyword:
                testing = True
            elif word[1] == "]]":
                testing = False
            elif (
                not redirection
                and word[1] == "in"
                and [raw for raw in leading if raw not in RESERVED][:1] == ["case"]
                and len(leading) >= 2
                and leading[-2] == "case"
            ):
                end_command()
                pattern, cases = True, cases + 1

        def end_command() -> None:
            nonlocal redirected, redirection, cases
            end_word()
            after_redirection, redirection = redirection, False
            rest = list(words)
            words.clear()
            redirected = False
            while rest and rest[0][1] in RESERVED:
                if rest[0][1] == "esac":
                    cases -= 1
                rest.pop(0)
            if not rest or data:
                return
            raws = [raw for _, raw in rest]
            # The words of a `for` or `case` header are data, not a command.
            header = not after_redirection and (
                (raws[0] == "case" and len(raws) == 3 and raws[2] == "in")
                or (raws[0] == "for" and (len(raws) == 2 or raws[2:3] == ["in"]))
            )
            if header and not (raws[0] == "for" and re.fullmatch(PROTECTED, raws[1])):
                return
            program, plain = next(
                (
                    (word, not re.search(r"""[$`'"\\]""", raw))
                    for word, raw in rest
                    if not ASSIGNMENT.match(raw)
                ),
                (None, True),
            )
            self.commands.append(
                Command(
                    [word for word, _ in rest],
                    program,
                    plain,
                    # `at` is where the command ends, redirections included.
                    line_key(source_lines(script, first, min(at, len(script)))),
                )
            )

        while at < len(script):
            char = script[at]
            if pattern and char not in " \t\n#":
                pattern = False
                if not re.compile(r"esac(?![\w-])").match(script, at):
                    found = CASE_PATTERN.match(script, at)
                    if not found:
                        self.problems.append("a `case` pattern that is not read")
                        return len(script)
                    at = found.end()
                    continue
            if char == "\\" and at + 1 < len(script):
                if script[at + 1] != "\n":
                    start_word()
                    value.append(script[at + 1])
                at += 2
            elif char == "'":
                start_word()
                close = script.find("'", at + 1)
                if close < 0:
                    self.problems.append("an open quote")
                    return len(script)
                value.append(script[at + 1 : close])
                at = close + 1
            elif char == '"':
                start_word()
                at = self.double_quoted(at + 1, value)
            elif script.startswith("$'", at):
                start_word()
                found = ANSI_C.match(script, at)
                if not found:
                    self.problems.append("an open quote")
                    return len(script)
                value.append(found[1].replace("\\n", "\n").replace("\\t", "\t"))
                at = found.end()
            elif char in "$`" or (script.startswith(("<(", ">("), at) and not testing):
                start_word()
                at = self.expansion(at, value)
            elif char == "#" and begun is None:
                end = script.find("\n", at)
                at = len(script) if end < 0 else end
            elif testing and char in "<>();&|\n":
                end_word()
                if not testing:  # that word was `]]`: read this one as usual
                    continue
                if char != "\n":
                    start_word()
                    value.append(char)
                    at += 1
                    end_word()
                else:
                    at += 1
            elif script.startswith("<<", at) and not script.startswith("<<<", at):
                # In `a[1<<x]=1` this is arithmetic, not a here-document.
                subscript = begun is not None and "[" in script[begun:at]
                end_word()
                redirection = True
                found = None if subscript else HEREDOC.match(script, at)
                if not found:
                    self.problems.append("a here-document that is not read")
                    return len(script)
                heredocs.append((found[3], not found[2], found[1] == "-"))
                at = found.end()
            elif char in "<>" or script.startswith("&>", at):
                if "".join(value).isdigit():  # the 2 of `2>`
                    value.clear()
                    begun = None
                end_word()
                redirected = redirection = True
                at += 1
                while at < len(script) and script[at] in "<>&|":
                    if script.startswith(("<(", ">("), at):
                        break
                    at += 1
            elif (
                char == "("
                and begun is not None
                and re.fullmatch(r"[A-Za-z_]\w*\+?=", script[begun:at])
            ):
                at = self.read(at + 1, ")", data=True)
            elif char in ";&|()\n":
                if char == "(" and EMPTY_PARENTHESES.match(script, at):
                    end_word()
                    if words:
                        self.functions.append(words[-1][0])
                        words.clear()
                end_command()
                if data and char in ";&|":
                    self.problems.append("an array that is not read")
                if char == "(":
                    if script.startswith("((", at):
                        self.problems.append("`((` is not read")
                    depth += 1
                elif char == ")":
                    if not depth and closer == ")":
                        return at + 1
                    depth -= 1
                at += 1
                if cases and script.startswith((";", "&"), at) and char == ";":
                    at += 2 if script.startswith(";&", at) else 1
                    pattern = True
                if char == "\n":
                    while heredocs:
                        at = self.heredoc(at, *heredocs.pop(0))
            elif char in " \t":
                end_word()
                at += 1
            else:
                start_word()
                value.append(char)
                at += 1
        end_command()
        if closer or testing or heredocs:
            self.problems.append("something left open")
        return len(script)

    def double_quoted(self, at: int, value: list[str]) -> int:
        script = self.script
        while at < len(script):
            char = script[at]
            if char == '"':
                return at + 1
            if char == "\\" and script[at + 1 : at + 2] in ('"', "\\", "$", "`", "\n"):
                value.append(script[at + 1].strip("\n"))
                at += 2
            elif char == "`" or script.startswith(("$(", "${"), at):
                at = self.expansion(at, value)
            else:
                value.append(char)
                at += 1
        self.problems.append("an open quote")
        return at

    def expansion(self, at: int, value: list[str]) -> int:
        """Read ``$x``, ``${ }``, ``$( )``, ``<( )`` or backticks."""
        script, start = self.script, at
        if script[at] == "`":
            close = script.find("`", at + 1)
            if close < 0:
                self.problems.append("an open backtick")
                return len(script)
            # Read the inside in place, as if the text ended at the backtick.
            self.script = script[:close]
            self.read(at + 1, "")
            self.script = script
            at = close + 1
        elif script.startswith("$((", at):
            found = ARITHMETIC.match(script, at)
            if not found:  # read on, its `<<` could pass for a here-document
                self.problems.append("arithmetic that is not read")
                return len(script)
            if names_a_tool(found[0]):
                self.problems.append("arithmetic naming a tool")
            for inner in re.finditer(r"\$\((?!\()", found[0]):
                self.read(at + inner.end(), ")")
            at = found.end()
        elif script.startswith(("$(", "<(", ">("), at):
            at = self.read(at + 2, ")")
        elif script.startswith("${", at):
            at += 2
            literal: list[str] = []  # the text of its branches, unescaped
            while at < len(script) and script[at] != "}":
                if script[at] == "\\":
                    literal.append(script[at + 1 : at + 2].strip("\n"))
                    at += 2
                elif script[at] == "'":
                    close = script.find("'", at + 1)
                    close = len(script) if close < 0 else close
                    literal.append(script[at + 1 : close])
                    at = close + 1
                elif script[at] == '"':
                    at = self.double_quoted(at + 1, literal)
                elif script[at] == "`" or script.startswith(("$(", "${"), at):
                    at = self.expansion(at, literal)
                else:
                    literal.append(script[at])
                    at += 1
            if at >= len(script):
                self.problems.append("an open `${`")
            at += 1
            self.note_literal(literal, start, at - 1)
        else:
            at += 1  # `$name`: the name follows as ordinary characters
        # A bare `$` is literal until what follows it is known.
        text = script[start:at]
        value.append(text if text == "$" else Expanded(text))
        return at

    def note_literal(self, parts: list[str], start: int, end: int) -> None:
        """Note ``$(`` or a backtick in text the shell takes literally."""
        literal = "".join("\0" if isinstance(v, Expanded) else v for v in parts)
        if "$(" in literal or "`" in literal:
            self.quoted.append(source_lines(self.script, start, end))

    def heredoc(self, at: int, ending: str, expands: bool, tabs: bool) -> int:
        """Skip a here-document's body, reading what it would run.

        Only ``<<-`` lets its terminator be indented, with tabs.
        """
        script = self.script
        indent = r"\t*" if tabs else ""
        close = re.compile(rf"(?m)^{indent}{re.escape(ending)}$").search(script, at)
        end = close.start() if close else len(script)
        if not close:
            self.problems.append("a here-document with no end")
        body = script[at:end]
        if names_a_tool(body):
            self.problems.append("a here-document naming a package tool")
        if expands:
            # The shell joins continued lines before it looks for anything.
            if "\\\n" in body:
                self.problems.append("a continued line in an expanding here-document")
            self.script = body.replace("\\\n", "")
            for found in re.finditer(r"(\\*)(\$\(|`)", self.script):
                if len(found[1]) % 2:
                    self.quoted.append(source_lines(script, at, end))
                else:
                    self.expansion(found.start(2), [])
            self.script = script
        return close.end() + 1 if close else len(script)


def uses_a_tool(words: list[str]) -> bool:
    return (
        words[0].rsplit("/", 1)[-1] in PACKAGE_TOOLS
        or any(w in PACKAGE_TOOLS for w in words)
        or any(w.rsplit("/", 1)[-1] in {"npm-cli.js", "npx-cli.js"} for w in words)
        or any("bootstrap.mjs" in w or "forme-local-bootstrap" in w for w in words)
    )


def allowed(words: list[str], writer: bool) -> bool:
    form = tuple(words)
    if form in BOOTSTRAP_FORMS | NPX_FORMS:
        return True
    if words[:2] == ["npm", "ci"]:
        return "--ignore-scripts" in words and set(words[2:]) <= CI_FLAGS
    if writer:
        return form in WRITER_FORMS
    if form == ("npm", "test"):
        return True
    if words[:2] == ["npm", "run"]:
        rest = words[2:]
        if rest[:1] == ["--silent"]:
            rest = rest[1:]
        return (
            bool(rest)
            and rest[0] in BUILD_SCRIPTS
            and (len(rest) == 1 or rest[1] == "--")
        )
    return False


def line_key(lines: str) -> str:
    return "\n".join(part.strip() for part in lines.split("\n"))


def forbidden_text(script: str, exempt: frozenset[str]) -> list[str]:
    """Lines using a construct the reader is not trusted with."""
    bad = []
    for line in logical_lines(script):
        joined = line.replace("\\\n", "")
        key = line_key(line)
        if key not in exempt:
            bad += [f"`{text}`: {key}" for text in FORBIDDEN_TEXT if text in joined]
    return bad


def protected_assignment(words: list[str], program: str | None) -> bool:
    return any(
        PROTECTED_ASSIGNMENT.fullmatch(w) or PROTECTED_DEFAULT.search(w) for w in words
    ) or (
        program in ASSIGNS_NAMES and any(PROTECTED_TARGET.fullmatch(w) for w in words)
    )


# A program and the subcommand with which it installs something by name.
INSTALLERS = {
    "pip": {"install"},
    "cargo": {"install", "binstall"},
    "go": {"install", "get"},
    "gem": {"install"},
    "bundle": {"install"},
    "apt": {"install"},
    "apt-get": {"install"},
    "brew": {"install"},
}
PIP = re.compile(r"pip(?:3(?:\.\d+)?)?")
PYTHON_MODULE = re.compile(r"-[A-Za-z]*m(pip|ensurepip)?")


def installs_by_name(words: list[str]) -> bool:
    """Whether the words run an installer, however they are prefixed."""
    names = [w.rsplit("/", 1)[-1] for w in words]
    for at, name in enumerate(names):
        after = set(words[at + 1 :])
        module = PYTHON_MODULE.fullmatch(words[at])
        if module:
            named = module[1] or (words[at + 1 : at + 2] or [""])[0]
            if named == "ensurepip" or (named == "pip" and "install" in after):
                return True
        if PIP.fullmatch(name):
            name = "pip"
        if (
            name == "pipx"
            or (name in INSTALLERS and INSTALLERS[name] & after)
            or (name == "uv" and {"pip", "tool"} & after and "install" in after)
            or (
                name == "gh"
                and {"extension", "extensions", "ext"} & after
                and "install" in after
            )
        ):
            return True
    return False


def refused(
    command: Command, writer: bool, exempt: frozenset[str], functions: frozenset[str]
) -> bool:
    words = command.words
    form_allowed = allowed(words, writer)
    if uses_a_tool(words) and not form_allowed:
        return True
    if command.source in exempt:
        return False
    if installs_by_name(words):
        return True
    program = command.program
    # A `for` header only reaches here when it assigns a protected name.
    if protected_assignment(words, words[0] if words[0] == "for" else program):
        return True
    if program is None:
        return False
    tool_path = any("/" in w and w.rsplit("/", 1)[-1] in PACKAGE_TOOLS for w in words)
    return (
        not command.plain
        or program not in ALLOWED_COMMANDS | functions
        or (tool_path and not form_allowed)
        or (
            program in RUNS_ANOTHER
            and any(RUNS_ANOTHER[program].fullmatch(w) for w in words)
        )
    )


def yaml_lines(job: str) -> list[str]:
    """The lines of ``job`` outside its block scalars and whole-line comments."""
    lines = []
    deeper: int | None = None  # inside a block scalar opened at this column
    for line in job.split("\n"):
        if deeper is not None:
            if not line.strip() or len(line) - len(line.lstrip()) > deeper:
                continue
            deeper = None
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        lines.append(line)
        if re.search(r"(?::|^[ \t]*-)[ \t]+[|>][+-]?[0-9]*[+-]?[ \t]*(?:#.*)?$", line):
            deeper = len(re.match(r"[ \t]*(?:-[ \t]+)?", line)[0])
    return lines


def odd_yaml(job: str) -> list[str]:
    """Anchors and tags before a key, and flow collections in ``steps``."""
    bad = []
    in_steps = False
    for line in yaml_lines(job):
        if re.match(r"    steps[ \t]*:", line):
            in_steps = True
        elif len(line) - len(line.lstrip()) <= 4 and not line.lstrip().startswith("-"):
            in_steps = False
        if re.match(r"[ \t]*(?:-[ \t]+)*[&!]", line):
            bad.append(f"an anchor or tag before a key: {line.strip()}")
        # `"steps":` would hide from the test above, so no key is quoted.
        if re.match(r"""[ \t]*(?:-[ \t]+)*(?:"[^"]*"|'[^']*')[ \t]*:(?:\s|$)""", line):
            bad.append(f"a quoted key: {line.strip()}")
        if in_steps and re.match(
            r"""[ \t]*(?:-[ \t]+)*(?:[^\s:#'"{\[][^:]*:[ \t]+|["'][^"']*["'][ \t]*:[ \t]+)?"""
            r"[{\[]",
            line,
        ):
            bad.append(f"a flow collection in `steps`: {line.strip()}")
    return bad


def other_shells(text: str) -> list[str]:
    found = re.findall(r"""(?m)\bshell["']?[ \t]*:[ \t]*([^,}\n]*)""", text)
    return [f"`shell: {s}` is not read" for s in found if s.strip() != "bash"]


def risky_installs(
    job: str, writer: bool = False, where: tuple[str, str] | None = None
) -> list[str]:
    """Everything in ``job`` that the model refuses.

    ``where`` is the (workflow file, job id) whose exemptions apply.
    """
    exempt = ALLOWED_WRAPPED.get(where, frozenset())
    functions = ALLOWED_FUNCTIONS.get(where, frozenset())
    scripts = run_scripts(job)
    bad = []
    if ODD_BREAKS.search(job) or any(ODD_BREAKS.search(s) for s in scripts):
        bad.append("an unusual line break character")
    bad += odd_yaml(job)
    for script in scripts:
        reader = ShellReader(script)
        bad += forbidden_text(script, exempt) + reader.problems
        bad += [
            " ".join(c.words)
            for c in reader.commands
            if refused(c, writer, exempt, functions)
        ]
        bad += [
            f"a function: {name}" for name in reader.functions if name not in functions
        ]
        bad += [
            f"`$(` in quoted text: {line_key(lines)}"
            for lines in reader.quoted
            if line_key(lines) not in exempt
        ]
    code = code_of(job)
    for line in code.splitlines():
        found = RUN_LINE.match(line)
        if found and (found[3] or "").strip().startswith("#"):
            bad.append("comment-only run line")
    bad += other_shells(code)
    # A step or value defined elsewhere, perhaps in a job with no token.
    if re.search(r"(?m)^[ \t]*(?:-[ \t]+|(?:-[ \t]+)?[\w.-]+:[ \t]+)\*\w|<<:", code):
        bad.append("a YAML alias is not read")
    if re.search(
        r"""(?m)^[ \t]*(?:-[ \t]+)?(?:\?[ \t]|"[^"\n]*\\[^"\n]*"[ \t]*:)""", code
    ):
        bad.append("a key that could not be read")
    if len(RUN_KEY.findall(code)) != len(scripts) or re.search(
        r"(?m)\brun[\"']?[ \t]*:[ \t]+\*", code
    ):
        bad.append("a `run` key that could not be read")
    return bad


def raw_jobs_of(text: str) -> dict[str, str]:
    """Job name to job text, comments kept: a ``#`` line can be script text."""
    return {
        block.split(":", 1)[0].strip(): block + "\n"
        for block in job_blocks(text)
        if re.match(r"  [A-Za-z0-9_-]+:", block)
    }


def may_write(text: str, job: str) -> bool:
    declared = mapping_at(job, "permissions", 4) or mapping_at(text, "permissions", 0)
    quoted_key = re.search(r"""(?m)^    ["']permissions["']\s*:""", job)
    return (
        not declared
        or quoted_key is not None
        or re.search(r":\s*write\b|write-all", unquoted(declared)) is not None
    )


def graph_of(projects: list[str]) -> list[Path]:
    """Every package directory reached from ``projects`` through ``file:``."""
    seen: list[Path] = []
    waiting = [(WORKFLOWS.parents[1] / project).resolve() for project in projects]
    while waiting:
        directory = waiting.pop()
        if directory in seen:
            continue
        seen.append(directory)
        manifest = json.loads((directory / "package.json").read_text(encoding="utf-8"))
        for field in (
            "dependencies",
            "devDependencies",
            "optionalDependencies",
            "peerDependencies",
        ):
            waiting += [
                (directory / version.removeprefix("file:")).resolve()
                for version in manifest.get(field, {}).values()
                if version.startswith("file:")
            ]
    return sorted(seen)


def script_hooks(scripts: dict[str, str]) -> list[str]:
    """``preX``/``postX`` scripts, which npm runs around ``X`` unasked."""
    return sorted(
        name
        for name in scripts
        for target in {*scripts, "bootstrap", "build"}
        if name in {f"pre{target}", f"post{target}"}
    )


class InstallsBesideAWriteTokenTests(unittest.TestCase):
    def test_no_job_that_can_write_installs_unlocked_or_runs_scripts(self) -> None:
        for path in workflow_files():
            text = path.read_text(encoding="utf-8")
            for name, job in raw_jobs_of(text).items():
                if may_write(code_of(text), code_of(job)):
                    defaults = mapping_at(code_of(text), "defaults", 0)
                    self.assertEqual(other_shells(defaults), [], path.name)
                    with self.subTest(workflow=path.name, job=name):
                        where = (path.name, name)
                        self.assertEqual(risky_installs(job, True, where), [])

    def test_no_pages_job_installs_unlocked_or_runs_scripts(self) -> None:
        for name, text in pages_workflows().items():
            found = other_shells(mapping_at(code_of(text), "defaults", 0))
            for job_id, job in raw_jobs_of(text).items():
                writer = may_write(code_of(text), code_of(job))
                found += risky_installs(job, writer, (name, job_id))
            with self.subTest(workflow=name):
                self.assertEqual(found, UNLOCKED_ALLOWED.get(name, []))

    def test_the_three_forme_sites_bootstrap_frozen_in_both_jobs(self) -> None:
        for workflow in ("deploy-blog.yml", "deploy-root.yml", "deploy-products.yml"):
            jobs = jobs_of((WORKFLOWS / workflow).read_text(encoding="utf-8"))
            for name in ("build", "deploy"):
                with self.subTest(workflow=workflow, job=name):
                    # Without --required-builds-only, --frozen also runs the
                    # site's own build, in the job that holds the token too.
                    self.assertEqual(
                        re.findall(r"npm run bootstrap.*", jobs[name]).count(
                            "npm run bootstrap -- --frozen --required-builds-only"
                        ),
                        len(re.findall(r"npm run bootstrap", jobs[name])),
                    )
                    self.assertIn("npm run bootstrap", jobs[name])

    def test_the_site_scripts_those_jobs_run_hide_no_install(self) -> None:
        # The workflow reader cannot see inside a package script, so pin the
        # ones it trusts: `bootstrap` must be the script that knows --frozen,
        # and the publishing scripts must install nothing.
        for site in SITES:
            manifest = WORKFLOWS.parents[1] / "code/sites" / site / "package.json"
            scripts = json.loads(manifest.read_text(encoding="utf-8"))["scripts"]
            with self.subTest(site=site):
                self.assertEqual(
                    scripts["bootstrap"],
                    "node ../../packages/typescript/forme-cli/bin/bootstrap.mjs .",
                )
                for name in ("deploy", "deploy:dry-run"):
                    self.assertTrue(scripts[name].startswith("forme deploy "))
                    self.assertNotRegex(scripts[name], r"&&|;|\||npm|npx")
                self.assertEqual(script_hooks(scripts), [])


class InstallsBesideAWriteTokenNegativeControls(unittest.TestCase):
    def test_each_unsafe_command_is_caught(self) -> None:
        for command in (
            "npm run bootstrap",
            "npm run bootstrap --frozen",
            "npm run bootstrap -- --frozen=false",
            "npm run bootstrap # -- --frozen",
            "npm run bootstrap -- # --frozen",
            "npm run-script bootstrap",
            "npm rum bootstrap -- --frozen",
            "npm run --silent bootstrap",
            "npm run bootstrap && echo --frozen",
            "npm run build:clean",
            "npm run install-deps",
            "npm run build --prefix ../x",
            "npm --prefix code/sites/blog run bootstrap -- --frozen",
            "npm run -w blog bootstrap -- --frozen",
            "npm ci --ignore-scripts --prefix ../x",
            "npm ci --ignore-scripts -w blog",
            "node ../forme-cli/bin/bootstrap.mjs .",
            "npm install",
            "npm install --ignore-scripts",
            "npm --prefix ../x install",
            "npm ci",
            "npm ci --ignore-scripts=false",
            "npm ci --ignore-scripts --ignore-scripts false",
            "npm ci --ignore-scripts --ignore-scripts=false",
            "npm ci --ignore-scripts --no-ignore-scripts",
            "npm clean-install --ignore-scripts",
            "npm ic",
            "npm install-clean",
            "npm in",
            "npm ins",
            "npm inst",
            "npm instal",
            "npm isntall",
            "npm udpate",
            "npm rebuild esbuild",
            "npm exec tsc",
            "npx tsx x.ts",
            "npx --no-install --yes left-pad",
            "yarn",
            "yarn --frozen-lockfile",
            "pnpm",
            "corepack yarn",
            "corepack enable",
            "bun install",
            "bunx cowsay",
            "npm ci --ignore-scripts && npm install left-pad",
            "env CI=1 npm install",
            "/usr/bin/npm install",
            'n""pm install',
            'bash -c "npm install"',
            'echo "$(npm install)"',
            "echo `npm install`",
            "echo don't\nnpm install",
            "bash <<EOF\nnpm install\nEOF",
            "cat <(npm install)",
            "echo x > >(npm install)",
            "diff <(echo a) <(npm install)",
            'bash <<<"npm install"',
            "$'npm' install",
            "$'\\x6epm' install",
            "bash -c $'npm\\ninstall'",
            "echo \"$($'npm' install)\"",
            "x=npm; $x install",
            'x=npm; "${x}" install',
            "x=npm; FOO=1 sudo -E $x install",
            'su -c "npm install"',
            'su -c"yarn" root',
            'env -S "npm install"',
            'sudo sh -c "npm install"',
            'dash -c "npm install"',
            'eval "npm install"',
            'echo "npm install" | bash',
            'echo "npm install" |\n  sh',
            'echo "npm install" | tee log |& sudo bash -e',
            '(echo "npm install") | zsh',
            'bash < <(echo "npm install")',
            "echo 'n\"\"pm install' | bash",
            "${x:-npm} install",
            "${x:-yarn}",
            "source <(echo yarn)",
            ". <(echo yarn)",
            "source setup.sh",
            ". ./setup.sh",
            "echo yarn > >(bash)",
            'bash -c "true;yarn"',
            '$"yarn"',
            "yarn${IFS}install",
            "y${x}arn",
            "env /usr/bin/npm install",
            "/usr/bin/echo a",
            '"echo" a',
            "e\\cho a",
            "np? install",
            "nohup yarn",
            "xargs -a list run",
            "find . -exec run {} +",
            "timeout 5 run",
            "exec run",
            "command run",
            "builtin eval run",
            "f() { run; }; f",
            "time run",
            'echo "$(echo ")"; run)"',
            'echo "`run`"',
            "echo ${x:-$(run)}",
            "echo ${x:-{}; run; echo }",
            "cat <<END\n$(run)\nEND",
            "cat <<\\END\nx\nEND",
            "x=(a $(run))",
            "case $x in $(run)) echo ;; esac",
            "case x in x) run ;; esac",
            "[[ -n x ]] && run",
            "echo [[ ; run ]]",
            "echo $((run) )",
            "((x = 1))",
            "tar -xzf a.tgz -C /tmp/npm",
            "sudo chmod 4755 /tmp/x",
            "bash code/scripts/ci/apt-install.sh && run",
            "(echo case a in && run x y )",
            "for x do yarn; done",
            "for x do run; done",
            "case x\nin run",
            "y=$((1<<x))\nrun\nx",
            "a[1<<x]=1\nrun\nx",
            "cat <<END\nrun",
            "mapfile -C run -c 1",
            "[[ a == b ]]; run",
            "[[ a == b ]] | run",
            "compgen -C run",
            'sudo chmod 4755 "$sandbox_target" > "a\nb" extra',
        ):
            for writer in (False, True):
                with self.subTest(command=command, writer=writer):
                    job = "      - run: |\n" + textwrap.indent(command, " " * 10)
                    self.assertNotEqual(risky_installs(job + "\n", writer), [])

    def test_shell_forms_that_redefine_or_hide_a_command(self) -> None:
        for command in (
            "echo() { q; }",
            "git () {\n:; }",
            "function git { :; }",
            "post() { :; }",
            "PATH=/tmp:$PATH",
            "PATH+=:/tmp git status",
            "export PATH=/tmp",
            'export "BASH_ENV=x"',
            "ENV=x",
            "GIT_SSH_COMMAND=q git fetch",
            "PS4='x' set -x",
            "PROMPT_COMMAND=q",
            "BASH_CMDS[git]=/tmp/q",
            ": ${PATH:=/tmp}",
            "read -r PATH",
            "printf -v PATH x",
            "for PATH in /tmp; do git status; done",
            "test -v 'a[$(q)]'",
            "printf -v 'a[$(q)]' x",
            "test -v a[\\$\\(q\\)]",
            'echo "\\$(q)"',
            "echo '`q`'",
            "cat <<END\n\\\\$(q)\nEND",
            "cat <<END\n$\\\n(q)\nEND",
            'echo "$\\\n(q)"',
            "cat <<-END\n\tEND\nq",
            "cat <<END\nx \\\nEND\nq",
            ">f [[ ; q ]]",
            ">f case a in ; q",
            "echo a\\\\\nq",
            "echo a\u2028q",
            "echo a\u2029q",
            "echo a\x85q",
            # A CR in a file is a line break to YAML and to `read_text`; this
            # covers in-memory strings (and, below, a `"\r"` escape).
            "echo a\rq",
            "echo ${x:-\\$(q)}",
            "echo ${x:-a[\\$\\(q\\)]}",
            "echo ${x:-'a[$(q)]'}",
            "printf -vPATH x",
            "printf -v PATH x",
            "read -aPATH",
            "read -ra PATH",
            "mapfile -t PATH",
            "read 'PATH[0]'",
            "echo a\vq",
            "echo a\fq",
        ):
            with self.subTest(command=command):
                job = "      - run: |\n" + "".join(
                    f"          {line}\n" for line in command.split("\n")
                )
                self.assertNotEqual(risky_installs(job), [])

    def test_installers_of_other_ecosystems_are_reported(self) -> None:
        for command in (
            "python3 -m pip install requests",
            "python -m pip install -U twine",
            "python3 -Im pip install x",
            "python3 -mpip install x",
            "python3 -m ensurepip",
            "pip install x",
            "pip3 install x",
            "pipx run x",
            "uv pip install x",
            "uv tool install x",
            "cargo install wasm-pack",
            "cargo +nightly binstall x",
            "go install example.com/x@latest",
            "go get example.com/x",
            "gem install x",
            "bundle install",
            "gh extension install a/b",
            "sudo apt-get install -y x",
            "apt install x",
            "brew install x",
            "curl -fsSL https://example.com/i | sh",
            "curl -fsSL https://example.com/i | bash",
        ):
            for writer in (False, True):
                with self.subTest(command=command, writer=writer):
                    job = f"      - run: {command}\n"
                    self.assertNotEqual(risky_installs(job, writer), [])
        for command in (
            "cargo build --release",
            "python3 -m unittest",
            "go build ./...",
        ):
            with self.subTest(command=command):
                self.assertEqual(risky_installs(f"      - run: {command}\n"), [])

    def test_tab_terminators_belong_to_the_dash_form_only(self) -> None:
        self.assertEqual(ShellReader("cat <<-END\n\tx\n\tEND\n").problems, [])
        self.assertNotEqual(ShellReader("cat <<END\n\tEND\n").problems, [])

    def test_yaml_forms_that_are_not_read(self) -> None:
        for name, job in {
            "anchor before key": "      - &a run: q\n",
            "tag before key": "      - !!str run: q\n",
            "anchor on its own line": "      - &a\n        run: echo\n",
            "flow step": "    steps:\n      - {name: x, run: q}\n",
            "flow escaped key": '    steps:\n      - {"r\\x75n": q}\n',
            "flow sequence": "    steps: [a]\n",
            "flow value": "    steps:\n      - with: {a: b}\n",
            "flow on its own line": "    steps:\n      [a]\n",
            "double-quoted steps": '    "steps":\n      - {a: b}\n',
            "single-quoted steps": "    'steps':\n      - {a: b}\n",
            "quoted key": '      - "name": x\n',
            "carriage return escape": '      - run: "echo a\\r q"\n',
            "indent indicator": "      - run: |2\n          echo\n",
            "chomp then indent": "      - run: >-1\n          echo\n",
        }.items():
            with self.subTest(name):
                self.assertNotEqual(risky_installs(job), [])

    def test_a_job_the_splitter_cannot_see_is_an_error(self) -> None:
        steps = "    steps:\n      - run: q\n"
        for name, text in {
            "four spaces": "on: push\njobs:\n    a:\n        steps: []\n",
            "keys at six": "on: push\njobs:\n  a:\n      steps: []\n",
            "quoted first id": f'on: push\njobs:\n  "a":\n{steps}  b:\n{steps}',
            "quoted later id": f'on: push\njobs:\n  a:\n{steps}  "b":\n{steps}',
            "flow job": "on: push\njobs:\n  a: {steps: []}\n",
            "flow jobs": "on: push\njobs: {a: {steps: []}}\n",
            "no jobs": "on: push\n",
            "empty jobs": "on: push\njobs:\n",
            "quoted jobs key": f'on: push\n"jobs":\n  a:\n{steps}',
        }.items():
            with self.subTest(name), self.assertRaises(ValueError):
                raw_jobs_of(text)
        ok = f"on: push\njobs:\n# c\n  a: # c\n{steps}env:\n  X: y\n"
        self.assertEqual(list(raw_jobs_of(ok)), ["a"])

    def test_an_exemption_belongs_to_one_job_of_one_workflow(self) -> None:
        line = "bash code/programs/mosaic/task-app/scripts/build-web.sh"
        job = f"      - run: {line}\n"
        here = next(k for k, v in ALLOWED_WRAPPED.items() if line in v)
        self.assertEqual(risky_installs(job, False, here), [])
        for where in (
            None,
            (here[0], "deploy"),
            ("deploy-blog.yml", here[1]),
        ):
            with self.subTest(where=where):
                self.assertEqual(risky_installs(job, True, where), [line])
        # The function one job defines is not a command elsewhere.
        self.assertEqual(risky_installs("      - run: post x\n", True), ["post x"])

    def test_every_way_of_writing_run_is_read(self) -> None:
        for name, job in {
            "plain": "      - run: npm install\n",
            "quoted": '      - run: "npm install"\n',
            "literal": "      - run: |\n          npm install\n",
            "folded": "      - run: >-\n          npm\n          install\n",
            "next line": "      - run:\n          npm install\n",
            "continued": "      - run: npm\n          install\n",
            "quoted key": '      - "run": npm install\n',
            "flow step": "      - {run: npm install}\n",
            "anchor and alias": "      - run: &a echo\n      - run: *a\n",
            "hex escape": '      - run: "n\\x70m install"\n',
            "unicode escape": '      - run: "n\\u0070m install"\n',
            "escape before a comment": '      - run: "n\\x70m install" # x\n',
            "escaped line break": '      - run: "n\\\n          pm install"\n',
            "anchored escape": '      - run: &a "n\\x70m install"\n',
            "tagged escape": '      - run: !!str "n\\x70m install"\n',
            "unknown escape": '      - run: "echo \\q"\n',
            "doubled single quote": "      - run: 'n''''pm install'\n",
            "comment, value below": "      - run: # c\n          npm install\n",
            "comment, safe below": "      - run: # c\n          echo a\n",
            "comment line, value below": (
                "      - run:\n      # c\n          npm install\n"
            ),
            "folded, indented line": (
                "      - run: >\n          echo a #\n            run\n"
            ),
            "quoted over lines": '      - run: "echo a\n          b"\n',
            "quoted below the key": '      - run:\n          "echo a\n          b"\n',
            "comment line in a block": (
                "      - run: |\n          echo \\\n          # c\n          run\n"
            ),
            "comment line in a quote": (
                "      - run: |\n          echo 'a\n          # '; run\n"
            ),
            "other shell": "      - shell: python\n        run: echo\n",
            "flow shell": "      - {shell: pwsh, x: 1}\n",
            "escaped key": '      - "r\\x75n": echo\n',
            "aliased step": "      - *step\n",
        }.items():
            with self.subTest(name):
                self.assertNotEqual(risky_installs(job), [])

    def test_safe_commands_pass(self) -> None:
        for command in (
            "npm run bootstrap -- --frozen",
            "npm run bootstrap -- --frozen --required-builds-only",
            "npm ci --ignore-scripts",
            "npm ci --ignore-scripts --no-audit --no-fund",
            "npx --no-install tsx route-preservation.ts urls > out.txt",
            "npm ci --ignore-scripts  # not `npm install`",
            'echo "npm has no pending publishers"',
            'echo "npm has no pending publishers" | grep -q pending',
            'x="${NAME:-none}" && echo "$((1 + 2)) $(date +%s) `date`"',
            'case "$x" in a|b) echo a ;; *) exit 1 ;; esac',
            'list=("$a" \'b c\')\n          for i in "${list[@]}"; do echo "$i"; done',
            'if [[ "$v" =~ ^(a|b)$ && -n "$v" ]]; then echo 2>&1; fi',
            '{ echo a; } >> "$GITHUB_OUTPUT"',
            "cat <<'END'\n          plain text\n          END",
        ):
            for writer in (False, True):
                with self.subTest(command=command, writer=writer):
                    job = f"      - run: |\n          {command}\n"
                    self.assertEqual(risky_installs(job, writer), [])

    def test_only_publishing_scripts_run_beside_a_write_token(self) -> None:
        job = "      - run: npm run build\n"
        self.assertEqual(risky_installs(job), [])
        self.assertEqual(risky_installs(job, writer=True), ["npm run build"])
        self.assertEqual(
            risky_installs("      - run: npm run deploy\n", writer=True), []
        )

    def test_script_hooks_are_seen(self) -> None:
        for hook in ("prebootstrap", "postbootstrap", "prebuild", "postbuild"):
            with self.subTest(hook=hook):
                self.assertEqual(script_hooks({hook: "x"}), [hook])
        self.assertEqual(script_hooks({"preview": "x", "postcss": "x"}), [])

    def test_dropping_the_flag_from_a_real_workflow_is_caught(self) -> None:
        for workflow in ("deploy-blog.yml", "deploy-root.yml", "deploy-products.yml"):
            text = (WORKFLOWS / workflow).read_text(encoding="utf-8")
            head, deploy = text.split("\n  deploy:\n")
            flag = "npm run bootstrap -- --frozen --required-builds-only"
            broken = head + "\n  deploy:\n" + deploy.replace(flag, "npm run bootstrap")
            job = jobs_of(broken)["deploy"]
            with self.subTest(workflow=workflow):
                self.assertTrue(may_write(code_of(broken), job))
                self.assertEqual(
                    risky_installs(job, True, (workflow, "deploy")),
                    ["npm run bootstrap"],
                )

    def test_which_jobs_count_as_writers(self) -> None:
        def writes(permissions: str) -> bool:
            text = f"on: push\n{permissions}jobs:\n  a:\n    steps: []\n"
            return may_write(text, jobs_of(text)["a"])

        self.assertTrue(writes(""))
        self.assertTrue(writes("permissions: write-all\n"))
        self.assertTrue(writes("permissions:\n  id-token: write\n"))
        self.assertTrue(writes('permissions:\n  contents: "write"\n'))
        self.assertTrue(writes("permissions:\n  contents: 'write'\n"))
        self.assertTrue(writes('permissions: "write-all"\n'))
        self.assertTrue(writes('permissions: {contents: "write"}\n'))
        quoted = 'on: push\njobs:\n  a:\n    permissions:\n      contents: "write"\n'
        self.assertEqual(list(writer_jobs(quoted)), ["a"])
        self.assertFalse(writes("permissions:\n  contents: read\n"))


# ---------------------------------------------------------------------------
# Concurrency group names are repository-wide
# ---------------------------------------------------------------------------
#
# Two workflow files whose groups evaluate to the same string wait for, and
# cancel, each other's runs. `visicalc-${{ github.ref }}` in a CI workflow and
# the same text in a deploy workflow is enough to drop a deploy without a
# trace. So every group is evaluated, under every context below, and a string
# may come from only one file, unless it is a lane named here on purpose.

# Lane name -> why sharing it is safe. Each user must queue, never cancel.
SHARED_LANES = {"gh-pages-deployment": "every gh-pages writer takes its turn"}


def _context(event: str, ref: str, **more: object) -> dict[str, object]:
    return {
        "github.event_name": event,
        "github.ref": ref,
        "github.event.pull_request.number": None,
        "github.event.schedule": None,
        **more,
    }


CONTEXTS = [
    _context("push", "refs/heads/main"),
    _context("push", "refs/heads/feature"),
    _context("push", "refs/tags/v1.0.0"),
    _context(
        "pull_request",
        "refs/pull/7/merge",
        **{"github.event.pull_request.number": 7},
    ),
    _context("workflow_dispatch", "refs/heads/main"),
    _context("workflow_dispatch", "refs/heads/feature"),
    _context("release", "refs/tags/v1.0.0"),
    # The two crons ci.yml tells apart.
    _context("schedule", "refs/heads/main", **{"github.event.schedule": "0 0 * * *"}),
    _context("schedule", "refs/heads/main", **{"github.event.schedule": "1 1 * * *"}),
]

TOKEN = re.compile(r"\s*('(?:[^']|'')*'|==|!=|&&|\|\||[!(),]|[A-Za-z_][\w.-]*|\d+)")


def evaluate(expression: str, context: dict[str, object]) -> object:
    """The subset of GitHub's expression language that group names use.

    Anything else (another function, an unlisted context) raises, so a group
    this cannot read fails the test rather than passing unexamined.
    """
    tokens: list[str] = []
    at = 0
    while expression[at:].strip():
        found = TOKEN.match(expression, at)
        if not found:
            raise ValueError(f"cannot read {expression[at:]!r}")
        tokens.append(found[1])
        at = found.end()

    def take(expected: str | None = None) -> str:
        token = tokens.pop(0)
        if expected is not None and token != expected:
            raise ValueError(f"wanted {expected!r}, found {token!r}")
        return token

    def peek() -> str:
        return tokens[0] if tokens else ""

    def either() -> object:
        value = both()
        while peek() == "||":
            take()
            other = both()
            value = value or other
        return value

    def both() -> object:
        value = comparison()
        while peek() == "&&":
            take()
            other = comparison()
            value = value and other
        return value

    def comparison() -> object:
        value = unary()
        while peek() in ("==", "!="):
            same = take() == "=="
            other = unary()
            value = (str(value).lower() == str(other).lower()) is same
        return value

    def unary() -> object:
        token = take()
        if token == "!":
            return not unary()
        if token == "(":
            value = either()
            take(")")
            return value
        if token.startswith("'"):
            return token[1:-1].replace("''", "'")
        if token.isdigit():
            return int(token)
        if token == "format":
            take("(")
            arguments = [either()]
            while peek() == ",":
                take()
                arguments.append(either())
            take(")")
            text = str(arguments[0])
            for index, argument in enumerate(arguments[1:]):
                text = text.replace(f"{{{index}}}", render(argument))
            return text
        return context[token]

    value = either()
    if tokens:
        raise ValueError(f"left over: {tokens}")
    return value


def render(value: object) -> str:
    return "" if value is None else str(value)


def group_of(template: str, context: dict[str, object]) -> str:
    group = re.sub(
        r"\$\{\{(.*?)\}\}",
        lambda found: render(evaluate(found[1], context)),
        template,
    )
    # An expression the pattern did not match (one split over lines, say) would
    # otherwise be compared as literal text, and match nothing.
    if "${{" in group:
        raise ValueError(f"cannot read the expression in {template!r}")
    return group.lower()  # group names ignore case


def without_comment(value: str) -> str:
    """One YAML value, without the ``# ...`` comment that may follow it.

    A ``#`` starts a comment only at the start or after white space, and never
    inside quotes. After a closing quote nothing but a comment may follow.
    """
    value = value.strip()
    quoted = re.match(r"""('(?:[^']|'')*'|"(?:[^"\\]|\\.)*")(.*)$""", value)
    if quoted:
        if quoted[2] and not re.match(r"\s+#", quoted[2]):
            raise ValueError(f"cannot read {value!r}")
        return quoted[1]
    if value[:1] in ("'", '"'):
        raise ValueError(f"unterminated quote in {value!r}")
    return re.split(r"(?:^|\s+)#", value, maxsplit=1)[0].strip()


# A `concurrency` key in any spelling: quoted or not, in a block or flow map.
CONCURRENCY_KEY = re.compile(
    r"""(?m)(?:^[ \t]*(?:-[ \t]+)?|[{,][ \t]*)(["']?)concurrency\1[ \t]*:(?=\s|$)"""
)


def declared_groups(text: str) -> list[tuple[str, set[str]]]:
    """(group template, the block's lines) for the workflow and each job."""
    code = code_of(text) + "\n"
    blocks = [(mapping_at(code, "concurrency", 0), 2)]
    blocks += [(mapping_at(job, "concurrency", 4), 6) for job in jobs_of(text).values()]
    found = []
    for block, indent in blocks:
        if not block:
            continue
        inline, _, nested = block.partition("\n")
        template = without_comment(inline)
        if not template:
            key = " " * indent
            line = re.search(rf"(?m)^{key}group:(.*)$", nested)
            if line:
                template = without_comment(line[1])
                following = nested[line.end() :].lstrip("\n").split("\n", 1)[0]
                if following.startswith(key + " "):
                    raise ValueError(f"group continues onto another line: {block!r}")
        elif nested.strip():
            raise ValueError(f"group continues onto another line: {block!r}")
        if len(template) > 1 and template[0] == template[-1] and template[0] in "\"'":
            template = template[1:-1]
        if not template or template[0] in ">|{&*!":
            raise ValueError(f"cannot read the group in {block!r}")
        found.append((template, {line.strip() for line in nested.splitlines()}))
    # Every key must be one of the declarations just read.
    if len(CONCURRENCY_KEY.findall(code)) != len(found):
        raise ValueError("a `concurrency` key was not read")
    return found


def group_collisions(texts: dict[str, str]) -> list[str]:
    users: dict[str, set[str]] = {}
    problems = set()
    for name, text in texts.items():
        title = re.search(r"(?m)^name:\s*(.+?)\s*$", text)
        workflow = title[1].strip("\"'") if title else f".github/workflows/{name}"
        for template, lines in declared_groups(text):
            for context in CONTEXTS:
                group = group_of(template, {**context, "github.workflow": workflow})
                users.setdefault(group, set()).add(name)
                if group in SHARED_LANES and not lines >= {
                    "cancel-in-progress: false",
                    "queue: max",
                }:
                    problems.add(f"{name}: uses {group} without queueing")
    problems |= {
        f"{group}: {', '.join(sorted(names))}"
        for group, names in users.items()
        if len(names) > 1 and group not in SHARED_LANES
    }
    return sorted(problems)


class ConcurrencyGroupNameTests(unittest.TestCase):
    def texts(self) -> dict[str, str]:
        return {p.name: p.read_text(encoding="utf-8") for p in workflow_files()}

    def test_no_two_workflows_share_a_group_by_accident(self) -> None:
        texts = self.texts()
        # Guards the reader: it must be seeing the real declarations.
        self.assertGreaterEqual(
            sum(bool(declared_groups(t)) for t in texts.values()), 40
        )
        self.assertEqual(group_collisions(texts), [])

    def test_negative_control_the_visicalc_collision(self) -> None:
        texts = self.texts()
        deploy = texts["deploy-visicalc.yml"]
        self.assertIn("'deploy-visicalc-", deploy)
        texts["deploy-visicalc.yml"] = deploy.replace("'deploy-visicalc-", "'visicalc-")
        self.assertIn(
            "visicalc-refs/heads/main: deploy-visicalc.yml, visicalc.yml",
            group_collisions(texts),
        )

    def test_negative_control_a_lane_that_cancels(self) -> None:
        texts = self.texts()
        arithmetic = texts["deploy-arithmetic.yml"]
        self.assertIn("  queue: max\n", arithmetic)
        texts["deploy-arithmetic.yml"] = arithmetic.replace("  queue: max\n", "", 1)
        self.assertEqual(
            group_collisions(texts),
            ["deploy-arithmetic.yml: uses gh-pages-deployment without queueing"],
        )

    def test_an_unreadable_group_is_not_a_pass(self) -> None:
        with self.assertRaises(KeyError):
            group_of("x-${{ matrix.os }}", CONTEXTS[0])
        for template in ("a-${{ github.ref\n}}", "a-${{ github.ref"):
            with self.subTest(template=template), self.assertRaises(ValueError):
                group_of(template, CONTEXTS[0])
        head = "concurrency:\n"
        tail = "jobs:\n  a:\n    steps: []\n"
        for name, block in {
            "block scalar": f"{head}  group: >-\n    x\n",
            "value on the next line": f"{head}  group:\n    x\n",
            "multi-line plain": f"{head}  group: x-\n    y\n",
            "multi-line expression": (
                f"{head}  group: ${{{{ format('x-{{0}}',\n    github.ref) }}}}\n"
            ),
            "multi-line inline": "concurrency: x-\n  y\n",
            "comment only": f"{head}  group: # x\n",
            "flow map": "concurrency: {group: x}\n",
            "quoted key": '"concurrency":\n  group: x\n',
            "single-quoted key": "'concurrency':\n  group: x\n",
            "quoted group key": f'{head}  "group": x\n',
            "text after a quote": f"{head}  group: 'x' y\n",
            "alias": f"{head}  group: *x\n",
        }.items():
            with self.subTest(name), self.assertRaises(ValueError):
                declared_groups(block + tail)
        for name, job in {
            "quoted job key": '    "concurrency":\n      group: x\n',
            "deeper indent": "      concurrency:\n        group: x\n",
        }.items():
            with self.subTest(name), self.assertRaises(ValueError):
                declared_groups(f"on: push\njobs:\n  a:\n{job}")
        with self.assertRaises(ValueError):
            declared_groups("on: push\njobs:\n  a: {concurrency: x, steps: []}\n")

    def test_a_trailing_comment_is_not_part_of_the_name(self) -> None:
        tail = "jobs:\n  a:\n    steps: []\n"
        for name, block in {
            "plain": "concurrency:\n  group: x-y # per ref\n",
            "quoted": 'concurrency:\n  group: "x-y" # per ref\n',
            "inline": "concurrency: x-y # per ref\n",
            "inline quoted": "concurrency: 'x-y' # per ref\n",
            "on the key": "concurrency: # per ref\n  group: x-y\n",
        }.items():
            with self.subTest(name):
                self.assertEqual(
                    [group for group, _ in declared_groups(block + tail)], ["x-y"]
                )
        self.assertEqual(without_comment("x#y"), "x#y")
        self.assertEqual(without_comment('"x # y"'), '"x # y"')


# ---------------------------------------------------------------------------
# A lock file only locks what it names by content
# ---------------------------------------------------------------------------
#
# `npm ci` checks a download against the entry's `integrity`. An entry that has
# only a version is fetched by name and accepted whatever its bytes are, and
# one of those was the `tsx` that runs beside the write token. So every
# registry entry, in every lock file a deploy installs from, has a sha512 and
# the registry URL of that very package and version: a correct hash of some
# other tarball is still the wrong code. A `link` entry installs a directory,
# which has to be one this test walks.

LOCKED_PROJECTS = [f"code/sites/{site}" for site in SITES] + [
    "code/packages/typescript/forme-cli"
]


PACKAGE_NAME = re.compile(r"(@[\w.~-]+/)?[\w~-][\w.~-]*", re.ASCII)


def package_name(key: str, entry: dict, lock: dict) -> str | None:
    """The package an entry installs, or None for an undeclared alias.

    ``name`` differs from the directory only for ``"x": "npm:y@1"``, so some
    entry in the same lock file has to have asked for that.
    """
    directory = key.rsplit("node_modules/", 1)[-1]
    name = entry.get("name", directory)
    declared = name == directory or any(
        other.get(field, {}).get(directory, "").startswith(f"npm:{name}@")
        for other in lock["packages"].values()
        for field in (
            "dependencies",
            "devDependencies",
            "optionalDependencies",
            "peerDependencies",
        )
    )
    return name if declared and PACKAGE_NAME.fullmatch(name) else None


# Anything else could be a path: `0/../../../esbuild/-/esbuild-0.25.0`.
SEMVER = re.compile(r"\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?", re.ASCII)


def tarball_url(name: str, version: str) -> str:
    basename = name.rsplit("/", 1)[-1]
    release = version.split("+", 1)[0]  # build metadata is not in the file name
    return f"https://registry.npmjs.org/{name}/-/{basename}-{release}.tgz"


def unverified_entries(lock: dict, directory: Path, graph: list[Path]) -> list[str]:
    """Entries of ``directory``'s lock file that do not pin what they install.

    Keys without ``node_modules/`` are the local packages themselves, which
    are not downloaded.
    """
    version = lock.get("lockfileVersion")
    if not isinstance(version, int) or version < 3 or "packages" not in lock:
        return [f"needs lockfileVersion 3 with `packages`, found version {version}"]
    bad = []
    for key, entry in lock["packages"].items():
        if entry.get("link"):
            target = entry.get("resolved")
            if target is None or (directory / target).resolve() not in graph:
                bad.append(key)
        elif "node_modules/" in key:
            name = package_name(key, entry, lock)
            if not (
                name
                and SEMVER.fullmatch(entry.get("version", ""))
                and entry.get("resolved") == tarball_url(name, entry.get("version", ""))
                and entry.get("integrity", "").startswith("sha512-")
            ):
                bad.append(key)
    return sorted(bad)


class DeployLockFilesPinContentsTests(unittest.TestCase):
    def test_every_registry_entry_names_its_url_and_hash(self) -> None:
        graph = graph_of(LOCKED_PROJECTS)
        self.assertGreater(len(graph), 70)  # the walk reaches the real graph
        for directory in graph:
            lock = json.loads(
                (directory / "package-lock.json").read_text(encoding="utf-8")
            )
            with self.subTest(package=directory.name):
                self.assertEqual(unverified_entries(lock, directory, graph)[:5], [])

    def products(self) -> tuple[dict, Path, list[Path]]:
        directory = (WORKFLOWS.parents[1] / "code/sites/products").resolve()
        text = (directory / "package-lock.json").read_text(encoding="utf-8")
        return json.loads(text), directory, graph_of(LOCKED_PROJECTS)

    def test_negative_control_a_missing_or_weak_pin(self) -> None:
        lock, directory, graph = self.products()
        key = "node_modules/tsx"
        entry = dict(lock["packages"][key])
        self.assertEqual(unverified_entries(lock, directory, graph), [])
        other = lock["packages"]["node_modules/esbuild"]
        for change in (
            {"resolved": None},
            {"integrity": None},
            {"integrity": "sha1-x"},
            {"resolved": "http://registry.npmjs.org/tsx.tgz"},
            {"resolved": "https://registry.npmjs.org.example/tsx.tgz"},
            # Another package's tarball, with that tarball's own correct hash.
            {"resolved": other["resolved"], "integrity": other["integrity"]},
            # The same, with the entry renamed to match, which nothing asked for.
            {name: other[name] for name in ("resolved", "integrity", "version")}
            | {"name": "esbuild"},
            {"version": "0.0.1"},
            # A version that walks to another tarball, which the URL follows.
            {
                "version": "0/../../../esbuild/-/esbuild-0.25.0",
                "resolved": tarball_url("tsx", "0/../../../esbuild/-/esbuild-0.25.0"),
                "integrity": other["integrity"],
            },
        ):
            with self.subTest(change=change):
                changed = {**entry, **change}
                lock["packages"][key] = {
                    k: v for k, v in changed.items() if v is not None
                }
                self.assertEqual(unverified_entries(lock, directory, graph), [key])

    def test_scoped_names_and_build_metadata(self) -> None:
        self.assertEqual(
            tarball_url("@scope/pkg", "1.2.3+build.4"),
            "https://registry.npmjs.org/@scope/pkg/-/pkg-1.2.3.tgz",
        )

    def test_negative_control_a_link_outside_the_graph(self) -> None:
        lock, directory, graph = self.products()
        key = next(k for k, v in lock["packages"].items() if v.get("link"))
        for target in ("../../packages/typescript/not-in-the-graph", "/tmp", None):
            with self.subTest(target=target):
                lock["packages"][key] = {"link": True}
                if target is not None:
                    lock["packages"][key]["resolved"] = target
                self.assertEqual(unverified_entries(lock, directory, graph), [key])

    def test_negative_control_an_old_or_partial_lock_file(self) -> None:
        lock, directory, graph = self.products()
        for name, changed in {
            "version 2": {**lock, "lockfileVersion": 2},
            "no version": {"packages": lock["packages"]},
            "no packages": {"lockfileVersion": 3},
        }.items():
            with self.subTest(name):
                (problem,) = unverified_entries(changed, directory, graph)
                self.assertIn("needs lockfileVersion 3", problem)


if __name__ == "__main__":
    unittest.main()
