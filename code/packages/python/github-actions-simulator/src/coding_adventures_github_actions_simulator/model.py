"""Turn workflow YAML text into a small, immutable model.

The loader is strict where silence would be dangerous:

* YAML aliases are refused.  Nine lines of nested aliases expand to billions
  of nodes (the "billion laughs" attack, CWE-776).
* Duplicate keys are refused.  PyYAML keeps the last one; GitHub rejects the
  file, and a simulator that guessed would model a workflow that cannot run.
* Size, job count and step count are bounded (CWE-400).

Anything the model does not understand is collected in
``Workflow.unresolved``.  It is not dropped: every verdict on such a workflow
becomes UNRESOLVED.
"""

from __future__ import annotations

import posixpath
import re
from collections.abc import Callable, Hashable, Iterator, Mapping
from dataclasses import dataclass, replace

import yaml

from .conditions import shape_of
from .errors import Unresolved, WorkflowError
from .expressions import Node, parse
from .recognise import (
    PublishSpec,
    built_app,
    checked_app,
    inline_publisher,
    is_rerun_check,
    looks_like_publisher,
    script_publisher,
    unrecognised_build_or_check,
)
from .shapes import job_shape_problems
from .shell import logical_lines, simple_commands

MAX_TEXT = 200_000
MAX_JOBS = 64
MAX_STEPS = 256
DEFAULT_TIMEOUT = 360

_WORKFLOW_KEYS = {
    "name",
    "on",
    "permissions",
    "concurrency",
    "jobs",
    "run-name",
    "defaults",
    "env",
}
_JOB_KEYS = {
    "name",
    "needs",
    "if",
    "runs-on",
    "permissions",
    "steps",
    "timeout-minutes",
    "continue-on-error",
    "defaults",
    "concurrency",
}
_STEP_KEYS = {
    "name",
    "id",
    "uses",
    "run",
    "with",
    "if",
    "continue-on-error",
    "timeout-minutes",
    "shell",
    "working-directory",
    "env",
}
_PUBLISHER_CHECKOUT_INPUTS = {"sparse-checkout", "persist-credentials"}
# Workflow-level `env` names that may reach a publishing job.  The repository's
# deploy workflows and the generator's template set none, so none is allowed.
PUBLISH_ENV_ALLOWLIST: frozenset[str] = frozenset()
# What each publisher runs from, relative to the workspace.
_PROTECTED = {"script": "code/scripts", "inline": "pages"}
# A literal name, optionally followed by the ref: the shapes the workflows use.
_GROUP = re.compile(r"[A-Za-z0-9._/-]+(?:-\$\{\{ github\.ref \}\})?")
_UBUNTU = re.compile(r"ubuntu-(?:latest|[0-9]{2}\.[0-9]{2}(?:-arm)?)")
_ACTIONS = {
    "actions/checkout": "checkout",
    "actions/upload-artifact": "upload",
    "actions/download-artifact": "download",
    "dtolnay/rust-toolchain": "setup",
    "ruby/setup-ruby": "setup",
}


# Guard scripts are recognised by shape, not interpreted.  The shape is read
# from shell tokens, never from the raw text: `echo #; exit 1` succeeds, and a
# pattern over the text cannot tell.
_EXIT_STATUS = re.compile(r"[1-9][0-9]{0,2}")
_RERUN_HEAD = 'if [ "${{ github.run_attempt }}" != "1" ]; then '
_RERUN_TAIL = "; fi"


def only_exits_non_zero(script: str) -> bool:
    """``echo`` commands and then ``exit N``: the script always fails.

    ``N`` is 1 to 255.  bash takes the status modulo 256, so ``exit 256``
    succeeds.
    """
    commands = simple_commands(script)
    if not commands or any(words[0] != "echo" for words in commands[:-1]):
        return False
    last = commands[-1]
    return (
        len(last) == 2
        and last[0] == "exit"
        and _EXIT_STATUS.fullmatch(last[1]) is not None
        and int(last[1]) <= 255
    )


def exits_on_rerun(script: str) -> bool:
    """The one-line shell test that fails when ``run_attempt`` is not 1."""
    lines = logical_lines(script)
    if lines is None or len(lines) != 1:
        return False
    line = lines[0]
    if not (line.startswith(_RERUN_HEAD) and line.endswith(_RERUN_TAIL)):
        return False
    return only_exits_non_zero(line[len(_RERUN_HEAD) : -len(_RERUN_TAIL)])


