"""Tests for the no-Lattice-compiler-in-the-browser check, on in-memory files."""

from __future__ import annotations

import sys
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


def check(files: dict[str, str], pending: frozenset[str] = frozenset()) -> list[str]:
    return policy.findings({APP + "index.html": "", **files}, pending)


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


if __name__ == "__main__":
    unittest.main()
