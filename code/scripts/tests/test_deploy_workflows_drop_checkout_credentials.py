"""Deploy workflows must not leave a write token in the checkout.

`actions/checkout` stores the job's GITHUB_TOKEN in `.git/config` unless told
`persist-credentials: false`. The Pages deploy workflows run with
`contents: write` -- the token can push to any branch -- and between the
checkout and the publish step they run third-party build code: `npm install`
or `npm ci` of hundreds of packages, Vite, Rust build scripts. Any of it can
read `.git/config`.

None of them needs the stored token. Every one publishes through
`peaceiris/actions-gh-pages` with the token passed explicitly as
`github_token`, which clones `gh-pages` into its own directory, and no step
fetches or pushes with the checkout's git. So the checkout drops it:

    checkout (persist-credentials: false)  ->  build (no token on disk)
                                           ->  peaceiris (github_token: input)

This test fails when a workflow that publishes through peaceiris has a
checkout that keeps its credentials, so a new deploy workflow copied from an
old template cannot quietly reintroduce the exposure.

Some go further and keep the write token out of the building job altogether:

    build   (contents: read)   checkout -> npm ci -> build -> upload dist/
    publish (contents: write)  download -> peaceiris        (nothing else)

The workflows listed in ``SPLIT_WORKFLOWS`` are held to that shape.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path


WORKFLOWS = Path(__file__).resolve().parents[3] / ".github" / "workflows"
PUBLISHER = re.compile(r"peaceiris/actions-gh-pages@", re.IGNORECASE)


# Any spelling GitHub accepts: quoted or not, extra spaces, any letter case
# (owner/repo names resolve case-insensitively).
CHECKOUT = re.compile(
    r"^(?P<indent>\s*)(?P<dash>-\s+)?uses:\s*[\"']?actions/checkout@", re.IGNORECASE
)
# The setting only counts inside the step's `with:` block.
WITH_DROPS_CREDENTIALS = re.compile(
    r"(?ms)^\s+with:\s*$.*?^\s+persist-credentials:\s*false\s*$"
)


SPLIT_WORKFLOWS = (
    "deploy-code39.yml",
    "deploy-crypto.yml",
    "deploy-ml-learning.yml",
    "deploy-nib-web.yml",
)

# Everything the job with the write token may use, each pinned to a commit.
PUBLISH_ACTIONS = (
    "actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333",
    "peaceiris/actions-gh-pages@84c30a85c19949d7eee79c4ff27748b70285e453",
)


def jobs_of(text: str) -> tuple[str, dict[str, str]]:
    """Split a workflow into the part above ``jobs:`` and one block per job.

    Comment lines are dropped, so that a comment can neither satisfy a rule nor
    break one.
    """
    code = "\n".join(
        line for line in text.splitlines() if not line.lstrip().startswith("#")
    )
    head, _, body = code.partition("\njobs:\n")
    pieces = re.split(r"(?m)^  ([A-Za-z0-9_-]+):[ \t]*$\n?", body)
    return head, dict(zip(pieces[1::2], pieces[2::2]))


def split_problems(text: str) -> list[str]:
    """Why ``text`` does not keep the write token away from the build."""
    head, jobs = jobs_of(text)
    problems = []
    if not re.search(r"(?m)^permissions:\n  contents: read$", head):
        problems.append("the workflow default is not `contents: read`")
    if re.search(r"\bwrite(-all)?\b", head.partition("\npermissions:")[2].split("\n\n")[0]):
        problems.append("the workflow default grants write access")
    writers = [n for n, job in jobs.items() if re.search(r":\s*write(-all)?\b", job)]
    if writers != ["publish"]:
        problems.append(f"write access belongs to `publish` alone, not {writers}")
    publish = jobs.get("publish", "")
    if not re.search(r"(?m)^    needs: build$", publish):
        problems.append("`publish` does not need `build`")
    if re.search(r"(?m)^\s*(-\s+)?run:", publish):
        problems.append("`publish` runs a command")
    used = re.findall(r"uses:\s*[\"']?([^\s\"']+)", publish)
    if tuple(used) != PUBLISH_ACTIONS:
        problems.append(f"`publish` uses {used}")
    build = jobs.get("build", "")
    if not re.search(r"(?m)^    permissions:\n      contents: read$", build):
        problems.append("`build` does not declare `contents: read`")
    if "npm install" in "".join(jobs.values()):
        problems.append("`npm install` where `npm ci` belongs")
    order = [
        build.find(step)
        for step in ("npm ci", "npm run build", "check-dist-cli.mjs dist", "actions/upload-artifact@")
    ]
    if -1 in order or order != sorted(order):
        problems.append("`build` must install, build, check, then upload")
    return problems


def workflow_files() -> list[Path]:
    return sorted([*WORKFLOWS.glob("*.yml"), *WORKFLOWS.glob("*.yaml")])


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


class DeployWorkflowsDropCheckoutCredentialsTests(unittest.TestCase):
    def test_publishing_workflows_exist(self) -> None:
        # Guards the test itself: if the publisher were renamed, every check
        # below would pass vacuously.
        publishing = [
            path
            for path in workflow_files()
            if PUBLISHER.search(path.read_text(encoding="utf-8"))
        ]
        self.assertGreaterEqual(len(publishing), 10)

    def test_checkouts_in_publishing_workflows_drop_credentials(self) -> None:
        for path in sorted(workflow_files()):
            text = path.read_text(encoding="utf-8")
            if not PUBLISHER.search(text):
                continue
            for line, step in checkout_steps(text):
                with self.subTest(workflow=path.name, line=line):
                    self.assertRegex(
                        step,
                        WITH_DROPS_CREDENTIALS,
                        f"{path.name}:{line} checks out with the write token "
                        "left in .git/config; add `persist-credentials: false`",
                    )

    def test_split_workflows_keep_the_token_out_of_the_build(self) -> None:
        for name in SPLIT_WORKFLOWS:
            with self.subTest(workflow=name):
                text = (WORKFLOWS / name).read_text(encoding="utf-8")
                self.assertEqual(split_problems(text), [])

    def test_split_rules_can_fail(self) -> None:
        # Negative controls: each edit to a good workflow must be reported.
        good = (WORKFLOWS / SPLIT_WORKFLOWS[0]).read_text(encoding="utf-8")
        edits = {
            "default": ("\npermissions:\n  contents: read\n", "\npermissions:\n  contents: write\n"),
            "build writes": ("    permissions:\n      contents: read\n", "    permissions:\n      contents: write\n"),
            "no needs": ("    needs: build\n", ""),
            "publish runs": ("          path: site\n", "          path: site\n\n      - run: npm ci\n"),
            "extra action": ("          path: site\n", "          path: site\n\n      - uses: actions/checkout@v7\n"),
            "unpinned": ("actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333", "actions/download-artifact@v8"),
            "install": ("npm ci --ignore-scripts", "npm install --ignore-scripts"),
            "no check": ("check-dist-cli.mjs dist", "true"),
        }
        for label, (old, new) in edits.items():
            with self.subTest(edit=label):
                self.assertIn(old, good)
                self.assertNotEqual(split_problems(good.replace(old, new, 1)), [])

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