def unrecognised_guard(script: str) -> bool:
    """It reads like a guard, ``echo`` and ``exit``, but may not fail."""
    lines = logical_lines(script) or ()
    return (
        bool(lines)
        and all(re.match(r"(?:echo|exit)(?![A-Za-z0-9_-])", line) for line in lines)
        and any(re.search(r"\bexit\b", line) for line in lines)
        and not only_exits_non_zero(script)
    )


# `String.prototype.trim`, which is what `@actions/core` getInput applies.
_JS_BLANKS = (
    "\t\n\v\f\r \xa0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006"
    "\u2007\u2008\u2009\u200a\u2028\u2029\u202f\u205f\u3000\ufeff"
)


def _text(value: object) -> str:
    """A YAML scalar as the runner passes it on: ``null`` is the empty string."""
    if value is None:
        return ""
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, float) and value.is_integer():
        return str(int(value))
    return str(value)


def _inputs(raw: object, what: str, notes: list[str]) -> tuple[tuple[str, str], ...]:
    """``with:`` as the action will read it.

    Names ignore case (the runner passes ``INPUT_<NAME>``), and values are
    trimmed, so ``"code/scripts "`` and ``Path:`` mean what they will mean.
    """
    found: dict[str, str] = {}
    for key, value in _mapping(raw or {}, f"{what} `with`").items():
        name = str(key).lower()
        if name in found:
            notes.append(f"{what}: input `{name}` is given twice")
        if isinstance(value, (dict, list)):
            notes.append(f"{what}: input `{name}` is not a scalar")
        found[name] = _text(value).strip(_JS_BLANKS)
    return tuple(found.items())


class _StrictLoader(yaml.SafeLoader):
    """``SafeLoader`` without aliases or duplicate keys.

    This is our own subclass; ``yaml.SafeLoader`` itself is left untouched.
    """

    def compose_node(self, parent, index):
        if self.check_event(yaml.events.AliasEvent):
            raise WorkflowError("YAML aliases are not allowed")
        return super().compose_node(parent, index)

    def construct_mapping(self, node, deep=False):
        """Refuse two spellings of one key.

        The *text* of a key is not its identity.  In YAML 1.1 ``on``, ``yes``
        and ``true`` all construct the boolean ``True``, so what is compared is
        the constructed value.  :func:`_build` reads ``True`` as ``"on"``, so
        those two are one key as well.  Merge keys (``<<``) are refused: they
        are a second, quieter way to have one key override another.
        """
        seen: set = set()
        for key_node, _ in node.value:
            if key_node.tag == "tag:yaml.org,2002:merge":
                raise WorkflowError("YAML merge keys are not allowed")
            key = self.construct_object(key_node, deep=True)
            if not isinstance(key, Hashable):
                raise WorkflowError("a mapping key must be a plain value")
            names = {True, "on"} if key is True or key == "on" else {key}
            if seen & names:
                raise WorkflowError(f"duplicate key {key!r}")
            seen |= names
        return super().construct_mapping(node, deep=deep)


@dataclass(frozen=True)
class Condition:
    """An ``if:``: its tree, or why there is none.

    The tree of a listed shape (:mod:`.conditions`) may support a proof.  Any
    other tree comes from the evaluator, for simulations only: its workflow is
    unresolved.
    """

    node: Node | None
    problem: str = ""


