"""Tests for code/scripts/hld_host_imports.py (spec HLD01, section 5.0).

The rules are exercised against an in-memory ``FakeRepo``; each rule has a
negative control (the breach is reported) beside the clean shape that must pass.
Only ``GitRepoTests`` touches a real repository, a throwaway one in a temporary
directory, with every ``GIT_*`` variable removed from the child's environment.
"""

from __future__ import annotations

import importlib.util
import io
import json
import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "hld_host_imports.py"
SPEC = importlib.util.spec_from_file_location("hld_host_imports", SCRIPT)
assert SPEC and SPEC.loader
hld = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = hld
SPEC.loader.exec_module(hld)

PKG = hld.PACKAGE
OUTSIDE = "code/programs/typescript/ladder/src/main.ts"
UP = "../../../../packages/typescript/human-language-data"


def violators(*pairs: tuple[str, str]) -> str:
    return hld.render_violators(list(pairs))


def consumers(*entries: str) -> str:
    return json.dumps({"comment": "c", "consumers": list(entries)})


class FakeRepo:
    """Files in the checkout, files at the base ref, and a history."""

    def __init__(self, files=None, base=None, history=(), shallow=False):
        self.files = dict(files or {})
        self.base = dict(base or {})
        self.history = set(history) | set(self.base)
        self.shallow = shallow

    def source_files(self):
        return [p for p in self.files if p.startswith(f"{PKG}/src/")]

    def outside_files(self):
        return [
            p
            for p, text in self.files.items()
            if not p.startswith(f"{PKG}/") and text is not None and "human-language-data" in text
        ]

    def read(self, path):
        return self.files.get(path)

    def read_base(self, ref, path):
        return self.base.get(path)

    def existed_in_history(self, ref, path):
        if self.shallow:
            raise hld.ListError("history is shallow")
        return path in self.history


def source(name: str, text: str) -> dict[str, str]:
    return {f"{PKG}/src/{name}": text}


def breaches(text: str, name: str = "src/lib.ts") -> set[str]:
    return set(hld.check_source(name, text)[0])


