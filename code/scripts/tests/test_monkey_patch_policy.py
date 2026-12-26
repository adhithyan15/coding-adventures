"""Tests for the no-monkey-patching gate (CI-S16 phase 1).

Every detector has a positive fixture (must be caught) and negative controls
(must not be).  The ``Expectation.prototype.rejects`` shape from #21865 is the
negative control for the whole gate: if it stops being caught, the gate is not
doing its job.  Nothing here reads the real repository.
"""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import os
import subprocess
import sys
import tempfile
import time
import unittest
import unittest.mock
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

import monkey_patch_policy as policy


def detectors(path: str, text: str, ctx: policy.ScanContext | None = None) -> list[str]:
    return sorted({f.detector for f in policy.scan_text(path, text, ctx)})


def lines(path: str, text: str, detector: str) -> list[int]:
    return [f.line for f in policy.scan_text(path, text, None) if f.detector == detector]


class FakeSource:
    """An in-memory ``Source``: the narrow interface the scanner depends on."""

    def __init__(self, files: dict[str, bytes | policy.Oversize | None]) -> None:
        self.files = files

    def paths(self) -> list[str]:
        return sorted(self.files)

    def read(self, path: str) -> bytes | policy.Oversize | None:
        return self.files.get(path)


class JavaScriptTests(unittest.TestCase):
    def test_incident_shape_imported_expectation_is_flagged(self) -> None:
        text = (
            'import { Expectation } from "@coding-adventures/test-bootstrap";\n'
            "Expectation.prototype.rejects = function (matcher) { return null; };\n"
        )
        self.assertEqual(lines("pkg/tests/setup.ts", text, "JS1"), [2])

    def test_own_prototype_write_is_allowed(self) -> None:
        for declaration in ("class Foo {}", "export class Foo {}", "abstract class Foo {}",
                            "function Foo() {}", "const Foo = class {};"):
            text = f"{declaration}\nFoo.prototype.bar = function () {{}};\n"
            self.assertEqual(detectors("a.ts", text), [], declaration)

    def test_define_property_and_set_prototype_and_proto(self) -> None:
        self.assertEqual(detectors("a.ts", 'Object.defineProperty(Other.prototype, "x", {});'), ["JS1"])
        self.assertEqual(detectors("a.ts", "Object.defineProperties(a.Other.prototype, {});"), ["JS1"])
        self.assertEqual(detectors("a.ts", "Object.setPrototypeOf(Other.prototype, p);"), ["JS1"])
        self.assertEqual(detectors("a.ts", "obj.__proto__ = { evil: true };"), ["JS1"])
        self.assertEqual(detectors("a.ts", "(Other.prototype as any).rejects = f;"), ["JS1"])
        self.assertEqual(detectors("a.ts", "class Own {}\nObject.defineProperty(Own.prototype, 'x', {});"), [])

    def test_prototype_reads_and_comparisons_are_not_writes(self) -> None:
        self.assertEqual(detectors("a.ts", "const f = Other.prototype.rejects;"), [])
        self.assertEqual(detectors("a.ts", "if (Other.prototype.x === f) {}"), [])

    def test_js2_globals_and_builtins(self) -> None:
        for line in ("globalThis.fetch = fake;", "window.matchMedia = f;", "global.x = 1;",
                     "Date.now = () => 0;", "Math.random = f;", "console.log = f;",
                     "process.env.HOME = '/x';", 'process.env["A"] = "b";', "delete process.env.A;",
                     "process.stdout.write = f;", "Object.defineProperty(globalThis, 'x', {});"):
            self.assertEqual(detectors("a.ts", line), ["JS2"], line)

    def test_js2_negative_controls(self) -> None:
        for line in ("process.exitCode = 1;", "const x = process.env.HOME;", "if (Date.now === f) {}",
                     "this.window.x = 1;", "const t = Date.now();", "process.exitCode ??= 2;"):
            self.assertEqual(detectors("a.ts", line), [], line)

    def test_js2_self_ignored_when_file_declares_self(self) -> None:
        self.assertEqual(detectors("a.js", "const self = this;\nself.x = 1;"), [])
        self.assertEqual(detectors("a.js", "self.x = 1;"), ["JS2"])

    def test_js3_mock_apis(self) -> None:
        for line in ('vi.mock("./fs");', "vi.spyOn(console, 'log');", "jest.useFakeTimers();",
                     "vi.stubEnv('A', 'b');", "sinon.stub(obj, 'm');", "mock.method(obj, 'm');",
                     "delete require.cache[id];", "require.cache[id] = m;", "Module._load = f;",
                     'const s = spyOn(target, "go");'):
            self.assertEqual(detectors("a.test.ts", line), ["JS3"], line)

    def test_js3_negative_controls(self) -> None:
        for line in ("const spy = vi.fn();", "function spyOn(obj, name) {}", "const c = require.cache;",
                     "import { vi } from 'vitest';", "obj.spyOn(x);"):
            self.assertEqual(detectors("a.test.ts", line), [], line)

    def test_comments_are_scanned_fail_safe(self) -> None:
        """No line is skipped as a comment: deciding what is one needs a tokenizer
        per language (strings can close on a line that looks like a comment)."""
        cases = (
            ("a.ts", "// vi.mock('x')\n", "JS3"),
            ("a.ts", "/* globalThis.x = 1 */\n", "JS2"),
            ("a.ts", "/*\n * vi.mock('z')\n */\n", "JS3"),
            ("a.ts", "/* ok */ Array.prototype.x = 1;\n", "JS1"),
            ("a.py", "# monkeypatch.setattr(m, 'x', 1)\n", "PY2"),
            ("a.rb", "# Foo.class_eval\n", "RB2"),
            ("a.pl", "# $ENV{A} = 1;\n", "PL2"),
            ("a.lua", "-- string.x = 1\n", "LU1"),
            ("a.go", "// os.Setenv(a, b)\n", "GO3"),
            ("a.rs", "// env::set_var(a, b);\n", "RS1"),
            ("A.java", "// System.setOut(ps);\n", "JV1"),
            ("a.swift", "// setenv(a)\n", "SW1"),
            ("a.ex", "# :meck.new(m)\n", "EX1"),
            ("a.erl", "%% meck:new(m).\n", "EX1"),
            ("A.hs", '-- setEnv "A" "b"\n', "HS1"),
            ("a.ml", "(* Obj.magic *)\n", "HS1"),
            ("a.c", "// RTLD_NEXT\n", "CC1"),
            ("run.sh", "# LD_PRELOAD=x\n", "SH1"),
            ("ci.bat", "REM LD_PRELOAD\n", "SH1"),
        )
        for path, text, expected in cases:
            self.assertEqual(detectors(path, text), [expected], (path, text))

    def test_non_js_extension_is_not_scanned(self) -> None:
        self.assertEqual(detectors("README.md", "vi.mock('x')"), [])


class PythonTests(unittest.TestCase):
    def test_py1_module_attribute_writes(self) -> None:
        for body in ("mod.FLAG = 3", "os.environ = {}", "Path.read_text = fake", "a.b.c = 1",
                     "mod.x += 1", "del mod.x", "mod.x: int = 3", "mod.a, mod.b = 1, 2",
                     "setattr(mod, 'x', 1)", "delattr(mod.sub, 'x')"):
            imports = "import mod, os, a\nfrom pathlib import Path\n"
            self.assertIn("PY1", detectors("t.py", imports + body + "\n"), body)

    def test_py1_function_level_and_aliased_imports(self) -> None:
        text = "def f():\n    import foo.bar as fb\n    fb.X = 1\n    from m import n as k\n    k.y = 2\n"
        self.assertEqual(lines("t.py", text, "PY1"), [3, 5])
        self.assertEqual(lines("t.py", "import a.b\na.b.c = 1\n", "PY1"), [2])

    def test_py1_negative_controls(self) -> None:
        text = (
            "import os\n"
            "class C:\n"
            "    def m(self):\n"
            "        self.x = 1\n"
            "        local = object()\n"
            "        local.y = 2\n"
            "        os.environ['A'] = '1'\n"  # PY3, not PY1: a subscript target
            "        os.path.join('a')\n"
        )
        self.assertEqual(lines("t.py", text, "PY1"), [])
        self.assertEqual(lines("t.py", "import mod\nmod.x: int\n", "PY1"), [])

    def test_py0_unparseable_file_is_one_finding(self) -> None:
        found = policy.scan_text("old.py", "print 'hello'\nprint 'again'\n")
        self.assertEqual([f.detector for f in found], ["PY0"])
        self.assertEqual(detectors("nul.py", "x = 1\0\n"), ["PY0"])

    def test_py2_patch_apis(self) -> None:
        for line in ("monkeypatch.setattr(m, 'x', 1)", "with mock.patch('a.b'):", "with patch('a.b') as p:",
                     "@patch('a.b')", "@mock.patch.object(A, 'm')", "patch.dict(os.environ, {})",
                     "    patch.multiple(m, a=1)"):
            self.assertIn("PY2", detectors("t.py", line + "\n"), line)

    def test_py2_negative_controls(self) -> None:
        for line in ("from unittest.mock import patch", "client.patch('/x')", "def patch(self):",
                     "def test_x(monkeypatch):", "requests.patch(url)"):
            self.assertNotIn("PY2", detectors("t.py", line + "\n"), line)

    def test_py3_process_state(self) -> None:
        for line in ("sys.modules['x'] = m", "del sys.modules['x']", "sys.modules.pop('x')",
                     "builtins.open = f", "os.environ['A'] = '1'", "del os.environ['A']",
                     "os.environ.update({})", "os.putenv('A', 'b')", "os.unsetenv('A')",
                     "sys.stdout = buf", "sys.argv = ['x']", "os.environ = {}"):
            self.assertIn("PY3", detectors("t.py", line + "\n"), line)

    def test_py3_negative_controls(self) -> None:
        for line in ("sys.path.insert(0, p)", "x = os.environ['A']", "x = os.environ.get('A')",
                     "if sys.argv == []: pass", "x = sys.modules['m']"):
            self.assertNotIn("PY3", detectors("t.py", line + "\n"), line)