@dataclass(frozen=True)
class Step:
    index: int
    name: str
    id: str
    kind: str  # checkout | setup | upload | download | publish | run | unknown
    env: tuple[tuple[str, str], ...]
    publisher: PublishSpec | None  # set exactly when kind is "publish"
    rerun_check: bool  # fails unless main's tip is this run's commit
    run: str
    inputs: tuple[tuple[str, str], ...]
    condition: Condition | None
    continue_on_error: bool
    timeout: float | None
    custom_shell: bool = False  # then the script's meaning is unknown

    def input(self, key: str, default: str = "") -> str:
        # An empty input is an unset one: the action applies its default.
        return dict(self.inputs).get(key) or default

    # A `run:` step can do several things at once, so these are flags.
    @property
    def installs(self) -> bool:
        return "npm ci" in self.run or "npm install" in self.run

    @property
    def checks_out_publisher(self) -> bool:
        """A checkout that puts ``code/scripts`` in the workspace."""
        sparse = self.input("sparse-checkout")
        return (
            self.kind == "checkout"
            and (not sparse or "code/scripts" in sparse.split())
            and not {"path", "ref", "repository"} & {k for k, _ in self.inputs}
        )

    @property
    def is_publisher_checkout(self) -> bool:
        """Nothing but the publisher, and no stored token."""
        return (
            self.kind == "checkout"
            # `repository`, `ref` or `path` would fetch or put other code.
            and {k for k, _ in self.inputs} <= _PUBLISHER_CHECKOUT_INPUTS
            and self.input("sparse-checkout").split() == ["code/scripts"]
            and self.input("persist-credentials") == "false"
        )

    @property
    def builds(self) -> bool:
        return built_app(self.run) != ""

    @property
    def always_fails(self) -> bool:
        """A script that can only end non-zero: comments, echoes, ``exit N``.

        Guard steps are written this way, so the simulator must not let the
        fake executor's default "success" stand for them.
        """
        return not self.custom_shell and only_exits_non_zero(self.run)

    @property
    def fails_on_rerun(self) -> bool:
        return not self.custom_shell and exits_on_rerun(self.run)

    @property
    def is_guard(self) -> bool:
        """A step that only refuses; it runs nothing from the repository."""
        return self.kind == "run" and (
            self.always_fails or self.fails_on_rerun or self.rerun_check
        )

    @property
    def checks_dist(self) -> bool:
        return not self.custom_shell and checked_app(self.run) != ""

    @property
    def labels(self) -> frozenset[str]:
        """Every name a fault can be aimed at."""
        flags = {
            "rerun-check": self.rerun_check,
            "install": self.installs,
            "build": self.builds,
            "check-dist": self.checks_dist,
        }
        names = {self.kind, self.name, self.id} - {""}
        return frozenset(names | {label for label, on in flags.items() if on})


@dataclass(frozen=True)
class Concurrency:
    group: str
    cancel_in_progress: bool
    queue_max: bool


@dataclass(frozen=True)
class Job:
    id: str
    needs: tuple[str, ...]
    condition: Condition | None
    permissions: tuple[tuple[str, str], ...] | None
    steps: tuple[Step, ...]
    timeout: float | None
    continue_on_error: bool
    concurrency: Concurrency | None = None

    @property
    def runs_other_code(self) -> bool:
        """Anything beyond what a publishing job needs.

        Such a job may check out ``code/scripts`` alone (without keeping the
        token), download artifacts, refuse (guards and the re-run check) and
        publish.  Any other checkout, script or action is code that could use
        a write token.
        """
        return any(
            not (
                step.is_publisher_checkout
                or step.is_guard
                or step.kind in ("download", "publish")
            )
            for step in self.steps
        )


@dataclass(frozen=True)
class Triggers:
    push: bool
    branches: tuple[str, ...]
    paths: tuple[str, ...]
    dispatch: bool


@dataclass(frozen=True)
class Workflow:
    name: str
    jobs: tuple[Job, ...]  # in an order where `needs` come first
    permissions: tuple[tuple[str, str], ...] | None
    concurrency: Concurrency | None
    triggers: Triggers
    unresolved: tuple[str, ...]

    def job(self, job_id: str) -> Job:
        return next(job for job in self.jobs if job.id == job_id)

    def effective_permissions(self, job: Job) -> dict[str, str]:
        """Job level replaces workflow level; it does not merge with it."""
        chosen = job.permissions if job.permissions is not None else self.permissions
        return dict(chosen or ())

    def can_write(self, job: Job) -> bool:
        return self.effective_permissions(job).get("contents") == "write"

    def holds_any_write(self, job: Job) -> bool:
        return "write" in self.effective_permissions(job).values()

    def ancestors(self, job_id: str) -> frozenset[str]:
        found: set[str] = set()
        by_id = {job.id: job for job in self.jobs}
        stack = list(by_id[job_id].needs)
        while stack:
            current = stack.pop()
            if current not in found:
                found.add(current)
                stack.extend(by_id[current].needs)
        return frozenset(found)