class TokenizerTests(unittest.TestCase):
    def test_comments_and_strings_are_not_code(self):
        text = """
        // process.argv
        /* import fs from "node:fs";
           setTimeout() */
        const a = "process.exit() fetch()";
        const b = 'it\\'s Date.now()';
        const c = `plain fetch() ${1 + 1} and Math.random()`;
        const d = /process|fetch['"`]/g;
        #!not a shebang here
        """
        self.assertEqual(breaches(text), set())

    def test_template_substitutions_are_code(self):
        text = "const a = `x ${ {k: `y ${process.pid}`}.k } z ${Date.now()}`; fetch();"
        self.assertEqual(breaches(text), {"process.pid", "Date.now", "fetch"})

    def test_division_is_not_a_regex(self):
        for left in ("a", "(a)", "b[0]", "a!", "2", "'s'"):
            with self.subTest(left=left):
                self.assertEqual(breaches(f"x = {left} / performance.now() / 2;"), {"performance"})

    def test_regex_after_a_keyword_hides_its_own_text(self):
        self.assertEqual(breaches("function f() { return /'fetch/.source; }"), set())

    def test_escapes_cannot_hide_a_name_or_specifier(self):
        self.assertEqual(
            breaches('proc\\u0065ss.pid; import x from "node\\u003a\\x66s";'),
            {"process.pid", "node:fs"},
        )

    def test_shebang_numbers_and_line_numbers(self):
        found, _ = hld.check_source("src/a.ts", "#!/usr/bin/env node\nx = .5e+3 + 1_000;\n\nfetch();\n")
        self.assertEqual(found, {"fetch": 4})
        self.assertEqual(hld.tokenize("#!only"), [])

    def test_every_line_terminator_ends_a_line_comment(self):
        for end in ("\n", "\r", "\u2028", "\u2029"):
            with self.subTest(end=repr(end)):
                self.assertEqual(breaches(f'// x{end}import fs from "node:fs";'), {"node:fs"})
                self.assertEqual(breaches(f"// x{end}process.exit(1);"), {"process.exit"})
                self.assertEqual(breaches(f"#!/bin/node{end}process.exit(1);"), {"process.exit"})

    def test_an_unterminated_string_does_not_backtrack(self):
        for quote in ("'", '"'):
            for newline in ("\n", "\r\n"):
                text = quote + ("\\" + newline) * 60
                started = time.monotonic()
                with self.assertRaises(hld.ScanError):
                    hld.tokenize(text)
                self.assertLess(time.monotonic() - started, 1.0)
        self.assertEqual(hld.tokenize("'a\\\r\nb'")[0].value, "ab")

    def test_a_slash_after_a_value_is_not_a_regex(self):
        cases = {
            "let a = i++ / 2; process.exit(1) / 2;": "process.exit",
            "a = i-- / 2; fetch(u) / 1;": "fetch",
            "o.in / 2; fetch(u) / 1;": "fetch",
            "o?.of / 2; fetch(u) / 1;": "fetch",
        }
        for text, expected in cases.items():
            with self.subTest(text=text):
                self.assertEqual(breaches(text), {expected})
        # The control: after a prefix operator or a real keyword it is a regex.
        self.assertEqual(breaches("x = ++/fetch/.lastIndex; return /fetch/;"), set())

    def test_more_globals_and_their_holders(self):
        for text, expected in {
            "window.fetch(u)": "fetch",
            "self.process.pid": "process.pid",
            "new XMLHttpRequest()": "XMLHttpRequest",
            "navigator.userAgent": "navigator",
            'window["fetch"](u)': "fetch",
        }.items():
            with self.subTest(text=text):
                self.assertEqual(breaches(text), {expected})
        # `window` and `self` are also ordinary local names.
        clean = """
        const window = a.slice(); window.every(f); window.name; g(self); f(window).x;
        if (window) {} if (window != null) {} if (self !== x) {} ((window)); h(a, (b), self);
        """
        self.assertEqual(breaches(clean), set())

    def test_a_disguised_holder_is_a_breach(self):
        for text, expected in {
            "(window as any).fetch(u)": "window",
            "window!.fetch(u)": "window",
            "(self).fetch(u)": "self",
            "((self))?.fetch(u)": "self",
            "return (window)[k];": "window",
            "window[k](u)": "window",
            "self?.[k](u)": "self",
            "window.window.fetch(u)": "window",
            "window.self.fetch(u)": "self",
            "globalThis.window.fetch(u)": "window",
            'globalThis["self"].fetch(u)': "self",
        }.items():
            with self.subTest(text=text):
                self.assertIn(expected, breaches(text))

    def test_a_string_dot_is_not_a_property_access(self):
        self.assertEqual(breaches('const a = "." in /[/*]/; fetch(u); /**/'), {"fetch"})

    def test_many_postfix_operators_do_not_recurse(self):
        self.assertEqual(breaches("a" + "!" * 10_000 + " / 2; fetch(u) / 1;"), {"fetch"})
        self.assertEqual(breaches("!" * 10_000 + "/fetch/.test(s);"), set())

    def test_relative_imports_that_leave_src(self):
        self.assertEqual(breaches('import x from "../local-deps.mjs";'), {"outside-src:local-deps.mjs"})
        self.assertEqual(
            breaches('await import("../../tests/a.js");', "src/sub/a.ts"), {"outside-src:tests/a.js"}
        )
        self.assertEqual(breaches('import x from "../a.js"; export * from "..";', "src/sub/a.ts"), set())

    def test_host_wrapper_packages(self):
        for specifier, expected in (("fs-extra", "fs-extra"), ("node-fetch", "node-fetch"), ("glob/sync", "glob")):
            with self.subTest(specifier=specifier):
                self.assertEqual(breaches(f'import x from "{specifier}";'), {expected})
        self.assertEqual(breaches('import x from "@scope/glob"; import y from "globby-like";'), set())

    def test_what_cannot_be_read_is_not_clean(self):
        for text in ("/* open", "const a = 'open", "const a = `open", "`${ 1"):
            with self.subTest(text=text), self.assertRaises(hld.ScanError):
                hld.tokenize(text)

    def test_lenient_mode_keeps_a_lone_quote_as_punctuation(self):
        tokens = hld.tokenize("<p>don't</p>\nimport x from 'y'", strict=False)
        self.assertEqual(tokens[-1], hld.Token("str", "y", 2))

    def test_an_import_that_is_not_understood_fails(self):
        with self.assertRaises(hld.ScanError):
            hld.check_source("src/a.ts", "import a b + c")