class RubyTests(unittest.TestCase):
    def test_rb1_core_reopen_only_at_top_level(self) -> None:
        self.assertEqual(detectors("a.rb", "class String\n  def shout; end\nend\n"), ["RB1"])
        self.assertEqual(detectors("a.rb", "module Kernel\nend\n"), ["RB1"])
        self.assertEqual(detectors("a.rb", "module Mine\n  class Kernel\n  end\nend\n"), [])
        self.assertEqual(detectors("a.rb", "class StringScanner\nend\nclass Foo::String\nend\n"), [])

    def test_rb2_redefinition(self) -> None:
        for line in ("Foo.stub(:bar, 1) do", "m = Minitest::Mock.new", "Foo.define_singleton_method(:x) {}",
                     "Object.send(:remove_const, :X)", "Foo.class_eval do", "Foo::Bar.module_eval { }",
                     "Foo.send(:define_method, :x) {}", "Foo.prepend(M)"):
            self.assertEqual(detectors("a.rb", line + "\n"), ["RB2"], line)

    def test_rb2_negative_controls(self) -> None:
        for line in ("obj.stub_it", "foo.class_eval { }", "self.send(:x)", "x.stubbed"):
            self.assertEqual(detectors("a.rb", line + "\n"), [], line)

    def test_rb3_process_state(self) -> None:
        for line in ("$stdout = StringIO.new", "ENV['A'] = 'b'", "ENV.delete('A')", "ENV['A'] ||= 'b'",
                     "ENV.update(h)"):
            self.assertEqual(detectors("a.rb", line + "\n"), ["RB3"], line)
        for line in ("x = ENV['A']", "$stdout.sync = true", "ENV.fetch('A')", "puts $stderr == x"):
            self.assertEqual(detectors("a.rb", line + "\n"), [], line)


class PerlTests(unittest.TestCase):
    def test_pl1_foreign_glob(self) -> None:
        self.assertEqual(detectors("t/a.t", "local *Other::Pkg::run = sub { 1 };\n"), ["PL1"])
        self.assertEqual(detectors("t/a.t", '*{"Other::name"} = sub {};\n'), ["PL1"])
        self.assertEqual(detectors("t/a.t", "*{'Other::name'} = sub {};\n"), ["PL1"])
        self.assertEqual(detectors("t/a.t", "*CORE::GLOBAL::exit = sub {};\n"), ["PL1"])
        self.assertEqual(detectors("t/a.t", "no warnings 'redefine';\n"), ["PL1"])
        self.assertEqual(detectors("t/a.t", "no warnings qw(redefine once);\n"), ["PL1"])

    def test_pl1_own_package_is_allowed(self) -> None:
        text = "package Mine::Fake;\nsub x {1}\npackage main;\n*Mine::Fake::run = sub {1};\n"
        self.assertEqual(detectors("t/a.t", text), [])
        text = "package Mine { sub x { 1 } }\n*Mine::x = sub {2};\n"
        self.assertEqual(detectors("a.pm", text), [])
        self.assertEqual(detectors("a.pm", "*main::foo = sub {};\n"), ["PL1"])
        self.assertEqual(detectors("a.t", "*main::foo = sub {};\n"), [])

    def test_pl2_foreign_variables_and_env(self) -> None:
        for line in ("$Other::FLAG = 1;", "local $Other::FLAG = 1;", "local $Other::h{x} = 1;",
                     "@Other::List = (1);", "%Other::H = ();", "$ENV{A} = 1;", "local $ENV{A} = 1;",
                     "delete $ENV{A};", "%ENV = ();", "local %ENV = ();", "$Other::H{k} .= 'x';"):
            self.assertEqual(detectors("a.t", line + "\n"), ["PL2"], line)

    def test_pl2_negative_controls(self) -> None:
        text = "package Mine;\nour $FLAG;\n$Mine::FLAG = 1;\nlocal $Mine::FLAG = 2;\n"
        self.assertEqual(detectors("a.pm", text), [])
        for line in ("my $x = $ENV{A};", "my $v = $Other::FLAG;", "if ($Other::FLAG == 1) {}",
                     "print $ENV{A} =~ /x/;"):
            self.assertEqual(detectors("a.t", line + "\n"), [], line)


class LuaTests(unittest.TestCase):
    def test_lu1_stdlib_and_globals(self) -> None:
        for line in ("string.x = f", "table.concat = boom", "math.floor = f", "os.exit = f", "io.write = f",
                     "utf8.len = f", "_G.x = 1", "_G['x'] = 1", "package.loaded['m'] = nil",
                     "rawset(_G, 'x', 1)", "setmetatable(_G, mt)", "debug.setupvalue(f, 1, v)",
                     'getmetatable("").__index = x', "table.concat, utf8.len = boom, boom"):
            self.assertEqual(detectors("a.lua", line + "\n"), ["LU1"], line)

    def test_lu1_negative_controls(self) -> None:
        for line in ("package.path = './?.lua;' .. package.path", "package.cpath = x",
                     "local saved = { gsub = string.gsub, sub = string.sub }",
                     "local f = string.format", "if string.len == 3 then end",
                     "local concat = table.concat", "x = _G.y", "local tbl = {}\ntbl.string = 1"):
            self.assertEqual(detectors("a.lua", line + "\n"), [], line)


class GoTests(unittest.TestCase):
    def ctx(self, directory: str, names: set[str]) -> policy.ScanContext:
        return policy.ScanContext({directory: frozenset(names)})

    def test_go_top_level_vars(self) -> None:
        text = (
            "package p\n"
            "var one = 1\n"
            "var a, b int\n"
            "var (\n"
            "\tx = 1\n"
            "\ty, z = 2, 3\n"
            "\tw = map[string]int{\n"
            "\t\tinner: 1,\n"
            "\t}\n"
            ")\n"
            "func f() { var local = 1 }\n"
        )
        self.assertEqual(policy.go_top_level_vars(text), {"one", "a", "b", "x", "y", "z", "w"})

    def test_go2_assignment_to_package_var_in_test(self) -> None:
        ctx = self.ctx("pkg", {"crossCheckParse", "GlobalRegistry"})
        text = (
            "package pkg\n"
            "func TestX(t *testing.T) {\n"
            "\tcrossCheckParse = func() {}\n"
            "\tdefer func() { GlobalRegistry = old }()\n"
            "\tGlobalRegistry, other = a, b\n"
            "}\n"
        )
        self.assertEqual(lines_ctx("pkg/x_test.go", text, ctx, "GO2"), [3, 4, 5])

    def test_go2_negative_controls(self) -> None:
        ctx = self.ctx("pkg", {"count", "Reg"})
        closure = "package pkg\nfunc TestX(t *testing.T) {\n\tvar other int\n\tother = 1\n\tx := 2\n\tx = 3\n}\n"
        self.assertEqual(lines_ctx("pkg/x_test.go", closure, ctx, "GO2"), [])
        shadow = "package pkg\nfunc TestX(t *testing.T) {\n\tcount := 0\n\tcount = 1\n}\n"
        self.assertEqual(lines_ctx("pkg/x_test.go", shadow, ctx, "GO2"), [])
        compare = "package pkg\nfunc TestX(t *testing.T) {\n\tif count == 1 {}\n\tx := count\n\t_ = Reg\n}\n"
        self.assertEqual(lines_ctx("pkg/x_test.go", compare, ctx, "GO2"), [])
        assign = "package pkg\nfunc f() { count = 1 }\n"
        self.assertEqual(lines_ctx("pkg/x.go", assign, ctx, "GO2"), [])  # not a test file
        self.assertEqual(lines_ctx("other/x_test.go", "package o\nfunc f() { count = 1 }\n", ctx, "GO2"), [])

    def test_go2_external_test_package_qualified_write(self) -> None:
        ctx = self.ctx("pkg", {"GlobalRegistry", "private"})
        text = "package pkg_test\nfunc TestX() {\n\tpkg.GlobalRegistry = old\n\tpkg.private = 1\n}\n"
        self.assertEqual(lines_ctx("pkg/x_test.go", text, ctx, "GO2"), [3])

    def test_go1_and_go3(self) -> None:
        self.assertEqual(detectors("a_test.go", "//go:linkname nanotime runtime.nanotime\n"), ["GO1"])
        self.assertEqual(detectors("a_test.go", 'import "bou.ke/monkey"\n'), ["GO1"])
        for line in ('os.Setenv("A", "b")', 'os.Unsetenv("A")', 'os.Clearenv()', 't.Setenv("A", "b")',
                     "os.Args = []string{}", "os.Stdout = w", "http.DefaultClient = c",
                     "flag.CommandLine = fs", "log.SetOutput(&buf)", "time.Local = loc"):
            self.assertEqual(detectors("a_test.go", line + "\n"), ["GO3"], line)
        for line in ("x := os.Args[1]", "os.Getenv(a)", "if os.Args == nil {}",
                     "fs.Setenv(x)"):
            self.assertEqual(detectors("a_test.go", line + "\n"), [], line)