def _mapping(value: object, what: str) -> dict:
    if not isinstance(value, dict):
        raise WorkflowError(f"{what} must be a mapping")
    return value


def _strings(value: object, what: str) -> tuple[str, ...]:
    if value is None:
        return ()
    if isinstance(value, str):
        return (value,)
    if isinstance(value, list) and all(isinstance(item, str) for item in value):
        return tuple(value)
    raise WorkflowError(f"{what} must be a string or a list of strings")


def _flag(value: object, what: str, notes: list[str]) -> bool:
    if value is None:
        return False
    if isinstance(value, bool):
        return value
    notes.append(f"{what}: `continue-on-error` is not a literal boolean")
    return False


def _minutes(value: object, what: str, notes: list[str]) -> float | None:
    if value is None:
        return None
    number = isinstance(value, (int, float)) and not isinstance(value, bool)
    if number and 0 < value <= 100_000:
        return float(value)
    notes.append(f"{what}: `timeout-minutes` is not a usable number")
    return None


def _permissions(value: object, what: str) -> tuple[tuple[str, str], ...] | None:
    if value is None:
        return None
    if value in ("read-all", "write-all"):
        level = str(value).split("-")[0]
        return (("contents", level), ("id-token", level), ("pages", level))
    pairs = _mapping(value, what)
    return tuple(sorted((str(k), str(v).lower()) for k, v in pairs.items()))


def _condition(mapping: dict, what: str, notes: list[str]) -> Condition | None:
    if "if" not in mapping:
        return None
    raw = mapping["if"]
    listed = shape_of(raw)
    if listed is not None:
        return Condition(listed)
    notes.append(f"{what}: a condition that is not one of the listed shapes")
    text = str(raw).lower() if isinstance(raw, bool) else str(raw)
    try:
        return Condition(parse(text))
    except Unresolved as problem:
        notes.append(f"{what}: {problem}")
        return Condition(None, str(problem))


def _changes_scripts(defaults: object) -> bool:
    """Whether ``defaults.run`` changes how every script is run."""
    run = defaults.get("run") if isinstance(defaults, dict) else None
    return isinstance(run, dict) and bool({"shell", "working-directory"} & set(run))


def _step(
    raw: object, index: int, job_id: str, notes: list[str], inherited: bool
) -> Step:
    what = f"{job_id}[{index}]"
    mapping = _mapping(raw, f"step {what}")
    for key in sorted(set(map(str, mapping)) - _STEP_KEYS):
        notes.append(f"{what}: step key `{key}` is not modelled")
    uses = str(mapping.get("uses") or "")
    run = str(mapping.get("run") or "")
    if bool(uses) == bool(run):
        raise WorkflowError(f"{what}: a step needs exactly one of `uses` and `run`")
    env = _mapping(mapping.get("env") or {}, f"{what} `env`")
    env_pairs = tuple((str(k), _text(v)) for k, v in env.items())
    kind = "run"
    custom_shell = bool(run) and (inherited or "shell" in mapping)
    publisher = None
    rerun_check = False
    if run and not custom_shell and "working-directory" not in mapping:
        publisher = script_publisher(run, dict(env_pairs)) or inline_publisher(
            run, dict(env_pairs)
        )
        rerun_check = is_rerun_check(run, dict(env_pairs))
    if run and logical_lines(run) is None:
        notes.append(f"{what}: characters or continuations the model does not read")
    if publisher:
        kind = "publish"
    elif looks_like_publisher(run):
        notes.append(f"{what}: a publish in a shape that is not recognised")
    if not (publisher or rerun_check) and any("${{" in v for _, v in env_pairs):
        notes.append(f"{what}: expressions in `env` are not modelled")
    if uses:
        action = uses.split("@")[0].lower()
        kind = _ACTIONS.get(action, "unknown")
        if action.startswith("actions/setup-"):
            kind = "setup"
        if kind == "unknown":
            notes.append(f"{what}: action `{action}` is not modelled")
    pairs = _inputs(mapping.get("with"), what, notes)
    for key, value in pairs:
        token = value.replace(" ", "") == "${{secrets.GITHUB_TOKEN}}"
        if "${{" in value and not (key == "token" and token):
            notes.append(f"{what}: expression in input `{key}` is not modelled")
    recognised = only_exits_non_zero(run) or exits_on_rerun(run) or rerun_check
    if "run_attempt" in run.lower() and not recognised:
        notes.append(f"{what}: what a script does with run_attempt")
    # The *raw* text: GitHub expands an expression in a comment or a
    # here-document too, and a value with a newline then ends the comment.
    if "${{" in run:
        notes.append(f"{what}: an expression in a script, expanded before it runs")
    if unrecognised_guard(run):
        notes.append(f"{what}: a guard that may not fail")
    if custom_shell:
        notes.append(f"{what}: what a script does under a custom shell or defaults")
    if unrecognised_build_or_check(run):
        notes.append(f"{what}: a build or check in a shape that is not recognised")
    elif (built_app(run) or checked_app(run)) and "working-directory" in mapping:
        notes.append(f"{what}: a build or check with `working-directory`")
    return Step(
        index=index,
        name=str(mapping.get("name") or uses or f"step {index}"),
        id=str(mapping.get("id") or ""),
        kind=kind,
        env=env_pairs,
        publisher=publisher,
        rerun_check=rerun_check,
        run=run,
        inputs=pairs,
        condition=_condition(mapping, what, notes),
        continue_on_error=_flag(mapping.get("continue-on-error"), what, notes),
        timeout=_minutes(mapping.get("timeout-minutes"), what, notes),
        custom_shell=custom_shell,
    )


