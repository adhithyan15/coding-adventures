"""Tests for ``build_tool_conformance.py sync-boundary``.

Each test builds a miniature repository in a temporary directory: copies of the
handful of real files the generator reads or rewrites (the boundary fixture,
its schema and registry, the two projections, the digest pins and the case
fixtures), and nothing else.  Discovery is replaced with a function returning
chosen roots, so a test can say "a crate appeared" without creating one.  The
discovery function itself is tested separately against a tiny real tree, and
against the whole repository by the corpus test.
"""

from __future__ import annotations

import io
import json
import os
import re
import shutil
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

import build_tool_boundary_sync as sync
import build_tool_conformance as runner

REAL = runner.REPO_ROOT
RUST_BOUNDARY = "starlark-rust-library-rule-consumers"
TS_BOUNDARY = "typescript-workspace-configuration"


def copy_working_set(destination: Path) -> None:
    """Copy exactly the files ``sync-boundary`` reads or rewrites."""

    paths = [
        sync.FIXTURE_PATH,
        sync.SCHEMA_PATH,
        sync.REGISTRY_PATH,
        sync.PYTHON_TEST_PATH,
        *(projection.path for projection in sync.PROJECTIONS),
        *(path for path, _pattern in sync.DIGEST_PINS),
        *(path for path, _pattern in sync.REGISTRY_DIGEST_PINS),
        *(path for path, _pattern, _metric in sync.NATIVE_COUNT_PINS),
        *sync.REGISTRY_BYTE_COPIES,
        sync.LUA_REGISTRY_PROJECTION,
        *(embed.path for embed in sync.GENERATED_EMBEDS),
    ]
    paths += [
        path.relative_to(REAL)
        for path in (REAL / sync.CASES_DIR).glob("*.json")
        if "boundary_sha256" in path.read_text(encoding="utf-8")
        or "registry_sha256" in path.read_text(encoding="utf-8")
    ]
    for relative in set(paths):
        target = destination / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(REAL / relative, target)


def load_boundary(root: Path) -> dict:
    return json.loads((root / sync.FIXTURE_PATH).read_text(encoding="utf-8"))


def roots_of(root: Path, boundary_id: str) -> list[str]:
    document = load_boundary(root)
    return next(b for b in document["boundaries"] if b["id"] == boundary_id)[
        "applies_to"
    ]["exact_roots"]


def snapshot(root: Path) -> dict[Path, bytes | None]:
    result: dict[Path, bytes | None] = {}
    for path in sorted(root.rglob("*")):
        try:
            if path.is_file():
                result[path] = path.read_bytes()
        except PermissionError:  # an unreadable file is part of some scenarios
            result[path] = None
    return result


class SyncBoundaryTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name)
        copy_working_set(self.root)
        # A missing scan root is an error, so the miniature repo has them all.
        for scan_root in sync.SCAN_ROOTS:
            (self.root / scan_root).mkdir(parents=True, exist_ok=True)
        # What discovery "sees": by default exactly what the fixture says.
        self.discovered = {
            RUST_BOUNDARY: roots_of(self.root, RUST_BOUNDARY),
            TS_BOUNDARY: roots_of(self.root, TS_BOUNDARY),
        }

    def invoke(self, *arguments: str) -> tuple[int, str, str]:
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            code = sync.run(
                list(arguments),
                self.root,
                discover=lambda _root: {k: list(v) for k, v in self.discovered.items()},
            )
        return code, out.getvalue(), err.getvalue()

    def pinned_digests(self) -> set[str]:
        found = set()
        for path in snapshot(self.root):
            found.update(
                re.findall(
                    r'"boundary_sha256": "([0-9a-f]{64})"',
                    path.read_text(encoding="utf-8") if path.suffix == ".json" else "",
                )
            )
        return found

    def test_in_sync_tree_passes_check_and_changes_nothing(self) -> None:
        before = snapshot(self.root)
        code, out, _err = self.invoke("--check")
        self.assertEqual(code, 0)
        self.assertIn("in sync", out)
        self.assertEqual(snapshot(self.root), before)

    def test_missing_root_is_added_everywhere(self) -> None:
        new_root = "code/packages/rust/aaa-new-crate"
        self.discovered[RUST_BOUNDARY] = sorted(
            [*self.discovered[RUST_BOUNDARY], new_root],
            key=lambda path: path.encode("utf-8"),
        )
        old_summary = runner._validate_repository_source_input_boundary(
            load_boundary(self.root),
            runner.load_document(self.root / sync.SCHEMA_PATH),
            runner.load_document(self.root / sync.REGISTRY_PATH),
        )
        code, _out, _err = self.invoke()
        self.assertEqual(code, 0)

        self.assertIn(new_root, roots_of(self.root, RUST_BOUNDARY))
        new_digest = runner.repository_source_input_boundary_digest(
            load_boundary(self.root)
        )
        self.assertEqual(self.pinned_digests(), {new_digest})
        for projection in sync.PROJECTIONS:
            self.assertIn(
                f'"{new_root}"', (self.root / projection.path).read_text("utf-8")
            )
        for path, _pattern in sync.DIGEST_PINS:
            self.assertIn(new_digest, (self.root / path).read_text("utf-8"), path)
        test_text = (self.root / sync.PYTHON_TEST_PATH).read_text("utf-8")
        self.assertIn(f'"scope_count": {old_summary["scope_count"] + 1},', test_text)
        self.assertIn(
            f'"authorization_count": {old_summary["authorization_count"] + 1},',
            test_text,
        )
        # The projection is the fixture, byte for byte.
        csharp = (self.root / sync.PROJECTIONS[0].path).read_text("utf-8")
        self.assertIn(
            (self.root / sync.FIXTURE_PATH).read_text("utf-8").rstrip("\n"), csharp
        )

    def test_new_boundary_updates_all_derived_count_pins(self) -> None:
        fixture_path = self.root / sync.FIXTURE_PATH
        fixture = load_boundary(self.root)
        fixture["boundaries"].append(
            {
                "id": "repository-source-input-count-pin-regression",
                "input_origin": "repository",
                "applies_to": {
                    "exact_roots": ["code/packages/go/zz-count-pin-regression"],
                    "descendant_roots": [],
                    "excluded_roots": [],
                },
                "inputs": [
                    {
                        "path": "code/specs/fixtures/build-tool-v1/"
                        "count-pin-regression-input.json",
                        "role": "cross_package_exact",
                    }
                ],
                "reason": "A unique synthetic input exercises every derived row count.",
                "owner": "build-tool-shared-and-generated-boundary-source-input-contract",
            }
        )
        fixture["boundaries"].sort(key=lambda entry: entry["id"].encode("utf-8"))
        fixture_path.write_text(sync._dump(fixture), encoding="utf-8", newline="\n")

        expected = runner._validate_repository_source_input_boundary(
            fixture,
            runner.load_document(self.root / sync.SCHEMA_PATH),
            runner.load_document(self.root / sync.REGISTRY_PATH),
        )
        expected_paths = len(
            {
                item["path"]
                for boundary in fixture["boundaries"]
                for item in boundary["inputs"]
            }
        )
        expected_boundary_count = expected["boundary_count"]
        expected_input_count = expected["input_count"]
        self.assertEqual(self.invoke()[0], 0)

        swift = (
            self.root
            / next(
                path
                for path, _pattern, metric in sync.NATIVE_COUNT_PINS
                if path.suffix == ".swift"
            )
        ).read_text("utf-8")
        self.assertRegex(
            swift,
            rf"#expect\(checked\.boundaries\.count == {expected_boundary_count}\)",
        )
        self.assertRegex(
            swift,
            rf"#expect\(checked\.boundaries\.flatMap\(\\\.inputs\)"
            rf"\.count == {expected_input_count}\)",
        )
        self.assertRegex(
            swift,
            rf"#expect\(Set\(checked\.boundaries\.flatMap\(\\\.inputs\)"
            rf"\.map\(\\\.path\)\)\.count == {expected_paths}\)",
        )
        csharp = (
            self.root
            / next(
                path
                for path, _pattern, metric in sync.NATIVE_COUNT_PINS
                if path.suffix == ".cs"
            )
        ).read_text("utf-8")
        self.assertRegex(
            csharp,
            rf"Assert\.Equal\({expected_boundary_count},\s*checkedBoundary"
            rf"\.RootElement\.GetProperty\(\"boundaries\"\)\.GetArrayLength\(\)\);",
        )
        corpus = (self.root / sync.PYTHON_TEST_PATH).read_text("utf-8")
        self.assertIn(
            'summary["repository_source_boundary_count"], '
            f"{expected_boundary_count})",
            corpus,
        )
        self.assertIn(
            'summary["repository_source_input_count"], '
            f"{expected_input_count})",
            corpus,
        )
        self.assertIn(
            f'"boundary_count": {expected_boundary_count},', corpus
        )
        self.assertIn(f'"input_count": {expected_input_count},', corpus)
        self.assertIn(f'"scope_count": {expected["scope_count"]},', corpus)
        self.assertIn(
            f'"authorization_count": {expected["authorization_count"]},', corpus
        )
        new_digest = runner.repository_source_input_boundary_digest(
            load_boundary(self.root)
        )
        self.assertEqual(self.pinned_digests(), {new_digest})
        for path, _pattern in sync.DIGEST_PINS:
            self.assertIn(new_digest, (self.root / path).read_text("utf-8"), path)
        for projection in sync.PROJECTIONS:
            self.assertIn(
                "repository-source-input-count-pin-regression",
                (self.root / projection.path).read_text("utf-8"),
            )
        after_first = snapshot(self.root)
        code, out, _err = self.invoke()
        self.assertEqual(code, 0)
        self.assertIn("nothing to do", out)
        self.assertEqual(snapshot(self.root), after_first)

    def test_native_count_pins_fail_closed_when_missing_or_duplicated(self) -> None:
        for path, pattern, _metric in sync.NATIVE_COUNT_PINS:
            target = self.root / path
            original = target.read_text("utf-8")
            match = re.search(pattern, original)
            self.assertIsNotNone(match, path)
            assert match is not None
            for state in ("missing", "duplicated"):
                with self.subTest(path=path, state=state):
                    if state == "missing":
                        changed = original[: match.start()] + original[match.end() :]
                    else:
                        changed = original + "\n" + match.group(0) + "\n"
                    target.write_text(changed, encoding="utf-8", newline="\n")
                    self.assert_refuses_without_writing(
                        "expected exactly one match of the pinned-format pattern"
                    )
            target.write_text(original, encoding="utf-8", newline="\n")

    def test_removed_root_is_dropped(self) -> None:
        dropped = self.discovered[TS_BOUNDARY].pop()
        old_summary = runner._validate_repository_source_input_boundary(
            load_boundary(self.root),
            runner.load_document(self.root / sync.SCHEMA_PATH),
            runner.load_document(self.root / sync.REGISTRY_PATH),
        )
        code, _out, _err = self.invoke()
        self.assertEqual(code, 0)
        self.assertNotIn(dropped, roots_of(self.root, TS_BOUNDARY))
        for projection in sync.PROJECTIONS:
            self.assertNotIn(
                f'"{dropped}"', (self.root / projection.path).read_text("utf-8")
            )
        self.assertIn(
            f'"scope_count": {old_summary["scope_count"] - 1},',
            (self.root / sync.PYTHON_TEST_PATH).read_text("utf-8"),
        )

    def test_second_run_is_idempotent(self) -> None:
        self.discovered[RUST_BOUNDARY].append("code/packages/rust/zzz-new-crate")
        self.assertEqual(self.invoke()[0], 0)
        after_first = snapshot(self.root)
        code, out, _err = self.invoke()
        self.assertEqual(code, 0)
        self.assertIn("nothing to do", out)
        self.assertEqual(snapshot(self.root), after_first)

    def test_check_fails_when_out_of_sync_and_names_the_fix(self) -> None:
        self.discovered[RUST_BOUNDARY].append("code/packages/rust/zzz-new-crate")
        before = snapshot(self.root)
        code, _out, err = self.invoke("--check")
        self.assertEqual(code, 1)
        self.assertIn(sync.SYNC_COMMAND, err)
        self.assertIn("+ " + RUST_BOUNDARY + ": code/packages/rust/zzz-new-crate", err)
        self.assertIn("boundary digest:", err)
        self.assertEqual(snapshot(self.root), before, "--check must not write")
        # ... and passes again once synchronised.
        self.assertEqual(self.invoke()[0], 0)
        self.assertEqual(self.invoke("--check")[0], 0)

    def assert_refuses_without_writing(self, expected_fragment: str) -> None:
        before = snapshot(self.root)
        code, _out, err = self.invoke()
        self.assertEqual(code, 2, err)
        self.assertIn(expected_fragment, err)
        self.assertEqual(snapshot(self.root), before)

    def test_unrecognised_digest_pin_format_is_an_error(self) -> None:
        self.discovered[RUST_BOUNDARY].append("code/packages/rust/zzz-new-crate")
        go_path = self.root / sync.DIGEST_PINS[0][0]
        text = go_path.read_text("utf-8").replace("digest != ", "digest == ")
        go_path.write_text(text, encoding="utf-8")
        self.assert_refuses_without_writing("pin format is not recognised")

    def test_missing_pin_file_is_an_error(self) -> None:
        (self.root / sync.DIGEST_PINS[1][0]).unlink()
        self.assert_refuses_without_writing("cannot read")

    def test_unrecognised_projection_format_is_an_error(self) -> None:
        path = self.root / sync.PROJECTIONS[1].path
        path.write_text(
            path.read_text("utf-8").replace("embeddedJSON", "somethingElse"),
            encoding="utf-8",
        )
        self.assert_refuses_without_writing("projection format is not recognised")

    def test_unrecognised_count_pin_format_is_an_error(self) -> None:
        path = self.root / sync.PYTHON_TEST_PATH
        path.write_text(
            path.read_text("utf-8").replace('"scope_count": ', '"scopes": ', 1),
            encoding="utf-8",
        )
        self.assert_refuses_without_writing("file format is not recognised")

    def _first_case_with_boundary_pin(self) -> Path:
        for path in sorted((self.root / sync.CASES_DIR).glob("*.json")):
            if '"boundary_sha256"' in path.read_text("utf-8"):
                return path
        self.fail("no case fixture with a boundary_sha256 pin found")

    def test_malformed_case_pin_is_an_error(self) -> None:
        case = self._first_case_with_boundary_pin()
        original = case.read_text("utf-8")
        updated = original.replace(
            '"boundary_sha256": "', '"boundary_sha256": "not-hex-', 1
        )
        self.assertNotEqual(updated, original)
        case.write_text(updated, encoding="utf-8")
        self.assert_refuses_without_writing("recognised format")

    def test_non_canonical_fixture_is_an_error(self) -> None:
        path = self.root / sync.FIXTURE_PATH
        path.write_text(path.read_text("utf-8").replace("  ", "    ", 1))
        self.assert_refuses_without_writing("not in canonical form")

    def test_emptied_boundary_is_an_error_not_a_silent_write(self) -> None:
        self.discovered[RUST_BOUNDARY] = []
        self.assert_refuses_without_writing("synchronised boundary is invalid")

    def test_digest_pinned_in_unknown_file_is_an_error(self) -> None:
        self.discovered[RUST_BOUNDARY].append("code/packages/rust/zzz-new-crate")
        digest = runner.repository_source_input_boundary_digest(
            load_boundary(self.root)
        )
        stray = self.root / "code/programs/ocaml/build-tool/test/pin.ml"
        stray.parent.mkdir(parents=True)
        stray.write_text(f'let d = "{digest}"\n', encoding="utf-8")
        self.assert_refuses_without_writing("pinned in files this tool does not")

    # ---- fail-closed stale-digest safety net ------------------------------

    def add_root(self) -> None:
        self.discovered[RUST_BOUNDARY].append("code/packages/rust/zzz-new-crate")

    def test_second_stale_copy_in_a_registered_file_is_an_error(self) -> None:
        self.add_root()
        old = runner.repository_source_input_boundary_digest(load_boundary(self.root))
        go_path = self.root / sync.DIGEST_PINS[0][0]
        go_path.write_text(
            go_path.read_text("utf-8") + f'\n// stale copy: "{old}"\n',
            encoding="utf-8",
        )
        self.assert_refuses_without_writing("still contains the stale boundary digest")

    def test_second_stale_copy_under_another_case_key_is_an_error(self) -> None:
        self.add_root()
        old = runner.repository_source_input_boundary_digest(load_boundary(self.root))
        case = self._first_case_with_boundary_pin()
        original = case.read_text("utf-8")
        updated = original.replace(
            '"boundary_sha256"', f'"other_digest": "{old}", "boundary_sha256"', 1
        )
        self.assertNotEqual(updated, original)
        case.write_text(updated, encoding="utf-8")
        self.assert_refuses_without_writing("still contains the stale boundary digest")

    def test_scan_has_no_suffix_allowlist_and_skips_binary_and_narrative(self) -> None:
        self.add_root()
        old = runner.repository_source_input_boundary_digest(load_boundary(self.root))
        programs = self.root / "code/programs/zz"
        programs.mkdir(parents=True)
        (programs / "pin.unheardof").write_text(old, encoding="utf-8")
        self.assert_refuses_without_writing("pin.unheardof")
        (programs / "pin.unheardof").unlink()

        # A binary file that happens to contain the bytes is not a pin site.
        (programs / "blob.bin").write_bytes(b"\0" + old.encode("ascii"))
        # The dated narrative copy is deliberately preserved.
        narrative = self.root / next(iter(sync.NARRATIVE_EXCLUSIONS))
        narrative.parent.mkdir(parents=True, exist_ok=True)
        narrative.write_text(f"validated {old}\n", encoding="utf-8")
        self.assertEqual(self.invoke()[0], 0)
        self.assertIn(old, narrative.read_text("utf-8"))
        # .github is scanned too.
        self.assertIn(".github", sync.SCAN_ROOTS)

    @unittest.skipIf(hasattr(os, "geteuid") and os.geteuid() == 0, "root ignores modes")
    def test_unreadable_file_during_scan_is_an_error(self) -> None:
        self.add_root()
        stray = self.root / "code/programs/zz/secret.txt"
        stray.parent.mkdir(parents=True)
        stray.write_text("x", encoding="utf-8")
        stray.chmod(0)
        self.addCleanup(stray.chmod, 0o644)
        self.assert_refuses_without_writing("cannot be read while scanning")

    @unittest.skipIf(hasattr(os, "geteuid") and os.geteuid() == 0, "root ignores modes")
    def test_unreadable_directory_during_scan_is_an_error(self) -> None:
        self.add_root()
        directory = self.root / "code/programs/zz"
        directory.mkdir(parents=True)
        directory.chmod(0)
        self.addCleanup(directory.chmod, 0o755)
        self.assert_refuses_without_writing("cannot scan a directory")

    def test_symlinked_target_is_refused_and_not_written_through(self) -> None:
        self.add_root()
        victim = self.root.parent / f"{self.root.name}-victim.txt"
        victim.write_text("precious", encoding="utf-8")
        self.addCleanup(victim.unlink)
        pin = self.root / sync.DIGEST_PINS[1][0]
        pin.unlink()
        pin.symlink_to(victim)
        before = snapshot(self.root)
        code, _out, err = self.invoke()
        self.assertEqual(code, 2)
        self.assertIn("symlink", err)
        self.assertEqual(victim.read_text("utf-8"), "precious")
        self.assertTrue(pin.is_symlink())
        self.assertEqual(snapshot(self.root), before)

    def test_target_resolving_outside_the_repository_is_refused(self) -> None:
        outside = self.root.parent / f"{self.root.name}-outside"
        outside.mkdir()
        self.addCleanup(shutil.rmtree, outside)
        (outside / "Hasher.swift").write_text("x", encoding="utf-8")
        parent = self.root / sync.DIGEST_PINS[3][0].parent
        shutil.rmtree(parent)
        parent.parent.mkdir(parents=True, exist_ok=True)
        parent.symlink_to(outside)
        code, _out, err = self.invoke()
        self.assertEqual(code, 2)
        self.assertIn("outside the repository", err)

    def test_write_is_atomic_and_leaves_no_temporary_files(self) -> None:
        requested_modes = (0o600, 0o644) if os.name == "posix" else (None,)
        for requested_mode in requested_modes:
            with self.subTest(requested_mode=requested_mode):
                temporary = tempfile.TemporaryDirectory()
                self.addCleanup(temporary.cleanup)
                root = Path(temporary.name)
                copy_working_set(root)
                for scan_root in sync.SCAN_ROOTS:
                    (root / scan_root).mkdir(parents=True, exist_ok=True)
                discovered = {
                    RUST_BOUNDARY: roots_of(root, RUST_BOUNDARY),
                    TS_BOUNDARY: roots_of(root, TS_BOUNDARY),
                }
                new_root = "code/packages/rust/aaa-new-crate"
                discovered[RUST_BOUNDARY] = sorted(
                    [*discovered[RUST_BOUNDARY], new_root],
                    key=lambda path: path.encode("utf-8"),
                )
                target = root / sync.FIXTURE_PATH
                self.assertNotIn(new_root, roots_of(root, RUST_BOUNDARY))
                if requested_mode is not None:
                    target.chmod(requested_mode)
                    actual_mode = target.stat().st_mode & 0o777
                    self.assertEqual(actual_mode, requested_mode)
                before_mode = target.stat().st_mode & 0o777
                code = sync.run(
                    [],
                    root,
                    discover=lambda _root: {
                        key: list(value) for key, value in discovered.items()
                    },
                )
                self.assertEqual(code, 0)
                self.assertIn(new_root, roots_of(root, RUST_BOUNDARY))
                after_mode = target.stat().st_mode & 0o777
                self.assertEqual(after_mode, before_mode)
                leftovers = [path for path in root.rglob(".*") if path.is_file()]
                self.assertEqual(leftovers, [])

    def test_apply_replaces_a_swapped_in_symlink_instead_of_following_it(self) -> None:
        self.add_root()
        plan = sync.plan(self.root, discover=lambda _r: dict(self.discovered))
        victim = self.root.parent / f"{self.root.name}-victim2.txt"
        victim.write_text("precious", encoding="utf-8")
        self.addCleanup(victim.unlink)
        target = self.root / sync.FIXTURE_PATH
        target.unlink()
        target.symlink_to(victim)
        with self.assertRaises(sync.SyncError):
            sync.apply(plan)
        self.assertEqual(victim.read_text("utf-8"), "precious")

    # ---- the language-registry digest ------------------------------------

    def change_registry(self) -> tuple[str, str]:
        """Edit the checked registry; return ``(old_digest, new_digest)``."""

        path = self.root / sync.REGISTRY_PATH
        document = json.loads(path.read_text("utf-8"))
        old = runner.source_input_registry_digest(document)
        document["universal_inputs"]["build_filenames"].append("BUILD_zz_test")
        path.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
        return old, runner.source_input_registry_digest(document)

    def without_embeds(self):
        """Pretend the generated embeds were regenerated (they are tested apart).

        Their digests are moved to the registry's current digest and the
        embeds are then ignored; ``test_stale_generated_embed...`` covers the
        real check.
        """

        digest = runner.source_input_registry_digest(
            runner.load_document(self.root / sync.REGISTRY_PATH)
        )
        for embed in sync.GENERATED_EMBEDS:
            if embed.digest_pattern:
                path = self.root / embed.path
                path.write_text(
                    re.sub(
                        embed.digest_pattern,
                        rf"\g<1>{digest}\g<3>",
                        path.read_text("utf-8"),
                    ),
                    encoding="utf-8",
                )
        return mock.patch.object(sync, "GENERATED_EMBEDS", ())

    def test_registry_change_propagates_to_every_copy(self) -> None:
        old, new = self.change_registry()
        self.assertNotEqual(old, new)
        registry_text = (self.root / sync.REGISTRY_PATH).read_text("utf-8")
        with self.without_embeds():
            code, _out, err = self.invoke()
        self.assertEqual(code, 0, err)
        for path, _pattern in sync.REGISTRY_DIGEST_PINS:
            text = (self.root / path).read_text("utf-8")
            self.assertIn(new, text, path)
            self.assertNotIn(old, text, path)
        for path in sync.REGISTRY_BYTE_COPIES:
            self.assertEqual((self.root / path).read_text("utf-8"), registry_text)
        lua = (self.root / sync.LUA_REGISTRY_PROJECTION).read_text("utf-8")
        self.assertIn(f'digest = "{new}"', lua)
        self.assertEqual(
            lua,
            sync.render_lua_registry(
                runner.load_document(self.root / sync.REGISTRY_PATH), new
            ),
        )
        pinned = 0
        for path in (self.root / sync.CASES_DIR).glob("*.json"):
            found = re.findall(
                r'"registry_sha256": "([0-9a-f]{64})"', path.read_text("utf-8")
            )
            pinned += len(found)
            self.assertEqual(set(found) - {new}, set(), path.name)
        self.assertGreater(pinned, 0)
        # The boundary field follows, and so do the C#/Swift projections.
        self.assertEqual(
            load_boundary(self.root)["language_source_input_registry_sha256"], new
        )
        for projection in sync.PROJECTIONS:
            self.assertIn(new, (self.root / projection.path).read_text("utf-8"))
        # A file that pins both digests keeps each one in its own place.
        cs = (self.root / sync.REGISTRY_DIGEST_PINS[0][0]).read_text("utf-8")
        boundary = runner.repository_source_input_boundary_digest(
            load_boundary(self.root)
        )
        self.assertIn(boundary, cs)
        with self.without_embeds():
            self.assertEqual(self.invoke("--check")[0], 0)

    def test_stale_generated_embed_fails_and_names_the_generator(self) -> None:
        self.change_registry()
        before = snapshot(self.root)
        for arguments in ((), ("--check",)):
            code, _out, err = self.invoke(*arguments)
            self.assertEqual(code, 2, err)
            self.assertEqual(snapshot(self.root), before, "nothing may be written")
        for embed in sync.GENERATED_EMBEDS:
            self.assertIn(str(embed.path), err)
            self.assertIn(embed.generator, err)
        self.assertIn("generate-language-source-input-registry.ps1", err)
        self.assertIn("generate-source-input-registries.ps1", err)
        self.assertIn("sync_source_input_registry.py", err)

    def test_generated_digest_beside_stale_data_is_never_rewritten(self) -> None:
        path = self.root / next(
            e.path for e in sync.GENERATED_EMBEDS if e.digest_pattern
        )
        stale = "1" * 64
        text = re.sub(
            sync.GENERATED_EMBEDS[0].digest_pattern,
            rf"\g<1>{stale}\g<3>",
            path.read_text("utf-8"),
        )
        path.write_text(text, encoding="utf-8")
        code, _out, err = self.invoke()
        self.assertEqual(code, 2)
        self.assertIn(stale, err)
        self.assertEqual(path.read_text("utf-8"), text)

    def test_unregistered_stale_registry_pin_is_an_error(self) -> None:
        old, _new = self.change_registry()
        stray = self.root / "code/programs/ocaml/build-tool/test/pin.ml"
        stray.parent.mkdir(parents=True)
        stray.write_text(f'let d = "{old}"\n', encoding="utf-8")
        embeds = self.without_embeds()
        before = snapshot(self.root)
        with embeds:
            code, _out, err = self.invoke()
        self.assertEqual(code, 2)
        self.assertIn("pin.ml", err)
        self.assertIn("registry", err)
        self.assertEqual(snapshot(self.root), before)

    def test_stale_registry_copy_inside_a_rewritten_file_is_an_error(self) -> None:
        old, _new = self.change_registry()
        path = self.root / sync.REGISTRY_DIGEST_PINS[0][0]
        path.write_text(
            path.read_text("utf-8") + f'\n// stale: "{old}"\n', encoding="utf-8"
        )
        with self.without_embeds():
            code, _out, err = self.invoke()
        self.assertEqual(code, 2)
        self.assertIn("still contains the stale registry digest", err)

    def test_check_flags_a_swift_hand_pin_alone(self) -> None:
        """The #20600 / #20623 incident: everything synced except Hasher.swift."""

        swift = self.root / next(
            p for p, _ in sync.REGISTRY_DIGEST_PINS if p.name == "Hasher.swift"
        )
        good = runner.source_input_registry_digest(
            runner.load_document(self.root / sync.REGISTRY_PATH)
        )
        swift.write_text(
            swift.read_text("utf-8").replace(good, "7" * 64), encoding="utf-8"
        )
        before = snapshot(self.root)
        code, _out, err = self.invoke("--check")
        self.assertEqual(code, 1, err)
        self.assertIn("REGISTRY digest", err)
        self.assertIn(str(swift.relative_to(self.root)), err)
        self.assertNotIn("stale BOUNDARY digest", err)
        self.assertEqual(snapshot(self.root), before)
        self.assertEqual(self.invoke()[0], 0)
        self.assertIn(good, swift.read_text("utf-8"))
        self.assertEqual(self.invoke("--check")[0], 0)

    def test_check_flags_a_stale_byte_copy(self) -> None:
        copy = self.root / sync.REGISTRY_BYTE_COPIES[0]
        copy.write_text(copy.read_text("utf-8") + "\n", encoding="utf-8")
        code, _out, err = self.invoke("--check")
        self.assertEqual(code, 1)
        self.assertIn(str(sync.REGISTRY_BYTE_COPIES[0]), err)

    def test_misplaced_lua_entry_is_flagged_and_repaired(self) -> None:
        # The real incident: a new registry entry pasted inside its neighbour,
        # with the digest correct.  Only the data is wrong.
        lua = self.root / sync.LUA_REGISTRY_PROJECTION
        good = lua.read_text("utf-8")
        lines = good.split("\n")
        reason = next(i for i, line in enumerate(lines) if '["reason"] = ' in line)
        moved = lines[:reason] + lines[reason + 1 :]
        moved.insert(len(moved) - 3, lines[reason])
        lua.write_text("\n".join(moved), encoding="utf-8")
        code, _out, err = self.invoke("--check")
        self.assertEqual(code, 1)
        self.assertIn(str(sync.LUA_REGISTRY_PROJECTION), err)
        self.assertEqual(self.invoke()[0], 0)
        self.assertEqual(lua.read_text("utf-8"), good)
        self.assertEqual(self.invoke("--check")[0], 0)

    def test_lua_rendering_refuses_unknown_value_types(self) -> None:
        for bad in (1.5, None):
            with self.subTest(bad), self.assertRaises(sync.SyncError):
                sync.render_lua_registry({"x": bad}, "0" * 64)

    def test_lua_strings_are_escaped(self) -> None:
        text = sync.render_lua_registry({"k": 'a"b\\c\nd\x01'}, "0" * 64)
        self.assertIn('["k"] = "a\\"b\\\\c\\nd\\001",', text)

    def test_check_names_a_stale_boundary_pin_as_boundary(self) -> None:
        go = self.root / sync.DIGEST_PINS[0][0]
        digest = runner.repository_source_input_boundary_digest(
            load_boundary(self.root)
        )
        go.write_text(go.read_text("utf-8").replace(digest, "8" * 64), encoding="utf-8")
        code, _out, err = self.invoke("--check")
        self.assertEqual(code, 1)
        self.assertIn("stale BOUNDARY digest", err)
        self.assertNotIn("stale REGISTRY digest", err)

    def test_in_sync_registry_writes_nothing(self) -> None:
        before = snapshot(self.root)
        code, out, _err = self.invoke()
        self.assertEqual(code, 0)
        self.assertIn("nothing to do", out)
        self.assertEqual(snapshot(self.root), before)

    def test_unrecognised_registry_pin_format_is_an_error(self) -> None:
        path = self.root / sync.REGISTRY_DIGEST_PINS[9][0]  # Hasher.swift
        path.write_text(
            path.read_text("utf-8").replace(
                "languageSourceInputRegistryDigest =", "renamedDigest ="
            ),
            encoding="utf-8",
        )
        self.assert_refuses_without_writing("registry-digest pin")


