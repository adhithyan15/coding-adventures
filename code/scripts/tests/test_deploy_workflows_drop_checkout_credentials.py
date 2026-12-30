"""Deploy workflows must not leave a write token in the checkout.

`actions/checkout` stores the job's GITHUB_TOKEN in `.git/config` unless told
`persist-credentials: false`. The Pages deploy workflows run with
`contents: write` -- the token can push to any branch -- and between the
checkout and the publish step they run third-party build code: `npm install`
or `npm ci` of hundreds of packages, Vite, Rust build scripts. Any of it can
read `.git/config`.

None of them needs the stored token. Every one publishes through
`code/scripts/deploy_gh_pages.py` (the Forme sites through
`deploy_forme_pages.py`), which is given the token in `GH_TOKEN` and clones
`gh-pages` into its own directory. So the checkout drops it, and the
job that does hold the token runs no build:

    build job   (contents: read)   checkout -> build -> upload artifact
    deploy job  (contents: write)  checkout script -> download -> publish

This test fails when a workflow that publishes to Pages has a checkout that
keeps its credentials, or runs the publisher in a job that also runs a build
tool, so a new deploy workflow copied from an old template cannot quietly
reintroduce the exposure.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

WORKFLOWS = Path(__file__).resolve().parents[3] / ".github" / "workflows"
# The shared script, or the inline `git push` a scaffolded workflow carries.
# Any mention outside a comment counts, however the command line is wrapped.
# ``test_deploy_..._pages.py`` is the publisher's test, not the publisher.
PUBLISHER = re.compile(r"(?<!test_)deploy_(?:gh|forme)_pages\.py|HEAD:(?:refs/heads/)?gh-pages")
# What must never share a job with the publisher.
BUILD_TOOLS = re.compile(r"\b(npm|npx|yarn|pnpm|setup-node|cargo|pip|bundle exec|make)\b")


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


if __name__ == "__main__":
    unittest.main()