def _may_touch(target: str, directory: str) -> bool:
    """Whether writing into ``target`` can change what is in ``directory``.

    True for the directory itself, a parent (``.`` is the parent of all), a
    child, and any path we cannot place inside the workspace.
    """
    path = posixpath.normpath(target or ".")
    if path == "." or path.startswith(("/", "~", "..")):
        return True
    return f"{directory}/".startswith(f"{path}/") or path.startswith(f"{directory}/")


def _unchecked_output(steps: tuple[Step, ...]) -> list[str]:
    """Ways a job could publish something `check-dist` never looked at.

    The model holds one build output per job and believes the check covers it.
    That is only sound for the plain shape: one app, its own ``dist`` leaves
    the job, and nothing from a script happens after the check::

        build app -> check app -> (guards only) -> upload app/dist
    """
    problems = []
    apps = {built_app(s.run) for s in steps} | {checked_app(s.run) for s in steps}
    apps.discard("")
    if len(apps) > 1:
        problems.append("it builds or checks more than one app")
    dist = f"code/programs/typescript/{min(apps)}/dist" if len(apps) == 1 else None
    downloaded: set[str] = set()
    checked = False
    for step in steps:
        if checked and step.kind == "run" and not step.is_guard:
            problems.append("a script runs after the check")
        checked = checked or step.checks_dist
        if step.kind == "upload" and step.input("path") != dist:
            problems.append("an upload that is not exactly the built app's `dist`")
        if step.kind == "download":
            target = step.input("path", ".")
            normal = posixpath.normpath(target)
            others = [posixpath.normpath(other) for other in downloaded]
            if any(_may_touch(normal, o) or _may_touch(o, normal) for o in others):
                problems.append("two downloads share or nest their directories")
            downloaded.add(target)
            if checked and dist and _may_touch(target, dist):
                problems.append("a download after the check can change its `dist`")
        if step.kind == "publish":
            directory = step.publisher.publish_dir
            if directory != dist and directory not in downloaded:
                problems.append("it publishes neither its app's `dist` nor a download")
    return problems


def _publisher_hazards(steps: tuple[Step, ...]) -> list[str]:
    """Ways other steps could change what the publishing step runs.

    A download or a second checkout can overwrite the publisher, and a
    variable such as ``BASH_ENV`` or ``NODE_OPTIONS`` can make another step,
    action or script, run code while the job holds a write token.
    """
    protected = {_PROTECTED[s.publisher.variant] for s in steps if s.publisher}
    if not protected:
        return []
    problems = []
    for step in steps:
        if step.env and not (step.publisher or step.rerun_check):
            problems.append(f"`env` on step {step.index} of a publishing job")
        other = step.kind == "checkout" and not step.is_publisher_checkout
        if other or step.kind == "download":
            target = step.input("path", ".")
            if any(_may_touch(target, directory) for directory in protected):
                problems.append(f"step {step.index} may overwrite the publisher")
    return problems