class RealCorpusTests(unittest.TestCase):
    def test_every_case_fixture_pins_the_current_digest(self) -> None:
        """No case carries a deliberately wrong digest.

        ``sync-boundary`` rewrites every ``boundary_sha256`` in the cases.  If a
        negative case ever needs a wrong digest, exclude it from ``CASE_PIN``
        explicitly and change this test; making that decision visible is the
        point.
        """

        digest = runner.repository_source_input_boundary_digest(
            runner.load_document(REAL / sync.FIXTURE_PATH)
        )
        seen = 0
        for path in sorted((REAL / sync.CASES_DIR).glob("*.json")):
            text = path.read_text(encoding="utf-8")
            for value in re.findall(r'"boundary_sha256": "([^"]*)"', text):
                seen += 1
                self.assertEqual(value, digest, path.name)
        self.assertGreater(seen, 0)


class RealRegistryCopiesTests(unittest.TestCase):
    """The committed copies really are in sync (what CI's --check enforces)."""

    def test_every_registry_copy_matches_the_registry(self) -> None:
        registry = runner.load_document(REAL / sync.REGISTRY_PATH)
        digest = runner.source_input_registry_digest(registry)
        fixture_bytes = (REAL / sync.REGISTRY_PATH).read_bytes()
        for path in sync.REGISTRY_BYTE_COPIES:
            self.assertEqual((REAL / path).read_bytes(), fixture_bytes, path)
        self.assertEqual(
            (REAL / sync.LUA_REGISTRY_PROJECTION).read_text("utf-8"),
            sync.render_lua_registry(registry, digest),
        )
        for path, pattern in sync.REGISTRY_DIGEST_PINS:
            match = re.search(pattern, (REAL / path).read_text("utf-8"))
            self.assertIsNotNone(match, path)
            self.assertEqual(match.group(2), digest, path)
        sync.check_generated_embeds(REAL, registry, digest)