class RuleATests(unittest.TestCase):
    def test_the_pure_list_by_named_import_only(self):
        clean = """
        import { join, type sep as s } from "node:path";
        import type { resolve } from "path";
        import {
          fileURLToPath,
        } from "node:url";
        import { createHash as h } from "node:crypto";
        export { dirname } from "node:path";
        import { paintVmSvg } from "@coding-adventures/paint-vm-svg";
        import { x } from "./other.js";
        export * from "./types.js";
        export * as ns from "./types.js";
        export type { T } from "./types.js";
        export const y = { a: 1 };
        export default function f() { return import.meta.url; }
        """
        self.assertEqual(breaches(clean), set())

    def test_everything_else_is_a_breach(self):
        cases = {
            'import path from "node:path";': "node:path",
            'import * as path from "path";': "node:path",
            'import path, { join } from "node:path";': "node:path",
            'import "node:path";': "node:path",
            'export * from "node:path";': "node:path",
            'const p = await import("node:path");': "node:path",
            'const p = require("node:path");': "node:path",
            'import p = require("node:path");': "node:path",
            'type T = import("node:fs").Stats;': "node:fs",
            'import { posix } from "node:path";': "node:path",
            'import { default as p } from "node:path";': "node:path",
            'import { pathToFileURL } from "node:url";': "node:url",
            'import { randomBytes } from "node:crypto";': "node:crypto",
            'import { readFileSync } from "fs";': "node:fs",
            'import type { Stats } from "node:fs";': "node:fs",
            'import { readFile } from "node:fs/promises";': "node:fs/promises",
            'import { "spawn" as s } from "node:child_process";': "node:child_process",
            'import { setTimeout } from "node:timers";': "node:timers",
            'export { env } from "node:process";': "node:process",
        }
        for text, expected in cases.items():
            with self.subTest(text=text):
                self.assertEqual(breaches(text), {expected})

    def test_v8_is_pure_in_one_file_only(self):
        text = 'import { deserialize } from "node:v8";'
        self.assertEqual(breaches(text, "src/lesson-cache.ts"), set())
        self.assertEqual(breaches(text, "src/other.ts"), {"node:v8"})

    def test_computed_specifiers(self):
        for text in (
            "await import(name);",
            "await import(`./x.js`);",
            'await import("./x" + ".js");',
            "require(name);",
            "const r = require;",
            'const m = import.meta.glob("./*.ts");',
        ):
            with self.subTest(text=text):
                self.assertEqual(breaches(text), {"dynamic-specifier"})
        self.assertEqual(breaches('await import("./x.js", { with: {} }); require.resolve("x");'), set())

    def test_process_members(self):
        cases = {
            "process.argv.slice(2)": "process.argv",
            "process?.stdout.write(x)": "process.stdout",
            'process["exitCode"] = 1': "process.exitCode",
            'process?.["env"]': "process.env",
            "process[key]": "process",
            "const p = process;": "process",
            "f({ ...process.env })": "process.env",
            "const a = x ? process : y;": "process",
            "globalThis.process.env": "process.env",
            'global["process"].pid': "process.pid",
            'globalThis?.["process"]?.pid': "process.pid",
        }
        for text, expected in cases.items():
            with self.subTest(text=text):
                self.assertEqual(breaches(text), {expected})

    def test_time_randomness_timers_network(self):
        cases = {
            "Date.now()": "Date.now",
            'Date["now"]()': "Date.now",
            "Date[m]()": "Date.now",
            "new Date()": "new Date()",
            "new Date": "new Date()",
            "Date()": "new Date()",
            "performance.now()": "performance",
            "Math.random()": "Math.random",
            "Math?.random()": "Math.random",
            "Math[m]()": "Math.random",
            "crypto.randomUUID()": "crypto",
            "setTimeout(f, 1)": "setTimeout",
            "clearInterval(t)": "clearInterval",
            "setImmediate(f)": "setImmediate",
            "fetch(url)": "fetch",
            "new WebSocket(u)": "WebSocket",
            "new EventSource(u)": "EventSource",
            "const o = { fetch };": "fetch",
            "const g = globalThis;": "globalThis",
            "globalThis.fetch(u)": "fetch",
            'globalThis["Date"].now()': "Date.now",
        }
        for text, expected in cases.items():
            with self.subTest(text=text):
                self.assertEqual(breaches(text), {expected})

    def test_look_alikes_are_clean(self):
        clean = """
        const a = new Date(value); const b = Date.parse(value); let c: Date;
        const d = Math.floor(1);
        const e = x.process.argv + y?.fetch() + z.setTimeout;
        const f = { process: 1, fetch?: 2 };
        interface G { performance?: number; crypto: string }
        """
        self.assertEqual(breaches(clean), set())

    def test_host_directory_is_exempt(self):
        self.assertEqual(breaches('import fs from "node:fs"; process.pid;', "src/host/node.ts"), set())