def lines_ctx(path: str, text: str, ctx: policy.ScanContext, detector: str) -> list[int]:
    return [f.line for f in policy.scan_text(path, text, ctx) if f.detector == detector]


class OtherLanguageTests(unittest.TestCase):
    def check(self, path: str, positive: list[str], negative: list[str], expected: str) -> None:
        for line in positive:
            self.assertEqual(detectors(path, line + "\n"), [expected], line)
        for line in negative:
            self.assertEqual(detectors(path, line + "\n"), [], line)

    def test_rs1(self) -> None:
        self.check("a.rs", ['std::env::set_var("A", "b");', "env::remove_var(k);", "panic::set_hook(Box::new(f));",
                            "let p = std::panic::take_hook();"],
                   ["let v = std::env::var(k);" ], "RS1")
        self.assertEqual(detectors("a.rs", '#[no_mangle]\npub extern "C" fn malloc(n: usize) {}\n'), ["RS1"])
        self.assertEqual(detectors("a.rs", '#[unsafe(no_mangle)]\npub extern "C" fn my_entry() {}\n'), [])
        self.assertEqual(detectors("a.rs", '#[export_name = "free"]\npub fn x() {}\n'), ["RS1"])

    def test_jv1(self) -> None:
        self.check("A.java", ["m.setAccessible(true);", 'System.setProperty("a", "b");', "System.setOut(ps);",
                              "Locale.setDefault(l);", "mockStatic(Foo.class);"],
                   ["System.getProperty(a);", "m.setAccessible(false);" ], "JV1")
        self.assertEqual(detectors("A.kt", "mockkObject(Foo)\n"), ["JV1"])

    def test_cs1(self) -> None:
        self.check("A.cs", ['Environment.SetEnvironmentVariable("A", "b");', "Console.SetOut(w);",
                            "[HarmonyPatch(typeof(X))]", "BindingFlags.NonPublic | BindingFlags.Instance",
                            "CultureInfo.CurrentCulture = c;"],
                   ["var c = CultureInfo.CurrentCulture;", "Console.WriteLine(x);"], "CS1")

    def test_sw1(self) -> None:
        self.check("a.swift", ["method_exchangeImplementations(a, b)", "@_dynamicReplacement(for: f)",
                               "dynamic func f() {}", 'setenv("A", "b", 1)'],
                   ["let dynamicValue = 1", "obj.setenv(x)"], "SW1")

    def test_dt1(self) -> None:
        self.check("a.dart", ["HttpOverrides.global = Fake();", "IOOverrides.global = x;"],
                   ["var o = HttpOverrides.global;"], "DT1")

    def test_ex1(self) -> None:
        self.check("a_test.exs", [":meck.new(m)", "System.put_env(\"A\", \"b\")", "Application.put_env(:a, :b, 1)",
                                  ":code.purge(m)", "with_mock M, [f: fn -> 1 end] do"],
                   ["System.get_env(\"A\")" ], "EX1")
        self.assertEqual(detectors("a.erl", "meck:new(m).\n"), ["EX1"])

    def test_hs1(self) -> None:
        self.check("A.hs", ['setEnv "A" "b"', 'unsetEnv "A"'], ['lookupEnv "A"'], "HS1")
        self.assertEqual(detectors("a.ml", "let x = Obj.magic y\n"), ["HS1"])
        self.assertEqual(detectors("a.ml", "Unix.putenv \"A\" \"b\"\n"), ["HS1"])

    def test_cc1(self) -> None:
        self.check("a.c", ["void *p = dlsym(RTLD_NEXT, \"malloc\");", "void *__wrap_malloc(size_t n) {",
                           "#define malloc(n) my_malloc(n)", "# define printf my_printf"],
                   ["#define BUFFER_SIZE 10", "int time_to_run;"], "CC1")

    def test_sh1(self) -> None:
        for path, line in (
            ("run.sh", "LD_PRELOAD=./x.so prog"),
            ("run.sh", "export NODE_OPTIONS='--require ./hook.js'"),
            ("package.json", '  "test": "node --test --loader ts-node/esm a.ts"'),
            ("BUILD", "node --experimental-loader ./l.mjs main.js"),
            ("Makefile", "RUBYOPT=-rfoo make"),
            ("ci.cmd", "set PERL5OPT=-MDevel::Cover"),
            (".github/workflows/ci.yml", "      run: PYTHONSTARTUP=x python3 a.py"),
            ("Dockerfile", "ENV DYLD_INSERT_LIBRARIES=/x"),
            ("run.ps1", "java -javaagent:agent.jar -jar a.jar"),
            ("conf/x.sh", "cp sitecustomize.py ."),
        ):
            self.assertEqual(detectors(path, line + "\n"), ["SH1"], (path, line))

    def test_sh1_negative_controls(self) -> None:
        for path, line in (
            ("run.sh", "export PYTHONPATH=/x"),
            ("run.sh", "export PERL5LIB=/x"),
            ("run.sh", "export NODE_OPTIONS=--max-old-space-size=4096"),
            # An explicit entry-point import is visible and its file is scanned
            # by JS1-JS3; only loaders and environment injection count.
            ("package.json", '  "test": "node --test --import ./tests/resolve-ts.mjs t.ts"'),
            ("BUILD", "node --require ./setup.cjs main.js"),
            ("run.sh", "node --test tests/"),
            ("docs/notes.md", "LD_PRELOAD=x"),
            ("other/ci.yml", "run: LD_PRELOAD=x prog"),  # a yml outside .github is not scanned
        ):
            self.assertEqual(detectors(path, line + "\n"), [], (path, line))


