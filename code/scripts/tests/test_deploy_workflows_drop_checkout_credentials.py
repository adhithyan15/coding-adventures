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

    build   (contents: read)   checkout -> npm ci -> build -> check -> upload
    publish (contents: write)  guard -> download -> peaceiris   (nothing else)

and it runs on pushes to ``main`` or a dispatch, publishing from ``main`` only.
A re-run repeats an old commit and could overwrite a newer site, so the guard in
``publish`` and a third job, ``refuse-rerun``, fail any attempt but the first.
Both jobs have time limits.  Each workflow
queues only behind itself, as ``deploy-<app>`` (from its file name), and only
``publish`` joins the ``gh-pages-deployment`` queue, the one every other writer
of gh-pages uses.

Every workflow that publishes through peaceiris or ``actions/deploy-pages``,
whatever its file name, is held to that shape, except those still listed by
path in ``code/specs/data/deploy-split/exempt.json``. That list only shrinks: it
may not gain an entry relative to ``origin/main``, and an entry for a workflow
that no longer needs it is an error. A renamed file is a new path, so renaming
an exempt workflow fails.

The shape is an ALLOW-list. It names the keys, steps and command lines that may
appear, and reports everything else, so a new way of skipping the check or of
widening what gets published does not need its own rule first. A workflow that
needs something new changes this file in the same review.

The bytes must be printable ASCII and ``\n``, no mapping key may repeat,
``keep_files: true`` is written literally, and no ``uses:`` is a local path.