def _job(job_id: str, raw: object, notes: list[str], inherited: bool) -> Job:
    mapping = _mapping(raw, f"job {job_id}")
    for key in sorted(set(map(str, mapping)) - _JOB_KEYS):
        notes.append(f"{job_id}: job key `{key}` is not modelled")
    steps = mapping.get("steps") or []
    if not isinstance(steps, list) or len(steps) > MAX_STEPS:
        raise WorkflowError(f"{job_id}: `steps` must be a list of bounded length")
    if not steps:
        notes.append(f"{job_id}: a job without steps is not modelled")
    needs = _strings(mapping.get("needs"), f"{job_id} `needs`")
    if len(needs) > MAX_JOBS:
        raise WorkflowError(f"{job_id}: too many `needs`")
    inherited = inherited or _changes_scripts(mapping.get("defaults"))
    parsed = tuple(_step(s, i, job_id, notes, inherited) for i, s in enumerate(steps))
    problems = _unchecked_output(parsed) + _publisher_hazards(parsed)
    notes += [f"{job_id}: {problem}" for problem in problems]
    return Job(
        id=job_id,
        needs=needs,
        condition=_condition(mapping, job_id, notes),
        permissions=_permissions(mapping.get("permissions"), f"{job_id} permissions"),
        steps=parsed,
        timeout=_minutes(mapping.get("timeout-minutes"), job_id, notes),
        continue_on_error=_flag(mapping.get("continue-on-error"), job_id, notes),
        concurrency=_concurrency(mapping.get("concurrency"), notes),
    )


def _runner_hazards(jobs: tuple[Job, ...], raw_jobs: dict) -> list[str]:
    """Publishing jobs, and every job they wait for, must run on Ubuntu.

    macOS finds ``Code/Scripts`` and ``code/scripts`` to be one directory, and
    Windows runs scripts in PowerShell; the model assumes neither.
    """
    by_id = {job.id: job for job in jobs}
    wanted = [j.id for j in jobs if any(step.publisher for step in j.steps)]
    seen: set[str] = set()
    while wanted:
        name = wanted.pop()
        if name not in seen:
            seen.add(name)
            wanted.extend(by_id[name].needs)
    labels = {str(k): v.get("runs-on") for k, v in raw_jobs.items()}
    return [
        f"{name}: `runs-on` is not a literal ubuntu label"
        for name in sorted(seen)
        if not (isinstance(labels[name], str) and _UBUNTU.fullmatch(labels[name]))
    ]


def _ordered(jobs: list[Job]) -> tuple[Job, ...]:
    """Topological order (Kahn), keeping file order among equals."""
    known = {job.id for job in jobs}
    for job in jobs:
        missing = set(job.needs) - known
        if missing:
            raise WorkflowError(f"{job.id} needs unknown jobs {sorted(missing)}")
    done: list[Job] = []
    placed: set[str] = set()
    pending = list(jobs)
    while pending:
        ready = next((job for job in pending if set(job.needs) <= placed), None)
        if ready is None:
            raise WorkflowError("`needs` contains a cycle")
        done.append(ready)
        placed.add(ready.id)
        pending.remove(ready)
    return tuple(done)


def _triggers(raw: object, notes: list[str]) -> Triggers:
    if isinstance(raw, str):
        raw = {raw: None}
    elif isinstance(raw, list):
        raw = {str(item): None for item in raw}
    events = _mapping(raw, "`on`")
    for event in sorted(set(map(str, events)) - {"push", "workflow_dispatch"}):
        notes.append(f"trigger `{event}` is not modelled")
    push = _mapping(events.get("push") or {}, "`on.push`")
    for key in sorted(set(map(str, push)) - {"branches", "paths"}):
        notes.append(f"`on.push.{key}` is not modelled")
    paths = _strings(push.get("paths"), "`paths`")
    branches = _strings(push.get("branches"), "`branches`")
    if any(p.startswith("!") for p in paths + branches):
        notes.append("negated path or branch patterns are not modelled")
    return Triggers("push" in events, branches, paths, "workflow_dispatch" in events)


