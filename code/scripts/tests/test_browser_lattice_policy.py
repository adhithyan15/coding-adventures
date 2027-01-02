"""Tests for the no-Lattice-compiler-in-the-browser check, on in-memory files."""

from __future__ import annotations

import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import browser_lattice_policy as policy

APP = "code/programs/typescript/demo/"
BROWSER = (
    'import { transpileLatticeInBrowser } from\n'
    '  "@coding-adventures/lattice-transpiler/src/browser.js";\n'
)
PACKAGE = 'import { transpileLattice } from "@coding-adventures/lattice-transpiler";\n'


def check(
    files: dict[str, str],
    pending: frozenset[str] = frozenset(),
    base: frozenset[str] | None = None,
) -> list[str]:
    return policy.findings({APP + "index.html": "", **files}, pending, base)


def pending_json(*paths: str) -> str:
    return json.dumps(
        {"schema": 1, "entries": [{"path": p, "reason": "r", "reference": "x"} for p in paths]}
    )


class BrowserLatticePolicyTest(unittest.TestCase):
    def test_build_time_import_is_clean(self) -> None:
        self.assertEqual(check({APP + "src/main.tsx": 'import "./app.lattice";\n'}), [])

    def test_browser_build_is_refused_even_in_a_test(self) -> None:
        for path in (APP + "src/styles.ts", APP + "src/styles.test.ts"):
            problems = check({path: BROWSER})
            self.assertEqual(len(problems), 1, path)
            self.assertIn(path, problems[0])

    def test_other_import_forms_are_refused(self) -> None:
        spec = "../../../../packages/typescript/lattice-transpiler/src/browser.ts"
        for text in (
            f'await import("{spec}");',
            f"require('{spec}');",
            f'import "{spec}";',
        ):
            self.assertEqual(len(check({APP + "src/a.ts": text})), 1, text)

    def test_package_import_is_refused_only_when_it_ships(self) -> None:
        self.assertEqual(len(check({APP + "src/styles.ts": PACKAGE})), 1)
        self.assertEqual(check({APP + "src/styles.test.ts": PACKAGE}), [])
        self.assertEqual(check({APP + "scripts/gen.ts": PACKAGE}), [])
        # A program without a page is not sent to a browser.
        self.assertEqual(
            policy.findings({"code/programs/typescript/cli/src/a.ts": PACKAGE}, frozenset()),
            [],
        )

    def test_vite_alias_is_not_an_import(self) -> None:
        config = '"@coding-adventures/lattice-transpiler": "x/lattice-transpiler/src/index.ts",'
        self.assertEqual(check({APP + "src/a.ts": config}), [])

    def test_lattice_docs_is_exempt(self) -> None:
        path = "code/programs/typescript/lattice-docs/src/play.ts"
        self.assertEqual(policy.findings({path: BROWSER}, frozenset()), [])

    def test_pending_entry_is_tolerated_and_must_not_go_stale(self) -> None:
        path = APP + "src/styles.ts"
        pending = frozenset({path})
        self.assertEqual(check({path: PACKAGE}, pending), [])
        stale = check({path: 'import "./app.lattice";'}, pending)
        self.assertEqual(len(stale), 1)
        self.assertIn("remove it", stale[0])

    def test_comments_and_line_breaks_do_not_hide_an_import(self) -> None:
        name = "@coding-adventures/lattice-lexer"
        for text in (
            f'await import(/* @vite-ignore */ "{name}");',
            f'await import(\n  // why\n  "{name}"\n);',
            f'import {{ x }} from /* a */ /* b */ "{name}";',
            f'require /* c */ ( "{name}" );',
            f'new Worker(new URL("../node_modules/{name}/index.js", import.meta.url));',
        ):
            self.assertEqual(len(check({APP + "src/a.ts": text})), 1, text)

    def test_every_compiler_package_is_refused_as_a_path_segment(self) -> None:
        for package in sorted(policy.SEGMENTS):
            for spec in (
                f"@coding-adventures/{package}",
                f"../../../../packages/typescript/{package}",
                f"../../../../packages/typescript/{package}/src/index.ts?x",
            ):
                self.assertEqual(len(check({APP + "src/a.ts": f'import "{spec}";'})), 1, spec)
        for spec in ("./lattice-lexer-notes", "@coding-adventures/vite-plugin-lattice"):
            self.assertEqual(check({APP + "src/a.ts": f'import "{spec}";'}), [], spec)

    def test_globs_that_name_the_compiler_are_refused(self) -> None:
        for call in (
            'import.meta.glob("../../packages/typescript/lattice-parser/src/*.ts")',
            'import.meta.glob<string>([\n "./a/*.ts", "../x/lattice-*/src/*.ts"], { eager: true })',
            'import.meta.glob("../x/lattice-{lexer,parser}/src/*.ts")',
        ):
            self.assertEqual(len(check({APP + "src/a.ts": call})), 1, call)
        self.assertEqual(check({APP + "src/a.ts": 'import.meta.glob("./styles/*.lattice")'}), [])

    def test_a_long_run_of_spaces_after_a_glob_is_scanned_quickly(self) -> None:
        text = "import.meta.glob" + " " * 20_000
        start = time.perf_counter()
        self.assertEqual(check({APP + "src/a.ts": text}), [])
        self.assertLess(time.perf_counter() - start, 1.0)
        # The call is still recognised across the same run.
        call = text + '<string> ("../x/lattice-lexer/*.ts")'
        self.assertEqual(len(check({APP + "src/a.ts": call})), 1)

    def test_pages_and_files_outside_src_are_scanned(self) -> None:
        link = '<script type="module" src="/x/lattice-transpiler/src/index.ts"></script>'
        inline = '<script type="module">import "@coding-adventures/lattice-parser";</script>'
        for text in (link, inline):
            self.assertEqual(len(policy.findings({APP + "index.html": text}, frozenset())), 1)
        self.assertEqual(len(check({APP + "boot.ts": PACKAGE})), 1)
        self.assertEqual(len(check({APP + "public/sw.js": PACKAGE})), 1)

    def test_tooling_is_checked_once_the_app_imports_it(self) -> None:
        for helper in ("tests/styles.ts", "src/styles.spec.ts"):
            files = {APP + helper: PACKAGE}
            self.assertEqual(check(files), [], helper)
            target = "../" + helper if helper.startswith("tests") else "./styles.spec"
            files[APP + "src/main.ts"] = f'import "{target}";'
            self.assertEqual(len(check(files)), 1, helper)
        page = '<script type="module" src="/tests/styles.ts"></script>'
        files = {APP + "index.html": page, APP + "tests/styles.ts": PACKAGE}
        self.assertEqual(len(policy.findings(files, frozenset())), 1)

    def test_pending_may_not_grow(self) -> None:
        path = APP + "src/styles.ts"
        files = {path: PACKAGE}
        listed = frozenset({path})
        self.assertEqual(check(files, listed, listed), [])
        self.assertEqual(check(files, listed, None), [])
        grown = check(files, listed, frozenset())
        self.assertEqual(len(grown), 1)
        self.assertIn("only shrink", grown[0])

    def test_pending_file_is_validated(self) -> None:
        self.assertEqual(policy.parse_pending(pending_json("a"), "f"), frozenset({"a"}))
        for bad in ("{", "[]", '{"schema": true, "entries": []}', pending_json("a", "a"),
                    '{"schema": 1, "entries": [{"path": "a"}]}'):
            with self.assertRaises(policy.PolicyError):
                policy.parse_pending(bad, "f")