Any job besides ``build``, ``publish`` and ``refuse-rerun`` must be in
``build``'s ``needs``; run on ``ubuntu-latest``; declare ``contents: read`` or
``{}``; set ``timeout-minutes: 10``; keep ``${{`` out of every ``run:``; refer
to no ``secrets.``; use only the actions in ``OTHER_JOB_ACTIONS``; and set only
the keys in ``JOB_KEYS`` and, on its steps, ``OTHER_STEP_KEYS``.

The split rules read a real YAML parse (PyYAML, which the runner's system
``python3`` ships), so quoting and layout cannot change their meaning.
"""

from __future__ import annotations

import functools
import json
import re
import subprocess
import unittest
from collections.abc import Iterator
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
WORKFLOWS = ROOT / ".github" / "workflows"
EXEMPT_FILE = "code/specs/data/deploy-split/exempt.json"
BASE_REF = "origin/main"
PUBLISHER = re.compile(r"peaceiris/actions-gh-pages@", re.IGNORECASE)
# Either way of putting a site on Pages, as the value of a `uses:`.
PAGES_ACTION = re.compile(
    r"(?:peaceiris/actions-gh-pages|actions/deploy-pages)[/@]", re.IGNORECASE
)


# Any spelling GitHub accepts: quoted or not, extra spaces, any letter case
# (owner/repo names resolve case-insensitively).
CHECKOUT = re.compile(
    r"^(?P<indent>\s*)(?P<dash>-\s+)?uses:\s*[\"']?actions/checkout@", re.IGNORECASE
)
# The setting only counts inside the step's `with:` block.
WITH_DROPS_CREDENTIALS = re.compile(
    r"(?ms)^\s+with:\s*$.*?^\s+persist-credentials:\s*false\s*$"
)


# The only actions the two jobs may use, each pinned to a commit.
CHECKOUT_ACTION = "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1"
SETUP_NODE_ACTION = "actions/setup-node@949feb2413d6458794dcd2491c4babbbce0c15c1"
UPLOAD_ACTION = "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9"
PUBLISH_ACTIONS = (
    "actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333",
    "peaceiris/actions-gh-pages@84c30a85c19949d7eee79c4ff27748b70285e453",
)
# What a job besides `build`, `publish` and `refuse-rerun` may use: the pinned
# checkout and Node setup, and the toolchains ml-learning's validation installs.
OTHER_JOB_ACTIONS = (
    CHECKOUT_ACTION,
    SETUP_NODE_ACTION,
    "actions/setup-go@b7ad1dad31e06c5925ef5d2fc7ad053ef454303e",
    "ruby/setup-ruby@d04e0ade5751d863a3a446549819cebffb0a6973",
    "dtolnay/rust-toolchain@4360b52568e2003a75bf9bc1d59f33a8e3fc893c",
)
OTHER_STEP_KEYS = {"name", "uses", "with", "run"}
# Printable ASCII and `\n`. Parsers disagree about `\r`, U+0085, U+2028 and
# U+2029 as line breaks, so what this test reads could differ from what runs.
NOT_PLAIN = re.compile(r"[^\x20-\x7e\n]")
# The publish action gets the YAML literal `true`, not another spelling of it.
KEEP_FILES_LINE = re.compile(r" +keep_files: true")
# The only keys allowed, level by level. What is missing matters: `env`,
# `defaults`, `shell`, `if`, `continue-on-error`, `container` and
# `working-directory` can each change what a command does or whether it runs.
# PyYAML reads the `on:` key as the boolean True.
WORKFLOW_KEYS = {"name", True, "permissions", "concurrency", "jobs"}
JOB_KEYS = {"name", "needs", "runs-on", "timeout-minutes", "permissions", "steps"}
USES_STEP_KEYS = {"name", "uses", "with"}
RUN_STEP_KEYS = {"name", "run"}

# One line of an install or build step.
COMMAND = re.compile(
    r"\(cd code/(?:packages|programs)/typescript/[a-z0-9][a-z0-9-]*"
    r" && npm (?:ci(?: --omit=dev)? --ignore-scripts|run build)\)"
)
BUILD_COMMAND = re.compile(
    r"\(cd code/programs/typescript/(?P<app>[a-z0-9][a-z0-9-]*) && npm run build\)"
)
NODE_VERSION = re.compile(r"\d+(?:\.\d+){0,2}")
# A relative path of plain names: no `..`, no leading or trailing `/`.
DESTINATION = re.compile(r"[a-z0-9][a-z0-9-]*(?:/[a-z0-9][a-z0-9-]*)*")
TOKEN = "${{ secrets.GITHUB_TOKEN }}"
# `workflow_dispatch` runs on whatever ref is picked, so `publish` says which
# ref may reach the site. GitHub still requires `needs` to have succeeded.
PUBLISH_IF = "github.ref == 'refs/heads/main'"
# The one command the job with the write token runs, and its first step. "Re-run
# failed jobs" re-runs `publish` without `refuse-rerun`, so it has to refuse on
# its own. `github.run_attempt` is an integer GitHub sets, not anything a
# contributor can write, so interpolating it into the script is safe.
GUARD_STEP = {
    "run": 'if [ "${{ github.run_attempt }}" != "1" ]; then echo "::error::Deploy '
    're-runs never publish. Start a new workflow_dispatch from main instead."; '
    "exit 1; fi\n"
}
# Minutes. Without a limit a hung job holds the shared Pages queue for hours.
TIMEOUTS = {"build": 30, "publish": 10, "refuse-rerun": 1}
OTHER_JOB_TIMEOUT = 10
# `publish` skips a re-run, which alone would finish green having published
# nothing. This job, exactly, turns that into a failure with a reason.
REFUSE_RERUN = {
    "if": "github.run_attempt != 1",
    "runs-on": "ubuntu-latest",
    "timeout-minutes": 1,
    "permissions": {},
    "steps": [
        {
            "run": 'echo "::error::Deploy re-runs never publish. Start a new '
            'workflow_dispatch from main instead." && exit 1'
        }
    ],
}
# The job that writes gh-pages takes turns with every other writer of the branch
# (the group name is repository-wide, so one lock), and none of the waiting ones
# is replaced.
PUBLISH_CONCURRENCY = {
    "group": "gh-pages-deployment",
    "cancel-in-progress": False,
    "queue": "max",
}


def workflow_concurrency(path: str) -> dict:
    """The one workflow-level block allowed in the file at ``path``.

    The group is the file's own name, so no two apps can share one, and there is
    no ``queue``: a newer pending run of the same app replaces the older.
    """
    return {"group": Path(path).stem, "cancel-in-progress": False}

EXPRESSION = re.compile(r"\$\{\{(.*?)\}\}", re.DOTALL)
SECRET = re.compile(r"\bsecrets\b(?:\s*\.\s*([A-Za-z0-9_-]+))?", re.IGNORECASE)
# `npm install` and every alias npm accepts for it, after any flags.
NPM_INSTALL = re.compile(
    r"\bnpm\b[^\n;&|]*?\s"
    r"(?:install|i|in|ins|inst|insta|instal|isnt|isnta|isntal|isntall|add|it|install-test)"
    r"(?![\w-])"
)


def strings(value: object, path: tuple = ()) -> Iterator[tuple[tuple, str]]:
    """Every (path, string) in a parsed document, mapping keys included."""
    if isinstance(value, str):
        yield path, value
    elif isinstance(value, dict):
        for name, item in value.items():
            if isinstance(name, str):
                yield (*path, "<key>"), name
            yield from strings(item, (*path, name))
    elif isinstance(value, list):
        for index, item in enumerate(value):
            yield from strings(item, (*path, index))


def secret_problems(document: object) -> list[str]:
    """Any mention of ``secrets`` beyond the one the publish action needs.

    This does not parse expressions. A string holding both ``${{`` and
    ``secrets`` is reported unless it is exactly the ``GITHUB_TOKEN``
    expression handed to a step of ``publish``.
    """
    problems = []
    for path, text in strings(document):
        if path[-1:] == ("<key>",) and text == "secrets":
            problems.append("secrets are handed on with a `secrets:` key")
            continue
        lowered = text.lower()
        # `if:` is an expression with or without `${{ }}`.
        expression = "${{" in text or path[-1:] == ("if",)
        if not (expression and "secrets" in lowered):
            continue
        handed_to_publisher = (
            text == TOKEN
            and len(path) == 6
            and path[:3] == ("jobs", "publish", "steps")
            and path[4:] == ("with", "github_token")
        )
        if not handed_to_publisher:
            problems.append(f"uses a secret outside the publish step: {text.strip()}")
    return problems


def is_flow(node: yaml.Node) -> bool:
    """Whether ``node`` or anything in it is written ``{...}`` or ``[...]``."""
    if isinstance(node, yaml.MappingNode):
        children = [item for pair in node.value for item in pair]
    elif isinstance(node, yaml.SequenceNode):
        children = node.value
    else:
        return False
    return bool(node.flow_style) or any(is_flow(child) for child in children)


def publish_steps_are_flow(text: str) -> bool:
    def value_of(node: yaml.Node, name: str) -> yaml.Node | None:
        if isinstance(node, yaml.MappingNode):
            for key, value in node.value:
                if key.value == name:
                    return value
        return None

    node = yaml.compose(text, Loader=yaml.SafeLoader)
    for name in ("jobs", "publish"):
        if isinstance(node, yaml.MappingNode) and node.flow_style:
            return True
        node = value_of(node, name)
    if isinstance(node, yaml.MappingNode) and node.flow_style:
        return True
    steps = value_of(node, "steps")
    return steps is not None and is_flow(steps)


def writes(permissions: object) -> bool:
    if isinstance(permissions, dict):
        return any(str(level).strip().lower() == "write" for level in permissions.values())
    return str(permissions).strip().lower() == "write-all"


def command_lines(step: dict) -> list[str]:
    return str(step.get("run", "")).splitlines()


def key_problems(where: str, mapping: dict, allowed: set) -> list[str]:
    return [f"{where} may not set `{key}`" for key in mapping if key not in allowed]


def build_problems(build: dict) -> list[str]:
    """Why ``build`` is not: checkout, Node, installs, build, check, upload."""
    problems = key_problems("`build`", build, JOB_KEYS)
    if build.get("runs-on") != "ubuntu-latest":
        problems.append("`build` must run on `ubuntu-latest`")
    if build.get("permissions") != {"contents": "read"}:
        problems.append("`build` does not declare exactly `contents: read`")

    steps = build.get("steps") or []
    order = "`build` must install, build, check, then upload"
    if len(steps) < 6:
        return [*problems, order]
    checkout, node, *installs, compile_step, check, upload = steps

    for step, keys in [
        (checkout, USES_STEP_KEYS),
        (node, USES_STEP_KEYS),
        *((step, RUN_STEP_KEYS) for step in [*installs, compile_step, check]),
        (upload, USES_STEP_KEYS),
    ]:
        problems += key_problems("`build`", step, keys)

    if checkout.get("uses") != CHECKOUT_ACTION or checkout.get("with") != {
        "persist-credentials": False
    }:
        problems.append("`build` must start with the pinned, credential-free checkout")
    version = node.get("with") or {}
    if (
        node.get("uses") != SETUP_NODE_ACTION
        or set(version) != {"node-version"}
        or not NODE_VERSION.fullmatch(str(version["node-version"]))
    ):
        problems.append("the second step must be the pinned Node setup, with a version")

    installed = []
    for step in installs:
        lines = command_lines(step)
        installed += lines
        if not str(step.get("name", "")).startswith("Install") or not lines:
            problems.append("every step between Node setup and build is an `Install` step")
        for line in lines:
            if not COMMAND.fullmatch(line):
                problems.append(f"not an allowed install command: {line!r}")

    built = command_lines(compile_step)
    match = BUILD_COMMAND.fullmatch(built[0]) if len(built) == 1 else None
    if match is None:
        return [*problems, order]
    app = f"code/programs/typescript/{match['app']}"
    if f"(cd {app} && npm ci --ignore-scripts)" not in installed:
        problems.append(f"{app} is built without being installed")

    expected = [
        f"cd {app}",
        "node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist",
    ]
    if command_lines(check) != expected:
        problems.append(f"the check step must be exactly {expected}")
    if upload.get("uses") != UPLOAD_ACTION or upload.get("with") != {
        "name": "site",
        "path": f"{app}/dist",
        "include-hidden-files": True,
        "if-no-files-found": "error",
        "retention-days": 1,
    }:
        problems.append(f"the upload must be pinned and take exactly {app}/dist")
    return problems


def trigger_problems(triggers: object) -> list[str]:
    """Why ``on:`` is not: pushes to main, and a dispatch with no inputs."""
    if not isinstance(triggers, dict) or not triggers:
        return ["`on:` must be a mapping of `push` and `workflow_dispatch`"]
    problems = [
        f"`on:` may not use `{event}`"
        for event in triggers
        if event not in ("push", "workflow_dispatch")
    ]
    if "push" in triggers:
        push = triggers["push"] or {}
        if push.get("branches") != ["main"] or set(push) - {"branches", "paths"}:
            problems.append("`push` takes `branches: [main]` and `paths` only")
    if triggers.get("workflow_dispatch") not in (None, {}):
        problems.append("`workflow_dispatch` takes no inputs")
    return problems


def publish_problems(publish: dict) -> list[str]:
    """Why ``publish`` is not: refuse a re-run, download, hand to peaceiris."""
    problems = key_problems("`publish`", publish, JOB_KEYS | {"if", "concurrency"})
    if not exactly(publish.get("concurrency"), PUBLISH_CONCURRENCY):
        problems.append(f"`publish` must set `concurrency` to {PUBLISH_CONCURRENCY}")
    if publish.get("if") != PUBLISH_IF:
        problems.append(f"`publish` must have exactly `if: {PUBLISH_IF}`")
    if publish.get("needs") not in ("build", ["build"]):
        problems.append("`publish` does not need `build` alone")
    if publish.get("runs-on") != "ubuntu-latest":
        problems.append("`publish` must run on `ubuntu-latest`")
    if publish.get("permissions") != {"contents": "write"}:
        problems.append("`publish` permissions are not exactly `contents: write`")
    steps = publish.get("steps") or []
    if steps[:1] != [GUARD_STEP]:
        problems.append("`publish` must start with the re-run guard, exactly GUARD_STEP")
    steps = steps[1:]
    for step in steps:
        problems += key_problems("a `publish` step", step, USES_STEP_KEYS)
    used = tuple(str(step.get("uses")) for step in steps)
    if used != PUBLISH_ACTIONS:
        return [*problems, f"`publish` uses {list(used)}"]

    download, deploy = (step.get("with") or {} for step in steps)
    if download != {"name": "site", "path": "site"}:
        problems.append("the download takes exactly `name` and `path`, both `site`")
    if set(deploy) != {"github_token", "publish_dir", "destination_dir", "keep_files"}:
        problems.append(f"the publish action may not take {sorted(deploy)}")
    if deploy.get("github_token") != TOKEN:
        problems.append("the publish action takes the job's `GITHUB_TOKEN`")
    if deploy.get("publish_dir") != "site":
        problems.append("`publish_dir` must be `site`")
    if not DESTINATION.fullmatch(str(deploy.get("destination_dir", ""))):
        problems.append("`destination_dir` must be a plain relative name")
    if deploy.get("keep_files") is not True:
        problems.append("`keep_files` must be true")
    return problems


class UniqueKeyLoader(yaml.SafeLoader):
    """``SafeLoader``, except that a repeated mapping key is an error.

    PyYAML keeps the last of two equal keys in silence, and reads ``yes:`` and
    ``on:`` as the same key, so a second block could stand in for the triggers
    that GitHub reads.
    """

    def construct_mapping(self, node: yaml.MappingNode, deep: bool = False) -> dict:
        seen = set()
        for key_node, _ in node.value:
            key = self.construct_object(key_node, deep=True)
            if key in seen:
                raise yaml.constructor.ConstructorError(
                    None, None, f"duplicate key {key!r}", key_node.start_mark
                )
            seen.add(key)
        return super().construct_mapping(node, deep)


def _yaml_12_bool(loader: UniqueKeyLoader, node: yaml.ScalarNode) -> object:
    """``off`` and ``no`` are words to GitHub (YAML 1.2), not ``False``.

    ``on`` and ``yes`` are left alone: PyYAML reads them as ``True``, which the
    ``on:`` key and the repeated-key check below rely on.  Neither can pass for
    ``False``.
    """
    if node.value.lower() in ("off", "no"):
        return node.value
    return loader.construct_yaml_bool(node)


UniqueKeyLoader.add_constructor("tag:yaml.org,2002:bool", _yaml_12_bool)


def exactly(actual: object, expected: dict) -> bool:
    """Equal *and* of the same types: Python says ``0 == False``, GitHub not."""
    return actual == expected and all(
        type(actual[key]) is type(value) for key, value in expected.items()
    )


# The one lock of the gh-pages branch.  Group names ignore case.
LOCK = "gh-pages-deployment"


def lock_problems(file_name: str, document: dict) -> list[str]:
    """Why a workflow's concurrency blocks could upset other workflows.

    Holding the lock without ``queue: max``, or cancelling what runs, would
    drop another app's publish; borrowing another app's ``deploy-`` group
    would do the same to that app.
    """
    blocks = [("the workflow", document.get("concurrency"))]
    blocks += [
        (f"`{name}`", job.get("concurrency"))
        for name, job in (document.get("jobs") or {}).items()
    ]
    stem = Path(file_name).stem
    problems = []
    for where, block in blocks:
        if block is None:
            continue
        if not isinstance(block, dict):
            block = {"group": block}
        group = str(block.get("group", "")).lower()
        if group == LOCK:
            if block.get("queue") != "max":
                problems.append(f"{where} takes `{LOCK}` without `queue: max`")
            if block.get("cancel-in-progress") is not False:
                problems.append(
                    f"{where} takes `{LOCK}` without `cancel-in-progress: false`"
                )
        own = stem.startswith("deploy-") and (
            group == stem or group.startswith(stem + "-${{")
        )
        if group.startswith("deploy-") and not own:
            problems.append(f"{where} uses `{group}`, another workflow's group")
    return problems


def other_job_problems(name: str, job: dict) -> list[str]:
    """Why a job besides the three is not a small, read-only one."""
    problems = key_problems(f"`{name}`", job, JOB_KEYS)
    if job.get("runs-on") != "ubuntu-latest":
        problems.append(f"`{name}` must run on `ubuntu-latest`")
    if job.get("permissions") not in ({"contents": "read"}, {}):
        problems.append(f"`{name}` must declare `contents: read` or no permissions")
    for step in job.get("steps") or []:
        problems += key_problems(f"a `{name}` step", step, OTHER_STEP_KEYS)
        if "${{" in str(step.get("run", "")):
            problems.append(f"`{name}` may not interpolate into `run:`")
        if "uses" in step and step["uses"] not in OTHER_JOB_ACTIONS:
            problems.append(f"`{name}` may not use `{step['uses']}`")
    if any("secrets." in text.lower() for _, text in strings(job)):
        problems.append(f"`{name}` may not refer to `secrets.`")
    return problems


def split_problems(text: str, workflow_path: str) -> list[str]:
    """Why ``text`` does not keep the write token away from the build."""
    odd = NOT_PLAIN.search(text)
    if odd:
        line = text.count("\n", 0, odd.start()) + 1
        return [f"line {line} is not plain ASCII: {odd[0]!r}"]
    try:
        document = yaml.load(text, Loader=UniqueKeyLoader)
    except yaml.YAMLError as error:
        return [f"does not load: {error}"]
    jobs = document.get("jobs") or {}
    problems = secret_problems(document)
    for path, value in strings(document):
        if path[-1:] == ("uses",) and value.startswith("."):
            problems.append(f"a local action or workflow may not be used: {value}")
    kept = [
        line
        for line in text.split("\n")
        if "keep_files" in line and not line.lstrip().startswith("#")
    ]
    if len(kept) != 1 or not KEEP_FILES_LINE.fullmatch(kept[0]):
        problems.append("`keep_files: true` must be written literally, once")
    for name, job in jobs.items():
        if name not in TIMEOUTS:
            problems += other_job_problems(name, job)
    problems += key_problems("the workflow", document, WORKFLOW_KEYS)
    problems += trigger_problems(document.get(True))
    expected = workflow_concurrency(workflow_path)
    if not exactly(document.get("concurrency"), expected):
        problems.append(f"`concurrency` must be exactly {expected}")
    for name, job in jobs.items():
        minutes = TIMEOUTS.get(name, OTHER_JOB_TIMEOUT)
        if job.get("timeout-minutes") != minutes:
            problems.append(f"`{name}` must set `timeout-minutes: {minutes}`")

    if document.get("permissions") != {"contents": "read"}:
        problems.append("the workflow default is not exactly `contents: read`")
    writers = [n for n, job in jobs.items() if writes(job.get("permissions", {}))]
    if writers != ["publish"]:
        problems.append(f"write access belongs to `publish` alone, not {writers}")

    build = jobs.get("build") or {}
    problems += build_problems(build)
    problems += publish_problems(jobs.get("publish") or {})
    if jobs.get("refuse-rerun") != REFUSE_RERUN:
        problems.append("`refuse-rerun` must be present, exactly as REFUSE_RERUN")
    if publish_steps_are_flow(text):
        problems.append("`publish` must be written in block style")

    # Another job may only run before `build`, never beside or after it, where
    # it could replace the artifact that `publish` downloads.
    needs = build.get("needs") or []
    needs = {needs} if isinstance(needs, str) else set(needs)
    # `refuse-rerun` is skipped on a first attempt, so `build` must not need it.
    if needs != set(jobs) - {"build", "publish", "refuse-rerun"}:
        problems.append("`build` must need every other job but `publish` and `refuse-rerun`")

    for name, job in jobs.items():
        for step in [job, *(job.get("steps") or [])]:
            run = str(step.get("run", "")).replace("\\\n", " ")
            if NPM_INSTALL.search(run):
                problems.append(f"`{name}` uses `npm install` where `npm ci` belongs")
    return problems


# A call to a reusable workflow that sits beside this one. Its file is scanned
# like any other, so whatever it publishes is seen there.
SIBLING_WORKFLOW = re.compile(r"\./\.github/workflows/[A-Za-z0-9_-]+\.ya?ml")


def is_covered(text: str) -> bool:
    """Whether a workflow is held to the split shape (or must be listed).

    It is if it uses a Pages action, or anything local (``./``), which could
    publish where this test does not look. The one exception is a job that
    calls a workflow in ``.github/workflows``. Loads with
    ``UniqueKeyLoader``: a parser that drops one of two equal keys (``yes:``
    and ``on:`` as job ids, say) could drop the job that publishes.
    """
    for path, value in strings(yaml.load(text, Loader=UniqueKeyLoader)):
        if path[-1:] != ("uses",):
            continue
        if PAGES_ACTION.match(value):
            return True
        calls_sibling = (
            len(path) == 3
            and path[0] == "jobs"
            and SIBLING_WORKFLOW.fullmatch(value) is not None
        )
        if value.startswith(".") and not calls_sibling:
            return True
    return False


def covered(workflows: dict[str, str]) -> dict[str, str]:
    """The covered ones of ``workflows`` (path -> text); all of them must load."""
    found = {}
    for path, text in workflows.items():
        try:
            if is_covered(text):
                found[path] = text
        except yaml.YAMLError as error:
            raise AssertionError(f"{path} does not load: {error}") from error
    return found


@functools.cache
def publishing_workflows() -> dict[str, str]:
    """Every covered workflow in the repository: path -> text."""
    return covered(
        {
            # Bytes, so that `\r` reaches the ASCII check untranslated.
            path.relative_to(ROOT).as_posix(): path.read_bytes().decode("utf-8")
            for path in workflow_files()
        }
    )


def parse_exempt(text: str) -> list[str]:
    data = json.loads(text)
    entries = data["entries"]
    if data["schema"] != 1 or entries != sorted(set(entries)):
        raise ValueError(f"{EXEMPT_FILE}: schema 1 with sorted, unique entries")
    return entries


def base_exempt(ref: str) -> list[str] | None:
    """The list at ``ref``, or ``None`` if the file is not there yet.

    An unknown ref raises, so the growth check cannot silently switch off.
    """

    def git(*args: str) -> str:
        return subprocess.run(
            ["git", *args], cwd=ROOT, check=True, capture_output=True, text=True
        ).stdout

    sha = git("rev-parse", "--verify", f"{ref}^{{commit}}").strip()
    if not git("ls-tree", "--name-only", sha, "--", EXEMPT_FILE).strip():
        return None
    return parse_exempt(git("show", f"{sha}:{EXEMPT_FILE}"))


def exemption_problems(
    exempt: list[str], base: list[str] | None, workflows: dict[str, str]
) -> list[str]:
    problems = []
    for name, text in workflows.items():
        found = split_problems(text, name)
        if name not in exempt:
            problems += [f"{name}: {problem}" for problem in found]
        elif not found:
            problems.append(f"{name}: is split now; remove it from {EXEMPT_FILE}")
    for name in exempt:
        if name not in workflows:
            problems.append(f"{name}: no such publishing workflow; remove the entry")
    if base is not None:
        for name in sorted(set(exempt) - set(base)):
            problems.append(f"{name}: the exemption list may only shrink")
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


CODE39 = ".github/workflows/deploy-code39.yml"
SPLIT = (
    "arithmetic",
    "code39",
    "crypto",
    "electronics-visualizers",
    "eniac",
    "logic-gates",
    "ml-learning",
    "nib-web",
    "transistors",
)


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

    def test_deploy_workflows_are_split_or_listed(self) -> None:
        exempt = parse_exempt((ROOT / EXEMPT_FILE).read_text(encoding="utf-8"))
        workflows = publishing_workflows()
        self.assertGreaterEqual(len(workflows), 10)
        self.assertEqual(exemption_problems(exempt, base_exempt(BASE_REF), workflows), [])

    def test_the_split_workflows_are_not_exempt(self) -> None:
        workflows = publishing_workflows()
        for name in SPLIT:
            with self.subTest(workflow=name):
                path = f".github/workflows/deploy-{name}.yml"
                self.assertEqual(split_problems(workflows[path], path), [])

    def test_exemption_list_rules_can_fail(self) -> None:
        good = publishing_workflows()[CODE39]
        bad = good.replace("    needs: build\n", "")
        self.assertEqual(exemption_problems(["a.yml"], ["a.yml"], {"a.yml": bad}), [])
        cases = {
            "unlisted": ([], None, {"a.yml": bad}),
            "stale: now split": ([CODE39], None, {CODE39: good}),
            "stale: gone": (["a.yml"], None, {}),
            "grown": (["a.yml"], [], {"a.yml": bad}),
        }
        for label, (exempt, base, workflows) in cases.items():
            with self.subTest(case=label):
                self.assertNotEqual(exemption_problems(exempt, base, workflows), [])

    def test_an_unknown_base_ref_is_an_error(self) -> None:
        with self.assertRaises(subprocess.CalledProcessError):
            base_exempt("origin/no-such-branch-for-this-test")

    # Negative controls: each edit to a good workflow must be reported, and
    # for the stated reason.
    def assert_reported(self, reason: str, old: str, new: str) -> None:
        good = publishing_workflows()[CODE39]
        self.assertEqual(split_problems(good, CODE39), [])
        self.assertIn(old, good)
        problems = split_problems(good.replace(old, new, 1), CODE39)
        self.assertTrue(any(reason in p for p in problems), f"{new!r}: {problems}")

    def test_reports_a_writable_default(self) -> None:
        self.assert_reported(
            "workflow default",
            "\npermissions:\n  contents: read\n",
            "\npermissions:\n  contents: write\n",
        )

    def test_reports_quoted_write_on_a_job_other_than_publish(self) -> None:
        for quoted in ("'write'", '"write"'):
            with self.subTest(value=quoted):
                self.assert_reported(
                    "alone",
                    "    permissions:\n      contents: read\n",
                    f"    permissions:\n      contents: {quoted}\n",
                )
                self.assert_reported(
                    "alone",
                    "jobs:\n",
                    f"jobs:\n  extra:\n    permissions:\n      contents: {quoted}\n    steps: []\n",
                )

    def test_reports_flow_style_publish_steps(self) -> None:
        self.assert_reported(
            "block style",
            "        with:\n          name: site\n          path: site\n",
            "        with: {name: site, path: site}\n",
        )
        good = publishing_workflows()[CODE39]
        head, _, _ = good.partition("\n  publish:\n")
        flow = (
            head + "\n  publish:\n    needs: build\n    runs-on: ubuntu-latest\n"
            f"    if: {PUBLISH_IF}\n"
            "    timeout-minutes: 10\n"
            "    permissions:\n      contents: write\n"
            f"    steps: [{json.dumps(GUARD_STEP)}, {{uses: '{PUBLISH_ACTIONS[0]}', with: {{name: site, path: site}}}},"
            f" {{uses: '{PUBLISH_ACTIONS[1]}', with: {{github_token: '{TOKEN}',"
            " publish_dir: site, destination_dir: code39, keep_files: true}}]\n"
        )
        self.assertEqual(
            split_problems(flow, CODE39),
            [
                # Flow style has no line that reads `keep_files: true`.
                "`keep_files: true` must be written literally, once",
                f"`publish` must set `concurrency` to {PUBLISH_CONCURRENCY}",
                "`publish` must be written in block style",
            ],
        )

    def test_reports_npm_install_and_its_aliases(self) -> None:
        for command in ("npm i", "npm install", "npm --prefix x install", "npm add", "npm it"):
            with self.subTest(command=command):
                self.assert_reported("npm install", "npm ci --ignore-scripts", command)

    def test_reports_any_other_secret(self) -> None:
        for expression in (
            "${{ secrets.DEPLOY_KEY }}",
            "${{ secrets['GITHUB_TOKEN'] }}",
            "${{ toJSON(secrets) }}",
        ):
            with self.subTest(expression=expression):
                self.assert_reported("secret", "${{ secrets.GITHUB_TOKEN }}", expression)
        self.assert_reported("secrets are handed on", "  publish:\n", "  other:\n    uses: ./x.yml\n    secrets: inherit\n  publish:\n")

    def test_reports_continue_on_error_or_if_in_build(self) -> None:
        check = "      - name: Check the built output\n"
        self.assert_reported("continue-on-error", check, check + "        continue-on-error: true\n")
        self.assert_reported("`build` may not set `if`", check, check + "        if: false\n")

    def test_reports_a_publish_that_is_not_limited_to_main(self) -> None:
        line = f"    if: {PUBLISH_IF}\n"
        for label, new in (
            ("missing", ""),
            ("first attempt, any ref", "    if: github.run_attempt == 1\n"),
            ("attempt clause", f"    if: {PUBLISH_IF} && github.run_attempt == 1\n"),
            ("always", "    if: always()\n"),
            ("widened", f"    if: {PUBLISH_IF} || always()\n"),
            ("other branch", "    if: github.ref == 'refs/heads/dev'\n"),
        ):
            with self.subTest(case=label):
                self.assert_reported("must have exactly `if:", line, new)

    def test_reports_other_triggers(self) -> None:
        dispatch = "  workflow_dispatch:\n"
        for event in ("pull_request", "pull_request_target", "workflow_run"):
            with self.subTest(event=event):
                self.assert_reported(
                    f"may not use `{event}`",
                    dispatch,
                    f"{dispatch}  {event}:\n    branches: [main]\n",
                )
        branches = "    branches: [main]\n"
        for label, new in (
            ("another branch", "    branches: [dev]\n"),
            ("one more branch", "    branches: [main, dev]\n"),
            ("ignore list", "    branches-ignore: [dev]\n"),
            ("both lists", branches + "    branches-ignore: [dev]\n"),
            ("tags", branches + "    tags: ['*']\n"),
        ):
            with self.subTest(case=label):
                self.assert_reported("`push` takes", branches, new)
        self.assert_reported(
            "takes no inputs", dispatch, dispatch + "    inputs:\n      ref: {}\n"
        )

    def test_reports_a_missing_or_different_time_limit(self) -> None:
        for job, minutes in (("build", 30), ("publish", 10)):
            limit = f"    timeout-minutes: {minutes}\n"
            for new in ("", "    timeout-minutes: 360\n"):
                with self.subTest(job=job, new=new):
                    self.assert_reported(f"`{job}` must set `timeout-minutes", limit, new)
        path = ".github/workflows/deploy-ml-learning.yml"
        good = publishing_workflows()[path]
        limit = "    timeout-minutes: 10\n"
        problems = split_problems(good.replace(limit, "", 1), path)
        self.assertIn(
            "`validate-language-consumers` must set `timeout-minutes: 10`", problems
        )

    def test_reports_a_missing_or_different_concurrency(self) -> None:
        block = "concurrency:\n  group: deploy-code39\n  cancel-in-progress: false\n"
        for label, new in (
            ("missing", ""),
            ("the old shared group", block.replace("deploy-code39", "gh-pages-deployment")),
            ("another app's group", block.replace("deploy-code39", "deploy-crypto")),
            ("per ref", block.replace("deploy-code39", "deploy-code39-${{ github.ref }}")),
            ("cancels", block.replace("false", "true")),
            ("queued", block + "  queue: max\n"),
        ):
            with self.subTest(case=label):
                self.assert_reported("`concurrency` must be exactly", block, new)

    def test_the_group_name_follows_the_file_name(self) -> None:
        good = publishing_workflows()[CODE39]
        renamed = ".github/workflows/deploy-other.yml"
        self.assertIn(
            "`concurrency` must be exactly",
            " ".join(split_problems(good, renamed)),
        )

    def test_reports_a_missing_or_different_publish_queue(self) -> None:
        block = (
            "    concurrency:\n      group: gh-pages-deployment\n"
            "      cancel-in-progress: false\n      queue: max\n"
        )
        for label, new in (
            ("missing", ""),
            ("own group", block.replace("gh-pages-deployment", "mine")),
            ("a second lock", block.replace("gh-pages-deployment", "gh-pages-publish")),
            ("cancels", block.replace("false", "true")),
            ("replaces", block.replace("      queue: max\n", "")),
        ):
            with self.subTest(case=label):
                self.assert_reported("`publish` must set `concurrency`", block, new)

    def test_cancel_in_progress_must_be_the_boolean_false(self) -> None:
        workflow = "concurrency:\n  group: deploy-code39\n  cancel-in-progress: false\n"
        publish = (
            "      group: gh-pages-deployment\n      cancel-in-progress: false\n"
        )
        for value in ("0", "off", "no", "'false'", "null"):
            for block, reason in (
                (workflow, "`concurrency` must be exactly"),
                (publish, "`publish` must set `concurrency`"),
            ):
                with self.subTest(value=value, reason=reason):
                    self.assert_reported(
                        reason, block, block.replace("false", value))

    def test_every_workflow_respects_the_shared_lock(self) -> None:
        holders = 0
        for path in workflow_files():
            text = path.read_text(encoding="utf-8")
            holders += LOCK in text
            with self.subTest(workflow=path.name):
                document = yaml.load(text, Loader=UniqueKeyLoader)
                self.assertEqual(lock_problems(path.name, document), [])
        # Guards the test itself against passing over nothing.
        self.assertGreaterEqual(holders, 10)

    def test_the_lock_rule_notices_a_bad_writer(self) -> None:
        good = {"group": "GH-Pages-Deployment", "cancel-in-progress": False,
                "queue": "max"}
        unqueued = {k: v for k, v in good.items() if k != "queue"}
        cases = (
            ("without `queue: max`", {"concurrency": unqueued}),
            ("without `queue: max`", {"jobs": {"w": {"concurrency": unqueued}}}),
            ("without `queue: max`", {"concurrency": "gh-pages-deployment"}),
            ("cancel-in-progress", {"concurrency": {**good, "cancel-in-progress": True}}),
            ("cancel-in-progress", {"concurrency": {**good, "cancel-in-progress": 0}}),
            ("another workflow's", {"concurrency": {"group": "deploy-code39"}}),
            ("another workflow's", {"jobs": {"w": {"concurrency": "Deploy-x"}}}),
        )
        for reason, document in cases:
            with self.subTest(document=document):
                problems = " ".join(lock_problems("retire.yml", document))
                self.assertIn(reason, problems)
        self.assertEqual(lock_problems("retire.yml", {"concurrency": good}), [])
        own = {"concurrency": "deploy-docs-${{ github.ref }}"}
        self.assertEqual(lock_problems("deploy-docs.yml", own), [])
        self.assertNotEqual(lock_problems("deploy-blog.yml", own), [])

    def test_reports_concurrency_on_any_other_job(self) -> None:
        self.assert_reported(
            "may not set `concurrency`",
            "  build:\n",
            "  build:\n    concurrency: gh-pages-deployment\n",
        )

    def test_reports_a_missing_or_altered_rerun_refusal(self) -> None:
        good = publishing_workflows()[CODE39]
        head, _, tail = good.partition("  refuse-rerun:\n")
        job, _, rest = tail.partition("\n  build:\n")
        without = head + "  build:\n" + rest
        self.assertIn("`refuse-rerun` must be present", " ".join(split_problems(without, CODE39)))
        self.assertIn("exit 1", job)
        for label, old, new in (
            ("another if", "if: github.run_attempt != 1", "if: github.run_attempt > 2"),
            ("no exit 1", " && exit 1\n", "\n"),
            ("swallowed", " && exit 1\n", " && exit 1 || true\n"),
            ("permissions", "permissions: {}", "permissions: {contents: read}"),
            ("write", "permissions: {}", "permissions: write-all"),
            ("longer", "timeout-minutes: 1\n", "timeout-minutes: 5\n"),
            (
                "an action",
                "    steps:\n",
                "    steps:\n      - uses: actions/checkout@v7\n",
            ),
            ("may fail", "    steps:\n", "    continue-on-error: true\n    steps:\n"),
        ):
            with self.subTest(case=label):
                self.assert_reported("`refuse-rerun` must be present", old, new)
        # Needing it would skip `build`, and so the deploy, on a first attempt.
        self.assert_reported(
            "`build` must need every other job",
            "  build:\n",
            "  build:\n    needs: refuse-rerun\n",
        )

    def test_reports_a_missing_moved_or_altered_publish_guard(self) -> None:
        reason = "must start with the re-run guard"
        good = publishing_workflows()[CODE39]
        head, _, publish = good.partition("\n  publish:\n")
        start = publish.index("      - run: |\n")
        end = publish.index("      - name: Download the built site\n")
        guard = publish[start:end]
        without = publish[:start] + publish[end:]
        for label, steps in (
            ("missing", without),
            ("after peaceiris", without.rstrip("\n") + "\n\n" + guard),
        ):
            with self.subTest(case=label):
                problems = split_problems(f"{head}\n  publish:\n{steps}", CODE39)
                self.assertTrue(any(reason in p for p in problems), problems)
        line = guard.splitlines()[1].strip()
        for label, old, new in (
            ("no exit 1", "exit 1; fi", "fi"),
            ("swallowed", "exit 1; fi", "exit 1; fi || true"),
            ("comparison", '!= "1" ]', '== "1" ]'),
            ("later attempts", '!= "1" ]', '!= "2" ]'),
        ):
            with self.subTest(case=label):
                self.assertIn(old, line)
                self.assert_reported(reason, line, line.replace(old, new))
        for extra in ("env: {A: b}", "shell: bash {0}", "continue-on-error: true", "if: false"):
            with self.subTest(key=extra):
                self.assert_reported(
                    reason, "      - run: |\n          if [", 
                    f"      - {extra}\n        run: |\n          if [",
                )

    def test_reports_bytes_that_are_not_plain_ascii(self) -> None:
        anchor = "permissions:\n  contents: read\n"
        for character in ("\r", "\x85", "\u2028", "\u2029", "\t", "\u2014"):
            with self.subTest(character=repr(character)):
                self.assert_reported(
                    "not plain ASCII", anchor, f"# a{character}comment\n{anchor}"
                )

    def test_reports_a_repeated_key(self) -> None:
        # `yes` and `on` are one key to PyYAML: the second would replace the
        # triggers GitHub actually reads with ones that pass.
        self.assert_reported(
            "duplicate key",
            "\npermissions:\n",
            "\nyes:\n  workflow_dispatch:\n\npermissions:\n",
        )
        self.assert_reported(
            "duplicate key",
            "    needs: build\n",
            "    needs: build\n    needs: build\n",
        )

    def test_reports_an_extra_job_that_is_not_small_and_read_only(self) -> None:
        good = publishing_workflows()[".github/workflows/deploy-ml-learning.yml"]
        head, _, tail = good.partition("\n  validate-language-consumers:\n")
        job, _, rest = tail.partition("\n  build:\n")
        step = "        run: python3 code/scripts/validate_reference_fixture_catalog.py\n"
        go = "actions/setup-go@b7ad1dad31e06c5925ef5d2fc7ad053ef454303e"
        for reason, old, new in (
            ("must run on", "runs-on: ubuntu-latest", "runs-on: self-hosted"),
            ("or no permissions", "contents: read", "issues: read"),
            ("timeout-minutes: 10", "timeout-minutes: 10", "timeout-minutes: 60"),
            ("may not interpolate", step, step.replace("\n", " ${{ github.ref }}\n")),
            ("refer to `secrets.`", "go-version: \"1.23.12\"", "go-version: secrets.X"),
            ("may not use `actions/setup-go@v7`", go, "actions/setup-go@v7"),
            ("may not set `env`", "    steps:\n", "    env: {A: b}\n    steps:\n"),
            ("may not set `shell`", step, step + "        shell: bash {0}\n"),
            ("local action", go, "./.github/actions/x"),
        ):
            with self.subTest(reason=reason):
                self.assertIn(old, job)
                problems = split_problems(
                    f"{head}\n  validate-language-consumers:\n"
                    f"{job.replace(old, new, 1)}\n  build:\n{rest}",
                    ".github/workflows/deploy-ml-learning.yml",
                )
                self.assertTrue(any(reason in p for p in problems), problems)

    def test_reports_keep_files_not_written_literally(self) -> None:
        line = "keep_files: true\n"
        for new in ("keep_files: True\n", "keep_files: yes\n", "keep_files: false\n",
                    '"keep_files": true\n', 'keep_files: !!bool "true"\n'):
            with self.subTest(new=new):
                self.assert_reported("written literally", line, new)

    def test_reports_a_local_action(self) -> None:
        for local in ("./.github/actions/build", "../elsewhere"):
            with self.subTest(uses=local):
                self.assert_reported("local action", PUBLISH_ACTIONS[0], local)

    def test_reports_any_other_install_flag(self) -> None:
        for command in ("npm ci --omit=optional --ignore-scripts", "npm ci"):
            with self.subTest(command=command):
                self.assert_reported(
                    "not an allowed install command", "npm ci --ignore-scripts", command
                )

    def test_reports_extra_download_keys(self) -> None:
        for extra in ("run-id: 1", "github-token: x", "repository: a/b"):
            with self.subTest(key=extra):
                self.assert_reported(
                    "exactly `name` and `path`",
                    "          path: site\n",
                    f"          path: site\n          {extra}\n",
                )
        self.assert_reported("exactly `name` and `path`", "          name: site\n          path: site\n", "          path: site\n")

    def test_reports_anything_run_or_added_in_publish(self) -> None:
        anchor = "          path: site\n"
        for second in ("npm ci", "true"):
            self.assert_reported(
                "may not set `run`", anchor, anchor + f"\n      - run: {second}\n"
            )
        self.assert_reported("`publish` uses", anchor, anchor + "\n      - uses: actions/checkout@v7\n")
        self.assert_reported("`publish` uses", PUBLISH_ACTIONS[0], "actions/download-artifact@v8")

    def test_reports_a_missing_dependency_or_check(self) -> None:
        self.assert_reported("does not need", "    needs: build\n", "")
        self.assert_reported("check step must be exactly", "check-dist-cli.mjs dist", "true")

    def test_reports_a_check_whose_failure_is_swallowed(self) -> None:
        self.assert_reported(
            "check step must be exactly",
            "check-dist-cli.mjs dist\n",
            "check-dist-cli.mjs dist || true\n",
        )

    def test_reports_a_check_that_is_only_echoed(self) -> None:
        self.assert_reported(
            "check step must be exactly",
            "          node ../../../packages/typescript/vite-plugin-lattice/",
            "          echo node ../../../packages/typescript/vite-plugin-lattice/",
        )

    def test_reports_a_shell_that_does_not_stop_on_errors(self) -> None:
        check = "      - name: Check the built output\n"
        self.assert_reported(
            "may not set `shell`", check, check + "        shell: bash {0}\n"
        )
        self.assert_reported(
            "may not set `defaults`",
            "\njobs:\n",
            "\ndefaults:\n  run:\n    shell: bash {0}\n\njobs:\n",
        )
        self.assert_reported(
            "may not set `defaults`",
            "  build:\n",
            "  build:\n    defaults: {run: {shell: 'bash {0}'}}\n",
        )

    def test_reports_an_upload_of_more_than_dist(self) -> None:
        self.assert_reported(
            "upload must be pinned",
            "path: code/programs/typescript/code39-visualizer/dist\n",
            "path: .\n",
        )

    def test_reports_extra_publish_inputs(self) -> None:
        keep = "          keep_files: true\n"
        self.assert_reported(
            "may not take", keep, keep + "          publish_branch: main\n"
        )
        for escape in ("../x", "/x", "a/../b", "."):
            with self.subTest(destination=escape):
                self.assert_reported(
                    "plain relative name",
                    "destination_dir: code39\n",
                    f"destination_dir: {escape}\n",
                )

    def test_reports_a_secret_hidden_behind_braces(self) -> None:
        hidden = "${{ format('}}{0}', secrets.PAT) }}"
        anchor = '          node-version: "20.20.2"\n'
        self.assert_reported(
            "outside the publish step", anchor, anchor + f'          token: "{hidden}"\n'
        )
        self.assert_reported(
            "outside the publish step",
            "  build:\n",
            f'  other:\n    env:\n      A: "{hidden}"\n  build:\n',
        )

    def test_reports_a_job_that_could_run_beside_build(self) -> None:
        self.assert_reported(
            "`build` must need every other job",
            "  publish:\n",
            "  extra:\n    runs-on: ubuntu-latest\n    steps: []\n  publish:\n",
        )

    def test_renaming_an_exempt_workflow_does_not_escape(self) -> None:
        unsplit = publishing_workflows()[CODE39].replace("    needs: build\n", "")
        old, new = ".github/workflows/a.yml", ".github/workflows/b.yaml"
        # Renamed with the list left alone: the new path is not listed.
        self.assertNotEqual(exemption_problems([old], [old], {new: unsplit}), [])
        # Renamed with the list following it: the list has grown.
        self.assertEqual(
            exemption_problems([new], [old], {new: unsplit}),
            [f"{new}: the exemption list may only shrink"],
        )

    def test_both_pages_actions_are_found_under_any_name(self) -> None:
        for action in ("Peaceiris/actions-gh-pages@v4", "actions/deploy-pages@v4"):
            with self.subTest(action=action):
                text = f"jobs:\n  x:\n    steps:\n      - uses: '{action}'\n"
                self.assertTrue(is_covered(text))
        self.assertFalse(is_covered("jobs:\n  x:\n    steps: []\n"))

    def test_a_local_action_or_workflow_is_covered(self) -> None:
        for text in (
            "jobs:\n  x:\n    steps:\n      - uses: ./.github/actions/publish\n",
            "jobs:\n  x:\n    steps:\n      - uses: ./.github/workflows/a.yml\n",
            "jobs:\n  x:\n    uses: ./elsewhere/publish.yml\n",
            "jobs:\n  x:\n    uses: ./.github/workflows/../actions/a.yml\n",
        ):
            with self.subTest(text=text):
                self.assertEqual(covered({"a.yml": text}), {"a.yml": text})
                self.assertIn("local action", " ".join(split_problems(text, CODE39)))

    def test_a_call_to_a_sibling_workflow_is_not_covered(self) -> None:
        # The called file is scanned itself; ci.yml makes such calls.
        self.assertFalse(
            is_covered("jobs:\n  x:\n    uses: ./.github/workflows/kiln-pilot.yml\n")
        )

    def test_a_workflow_that_does_not_load_is_an_error_naming_it(self) -> None:
        publisher = f"    steps:\n      - uses: {PUBLISH_ACTIONS[1]}\n"
        for label, text in (
            # Two job ids to GitHub, one key to PyYAML: the publisher vanishes.
            ("yes/on job ids", f"jobs:\n  yes:\n{publisher}  on:\n    steps: []\n"),
            ("merge key", "a: &a {b: 1}\nc:\n  <<: *a\n"),
            ("two documents", "a: 1\n---\nb: 2\n"),
        ):
            with (
                self.subTest(case=label),
                self.assertRaisesRegex(AssertionError, r"^w\.yml does not load"),
            ):
                covered({"w.yml": text})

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