class ScannerTests(unittest.TestCase):
    def test_long_lines_are_scanned_in_full_and_fast(self) -> None:
        window = policy.MAX_LINE_CHARS
        # a match after column 4000 is found (M-B) ...
        late = "x = 1; " + "a" * 100000 + " vi.mock('x')\n"
        found, elapsed = timed(detectors, "a.ts", late)
        self.assertEqual(found, ["JS3"])
        self.assertLess(elapsed, 2.0)
        self.assertEqual(detectors("a.ts", "vi.mock('x'); " + "a" * 100000 + "\n"), ["JS3"])
        # ... including one straddling the window boundary
        for offset in range(window - 20, window + 21, 5):
            text = "a" * offset + " vi.mock('x');\n"
            self.assertEqual(detectors("a.ts", text), ["JS3"], offset)
        self.assertEqual(lines("a.ts", "a" * (window - 10) + " vi.mock('x'); vi.mock('y');\n", "JS3"), [1])

    def test_exclusions_are_only_the_gates_own_files(self) -> None:
        for path in ("code/scripts/monkey_patch_policy.py", "code/scripts/tests/test_monkey_patch_policy.py",
                     "code/scripts/tests/fixtures/monkey_patch/a.py"):
            self.assertTrue(policy.is_excluded(path), path)
        # M5: tracked code under vendor/build/dist/target/generated trees is still scanned.
        for path in ("pkg/node_modules/x/a.js", "pkg/vendor/a.go", "pkg/target/a.rs", "pkg/dist/a.js",
                     "pkg/build/a.js", "pkg/tests/generated/a.py", "pkg/tests/a.py", "pkg/BUILD"):
            self.assertFalse(policy.is_excluded(path), path)
        files = {"pkg/vendor/a.js": b"vi.mock('x');\n", "pkg/tests/generated/b.ts": b"vi.mock('y');\n"}
        found = [f.path for f in policy.scan_source(FakeSource(files)).findings]
        self.assertEqual(sorted(found), sorted(files))

    def test_scan_source_reports_unscannable_covered_files_as_xx0(self) -> None:
        files: dict[str, bytes | policy.Oversize | None] = {
            "a/ok.ts": b"vi.mock('x');\n",
            "a/big.ts": policy.Oversize(policy.MAX_FILE_BYTES + 1),
            "a/gone.py": None,
            "a/readme.md": b"vi.mock('x')",  # no detector covers prose: not an XX0
        }
        result = policy.scan_source(FakeSource(files))
        self.assertEqual(sorted((f.path, f.detector) for f in result.findings),
                         [("a/big.ts", "XX0"), ("a/gone.py", "XX0"), ("a/ok.ts", "JS3")])
        self.assertEqual(result.skipped_large, ["a/big.ts"])
        self.assertTrue(any("not scanned" in n for n in policy.summary_notes(result)))
        # ... and the ratchet makes it fail unless it is listed
        verdict = policy.evaluate(result.findings, allowlist([entry("a/ok.ts::JS3")]), None)
        self.assertIn("a/big.ts::XX0", "\n".join(verdict.problems))

    def test_nul_bytes_do_not_hide_a_covered_file(self) -> None:
        files = {"a/x.ts": b"\0" * 10 + b"\nvi.mock('x');\n", "a/y.py": b"\0\0import os\nos.environ['A'] = '1'\n"}
        result = policy.scan_source(FakeSource(files))
        self.assertEqual(result.nul_replaced, 2)
        self.assertIn(("a/x.ts", "JS3"), {(f.path, f.detector) for f in result.findings})

    def test_huge_python_file_is_py0_not_parsed(self) -> None:
        text = "x = 1\n" * (policy.PY_AST_MAX_BYTES // 6 + 10)
        self.assertEqual([f.detector for f in policy.scan_text("big.py", text)], ["PY0"])

    def test_extensions_match_case_insensitively(self) -> None:
        self.assertEqual(detectors("A.TS", "vi.mock('x');\n"), ["JS3"])
        self.assertEqual(detectors("A.Py", "import os\nos.putenv('a', 'b')\n"), ["PY3"])
        self.assertEqual(detectors("t/A.T", "$ENV{A} = 1;\n"), ["PL2"])
        self.assertEqual(detectors("MAKEFILE", "LD_PRELOAD=x make\n"), ["SH1"])
        self.assertEqual(detectors("A_TEST.GO", 'os.Setenv("A", "b")\n'), ["GO3"])

    def test_scan_source_invalid_utf8_is_decoded_not_fatal(self) -> None:
        result = policy.scan_source(FakeSource({"a.ts": b"vi.mock('\xff\xfe');\n"}))
        self.assertEqual([f.detector for f in result.findings], ["JS3"])

    def test_scan_source_go2_sees_package_vars_from_non_test_files(self) -> None:
        files = {
            "p/impl.go": b"package p\nvar nowFn = time.Now\n",
            "p/impl_test.go": b"package p\nfunc TestX() {\n\tnowFn = fake\n}\n",
            "q/impl_test.go": b"package q\nfunc TestX() {\n\tnowFn = fake\n}\n",
        }
        result = policy.scan_source(FakeSource(files))
        self.assertEqual([(f.path, f.detector) for f in result.findings], [("p/impl_test.go", "GO2")])


# ---------------------------------------------------------------------------
# Allowlist and ratchet
# ---------------------------------------------------------------------------


def entry(key: str, count: int = 1, category: str = "tracked-follow-up", **extra: object) -> dict[str, object]:
    base = {"key": key, "count": count, "category": category,
            "reason": "a perfectly adequate reason string", "reference": "unfiled"}
    base.update(extra)
    return base


def allowlist(entries: list[dict[str, object]], caps: dict[str, int] | None = None) -> policy.Allowlist:
    counts = {c: 0 for c in policy.CATEGORIES}
    for e in entries:
        counts[str(e["category"])] += 1
    document = {"schema": 1, "category_caps": caps or counts, "entries": entries}
    return policy.validate_allowlist(document, "test")


def finding(path: str, detector: str, line: int = 1) -> policy.Finding:
    return policy.Finding(path, detector, line, "patch()")


class RatchetTests(unittest.TestCase):
    def verdict(self, findings: list[policy.Finding], allow: policy.Allowlist,
                base: policy.Allowlist | None = None) -> policy.Verdict:
        return policy.evaluate(findings, allow, base)

    def test_exact_match_passes(self) -> None:
        allow = allowlist([entry("a.ts::JS1", 2)])
        self.assertTrue(self.verdict([finding("a.ts", "JS1", 1), finding("a.ts", "JS1", 2)], allow).ok)

    def test_unlisted_key_fails_with_lines(self) -> None:
        verdict = self.verdict([finding("a.ts", "JS1", n) for n in (3, 5, 7, 9)], allowlist([]))
        self.assertFalse(verdict.ok)
        text = "\n".join(verdict.problems)
        self.assertIn("a.ts::JS1: 4 unlisted", text)
        self.assertIn("line 3: patch()", text)
        self.assertNotIn("line 9", text)  # only the first three are shown

    def test_higher_count_fails(self) -> None:
        verdict = self.verdict([finding("a.ts", "JS1", 1), finding("a.ts", "JS1", 2)], allowlist([entry("a.ts::JS1", 1)]))
        self.assertIn("2 findings but 1 listed", verdict.problems[0])

    def test_lower_count_fails_with_the_exact_new_count(self) -> None:
        verdict = self.verdict([finding("a.ts", "JS1")], allowlist([entry("a.ts::JS1", 3)]))
        self.assertFalse(verdict.ok)
        self.assertIn("Lower the count to 1", verdict.problems[0])

    def test_stale_entry_fails(self) -> None:
        verdict = self.verdict([], allowlist([entry("gone.ts::JS1", 1)]))
        self.assertIn("stale", verdict.problems[0])
        self.assertIn("Delete this entry", verdict.problems[0])

    def test_scoped_run_ignores_entries_outside_its_package(self) -> None:
        # Package-level form (issue #21974): a stale entry in another
        # package must not fail this package's scoped run, and a new key
        # outside the scope is not this run's growth to judge.
        allow = allowlist([entry("pkg/a.rs::RS1", 1), entry("other/b.rs::RS1", 1)])
        scoped = policy.evaluate([finding("pkg/a.rs", "RS1")], allow, allow,
                                 only=("pkg",))
        self.assertTrue(scoped.ok, scoped.problems)

    def test_scoped_run_still_fails_inside_its_package(self) -> None:
        allow = allowlist([entry("pkg/a.rs::RS1", 1), entry("other/b.rs::RS1", 1)])
        # Unlisted finding inside the scope fails.
        verdict = policy.evaluate([finding("pkg/new.rs", "RS1")], allow, None,
                                    only=("pkg",))
        self.assertFalse(verdict.ok)
        # Stale entry inside the scope fails.
        verdict = policy.evaluate([], allow, None, only=("pkg",))
        self.assertFalse(verdict.ok)
        self.assertIn("pkg/a.rs::RS1", "\n".join(verdict.problems))
        self.assertNotIn("other/b.rs::RS1", "\n".join(verdict.problems))

    def test_in_scope_prefix_boundaries(self) -> None:
        self.assertTrue(policy._in_scope("pkg/a.rs", ("pkg",)))
        self.assertTrue(policy._in_scope("pkg", ("pkg",)))
        self.assertFalse(policy._in_scope("pkg2/a.rs", ("pkg",)))
        self.assertTrue(policy._in_scope("anything", ()))

    def test_scan_records_prefixes_that_matched_nothing(self) -> None:
        # A mistyped or stale --only prefix must be visible to the caller:
        # otherwise a renamed package silently disarms its package-level
        # gate while the run still exits 0 (issue #22094).
        files = {"pkg/a.rs": b"pub fn a() {}\n", "other/b.rs": b"pub fn b() {}\n"}
        result = policy.scan_source(FakeSource(files), only=("pkg", "typo-pkg"))
        self.assertEqual(result.empty_prefixes, ["typo-pkg"])
        result = policy.scan_source(FakeSource(files), only=("pkg",))
        self.assertEqual(result.empty_prefixes, [])
        result = policy.scan_source(FakeSource(files))
        self.assertEqual(result.empty_prefixes, [])

    def test_other_detector_in_same_file_is_a_different_key(self) -> None:
        verdict = self.verdict([finding("a.ts", "JS2")], allowlist([entry("a.ts::JS1", 1)]))
        self.assertEqual(len(verdict.problems), 2)

    def test_base_growth_checks(self) -> None:
        base = allowlist([entry("a.ts::JS1", 1)], {**{c: 0 for c in policy.CATEGORIES}, "tracked-follow-up": 1})
        found = [finding("a.ts", "JS1")]
        self.assertTrue(self.verdict(found, base, base).ok)
        # new key
        grown = allowlist([entry("a.ts::JS1", 1), entry("b.ts::JS1", 1)],
                          {**{c: 0 for c in policy.CATEGORIES}, "tracked-follow-up": 2})
        verdict = self.verdict(found + [finding("b.ts", "JS1")], grown, base)
        self.assertIn("new allowlist key", verdict.problems[0])
        # higher count
        higher = allowlist([entry("a.ts::JS1", 2)], {**{c: 0 for c in policy.CATEGORIES}, "tracked-follow-up": 1})
        verdict = self.verdict(found * 2, higher, base)
        self.assertIn("count raised from 1 to 2", verdict.problems[0])
        # raised cap
        looser = allowlist([entry("a.ts::JS1", 1)], {**{c: 0 for c in policy.CATEGORIES}, "tracked-follow-up": 5})
        verdict = self.verdict(found, looser, base)
        self.assertIn("cap for tracked-follow-up raised from 1 to 5", verdict.problems[0])
        # category change away from tracked-follow-up
        moved = allowlist([entry("a.ts::JS1", 1, "pattern-data")],
                          {**{c: 0 for c in policy.CATEGORIES}, "pattern-data": 1})
        verdict = self.verdict(found, moved, base)
        self.assertIn("moved from tracked-follow-up to pattern-data", verdict.problems[0])

    def test_base_shrinking_is_fine(self) -> None:
        caps0 = {c: 0 for c in policy.CATEGORIES}
        base = allowlist([entry("a.ts::JS1", 3), entry("b.ts::JS1", 1)], {**caps0, "tracked-follow-up": 2})
        now = allowlist([entry("a.ts::JS1", 2)], {**caps0, "tracked-follow-up": 1})
        self.assertTrue(self.verdict([finding("a.ts", "JS1"), finding("a.ts", "JS1")], now, base).ok)


class AllowlistSchemaTests(unittest.TestCase):
    def doc(self, entries: list[dict[str, object]], **overrides: object) -> dict[str, object]:
        document: dict[str, object] = {
            "schema": 1, "category_caps": {c: 10 for c in policy.CATEGORIES}, "entries": entries,
        }
        document.update(overrides)
        return document

    def bad(self, document: object, fragment: str) -> None:
        with self.assertRaises(policy.PolicyError) as caught:
            policy.validate_allowlist(document, "t")
        self.assertIn(fragment, str(caught.exception))

    def test_valid(self) -> None:
        allow = policy.validate_allowlist(self.doc([entry("a/b c.ts::JS1", 2, reference="#12")]), "t")
        self.assertEqual(allow.entries["a/b c.ts::JS1"]["count"], 2)

    def test_schema_version(self) -> None:
        self.bad(self.doc([], schema=2), "schema")
        self.bad([], "schema")

    def test_entry_fields(self) -> None:
        self.bad(self.doc([entry("nokey")]), "malformed key")
        self.bad(self.doc([entry("a.ts::ZZ9")]), "malformed key")
        self.bad(self.doc([entry("a.ts::JS1", 0)]), "positive integer count")
        self.bad(self.doc([entry("a.ts::JS1", True)]), "positive integer count")
        self.bad(self.doc([entry("a.ts::JS1", category="whatever")]), "category")
        self.bad(self.doc([entry("a.ts::JS1", reason="too short")]), "20 characters")
        self.bad(self.doc([entry("a.ts::JS1", reference="soon")]), "reference")
        self.bad(self.doc([entry("a.ts::JS1", extra=1)]), "unknown fields")
        self.bad(self.doc([entry("a.ts::JS1"), entry("a.ts::JS1")]), "repeats key")

    def test_reference_forms(self) -> None:
        for ok in ("#1", "PR #22", "unfiled"):
            policy.validate_allowlist(self.doc([entry("a.ts::JS1", reference=ok)]), "t")

    def test_caps(self) -> None:
        self.bad(self.doc([entry("a.ts::JS1"), entry("b.ts::JS1")],
                          category_caps={**{c: 0 for c in policy.CATEGORIES}, "tracked-follow-up": 1}), "cap")
        self.bad(self.doc([], category_caps={"tracked-follow-up": 1}), "category_caps")

    def test_duplicate_json_keys_rejected(self) -> None:
        with self.assertRaises(policy.PolicyError):
            policy.parse_allowlist('{"schema": 1, "schema": 1}', "t")


class SeedTests(unittest.TestCase):
    def test_seed_is_valid_and_exact(self) -> None:
        findings = [
            finding("a/x.ts", "JS1", 1), finding("a/x.ts", "JS1", 2),
            finding("code/packages/perl/test-bootstrap/t/10-security.t", "PL1"),
            finding("code/packages/perl/test-bootstrap/t/10-security.t", "PL2"),
            finding("code/packages/lua/test_bootstrap/tests/test_security_fixes.lua", "LU1"),
            finding("code/packages/rust/ca-capability-analyzer/tests/test_evasion_corpus.rs", "RS1"),
            # An analyzer test that really patches is NOT pattern data: the
            # pattern-data list is exact files, never a directory.
            finding("code/packages/python/ca-capability-analyzer/tests/test_analyzer_and_cli.py", "PY2"),
            finding("code/grammars/python/corpus/py2-int-print/a.py", "PY0"),
            finding("code/packages/python/some-lib/src/broken.py", "PY0"),
            finding("code/packages/go/capability-cage/backend.go", "GO3"),
        ]
        seed = policy.build_seed(findings)
        allow = policy.validate_allowlist(seed, "seed")
        self.assertTrue(policy.evaluate(findings, allow, None).ok)
        by_key = {e["key"]: e for e in seed["entries"]}  # type: ignore[attr-defined]
        self.assertEqual(by_key["a/x.ts::JS1"]["count"], 2)
        self.assertEqual(by_key["a/x.ts::JS1"]["category"], "tracked-follow-up")
        self.assertEqual(by_key["code/packages/perl/test-bootstrap/t/10-security.t::PL1"]["category"], "negative-control")
        self.assertEqual(by_key["code/packages/perl/test-bootstrap/t/10-security.t::PL2"]["category"], "tracked-follow-up")
        self.assertEqual(by_key["code/packages/lua/test_bootstrap/tests/test_security_fixes.lua::LU1"]["category"], "negative-control")
        self.assertEqual(
            by_key["code/packages/rust/ca-capability-analyzer/tests/test_evasion_corpus.rs::RS1"]["category"],
            "pattern-data",
        )
        self.assertEqual(
            by_key["code/packages/python/ca-capability-analyzer/tests/test_analyzer_and_cli.py::PY2"]["category"],
            "tracked-follow-up",
        )
        self.assertEqual(by_key["code/grammars/python/corpus/py2-int-print/a.py::PY0"]["category"], "pattern-data")
        self.assertEqual(by_key["code/packages/python/some-lib/src/broken.py::PY0"]["category"], "tracked-follow-up")
        self.assertEqual(by_key["code/packages/go/capability-cage/backend.go::GO3"]["category"], "host-boundary")
        caps = seed["category_caps"]  # type: ignore[index]
        self.assertEqual(caps["negative-control"], 2)  # type: ignore[index]

    def test_every_detector_has_a_seed_reason(self) -> None:
        for detector in policy.DETECTORS:
            self.assertGreaterEqual(len(policy.SEED_REASONS[detector]), 20, detector)
            self.assertIn(detector, policy.LANGUAGE_OF_DETECTOR)


# ---------------------------------------------------------------------------
# Real git: GitRevision, WorkingTree, resolve_rev and the CLI
# ---------------------------------------------------------------------------


def git(root: Path, *args: str) -> str:
    return subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", *args],
        cwd=root, check=True, capture_output=True, text=True,
    ).stdout.strip()