class RuleBTests(unittest.TestCase):
    def problems(self, name: str, specifier: str) -> list[str]:
        return hld.check_source(name, f'import {{ a }} from "{specifier}";')[1]

    def test_only_entries_import_host(self):
        for specifier in (
            "./host/node.js",
            "./host",
            "@coding-adventures/human-language-data/host-adapters",
            "@coding-adventures/human-language-data/src/host/node",
        ):
            with self.subTest(specifier=specifier):
                self.assertIn("rule (b)", self.problems("src/loader.ts", specifier)[0])
                self.assertEqual(self.problems("src/cli.ts", specifier), [])
                self.assertEqual(self.problems("src/book-cli.ts", specifier), [])
        self.assertIn("rule (b)", self.problems("src/sub/a.ts", "../host/node.js")[0])
        self.assertIn("rule (b)", self.problems("src/index.ts", "./host/facade.js")[0])
        self.assertEqual(self.problems("src/a.ts", "./hostile.js"), [])

    def test_outside_packages_may_not_reach_into_host(self):
        for path in (f"{UP}/src/host/node.js", f"{UP}/dist/host/node.js", f"{UP}/src/host"):
            with self.subTest(path=path):
                problems = hld.check_outside(OUTSIDE, f'import {{ a }} from "{path}";', frozenset())
                self.assertIn("rule (b)", problems[0])
        clean = f'import {{ a }} from "{UP}/src/loader.js"; import(name);'
        self.assertEqual(hld.check_outside(OUTSIDE, clean, frozenset()), [])


class RuleCTests(unittest.TestCase):
    SPECIFIERS = (
        "@coding-adventures/human-language-data/host-adapters",
        f"{UP}/src/host/facade.js",
        f"{UP}/src/host/facade",
    )

    def test_only_listed_consumers(self):
        for specifier in self.SPECIFIERS:
            text = f'export {{ a }} from "{specifier}";'
            with self.subTest(specifier=specifier):
                self.assertIn("rule (c)", hld.check_outside(OUTSIDE, text, frozenset())[0])
                for entry in (OUTSIDE, "code/programs/typescript/ladder/"):
                    self.assertEqual(hld.check_outside(OUTSIDE, text, frozenset([entry])), [])
                other = frozenset(["code/programs/typescript/lad"])
                self.assertEqual(len(hld.check_outside(OUTSIDE, text, other)), 1)

    def test_through_check(self):
        text = f'import {{ a }} from "{self.SPECIFIERS[0]}";'
        repo = FakeRepo({**source("a.ts", ""), OUTSIDE: text})
        self.assertIn("rule (c)", hld.check(repo)[0])
        repo.files[hld.CONSUMERS] = consumers(OUTSIDE)
        self.assertEqual(hld.check(repo), [])


