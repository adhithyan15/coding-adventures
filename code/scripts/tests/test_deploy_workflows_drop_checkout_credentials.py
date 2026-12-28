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

import os
import re
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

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


def job_blocks(text: str) -> list[str]:
    """The text of each job: everything from one two-space key to the next."""
    jobs = text.split("\njobs:\n", 1)[1]
    return re.split(r"(?m)^(?=  [A-Za-z0-9_-]+:\s*$)", jobs)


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


def writer_jobs(text: str) -> dict[str, str]:
    workflow_wide = "contents: write" in mapping_at(text, "permissions", 0)
    return {
        name: job
        for name, job in jobs_of(text).items()
        if workflow_wide or "contents: write" in mapping_at(job, "permissions", 4)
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
        self.check_all(missing_rerun_check, "copy the step in, straight after the checkout")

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
                    env=env, input="", text=True, capture_output=True, check=True,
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
                    text=True, capture_output=True,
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
            ("deploy-arithmetic.yml", line, "    if: github.ref != 'refs/heads/main'\n"),
            ("deploy-arithmetic.yml", line, f"    if: {MAIN_ONLY} || always()\n"),
            ("deploy-macsyma.yml", both, "github.event_name != 'pull_request'"),
        ):
            with self.subTest(workflow=workflow, new=new):
                self.assert_caught(not_main_only, workflow, old, new, "deploy")

    def test_rerun_check(self) -> None:
        for old, new in (
            ("      - name: Refuse a stale re-run\n", "      - run: true\n      - name: x\n"),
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
# Not seen here: installs made inside a script (`npm run bootstrap` in the
# blog, root and products sites; the mosaic web build scripts).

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
    lines = {
        line.strip() for line in mapping_at(text, "concurrency", 0).splitlines()
    }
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
        if not {l.strip() for l in job_lanes[name].splitlines()}.issuperset(
            SHARED_LANE
        )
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
            ("deploy-unix-history.yml", "cancel-in-progress: false\n\n", "cancel-in-progress: true\n\n"),
            ("deploy-visicalc.yml", "      group: gh-pages-deployment", "      group: mine"),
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
                text = text.replace("{%d}" % index, render(argument))
            return text
        return context[token]

    value = either()
    if tokens:
        raise ValueError(f"left over: {tokens}")
    return value


def render(value: object) -> str:
    return "" if value is None else str(value)


def group_of(template: str, context: dict[str, object]) -> str:
    return re.sub(
        r"\$\{\{(.*?)\}\}",
        lambda found: render(evaluate(found[1], context)),
        template,
    ).lower()  # group names ignore case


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
        template = inline.strip()
        if not template:
            line = re.search(rf"(?m)^{' ' * indent}group:(.*)$", nested)
            template = line[1].strip() if line else ""
        if len(template) > 1 and template[0] == template[-1] and template[0] in "\"'":
            template = template[1:-1]
        if not template or template[0] in ">|{":
            raise ValueError(f"cannot read the group in {block!r}")
        found.append((template, {line.strip() for line in nested.splitlines()}))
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
        self.assertGreaterEqual(sum(bool(declared_groups(t)) for t in texts.values()), 40)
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
        with self.assertRaises(ValueError):
            declared_groups("concurrency:\n  group: >-\n    x\njobs:\n  a:\n")


if __name__ == "__main__":
    unittest.main()