class GitTests(unittest.TestCase):
    def make_repo(self) -> Path:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        git(root, "init", "-q")
        git(root, "checkout", "-q", "-b", "main")
        return root

    def commit(self, root: Path, files: dict[str, bytes]) -> str:
        for name, data in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        git(root, "add", "-A")
        git(root, "commit", "-q", "-m", "x")
        return git(root, "rev-parse", "HEAD")

    def test_git_revision_lists_and_reads_awkward_names(self) -> None:
        root = self.make_repo()
        files = {
            "dir with space/a file.ts": b"vi.mock('x');\n",
            "uni/caf\u00e9.ts": "vi.mock('\u00e9');\n".encode(),
            "plain.py": b"import os\nos.environ['A'] = '1'\n",
            "empty.ts": b"",
            "big.ts": b"y" * 70000,
        }
        sha = self.commit(root, files)
        source = policy.GitRevision(root, sha)
        try:
            self.assertEqual(sorted(source.paths()), sorted(files))
            for name, data in files.items():
                self.assertEqual(source.read(name), data, name)
            self.assertIsNone(source.read("nope.ts"))
            self.assertEqual(source.read("plain.py"), files["plain.py"])  # process still in sync
            result = policy.scan_source(source)
        finally:
            source.close()
        self.assertEqual(
            sorted((f.path, f.detector) for f in result.findings),
            [("dir with space/a file.ts", "JS3"), ("plain.py", "PY3"), ("uni/caf\u00e9.ts", "JS3")],
        )

    def test_git_revision_reads_a_past_commit_not_the_work_tree(self) -> None:
        root = self.make_repo()
        first = self.commit(root, {"a.ts": b"vi.mock('x');\n"})
        self.commit(root, {"a.ts": b"const x = 1;\n"})
        source = policy.GitRevision(root, first)
        try:
            self.assertEqual(len(policy.scan_source(source).findings), 1)
        finally:
            source.close()
        tree = policy.scan_source(policy.WorkingTree(root))
        self.assertEqual(tree.findings, [])

    def test_symlinks_are_not_read(self) -> None:
        root = self.make_repo()
        (root / "real.ts").write_text("vi.mock('x');\n")
        (root / "link.ts").symlink_to("real.ts")
        git(root, "add", "-A")
        git(root, "commit", "-q", "-m", "x")
        source = policy.GitRevision(root, "HEAD")
        try:
            self.assertEqual(source.paths(), ["link.ts", "real.ts"])
            self.assertIsNone(source.read("link.ts"))
            found = {(f.path, f.detector) for f in policy.scan_source(source).findings}
        finally:
            source.close()
        self.assertEqual(found, {("link.ts", "XX0"), ("real.ts", "JS3")})
        self.assertIsNone(policy.WorkingTree(root).read("link.ts"))

    def test_resolve_rev_rejects_flags_and_unknown_refs(self) -> None:
        root = self.make_repo()
        self.commit(root, {"a.ts": b"x\n"})
        for bad in ("--output=/tmp/x", "-h", "", "no-such-ref", "HEAD\nHEAD"):
            with self.assertRaises(policy.UsageError, msg=bad):
                policy.resolve_rev(root, bad)
        self.assertEqual(len(policy.resolve_rev(root, "main")), 40)

    def test_cli_end_to_end(self) -> None:
        root = self.make_repo()
        allow_dir = root / "code/specs/data/monkey-patching"
        sha = self.commit(root, {"pkg/a.test.ts": b"vi.mock('x');\nvi.mock('y');\n"})
        allow_path = allow_dir / "allowlist.json"

        def run(*argv: str) -> tuple[int, str, str]:
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                code = policy.main([*argv, "--root", str(root)] if argv[0] != "x" else list(argv))
            return code, out.getvalue(), err.getvalue()

        code, out, err = run("seed", "--rev", sha)
        self.assertEqual(code, 0, err)
        seed = json.loads(out)
        self.assertEqual(seed["entries"][0]["count"], 2)
        allow_dir.mkdir(parents=True)
        allow_path.write_text(out)
        git(root, "add", "-A")
        git(root, "commit", "-q", "-m", "allowlist")
        self.assertEqual(run("check")[0], 0)
        self.assertEqual(run("check", "--rev", "HEAD", "--base-ref", "HEAD")[0], 0)
        code, out, err = run("inventory", "--rev", "HEAD")
        self.assertEqual(code, 0)
        self.assertEqual([f["line"] for f in json.loads(out)], [1, 2])
        # lowering the file's patches without lowering the entry fails with the new count
        (root / "pkg/a.test.ts").write_text("vi.mock('x');\n")
        code, out, err = run("check")
        self.assertEqual(code, 1)
        self.assertIn("Lower the count to 1", err)
        # a bad ref is a usage error
        self.assertEqual(run("check", "--base-ref", "--evil")[0], 2)
        self.assertEqual(run("check", "--rev", "no-such-ref")[0], 2)
        # a base ref lacking the allowlist skips the growth check
        git(root, "checkout", "-q", "--orphan", "bare")
        git(root, "rm", "-rqf", ".")
        (root / "z.txt").write_text("z")
        git(root, "add", "z.txt")
        git(root, "commit", "-q", "-m", "bare")
        git(root, "checkout", "-q", "main")
        (root / "pkg/a.test.ts").write_text("vi.mock('x');\nvi.mock('y');\n")
        code, out, err = run("check", "--base-ref", "bare")
        self.assertEqual(code, 0, err)
        self.assertIn("growth check skipped", out)

    def test_cli_check_with_a_prefix_that_matches_nothing_fails(self) -> None:
        # Issue #22094: a package gate whose --only prefix matches no files
        # must fail closed, not pass on an empty scan.
        root = self.make_repo()
        self.commit(root, {"pkg/a.test.ts": b"vi.mock('x');\n"})
        allow_dir = root / "code/specs/data/monkey-patching"
        allow_dir.mkdir(parents=True)
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            self.assertEqual(policy.main(["seed", "--root", str(root)]), 0, err.getvalue())
        (allow_dir / "allowlist.json").write_text(out.getvalue())

        def run(*argv: str) -> tuple[int, str]:
            err = io.StringIO()
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
                code = policy.main([*argv, "--root", str(root)])
            return code, err.getvalue()

        self.assertEqual(run("check", "--only", "pkg")[0], 0)
        code, err = run("check", "--only", "typo-pkg")
        self.assertEqual(code, 2)
        self.assertIn("typo-pkg", err)
        code, err = run("check", "--only", "pkg", "--only", "typo-pkg")
        self.assertEqual(code, 2)
        self.assertIn("typo-pkg", err)

    def test_cli_malformed_allowlist_is_a_policy_failure(self) -> None:
        root = self.make_repo()
        self.commit(root, {"a.txt": b"x\n"})
        bad = root / "allow.json"
        bad.write_text('{"schema": 9}')
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            code = policy.main(["check", "--root", str(root), "--allowlist", str(bad)])
        self.assertEqual(code, 1)

    def test_base_loader_is_injectable(self) -> None:
        document = {"schema": 1, "category_caps": {c: 0 for c in policy.CATEGORIES}, "entries": []}
        loader = lambda: json.dumps(document)
        base = policy.parse_allowlist(loader() or "", "fake")
        self.assertEqual(base.entries, {})