class DiscoveryTests(unittest.TestCase):
    """``expected_repository_source_exact_roots`` on a tiny, real directory tree."""

    def test_finds_rust_starlark_consumer_and_typescript_workspace_root(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            (root / "code/programs").mkdir(parents=True)
            (root / "code/packages/python").mkdir(parents=True)
            (root / "code/packages/python/pyproject.toml").write_text(
                "[tool.uv.workspace]\nmembers = []\n[tool.uv.sources]\n",
                encoding="utf-8",
            )
            crate = root / "code/packages/rust/zz-demo"
            crate.mkdir(parents=True)
            (crate / "BUILD").write_text(
                'load("code/packages/starlark/library-rules/rust_library.star", "x")\n',
                encoding="utf-8",
            )
            ts = root / "code/packages/typescript/zz-demo"
            ts.mkdir(parents=True)
            (ts / "BUILD").write_text("npm install\n", encoding="utf-8")
            (ts / "tsconfig.json").write_text(
                '{"extends": "../tsconfig.base.json"}', encoding="utf-8"
            )
            # A TypeScript package that does not extend the base is not a root.
            other = root / "code/packages/typescript/zz-other"
            other.mkdir()
            (other / "BUILD").write_text("npm install\n", encoding="utf-8")
            (other / "tsconfig.json").write_text("{}", encoding="utf-8")

            roots = runner.expected_repository_source_exact_roots(root)

        self.assertEqual(roots[RUST_BOUNDARY], ["code/packages/rust/zz-demo"])
        self.assertEqual(roots[TS_BOUNDARY], ["code/packages/typescript/zz-demo"])
        self.assertEqual(roots["starlark-go-library-rule-consumers"], [])

    def make_tree(self, root: Path, members: str = "") -> Path:
        (root / "code/packages/python").mkdir(parents=True)
        (root / "code/packages/python/pyproject.toml").write_text(
            f"[tool.uv.workspace]\nmembers = [{members}]\n[tool.uv.sources]\n",
            encoding="utf-8",
        )
        (root / "code/programs").mkdir(parents=True)
        return root

    def test_workspace_member_escaping_the_python_tree_is_rejected(self) -> None:
        for member in ("../../programs/x", "/etc", "a/../../b"):
            with self.subTest(member=member), tempfile.TemporaryDirectory() as raw:
                root = self.make_tree(Path(raw), f'"{member}"')
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.expected_repository_source_exact_roots(root)
                self.assertEqual(
                    raised.exception.code, "BOUNDARY_DISCOVERY_MEMBER_ESCAPES"
                )

    def test_oversized_discovery_input_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = self.make_tree(Path(raw))
            big = root / "code/packages/rust/big"
            big.mkdir(parents=True)
            (big / "BUILD").write_bytes(b"#" * (1024 * 1024 + 1))
            with self.assertRaises(runner.ConformanceError) as raised:
                runner.expected_repository_source_exact_roots(root)
            self.assertEqual(raised.exception.code, "BOUNDARY_DISCOVERY_FILE_TOO_LARGE")

    def test_symlinked_build_and_tsconfig_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = self.make_tree(Path(raw))
            real = root / "real.txt"
            real.write_text("x", encoding="utf-8")
            pkg = root / "code/packages/rust/linked"
            pkg.mkdir(parents=True)
            (pkg / "BUILD").symlink_to(real)
            with self.assertRaises(runner.ConformanceError) as raised:
                runner.expected_repository_source_exact_roots(root)
            self.assertEqual(raised.exception.code, "BOUNDARY_DISCOVERY_SYMLINK")
        with tempfile.TemporaryDirectory() as raw:
            root = self.make_tree(Path(raw))
            pkg = root / "code/packages/typescript/linked"
            pkg.mkdir(parents=True)
            (pkg / "BUILD").write_text("npm install\n", encoding="utf-8")
            (root / "real.json").write_text("{}", encoding="utf-8")
            (pkg / "tsconfig.json").symlink_to(root / "real.json")
            with self.assertRaises(runner.ConformanceError) as raised:
                runner.expected_repository_source_exact_roots(root)
            self.assertEqual(raised.exception.code, "BOUNDARY_DISCOVERY_SYMLINK")

    @unittest.skipIf(hasattr(os, "geteuid") and os.geteuid() == 0, "root ignores modes")
    def test_unreadable_directory_fails_instead_of_being_omitted(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = self.make_tree(Path(raw))
            hidden = root / "code/packages/rust/hidden"
            hidden.mkdir(parents=True)
            hidden.chmod(0)
            try:
                with self.assertRaises(runner.ConformanceError) as raised:
                    runner.expected_repository_source_exact_roots(root)
            finally:
                hidden.chmod(0o755)
            self.assertEqual(raised.exception.code, "BOUNDARY_DISCOVERY_UNREADABLE")

    def test_generated_directories_are_pruned(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = self.make_tree(Path(raw))
            for name in ("node_modules", "target", ".venv", "dist", "bin"):
                vendored = root / "code/packages/rust/pkg" / name / "inner"
                vendored.mkdir(parents=True)
                (vendored / "BUILD").write_text(
                    'load("code/packages/starlark/library-rules/rust_library.star")\n',
                    encoding="utf-8",
                )
            roots = runner.expected_repository_source_exact_roots(root)
        self.assertEqual(roots[RUST_BOUNDARY], [])


if __name__ == "__main__":
    unittest.main()