def _concurrency(raw: object, notes: list[str]) -> Concurrency | None:
    if raw is None:
        return None
    if isinstance(raw, str):
        raw = {"group": raw}
    mapping = _mapping(raw, "`concurrency`")
    raw_group = mapping.get("group") or ""
    group = str(raw_group)
    if not group:
        raise WorkflowError("`concurrency` needs a `group`")
    for key in sorted(
        set(map(str, mapping)) - {"group", "cancel-in-progress", "queue"}
    ):
        notes.append(f"`concurrency.{key}` is not modelled")
    if not (isinstance(raw_group, str) and _GROUP.fullmatch(raw_group)):
        notes.append("concurrency group is not a name, or a name and github.ref")
    cancel = mapping.get("cancel-in-progress", False)
    if not isinstance(cancel, bool):
        notes.append("`cancel-in-progress` is not a literal boolean")
        cancel = False
    queue = str(mapping.get("queue", "single"))
    if queue not in ("single", "max"):
        notes.append(f"concurrency queue `{queue}` is not documented")
    if queue == "max" and cancel:
        # Documented: "will result in a workflow validation error".
        raise WorkflowError("`queue: max` cannot be used with `cancel-in-progress`")
    return Concurrency(group, cancel, queue == "max")


# Line breaks to PyYAML (YAML 1.1) but ordinary characters to GitHub (YAML
# 1.2): after one of these, PyYAML reads what the runner takes for a comment.
_FOREIGN_BREAKS = ("\x85", "\u2028", "\u2029")
# Any mention of `secrets` but the job's own token.  Expressions ignore case
# and also allow `secrets['X']` and `toJSON(secrets)`.
_OTHER_SECRET = re.compile(
    r"(?<![\w-])secrets(?![\w-])(?!\.GITHUB_TOKEN(?![\w-]))", re.IGNORECASE
)


def _scalars(value: object, path: tuple = ()) -> Iterator[tuple[tuple, str]]:
    """Every string in the document, keys included, with where it sits."""
    if isinstance(value, dict):
        for key, item in value.items():
            name = "on" if key is True else str(key)
            if isinstance(key, str):
                yield (*path, "<key>"), key
            yield from _scalars(item, (*path, name))
    elif isinstance(value, list):
        for index, item in enumerate(value):
            yield from _scalars(item, (*path, index))
    elif isinstance(value, str):
        yield path, value


def _checked_elsewhere(path: tuple) -> bool:
    """A position where an exact rule already says which expressions may sit.

    ``*`` stands for any job id, step index or name.  CI-S25 lists why each is
    safe.  Everywhere else GitHub's `${{` is refused.
    """
    return path[-1:] != ("<key>",) and any(
        len(path) == len(pattern)
        and all(want in ("*", got) for want, got in zip(pattern, path, strict=True))
        for pattern in (
            ("concurrency",),  # the group pattern
            ("concurrency", "group"),
            ("jobs", "*", "concurrency"),
            ("jobs", "*", "concurrency", "group"),
            ("jobs", "*", "if"),  # the listed conditions
            ("jobs", "*", "steps", "*", "if"),
            ("jobs", "*", "steps", "*", "env", "*"),  # the recognisers' `env`
            ("jobs", "*", "steps", "*", "with", "*"),  # only the token
            ("jobs", "*", "steps", "*", "run"),  # checked, raw, in `_step`
        )
    )


def _artifact_name_hazards(jobs: tuple[Job, ...]) -> list[str]:
    """Artifact names the service might not keep apart as the model does.

    Names that differ only in case, and any name outside ASCII: how the
    service compares a dotless i or a full-width letter is not documented.
    """
    spellings: dict[str, set[str]] = {}
    for job in jobs:
        for step in job.steps:
            if step.kind in ("upload", "download"):
                name = step.input("name", "artifact")
                spellings.setdefault(name.casefold(), set()).add(name)
    every = sorted(name for found in spellings.values() for name in found)
    return [
        f"artifact names differ only in case: {sorted(found)}"
        for found in spellings.values()
        if len(found) > 1
    ] + [f"artifact name {name!a} is not ASCII" for name in every if not name.isascii()]


Shapes = Callable[[Mapping, "Workflow"], list[str]]