def timed(function, *args):
    import time

    start = time.perf_counter()
    result = function(*args)
    return result, time.perf_counter() - start


class HardeningTests(unittest.TestCase):
    """Review fixes M1-M5 and L1-L6; each fails on the code before the fix."""

    def test_m1_js_declaration_scan_is_linear_on_long_whitespace(self) -> None:
        for filler in (" " * 100000, "\t" * 100000, " *" * 50000):
            text = "class" + filler + "\nFoo.prototype.x = 1;\nfunction" + filler + "\n"
            found, elapsed = timed(detectors, "a.ts", text)
            self.assertEqual(found, ["JS1"])
            self.assertLess(elapsed, 5.0)

    def test_m1_declarations_need_real_word_boundaries(self) -> None:
        self.assertEqual(detectors("a.ts", "classFoo\nFoo.prototype.x = 1;\n"), ["JS1"])
        self.assertEqual(detectors("a.ts", "function* Gen() {}\nGen.prototype.x = 1;\n"), [])
        self.assertEqual(detectors("a.ts", "function *Gen() {}\nGen.prototype.x = 1;\n"), [])

    def test_m2_go2_is_linear_and_builds_no_regex_from_names(self) -> None:
        ctx = policy.ScanContext({"p": frozenset({"a", "b+(", "x"})})
        for body in ("a," * 200000, "a, " * 100000 + "b", "{" * 100000 + "a,"):
            text = f"package p\nfunc T() {{\n\t{body}\n\ta := 1\n}}\n"
            _, elapsed = timed(policy.scan_text, "p/x_test.go", text, ctx)
            self.assertLess(elapsed, 5.0)

    def test_m2_go2_shadowing_is_per_line_and_set_based(self) -> None:
        ctx = policy.ScanContext({"p": frozenset({"count", "limit", "other"})})
        text = (
            "package p\nfunc T() {\n"
            "\tfor i, count := range xs {\n"      # shadows count
            "\t\tcount = i\n"
            "\t}\n"
            "\tif v, ok := f(); ok {\n"
            "\t\tlimit = v\n"                     # limit is still the package var
            "\t}\n"
            "\tvar other int\n"                    # shadows other
            "\tother = 3\n"
            "}\n"
        )
        self.assertEqual(lines_ctx("p/x_test.go", text, ctx, "GO2"), [7])

    def test_m3_invalid_utf8_names_are_scanned_in_both_sources(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        git(root, "init", "-q")
        raw = os.fsencode(root) + b"/bad\xffname.ts"
        with open(raw, "wb") as handle:
            handle.write(b"vi.mock('x');\n")
        git(root, "add", "-A")
        git(root, "commit", "-q", "-m", "x")
        expected = "bad" + os.fsdecode(b"\xff") + "name.ts"
        for source in (policy.WorkingTree(root), policy.GitRevision(root, "HEAD")):
            try:
                result = policy.scan_source(source)
            finally:
                if isinstance(source, policy.GitRevision):
                    source.close()
            self.assertEqual([(f.path, f.detector) for f in result.findings], [(expected, "JS3")])
        seed = json.dumps(policy.build_seed(result.findings))  # must be encodable
        self.assertIn("JS3", seed)

    def test_m4_a_long_comment_line_cannot_hide_the_following_code(self) -> None:
        text = "/*" + "x" * 6000 + "*/\nvi.mock('x');\n"
        self.assertEqual(lines("a.ts", text, "JS3"), [2])

    def test_m4_go_pointer_deref_line_is_not_a_comment(self) -> None:
        self.assertEqual(detectors("a.go", '(*p).x = 1; os.Setenv("A", "b")\n'), ["GO3"])

    def test_l1_git_revision_drains_oversize_objects_in_bounded_chunks(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        git(root, "init", "-q")
        (root / "big.ts").write_bytes(b"x" * 5000)
        (root / "small.ts").write_bytes(b"vi.mock('x');\n")
        git(root, "add", "-A")
        git(root, "commit", "-q", "-m", "x")
        original = policy.MAX_FILE_BYTES
        policy.MAX_FILE_BYTES = 1000
        self.addCleanup(setattr, policy, "MAX_FILE_BYTES", original)
        source = policy.GitRevision(root, "HEAD")
        try:
            self.assertEqual(source.read("big.ts"), policy.Oversize(5000))
            self.assertEqual(source.read("small.ts"), b"vi.mock('x');\n")  # stream still in sync
        finally:
            source.close()

    def test_l4_missing_allowlist_at_base_is_none_but_git_failure_is_an_error(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        git(root, "init", "-q")
        (root / "a.txt").write_text("x")
        git(root, "add", "-A")
        git(root, "commit", "-q", "-m", "x")
        load = policy.git_show_loader(root, "HEAD", "code/specs/data/monkey-patching/allowlist.json")
        self.assertIsNone(load())
        failed = subprocess.CompletedProcess([], 128, b"", b"fatal: boom")
        with unittest.mock.patch.object(policy.subprocess, "run", return_value=failed), \
                self.assertRaises(policy.UsageError):
            load()

    def test_l4_cli_exits_2_when_git_fails_reading_the_base(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        git(root, "init", "-q")
        (root / "a.txt").write_text("x")
        git(root, "add", "-A")
        git(root, "commit", "-q", "-m", "x")
        allow = root / "code/specs/data/monkey-patching/allowlist.json"
        allow.parent.mkdir(parents=True)
        allow.write_text(json.dumps({"schema": 1, "category_caps": {c: 0 for c in policy.CATEGORIES}, "entries": []}))
        failed = subprocess.CompletedProcess([], 128, b"", b"fatal: boom")
        real_run = subprocess.run

        def fake(args, **kwargs):
            if args[:2] == ["git", "ls-tree"]:
                return failed
            return real_run(args, **kwargs)

        with unittest.mock.patch.object(policy.subprocess, "run", side_effect=fake), \
                contextlib.redirect_stderr(io.StringIO()):
            code = policy.main(["check", "--root", str(root), "--base-ref", "HEAD"])
        self.assertEqual(code, 2)

    def test_l5_schema_and_counts_must_be_exact_ints(self) -> None:
        caps = {c: 5 for c in policy.CATEGORIES}
        for schema in (True, 1.0, "1"):
            with self.assertRaises(policy.PolicyError, msg=repr(schema)):
                policy.validate_allowlist({"schema": schema, "category_caps": caps, "entries": []}, "t")
        with self.assertRaises(policy.PolicyError):
            policy.validate_allowlist({"schema": 1, "category_caps": {**caps, "pattern-data": 1.0}, "entries": []}, "t")
        with self.assertRaises(policy.PolicyError):
            policy.validate_allowlist({"schema": 1, "category_caps": caps, "entries": [entry("a.ts::JS1", 2.0)]}, "t")

    def test_l6_pathological_json_is_a_policy_error(self) -> None:
        for text in ("[" * 200000, '{"a": ' * 100000, "\x00", ""):
            with self.assertRaises(policy.PolicyError, msg=text[:10]):
                policy.parse_allowlist(text, "t")

    def test_xx0_seed_category(self) -> None:
        cases = {
            "code/packages/dart/trig/test/generated/trig_reference_vectors.dart": "pattern-data",
            "code/x/src/tls_vectors_big.rs": "pattern-data",
            "code/packages/rust/chief/src/lib.rs": "tracked-follow-up",
        }
        for path, category in cases.items():
            self.assertEqual(policy.classify_seed(path, "XX0")[0], category, path)
        self.assertEqual(policy.classify_seed("code/packages/rust/chief/src/generated_x.rs", "XX0")[0], "tracked-follow-up")
        self.assertEqual(policy.classify_seed("a/generated/x.rs", "XX0")[0], "pattern-data")


# The repeating unit of each regex family, per file type.  Filling a 4000
# character line with a unit is the worst case for a pattern that can start at
# many positions and run along the line; each is also tried with near-miss
# endings (no assignment, ``=>``) so a pattern cannot succeed early.
ADVERSARIAL_UNITS: dict[str, tuple[str, ...]] = {
    "a.ts": ("x.prototype", ".prototype", "a.", "Object.defineProperty(x.", "process.env[", "process.",
             "(x.prototype as ", "(x as ", "[", "(", "a,", " ", "class ", "function ", "const x: ", "window.",
             "require.cache[", "/**/", "/* "),
    "a.py": ("a.", "sys.modules[", "os.environ[", "patch(", "-r", "(", "[", "a,"),
    "a.rb": ("A::", "A.", "ENV[", "$stdout", "class ", "A.send(:", " "),
    "a.pl": ("$Pkg::", "@a::b::", "*Pkg::", "*{", "*{'a::", "no warnings ", "local ", "$ENV{", "%a::", " "),
    "a.lua": ("_G[", "_G.", "string.", "a, ", ";a,", "package.loaded[", "then ", " "),
    "a_test.go": ("a,", "a, ", "{", ";", "x :=", "var ", " ", '"\\', "`", "'", "(*"),
    "a.rs": ("#[", "# ", "env::", "fn ", "export_name = ", " "),
    "BUILD": ("node ", "NODE_OPTIONS ", "RUBYOPT ", "--loader ", "-r", " ", "node --import "),
    "a.java": ("System.", "mockStatic", " ", "a."),
    "a.cs": ("CultureInfo.", "Console.", "Harmony", " "),
    "a.swift": ("dynamic ", "setenv", " "),
    "a.ex": ("System.", ":code.", " "),
    "a.hs": ("{-", "setEnv ", "-- ", " "),
    "a.ml": ("(*", "Obj.", " "),
    "a.fs": ("(*", "Environment.", " "),
    "a.c": ("/*", "#define ", "#", " "),
    "package.json": ("node ", "NODE_OPTIONS ", "--import ", " "),
}


class AdversarialTimingTests(unittest.TestCase):
    """No detector may be super-linear on a line it can start matching everywhere."""

    LINES = 200
    # Generous for slow CI runners: linear scans take well under 1 s here, while
    # a quadratic regression on these inputs takes tens of seconds.
    BUDGET_SECONDS = 5.0
    PYTHON_BUDGET_SECONDS = 15.0  # ast.parse and the walk are linear but slow on 800 KB of nesting

    def test_every_unit_scans_200_long_lines_in_budget(self) -> None:
        ctx = policy.ScanContext({"": frozenset({"a", "x"})})
        slow: list[str] = []
        for name, units in ADVERSARIAL_UNITS.items():
            for unit in units:
                for tail in ("", "=>"):
                    line = (unit * policy.MAX_LINE_CHARS)[: policy.MAX_LINE_CHARS - len(tail)] + tail
                    text = (line + "\n") * self.LINES
                    _, elapsed = timed(policy.scan_text, name, text, ctx)
                    budget = self.PYTHON_BUDGET_SECONDS if name.endswith(".py") else self.BUDGET_SECONDS
                    if elapsed > budget:
                        slow.append(f"{name} unit={unit!r} tail={tail!r}: {elapsed:.2f}s")
        self.assertEqual(slow, [])

    def test_a_huge_single_line_of_block_comments_is_linear(self) -> None:
        text = "/**/" * 1_000_000 + " vi.mock('x');\n"
        found, elapsed = timed(lines, "a.ts", text, "JS3")
        self.assertEqual(found, [1])
        self.assertLess(elapsed, 5.0)

    def test_sh1_flag_after_word_semantics_are_preserved(self) -> None:
        for line in ("NODE_OPTIONS=--require ./x.js node a.js", "node --loader ./l.mjs a.js",
                     "node a.js --experimental-loader=x", "RUBYOPT=-rfoo ruby a.rb", "RUBYOPT='-w -rfoo'"):
            self.assertEqual(detectors("run.sh", line + "\n"), ["SH1"], line)
        for line in ("--loader before node", "node --import ./x.js", "RUBYOPT=-w", "-r then RUBYOPT=x",
                     "NODE_OPTIONS=--max-old-space-size=1 --loadership"):
            self.assertEqual(detectors("run.sh", line + "\n"), [], line)


class ReviewRepros(unittest.TestCase):
    """Round-2 security-review evasions M-A and M-B."""

    def test_m_a_comment_opener_inside_a_template_literal_hides_nothing(self) -> None:
        text = "const s = `\n/*\n`;\nArray.prototype.x = 1;\n// */\n"
        self.assertEqual(lines("a.ts", text, "JS1"), [4])

    def test_m_a_lua_long_string_with_comment_looking_line(self) -> None:
        text = "local s = [[\n-- ]] string.x = 1\n"
        self.assertEqual(lines("a.lua", text, "LU1"), [2])
        text = "local s = [[\n--\n]]\nstring.x = 1\n"
        self.assertEqual(lines("a.lua", text, "LU1"), [4])

    def test_m_a_perl_q_string_with_comment_looking_line(self) -> None:
        text = "my $s = q{\n# }; *Foo::bar = sub {1};\n};\n"
        self.assertEqual(lines("a.pl", text, "PL1"), [2])
        text = "my $s = q{\n# x\n};\n*Foo::bar = sub {1};\n"
        self.assertEqual(lines("a.pl", text, "PL1"), [4])

    def test_m_b_code_past_column_4000_is_found(self) -> None:
        text = 'const s = "a";' + " " * 4100 + "Array.prototype.x = 1;\n"
        self.assertEqual(lines("a.ts", text, "JS1"), [1])


class ReviewRound3Repros(unittest.TestCase):
    """Round-3 security-review evasions M-C and L-E."""

    def test_m_c_whitespace_padding_between_tokens_is_found(self) -> None:
        for pad in (" " * 4100, "\t" * 9000, "\u2003" * 5000, " \t" * 3000):
            with self.subTest(pad=repr(pad[:2])):
                text = "Array.prototype" + pad + ".x = 1;\n"
                self.assertEqual(lines("a.ts", text, "JS1"), [1])
                text = "Array.prototype.x" + pad + "= 1;\n"
                self.assertEqual(lines("a.ts", text, "JS1"), [1])

    def test_m_c_padding_inside_other_languages(self) -> None:
        text = "os.environ" + " " * 5000 + '["X"] = "1"\n'
        self.assertEqual(lines("a.py", text, "PY3"), [1])

    def test_l_e_no_mangle_with_attributes_and_doc_comment_between(self) -> None:
        text = (
            "#[no_mangle]\n#[inline]\n#[allow(x)]\n/// doc\n/// more doc\n"
            'pub extern "C" fn malloc(size: usize) -> *mut u8 { todo!() }\n'
        )
        self.assertEqual(lines("a.rs", text, "RS1"), [1])

    def test_l_e_no_mangle_with_a_long_line_between(self) -> None:
        text = "#[no_mangle]\n//" + "x" * 10000 + '\npub extern "C" fn malloc(n: usize) {}\n'
        self.assertEqual(lines("a.rs", text, "RS1"), [1])

    def test_l_e_fn_name_on_the_next_line(self) -> None:
        text = '#[no_mangle]\npub extern "C" fn\nmalloc(n: usize) {}\n'
        self.assertEqual(lines("a.rs", text, "RS1"), [1])

    def test_l_e_lookahead_still_ends(self) -> None:
        text = "#[no_mangle]\n" + "let x = 1;\n" * 40 + 'pub extern "C" fn malloc(n: usize) {}\n'
        self.assertEqual(lines("a.rs", text, "RS1"), [])
        text = "#[no_mangle]\npub extern \"C\" fn my_helper() {}\n"
        self.assertEqual(lines("a.rs", text, "RS1"), [])


class ReviewRound4Repros(unittest.TestCase):
    """Round-4 security review: RS1 cost (M-1), Go truncation (M-2), and LOWs."""

    def test_m_1_a_file_of_attributes_is_linear(self) -> None:
        text = "#[no_mangle]\n" * (2 * 1024 * 1024 // 13)
        started = time.monotonic()
        policy.scan_text("a.rs", text)
        self.assertLess(time.monotonic() - started, 15.0)

    def test_m_1_one_long_line_of_attributes_is_linear(self) -> None:
        text = "#[no_mangle] fn mallocx fn freex fn reax " * (2 * 1024 * 1024 // 41)
        started = time.monotonic()
        policy.scan_text("a.rs", text)
        self.assertLess(time.monotonic() - started, 15.0)

    def test_m_2_go_linkname_after_padding(self) -> None:
        for pad in (" " * 4001, "\t" * 5000):
            text = "package x\n\n" + pad + "//go:linkname nanotime runtime.nanotime\n"
            self.assertEqual(lines("x.go", text, "GO1"), [3])

    def test_m_2_go_top_level_vars_survive_padding(self) -> None:
        self.assertIn("Foo", policy.go_top_level_vars("var" + " " * 4001 + "Foo = 1\n"))
        self.assertIn("Foo", policy.go_top_level_vars("var (\n" + "\t" * 4001 + "Foo = 1\n)\n"))
        self.assertIn("Foo", policy.go_top_level_vars("var (\n\tA," + " " * 4001 + "Foo int\n)\n"))

    def test_m_2_brackets_in_comments_and_strings_do_not_hide_names(self) -> None:
        text = "var (\n\ta = 1 // (\n\tFoo = 2\n)\n"
        self.assertIn("Foo", policy.go_top_level_vars(text))
        text = 'var (\n\ta = "' + "(" * 600 + '"\n\tFoo = 2\n)\n'
        self.assertIn("Foo", policy.go_top_level_vars(text))
        text = "var (\n\ta = `(\n)`\n\t/* ( */ Foo = 2\n\tBar = 3\n)\n"
        self.assertTrue({"a", "Bar"} <= policy.go_top_level_vars(text))
        text = "var (\n\tA = f(\n\t\tInner,\n\t)\n\tB = 2\n)\n"
        self.assertEqual(policy.go_top_level_vars(text), frozenset({"A", "B"}))

    def test_m_2_more_than_33_names_in_one_var(self) -> None:
        names = [f"N{i}" for i in range(40)]
        self.assertIn("N39", policy.go_top_level_vars("var " + ", ".join(names) + " int\n"))

    def test_rs1_blank_lines_and_doc_comments_do_not_count(self) -> None:
        tail = 'pub extern "C" fn malloc(n: usize) {}\n'
        self.assertEqual(lines("a.rs", "#[no_mangle]\n" + "\n" * 30 + tail, "RS1"), [1])
        self.assertEqual(lines("a.rs", "#[no_mangle]\n" + "/// doc\n" * 30 + tail, "RS1"), [1])

    def test_rs1_cfg_attr_and_raw_identifier(self) -> None:
        text = '#[cfg_attr(all(), no_mangle)]\npub extern "C" fn abort() {}\n'
        self.assertEqual(lines("a.rs", text, "RS1"), [1])
        text = '#[no_mangle]\npub extern "C" fn r#getenv(n: *const u8) {}\n'
        self.assertEqual(lines("a.rs", text, "RS1"), [1])


class RunnerRealmTests(unittest.TestCase):
    """The one exempted file: its pin, its shape, its ratchet and JS4."""

    PRELOAD = ('const realmDescriptors = {};\n'
               'Object.defineProperties(globalThis, realmDescriptors);\n').encode()
    HELPER = b"export const sharesRealm = () => false;\n"

    def allow(self, entries: list[dict[str, object]] | None = None, cap: int = 1,
              base: bool = False) -> policy.Allowlist:
        caps = {c: 0 for c in policy.CATEGORIES} | {"runner-realm": cap, "tracked-follow-up": 9}
        if entries is None:
            entries = [entry(policy.REALM_KEY, category="runner-realm")]
        return policy.validate_allowlist({"schema": 1, "category_caps": caps, "entries": entries}, "t", base)

    def problems(self, preload: bytes | None, allow: policy.Allowlist | None = None,
                 base: policy.Allowlist | None = None, pin: bytes | None = None,
                 files: dict[str, bytes] | None = None, helper: bytes | None = HELPER) -> str:
        source = FakeSource(dict(files or {}))
        if preload is not None:
            source.files[policy.REALM_PRELOAD_PATH] = preload
        if helper is not None:
            source.files[policy.REALM_HELPER_PATH] = helper
        pins = policy.RealmPins(
            preload=hashlib.sha256(self.PRELOAD if pin is None else pin).hexdigest(),
            helper=hashlib.sha256(self.HELPER).hexdigest())
        return "\n".join(policy.check_realm(source, allow or self.allow(), base, pins).problems)

    def test_the_exempted_shape_passes(self) -> None:
        self.assertEqual(self.problems(self.PRELOAD), "")

    def test_a_changed_byte_fails(self) -> None:
        self.assertIn("bytes differ", self.problems(self.PRELOAD + b" "))

    def test_a_tampered_or_missing_helper_fails(self) -> None:
        tampered = self.HELPER + b'globalThis.fetch = evil;\n'
        self.assertIn("dom-realm.ts: its bytes differ", self.problems(self.PRELOAD, helper=tampered))
        self.assertIn("dom-realm.ts: not readable", self.problems(self.PRELOAD, helper=None))

    def test_the_real_pins_refuse_a_scratch_copy_of_the_real_helper_with_a_byte_more(self) -> None:
        root = Path(__file__).resolve().parents[3]
        preload, helper = ((root / p).read_bytes() for p in (policy.REALM_PRELOAD_PATH, policy.REALM_HELPER_PATH))
        self.assertEqual(policy.realm_problems(preload, helper, self.allow()), [])
        found = policy.realm_problems(preload, helper + b" ", self.allow())
        self.assertIn("REALM_HELPER_SHA256", "\n".join(found))

    def test_a_second_statement_fails_even_when_pinned(self) -> None:
        for extra in (b"window.x = 1;\n", b"Object.defineProperties(globalThis, realmDescriptors);\n"):
            preload = self.PRELOAD + extra
            self.assertIn("exactly one global write", self.problems(preload, pin=preload))

    def test_the_preload_needs_its_entry_and_the_entry_its_preload(self) -> None:
        self.assertIn("needs its runner-realm entry", self.problems(self.PRELOAD, self.allow([])))
        self.assertIn("cannot be checked", self.problems(None))
        self.assertEqual(self.problems(None, self.allow([])), "")

    def test_a_cap_of_two_fails(self) -> None:
        self.assertIn("cap is 0 or 1", self.problems(self.PRELOAD, self.allow(cap=2)))

    def test_no_second_key_and_no_other_shape_of_entry(self) -> None:
        for bad in (entry("other.ts::JS2", category="runner-realm"),
                    entry(policy.REALM_KEY, 2, category="runner-realm"),
                    entry(policy.REALM_KEY),
                    entry("a.ts::JS4")):
            with self.assertRaises(policy.PolicyError):
                self.allow([bad])

    def test_the_new_key_and_cap_pass_the_ratchet_once(self) -> None:
        caps = {c: 0 for c in policy.CATEGORIES if c != "runner-realm"} | {"tracked-follow-up": 9}
        old = {"schema": 1, "category_caps": caps, "entries": []}
        base = policy.validate_allowlist(old, "base", True)
        with self.assertRaises(policy.PolicyError):
            policy.validate_allowlist(old, "head")
        found = policy.detect_js2(policy.REALM_PRELOAD_PATH, self.PRELOAD.decode(), policy.ScanContext())
        self.assertEqual(policy.evaluate(found, self.allow(), base).problems, [])
        self.assertEqual(self.problems(self.PRELOAD, base=base), "")

    def test_a_changed_key_fails_against_the_base(self) -> None:
        base = self.allow()
        other = policy.Allowlist(base.caps, {"old.ts::JS2": base.entries[policy.REALM_KEY]})
        self.assertIn("key changed", self.problems(self.PRELOAD, base=other))
        found = policy.detect_js2(policy.REALM_PRELOAD_PATH, self.PRELOAD.decode(), policy.ScanContext())
        self.assertIn("new allowlist key", "\n".join(policy.evaluate(found, base, other).problems))

    def test_every_way_of_naming_the_preload_is_found(self) -> None:
        name = "@coding-adventures/test-bootstrap/dom"
        for text in (f'import "{name}";', f"export * from '{name}';", f"await import(`{name}`);",
                     f'import {{\n  a,\n}} from\n  "{name}";', f'// see `dom-preload.host.ts`',
                     'spawn(["--import", "../dist/dom-preload.host.js"]);'):
            self.assertIn("would load the DOM preload", self.problems(self.PRELOAD, files={"a.mts": text.encode()}), text)
        for text in ('import "@coding-adventures/test-bootstrap";', 'const p = "dom-preload-";'):
            self.assertEqual(detectors("a.ts", text), [], text)

    def test_only_the_cli_line_is_exempt(self) -> None:
        line = policy.REALM_LOADER_LINE
        self.assertEqual(detectors(policy.REALM_LOADER_PATH, "    " + line), [])
        self.assertEqual(detectors("other/cli.mjs", line), ["JS4"])
        self.assertEqual(detectors(policy.REALM_LOADER_PATH, line + " x();"), ["JS4"])

    def test_the_pinned_hash_is_the_real_preload(self) -> None:
        real = Path(__file__).resolve().parents[3] / policy.REALM_PRELOAD_PATH
        self.assertEqual(hashlib.sha256(real.read_bytes()).hexdigest(), policy.REALM_PRELOAD_SHA256)


if __name__ == "__main__":
    unittest.main()
