"""The twig .vsix build compiles every in-repo package its generator imports.

``release-twig-vscode.yml`` runs ``vscode-lang-extension-generator`` straight
from a fresh checkout. The generator reaches other packages of this repository
through ``file:`` links, and a fresh checkout has no ``dist/`` for any of them,
so the workflow has to build each one first. It once did not, and the release
failed with ``ERR_MODULE_NOT_FOUND`` on ``directed-graph/dist/index.js``
(issue #24156).

The list of packages is not written here. It is computed from the
``package.json`` files, so adding a dependency fails this test until the
workflow builds it::

    generator -> cli-builder -> state-machine -> directed-graph
                      \\------------------------------^
    build order: leaf (directed-graph) first, the reverse of the arrows

Only one spelling of a build line is accepted, and a step counts only when
every command in it has that spelling. Anything cleverer (``|| true``, a
conditional step, a loop, an ``exit 0`` above the builds) is not recognised,
so it counts as not built.

A ``file:`` link must also stay inside the repository: code from anywhere else
is not reviewed with this commit.
"""

from __future__ import annotations

import copy
import json
import os
import posixpath
import re
import tempfile
import unittest
from collections.abc import Callable
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
WORKFLOW = ROOT / ".github" / "workflows" / "release-twig-vscode.yml"
GENERATOR = "code/programs/typescript/vscode-lang-extension-generator"
SECTIONS = (
    "dependencies",
    "devDependencies",
    "optionalDependencies",
    "peerDependencies",
)
BUILD_LINE = re.compile(
    r"\(cd (?P<dir>[\w./-]+) && npm ci --ignore-scripts(?: --silent)?"
    r" && npm run build\)"
)

# A reader takes a package directory and returns its parsed package.json. It is
# a parameter so that a negative control can describe a dependency that does
# not exist on disk.
Reader = Callable[[str], dict]


def read_manifest(directory: str) -> dict:
    return json.loads((ROOT / directory / "package.json").read_text("utf-8"))


def file_dependencies(directory: str, read: Reader) -> list[str]:
    """The in-repo directories that ``directory`` links to with ``file:``."""
    manifest = read(directory)
    return sorted(
        {
            posixpath.normpath(posixpath.join(directory, spec[len("file:") :]))
            for section in SECTIONS
            for spec in manifest.get(section, {}).values()
            if spec.startswith("file:")
        }
    )


def contained(directory: str, root: Path = ROOT) -> bool:
    """Whether ``directory`` is really inside ``root``.

    Symlinks and ``..`` are resolved first, so the answer is about the place
    ``npm`` would actually read, not about how the path is spelled.
    """
    real_root = os.path.realpath(root)
    real = os.path.realpath(os.path.join(real_root, directory))
    return os.path.commonpath([real_root, real]) == real_root


def closure(directory: str, read: Reader) -> dict[str, list[str]]:
    """Every transitive dependency of ``directory``, with its own direct ones."""
    found: dict[str, list[str]] = {}
    pending = file_dependencies(directory, read)
    while pending:
        current = pending.pop()
        if current not in found:
            # An outside directory is reported, and its manifest never read.
            found[current] = (
                file_dependencies(current, read) if contained(current) else []
            )
            pending.extend(found[current])
    return found


def problems(workflow: dict, read: Reader = read_manifest) -> list[str]:
    """What is wrong with the build order in ``build-vsix``; empty when fine."""
    job = workflow["jobs"]["build-vsix"]
    steps = job["steps"]
    generate = [
        index
        for index, step in enumerate(steps)
        if f"{GENERATOR}/src/index.ts" in step.get("run", "")
    ]
    if len(generate) != 1:
        return [f"expected one step running the generator, found {len(generate)}"]

    found: list[str] = []
    for holder in (workflow, job):
        permissions = holder.get("permissions", {})
        if not isinstance(permissions, dict) or "write" in permissions.values():
            found.append("build-vsix must not hold a write permission")
        if "defaults" in holder:
            found.append("defaults: could change how the build lines run")

    built: list[str] = []
    for step in steps[: generate[0]]:
        # A step that may be skipped, ignored or run elsewhere proves nothing.
        if step.keys() - {"name", "run"}:
            continue
        # Split on newlines only, as the shell does: splitlines() would also
        # break a comment at characters bash reads as part of it.
        commands = [
            line.strip()
            for line in step.get("run", "").split("\n")
            if line.strip() and not line.strip().startswith("#")
        ]
        matches = [BUILD_LINE.fullmatch(command) for command in commands]
        # One other command (`exit 0`, `set +e`) can undo the lines around it.
        if all(matches):
            built.extend(match["dir"] for match in matches)

    for package, needs in sorted(closure(GENERATOR, read).items()):
        if not contained(package):
            found.append(f"{package} is outside the repository")
        if package not in built:
            found.append(f"{package} is not built before the generator runs")
            continue
        for need in needs:
            if need not in built[: built.index(package)]:
                found.append(f"{need} must be built before {package}")
    return found


def persisted_credentials(workflow: dict) -> list[str]:
    """Jobs with a checkout that writes its token into ``.git/config``.

    No job here pushes with git, so none has a reason to.
    """
    return [
        name
        for name, job in workflow["jobs"].items()
        for step in job["steps"]
        if step.get("uses", "").startswith("actions/checkout@")
        and step.get("with", {}).get("persist-credentials") is not False
    ]


LEAF = "code/packages/typescript/directed-graph"
MIDDLE = "code/packages/typescript/state-machine"
TOP = "code/packages/typescript/cli-builder"