class ViolatorListTests(unittest.TestCase):
    PAIR = ("src/a.ts", "node:fs")
    MORE = ("src/a.ts", "process.argv")

    def repo(self, listed, *, text='import fs from "node:fs";', **kwargs):
        files = source("a.ts", text)
        if listed is not None:
            files[hld.VIOLATORS] = violators(*listed)
        return FakeRepo(files, **kwargs)

    def test_listed_passes_unlisted_fails_stale_fails(self):
        self.assertEqual(hld.check(self.repo([self.PAIR])), [])
        self.assertIn("src/a.ts:1: rule (a): node:fs", hld.check(self.repo([]))[0])
        stale = hld.check(self.repo([self.PAIR], text=""))
        self.assertIn("stale pair", stale[0])

    def test_a_listed_file_cannot_gain_a_new_kind_of_access(self):
        repo = self.repo([self.PAIR], text='import fs from "node:fs"; process.argv;')
        self.assertIn("process.argv", hld.check(repo)[0])

    def test_adding_a_pair_fails_against_the_base(self):
        repo = self.repo(
            [self.PAIR, self.MORE],
            text='import fs from "node:fs"; process.argv;',
            base={hld.VIOLATORS: violators(self.PAIR)},
        )
        self.assertEqual(hld.check(repo), [])  # no base ref: nothing to compare
        problems = hld.check(repo, "origin/main")
        self.assertEqual(len(problems), 1)
        self.assertIn("may only shrink", problems[0])
        self.assertIn("process.argv", problems[0])

    def test_removing_a_pair_passes(self):
        repo = self.repo([self.PAIR], base={hld.VIOLATORS: violators(self.PAIR, self.MORE)})
        self.assertEqual(hld.check(repo, "origin/main"), [])

    def test_first_creation_passes(self):
        self.assertEqual(hld.check(self.repo([self.PAIR]), "origin/main"), [])

    def test_deleted_then_recreated_allows_nothing(self):
        repo = self.repo([self.PAIR], history=[hld.VIOLATORS])
        self.assertIn("may only shrink", hld.check(repo, "origin/main")[0])

    def test_shallow_history_fails(self):
        repo = self.repo([self.PAIR], shallow=True)
        self.assertEqual(hld.check(repo, "origin/main"), ["history is shallow"])

    def test_malformed_lists_fail(self):
        bad = [
            "{",
            "[]",
            '{"comment": "c", "violators": {}}',
            '{"comment": "c", "violators": [], "violators": []}',
            '{"comment": "c", "violators": [["a"]]}',
            '{"comment": "c", "violators": [["a", ""]]}',
            '{"comment": "c", "violators": [["a", "b"], ["a", "b"]]}',
        ]
        for text in bad:
            with self.subTest(text=text), self.assertRaises(hld.ListError):
                hld.parse_violators(text, "list")

    def test_consumer_entries_are_narrow(self):
        good = consumers(OUTSIDE, "code/packages/typescript/ductus/")
        self.assertEqual(len(hld.parse_consumers(good, "l")), 2)
        for entry in (
            "code/",
            "code/programs/",
            "code/programs/typescript/",
            "code/programs/typescript/ladder/../x",
            f"{PKG}/tests/a.ts",
            7,
        ):
            with self.subTest(entry=entry), self.assertRaises(hld.ListError):
                hld.parse_consumers(consumers(entry), "l")
        with self.assertRaises(hld.ListError):
            hld.parse_consumers(consumers(OUTSIDE, OUTSIDE), "l")

    def test_consumer_list_ratchets_too(self):
        repo = FakeRepo(
            {**source("a.ts", ""), hld.CONSUMERS: consumers(OUTSIDE)},
            base={hld.CONSUMERS: consumers()},
        )
        self.assertIn("may only shrink", hld.check(repo, "origin/main")[0])

    def test_render_is_stable_and_round_trips(self):
        text = violators(self.MORE, self.PAIR)
        self.assertEqual(text, violators(self.PAIR, self.MORE))
        self.assertEqual(hld.parse_violators(text, "l"), {self.PAIR, self.MORE})
        self.assertEqual(hld.parse_violators(violators(), "l"), set())


class UnreadableTests(unittest.TestCase):
    def test_no_sources_is_a_failure(self):
        self.assertIn("no source files", hld.check(FakeRepo())[0])

    def test_unreadable_or_unscannable_files_fail(self):
        repo = FakeRepo(source("a.ts", "/*"))
        repo.files[f"{PKG}/src/b.ts"] = None
        repo.files[OUTSIDE] = "/* human-language-data"
        problems = hld.check(repo)
        self.assertEqual(len(problems), 3, problems)
        self.assertTrue(all("not analysed" in p for p in problems))

    def test_unreadable_outside_file(self):
        class Vanishing(FakeRepo):
            def outside_files(self):
                return [OUTSIDE]

        self.assertIn("cannot be read", hld.check(Vanishing(source("a.ts", "")))[0])