class HostTest(unittest.TestCase):
    """The thin host layer, against real files in a temporary directory."""

    def setUp(self) -> None:
        holder = tempfile.TemporaryDirectory()
        self.addCleanup(holder.cleanup)
        self.root = Path(holder.name)

    def write(self, path: str, text: str) -> Path:
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")
        return target

    def link(self, path: str, target: Path) -> None:
        (self.root / path).parent.mkdir(parents=True, exist_ok=True)
        try:
            os.symlink(target, self.root / path)
        except (OSError, NotImplementedError) as error:  # Windows without the right
            self.fail(f"cannot create a symlink: {error}")

    def test_read_capped_refuses_links_and_oversize_files(self) -> None:
        small = self.write("small.ts", "x")
        big = self.write("big.ts", "x" * (policy.MAX_BYTES + 1))
        full = self.write("full.ts", "x" * policy.MAX_BYTES)
        self.link("link.ts", small)
        self.assertEqual(policy.read_capped(small), ("x", None))
        self.assertIsNone(policy.read_capped(full)[1])
        self.assertIn("larger", policy.read_capped(big)[1])
        self.assertEqual(policy.read_capped(self.root / "link.ts"), (None, "is a symlink"))
        self.assertIsNotNone(policy.read_capped(self.root / "missing.ts")[1])

    def test_load_reports_what_it_skips(self) -> None:
        self.write(APP + "index.html", "")
        outside = self.write("outside/real.ts", PACKAGE)
        self.link(APP + "src/linked.ts", outside)
        self.link(APP + "src/folder", outside.parent)
        self.write(APP + "src/huge.ts", "x" * (policy.MAX_BYTES + 1))
        listed = [APP + name for name in ("index.html", "src/linked.ts", "src/folder", "src/huge.ts")]
        files, skipped = policy.load(self.root, listed)
        self.assertEqual(sorted(files), [APP + "index.html"])
        self.assertEqual(len(skipped), 3)

    def test_main_compares_the_pending_list_with_the_base_ref(self) -> None:
        def git(*args: str) -> None:
            subprocess.run(
                ["git", "-c", "user.email=t@t", "-c", "user.name=t", *args],
                cwd=self.root, check=True, capture_output=True,
            )

        def run(*args: str) -> tuple[int, str]:
            out = io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
                code = policy.main(["--repo-root", str(self.root), *args])
            return code, out.getvalue()

        styles = APP + "src/styles.ts"
        self.write(APP + "index.html", "")
        self.write(styles, PACKAGE)
        self.write(policy.PENDING_FILE, pending_json(styles))
        git("init", "-q")
        git("add", "-A")
        git("commit", "-qm", "one")
        self.assertEqual(run("--base-ref", "HEAD")[0], 0)

        more = APP + "src/more.ts"
        self.write(more, PACKAGE)
        self.write(policy.PENDING_FILE, pending_json(styles, more))
        git("add", "-A")
        code, output = run("--base-ref", "HEAD")
        self.assertEqual(code, 1)
        self.assertIn("only shrink", output)
        self.assertEqual(run("--base-ref", "no-such-ref")[0], 2)
        self.assertEqual(run("--base-ref=--output=x")[0], 2)


if __name__ == "__main__":
    unittest.main()