class TwigVsixDependencyBuildTests(unittest.TestCase):
    def setUp(self) -> None:
        self.workflow = yaml.safe_load(WORKFLOW.read_text("utf-8"))

    def mutated(self, change: Callable[[list[dict], int], None]) -> list[str]:
        """Problems after ``change`` edits a copy; it gets the build step's index."""
        workflow = copy.deepcopy(self.workflow)
        steps = workflow["jobs"]["build-vsix"]["steps"]
        (index,) = [
            i for i, step in enumerate(steps) if "npm run build" in step.get("run", "")
        ]
        change(steps, index)
        return problems(workflow)

    def test_the_live_workflow_builds_every_dependency_in_order(self) -> None:
        self.assertEqual(problems(self.workflow), [])

    def test_the_closure_is_not_empty(self) -> None:
        # Guard against a rule that passes because it matched nothing.
        self.assertLessEqual({LEAF, MIDDLE, TOP}, set(closure(GENERATOR, read_manifest)))

    def test_negative_each_missing_build_is_noticed(self) -> None:
        for package in closure(GENERATOR, read_manifest):
            with self.subTest(package=package):

                def drop(steps, index, package=package):
                    lines = steps[index]["run"].splitlines()
                    kept = [line for line in lines if f"cd {package} " not in line]
                    self.assertEqual(len(kept), len(lines) - 1)
                    steps[index]["run"] = "\n".join(kept)

                self.assertIn(
                    f"{package} is not built before the generator runs",
                    self.mutated(drop),
                )

    def test_negative_wrong_order_is_noticed(self) -> None:
        def reverse(steps, index):
            steps[index]["run"] = "\n".join(steps[index]["run"].splitlines()[::-1])

        self.assertIn(f"{LEAF} must be built before {MIDDLE}", self.mutated(reverse))

    def test_negative_building_after_the_generator_is_noticed(self) -> None:
        def move(steps, index):
            steps.append(steps.pop(index))

        self.assertIn(
            f"{LEAF} is not built before the generator runs", self.mutated(move)
        )

    def test_negative_a_build_that_may_be_skipped_does_not_count(self) -> None:
        def conditional(steps, index):
            steps[index]["if"] = "false"

        def forgiven(steps, index):
            steps[index]["run"] = steps[index]["run"].replace(")", ") || true")

        for change in (conditional, forgiven):
            with self.subTest(change=change.__name__):
                self.assertIn(
                    f"{LEAF} is not built before the generator runs",
                    self.mutated(change),
                )

    def test_negative_another_command_in_the_build_step_is_noticed(self) -> None:
        for command in ("exit 0", "set +e", "cd() { :; }"):
            with self.subTest(command=command):

                def prefix(steps, index, command=command):
                    steps[index]["run"] = command + "\n" + steps[index]["run"]

                self.assertIn(
                    f"{LEAF} is not built before the generator runs",
                    self.mutated(prefix),
                )

    def test_comments_and_blank_lines_in_the_build_step_are_allowed(self) -> None:
        def comment(steps, index):
            steps[index]["run"] = "# leaf to root\n\n" + steps[index]["run"]

        self.assertEqual(self.mutated(comment), [])

    def test_negative_a_dependency_outside_the_repository_is_noticed(self) -> None:
        # The matching build line is present, so only containment can object.
        for outside in ("../outside", "/outside"):
            with self.subTest(outside=outside):
                spec = "file:" + (
                    outside
                    if outside.startswith("/")
                    else posixpath.relpath(outside, TOP)
                )

                def read(directory: str, outside=outside, spec=spec) -> dict:
                    self.assertNotEqual(directory, outside, "read outside ROOT")
                    manifest = read_manifest(directory)
                    if directory == TOP:
                        manifest["dependencies"]["new"] = spec
                    return manifest

                workflow = copy.deepcopy(self.workflow)
                for step in workflow["jobs"]["build-vsix"]["steps"]:
                    if "npm run build" in step.get("run", ""):
                        step["run"] = (
                            f"(cd {outside} && npm ci --ignore-scripts"
                            " && npm run build)\n" + step["run"]
                        )
                self.assertEqual(
                    problems(workflow, read),
                    [f"{outside} is outside the repository"],
                )

    def test_containment_follows_symlinks(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary, "repo")
            Path(root, "inside").mkdir(parents=True)
            Path(temporary, "repo-sibling").mkdir()
            Path(root, "link").symlink_to(
                Path(temporary, "repo-sibling"), target_is_directory=True
            )
            self.assertTrue(contained("inside", root))
            self.assertFalse(contained("link", root))
            self.assertFalse(contained("../repo-sibling", root))

    def test_no_checkout_leaves_its_token_behind(self) -> None:
        self.assertEqual(persisted_credentials(self.workflow), [])

    def test_negative_a_checkout_that_keeps_its_token_is_noticed(self) -> None:
        for job in ("build-vsix", "build-binaries"):
            with self.subTest(job=job):
                workflow = copy.deepcopy(self.workflow)
                del workflow["jobs"][job]["steps"][0]["with"]["persist-credentials"]
                self.assertEqual(persisted_credentials(workflow), [job])

    def test_negative_a_new_dependency_is_noticed(self) -> None:
        new = "code/packages/typescript/not-built-yet"

        def read(directory: str) -> dict:
            if directory == new:
                return {}
            manifest = read_manifest(directory)
            if directory == TOP:
                manifest["dependencies"]["new"] = "file:../not-built-yet"
            return manifest

        self.assertIn(
            f"{new} is not built before the generator runs",
            problems(self.workflow, read),
        )


if __name__ == "__main__":
    unittest.main()