class GitRepoTests(unittest.TestCase):
    """The adapter and the command line, against a throwaway repository."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name) / "repo"
        self.root.mkdir()
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.git("init", "-q", "-b", "main")
        self.write(f"{PKG}/src/a.ts", 'import fs from "node:fs";\n')
        self.write(OUTSIDE, f'import {{ a }} from "{UP}/src/a.js";\n')
        self.commit()

    def git(self, *args, cwd=None):
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"]
        subprocess.run(
            ["git", *identity, *args], cwd=cwd or self.root, env=self.env, check=True,
            capture_output=True,
        )

    def write(self, path, text):
        (self.root / path).parent.mkdir(parents=True, exist_ok=True)
        (self.root / path).write_text(text, encoding="utf-8")

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "c")

    def run_main(self, *args, root=None):
        out, err = io.StringIO(), io.StringIO()
        code = hld.main(["--root", str(root or self.root), *args], out=out, err=err)
        return code, out.getvalue() + err.getvalue()

    def test_seed_then_check_then_ratchet(self):
        self.assertIn("rule (a)", self.run_main()[1])
        self.assertEqual(self.run_main("--seed"), (0, "wrote 1 violator pair(s)\n"))
        self.assertIn("refusing to seed", self.run_main("--seed")[1])
        # Creating the list: it never existed at the base.
        self.assertEqual(self.run_main("--base-ref", "main"), (0, "hld_host_imports: passed\n"))
        self.commit()
        self.assertEqual(self.run_main("--base-ref", "main")[0], 0)
        # An untracked new breach, then the list widened to match it.
        self.write(f"{PKG}/src/b.ts", "process.pid;\n")
        self.assertIn("process.pid", self.run_main()[1])
        pairs = [("src/a.ts", "node:fs"), ("src/b.ts", "process.pid")]
        self.write(hld.VIOLATORS, hld.render_violators(pairs))
        self.assertIn("may only shrink", self.run_main("--base-ref", "main")[1])
        # Delete the list on the base, then bring it back.
        (self.root / f"{PKG}/src/b.ts").unlink()
        self.git("checkout", "-q", "--", hld.VIOLATORS)
        self.git("rm", "-q", "--cached", hld.VIOLATORS)
        self.git("commit", "-q", "-m", "drop")
        self.assertIn("may only shrink", self.run_main("--base-ref", "main")[1])

    def test_shallow_clone_cannot_create_a_list(self):
        self.commit_again()
        clone = self.root.parent / "shallow"
        self.git("clone", "-q", "--depth", "1", self.root.as_uri(), str(clone), cwd=self.root.parent)
        (clone / hld.VIOLATORS).parent.mkdir(parents=True)
        (clone / hld.VIOLATORS).write_text(
            hld.render_violators([("src/a.ts", "node:fs")]), encoding="utf-8"
        )
        self.assertIn("shallow", self.run_main("--base-ref", "main", root=clone)[1])

    def commit_again(self):
        self.write("note.txt", "second commit\n")
        self.commit()

    def test_bad_base_refs_fail(self):
        self.run_main("--seed")
        for ref in ("--output=x", "no-such-ref"):
            with self.subTest(ref=ref):
                code, text = self.run_main(f"--base-ref={ref}")
                self.assertEqual(code, 1, text)

    def test_seed_does_not_write_when_a_file_cannot_be_analysed(self):
        self.write(f"{PKG}/src/bad.ts", "/*")
        self.assertEqual(self.run_main("--seed")[0], 1)
        self.assertFalse((self.root / hld.VIOLATORS).exists())

    def test_sparse_files_are_still_read_and_deleted_ones_are_gone(self):
        repo = hld.GitRepo(self.root)
        self.assertEqual(repo.outside_files(), [OUTSIDE])
        self.git("sparse-checkout", "set", "--cone", PKG)
        self.assertFalse((self.root / OUTSIDE).exists())
        self.assertEqual(repo.outside_files(), [OUTSIDE])
        self.assertIn("human-language-data", repo.read(OUTSIDE))
        (self.root / f"{PKG}/src/a.ts").unlink()
        self.assertIsNone(repo.read(f"{PKG}/src/a.ts"))

    def test_symlinks_are_not_followed(self):
        (self.root / "link.ts").symlink_to(self.root / OUTSIDE)
        self.assertIsNone(hld.GitRepo(self.root).read("link.ts"))

    def test_git_failure_is_reported(self):
        with tempfile.TemporaryDirectory() as empty:
            code, text = self.run_main(root=empty)
        self.assertEqual(code, 1)
        self.assertIn("failed", text)


if __name__ == "__main__":
    unittest.main()