def load_workflow(text: str, shapes: Shapes | None = job_shape_problems) -> Workflow:
    """Parse ``text``.  Raises only :class:`WorkflowError`.

    ``shapes`` says which whole jobs a proof may rest on (:mod:`.shapes`).
    Passing ``None`` drops that requirement, which only a test of the encoder's
    own rules should do: a proof over such a model says nothing about GitHub.
    """
    if not isinstance(text, str) or len(text) > MAX_TEXT:
        raise WorkflowError("workflow text is missing or too large")
    try:
        document = yaml.load(text, Loader=_StrictLoader)  # noqa: S506 - safe subclass
        workflow = _build(document)
        notes = _artifact_name_hazards(workflow.jobs)
        if any(character in text for character in _FOREIGN_BREAKS):
            notes.append("a line break that YAML 1.2 does not have")
        strings = list(_scalars(document))
        if any(_OTHER_SECRET.search(item) for _, item in strings):
            notes.append("a secret other than GITHUB_TOKEN is referred to")
        notes += [
            f"{'.'.join(map(str, path))}: an expression where none is modelled"
            for path, item in strings
            if "${{" in item and not _checked_elsewhere(path)
        ]
        if shapes is not None:
            normal = {("on" if k is True else k): v for k, v in document.items()}
            notes += shapes(normal, workflow)
        return replace(workflow, unresolved=(*workflow.unresolved, *notes))
    except WorkflowError:
        raise
    except yaml.YAMLError as error:
        raise WorkflowError(f"not valid YAML: {type(error).__name__}") from error
    except (
        AttributeError,
        IndexError,
        KeyError,
        OverflowError,
        RecursionError,
        TypeError,
        ValueError,
    ) as error:
        # PyYAML raises plain ValueError for some scalars (dates such as
        # 2026-99-99) and TypeError for unhashable keys.
        raise WorkflowError(f"unloadable workflow: {type(error).__name__}") from error


def _build(document: object) -> Workflow:
    mapping = _mapping(document, "the workflow")
    # YAML 1.1 reads a bare `on:` key as the boolean True.
    mapping = {("on" if k is True else k): v for k, v in mapping.items()}
    notes: list[str] = []
    for key in sorted(set(map(str, mapping)) - _WORKFLOW_KEYS):
        notes.append(f"workflow key `{key}` is not modelled")
    for key in ("env", "defaults"):
        if "${{" in str(mapping.get(key, "")):
            notes.append(f"expressions in `{key}` are not modelled")
    raw_jobs = _mapping(mapping.get("jobs"), "`jobs`")
    if not raw_jobs or len(raw_jobs) > MAX_JOBS:
        raise WorkflowError(f"`jobs` must have between 1 and {MAX_JOBS} entries")
    if len({str(key) for key in raw_jobs}) != len(raw_jobs):
        raise WorkflowError("two job ids are spelled the same")  # `1` and "1"
    inherited = _changes_scripts(mapping.get("defaults"))
    jobs = _ordered([_job(str(k), v, notes, inherited) for k, v in raw_jobs.items()])
    permissions = _permissions(mapping.get("permissions"), "permissions")
    notes += _runner_hazards(jobs, raw_jobs)
    environment = mapping.get("env") or {}
    extra = set(map(str, environment)) - PUBLISH_ENV_ALLOWLIST
    if extra and any(step.publisher for job in jobs for step in job.steps):
        notes.append(f"workflow `env` reaches a publishing job: {sorted(extra)}")
    for job in jobs:
        if job.permissions is None and permissions is None:
            notes.append(f"{job.id}: the repository's default permissions are unknown")
        if job.continue_on_error and any(job.id in o.needs for o in jobs):
            notes.append(f"{job.id}: dependents of a continue-on-error job")
    concurrency = _concurrency(mapping.get("concurrency"), notes)
    for job in jobs:
        if job.concurrency is None:
            continue
        if job.concurrency.cancel_in_progress:
            notes.append(f"{job.id}: what job-level `cancel-in-progress` cancels")
        if concurrency and job.concurrency.group.lower() == concurrency.group.lower():
            notes.append(f"{job.id}: the job and its workflow share one group")
    return Workflow(
        name=str(mapping.get("name") or ""),
        jobs=jobs,
        permissions=permissions,
        concurrency=concurrency,
        triggers=_triggers(mapping.get("on"), notes),
        unresolved=tuple(notes),
    )
