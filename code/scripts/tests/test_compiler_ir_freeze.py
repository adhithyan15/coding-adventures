"""Tests for the compiler-IR freeze gate (LANG106 phase 0).

Layout: name-normalisation checks, parser fixtures per ecosystem, the ratchet
itself (new dependent, stale entry, growth against a base ref, naming traps as
negative controls), and finally the real tree.
"""

from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

import compiler_ir_freeze as freeze

REPO_ROOT = SCRIPTS_DIR.parents[1]
ALLOWLIST = Path("code/specs/data/compiler-ir-freeze/allowlist.json")


def run_git(root: Path, *args: str) -> None:
    subprocess.run(
        ["git", "-c", "user.email=t@t", "-c", "user.name=t", *args],
        cwd=root, check=True, capture_output=True,
    )


class Tree:
    """A throwaway repository holding fixture packages."""

    def __init__(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        run_git(self.root, "init", "-q")

    def close(self) -> None:
        self._tmp.cleanup()

    def write(self, path: str, text: str) -> None:
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")

    def commit(self, message: str = "c") -> None:
        run_git(self.root, "add", "-A")
        run_git(self.root, "commit", "-q", "-m", message)

    def entries(self) -> dict[str, freeze.Entry]:
        run_git(self.root, "add", "-A")  # the gate only sees tracked files
        found, problems = freeze.analyse(freeze.collect_packages(self.root))
        assert not problems, problems
        return found

    def seed(self) -> None:
        target = self.root / ALLOWLIST
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(freeze.render_allowlist(self.entries()))

    def run(self, *args: str) -> tuple[int, str, str]:
        run_git(self.root, "add", "-A")  # the gate only sees tracked files
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = freeze.main([*args, "--root", str(self.root)])
        return code, out.getvalue(), err.getvalue()


class TreeCase(unittest.TestCase):
    def setUp(self) -> None:
        self.tree = Tree()
        self.addCleanup(self.tree.close)

    def deps_of(self, path: str) -> tuple[str, ...]:
        return self.tree.entries()[path].depends_on


class NormalisationTests(unittest.TestCase):
    def test_every_spelling_of_compiler_ir(self) -> None:
        for raw in (
            "compiler-ir",
            "coding-adventures-compiler-ir",
            "coding_adventures_compiler_ir",
            "@coding-adventures/compiler-ir",
            "file:../compiler-ir",
            "../compiler-ir",
            "github.com/x/coding-adventures/code/packages/go/compiler-ir",
            "CodingAdventures::CompilerIr",
            "compiler_ir",
        ):
            self.assertEqual(freeze.canonical(raw), "compiler-ir", raw)

    def test_camel_case_with_acronyms(self) -> None:
        self.assertEqual(freeze.canonical("CodingAdventures::IrToWasmCompiler"), "ir-to-wasm-compiler")
        self.assertEqual(freeze.canonical("CodingAdventures.IIRToWasm"), "iir-to-wasm")

    def test_route_a_names(self) -> None:
        for name in (
            "compiler-ir", "ir-optimizer", "cir-to-compiler-ir", "ir-to-beam", "ir-to-wasm-validator",
            "brainfuck-ir-compiler", "nib-ir-compiler", "oct-ir-compiler", "algol-ir-compiler",
        ):
            self.assertTrue(freeze.is_route_a_name(name, "ruby"), name)

    def test_naming_traps_are_not_route_a(self) -> None:
        for name in (
            "iir-to-wasm", "iir-to-cil-bytecode", "twig-ir-compiler", "semantic-ir-to-c",
            "mosaic-ir-to-layout", "interpreter-ir", "compiler-source-map", "jit-core",
        ):
            self.assertFalse(freeze.is_route_a_name(name, "rust"), name)

    def test_dartmouth_depends_on_language(self) -> None:
        for lang in ("rust", "python", "go"):
            self.assertTrue(freeze.is_route_a_name("dartmouth-basic-ir-compiler", lang))
        for lang in ("typescript", "ruby", "perl", "lua"):
            self.assertFalse(freeze.is_route_a_name("dartmouth-basic-ir-compiler", lang))


class ParserTests(TreeCase):
    """One fixture per ecosystem; each reaches Route A in a different spelling."""

    def pkg(self, lang: str, name: str, filename: str, text: str) -> str:
        path = f"code/packages/{lang}/{name}"
        self.tree.write(f"{path}/{filename}", text)
        self.tree.commit()
        return path

    def test_cargo_all_tables_and_renames(self) -> None:
        path = self.pkg("rust", "a", "Cargo.toml", """
[package]
name = "a"
[dependencies]
x = { path = "../x" }
[dev-dependencies]
ir-optimizer = { path = "../ir-optimizer" }
[build-dependencies]
renamed = { package = "ir-to-beam", path = "../whatever" }
[target.'cfg(unix)'.dependencies]
compiler-ir = { path = "../compiler-ir" }
""")
        self.assertEqual(self.deps_of(path), ("compiler-ir", "ir-optimizer", "ir-to-beam"))

    def test_cargo_path_rename_without_package_key(self) -> None:
        path = self.pkg("rust", "a", "Cargo.toml", '[dependencies]\nalias = { path = "../compiler-ir" }\n')
        self.assertEqual(self.deps_of(path), ("compiler-ir",))

    def test_cargo_iir_naming_traps_are_not_route_a(self) -> None:
        self.pkg(
            "rust", "a", "Cargo.toml",
            '[dependencies]\niir-to-wasm = { path = "../iir-to-wasm" }\n'
            'twig-ir-compiler = { path = "../twig-ir-compiler" }\n',
        )
        self.assertEqual(self.tree.entries(), {})

    def test_pyproject_dependencies_optional_groups_and_uv_sources(self) -> None:
        path = self.pkg("python", "a", "pyproject.toml", """
[project]
name = "coding-adventures-a"
dependencies = ["coding-adventures-compiler-ir>=0.1", "requests"]
[project.optional-dependencies]
dev = ["coding-adventures-ir-optimizer"]
[dependency-groups]
test = ["coding-adventures-ir-to-beam; python_version>'3'", {include-group = "dev"}]
[tool.uv.sources]
coding-adventures-ir-to-wasm-compiler = { path = "../ir-to-wasm-compiler", editable = true }
""")
        self.assertEqual(
            self.deps_of(path),
            ("compiler-ir", "ir-optimizer", "ir-to-beam", "ir-to-wasm-compiler"),
        )

    def test_package_json_file_deps(self) -> None:
        path = self.pkg("typescript", "a", "package.json", json.dumps({
            "name": "@coding-adventures/a",
            "dependencies": {"@coding-adventures/compiler-ir": "file:../compiler-ir"},
            "devDependencies": {"@coding-adventures/ir-optimizer": "file:../ir-optimizer"},
            "peerDependencies": {"@coding-adventures/ir-to-wasm-validator": "*"},
            "optionalDependencies": {"alias": "file:../nib-ir-compiler"},
        }))
        self.assertEqual(
            self.deps_of(path),
            ("compiler-ir", "ir-optimizer", "ir-to-wasm-validator", "nib-ir-compiler"),
        )

    def test_package_json_dartmouth_is_iir_in_typescript(self) -> None:
        self.pkg("typescript", "a", "package.json", json.dumps({
            "dependencies": {"@coding-adventures/dartmouth-basic-ir-compiler": "file:../d"}}))
        self.assertEqual(self.tree.entries(), {})

    def test_go_mod_blocks_indirect_and_replace(self) -> None:
        path = self.pkg("go", "a", "go.mod", """module example.com/a

go 1.26

require (
\texample.com/x/code/packages/go/compiler-ir v0.0.0
)

require example.com/x/code/packages/go/ir-optimizer v0.0.0 // indirect

replace (
\texample.com/x/code/packages/go/ir-to-jvm-class-file => ../ir-to-jvm-class-file
)
replace example.com/x/code/packages/go/nib-ir-compiler => ../nib-ir-compiler
""")
        self.assertEqual(
            self.deps_of(path),
            ("compiler-ir", "ir-optimizer", "ir-to-jvm-class-file", "nib-ir-compiler"),
        )

    def test_go_module_line_is_not_a_dependency(self) -> None:
        self.pkg("go", "other", "go.mod", "module example.com/x/compiler-ir\n\ngo 1.26\n")
        self.assertEqual(self.tree.entries(), {})

    def test_ruby_gemspec_and_gemfile(self) -> None:
        self.tree.write(
            "code/packages/ruby/a/Gemfile",
            'source "https://rubygems.org"\ngem "coding_adventures_ir_optimizer", path: "../ir-optimizer"\n',
        )
        path = self.pkg(
            "ruby", "a", "coding_adventures_a.gemspec",
            'spec.add_dependency "coding_adventures_compiler_ir", "~> 0.1"\n'
            'spec.add_development_dependency "minitest"\n',
        )
        self.assertEqual(self.deps_of(path), ("compiler-ir", "ir-optimizer"))

    def test_perl_makefile_pl_and_cpanfile(self) -> None:
        self.tree.write(
            "code/packages/perl/a/cpanfile",
            "requires 'coding-adventures-ir-optimizer', '0.01';\n"
            "on 'test' => sub {\n    requires 'coding-adventures-ir-to-beam';\n};\n"
            "# requires 'coding-adventures-nib-ir-compiler';\n",
        )
        path = self.pkg("perl", "a", "Makefile.PL", """
WriteMakefile(
    NAME => 'CodingAdventures::A',
    PREREQ_PM => { 'CodingAdventures::CompilerIr' => 0 },
    TEST_REQUIRES => { 'CodingAdventures::IrToWasmCompiler' => 0 },
);
""")
        self.assertEqual(
            self.deps_of(path), ("compiler-ir", "ir-optimizer", "ir-to-beam", "ir-to-wasm-compiler")
        )

    def test_lua_rockspec(self) -> None:
        path = self.pkg("lua", "a", "coding-adventures-a-0.1.0-1.rockspec", """
package = "coding-adventures-a"
dependencies = {
    "lua >= 5.4",
    "coding-adventures-compiler-ir >= 0.1.0",  -- a comment
}
build = { type = "builtin" }
""")
        self.assertEqual(self.deps_of(path), ("compiler-ir",))

    def test_mix_exs(self) -> None:
        path = self.pkg("elixir", "a", "mix.exs", """
defmodule A.MixProject do
  def project, do: [app: :coding_adventures_a, deps: deps()]
  defp deps do
    [
      {:coding_adventures_compiler_ir, path: "../compiler_ir"},
      {:jason, "~> 1.0"},
      # {:coding_adventures_ir_optimizer, path: "../ir_optimizer"},
    ]
  end
end
""")
        # Comments are deliberately not stripped: a commented-out Route-A
        # dependency counts (fails closed) because naive ``#`` stripping let
        # a ``"#"`` string hide a real dependency.
        self.assertEqual(self.deps_of(path), ("compiler-ir", "ir-optimizer"))

    def test_cabal_build_depends_with_leading_commas_and_self(self) -> None:
        path = self.pkg("haskell", "a", "a.cabal", """
name: a
library
    build-depends:    base >=4.14
                    , compiler-ir >=0.1
                    , ir-optimizer
    default-language: Haskell2010

test-suite spec
    build-depends: a, ir-to-beam == 1.*
""")
        self.assertEqual(self.deps_of(path), ("compiler-ir", "ir-optimizer", "ir-to-beam"))

    def test_generic_manifest_catches_first_route_a_in_a_new_language(self) -> None:
        path = self.pkg(
            "java", "a", "pom.xml",
            "<dependency><artifactId>coding-adventures-compiler-ir</artifactId></dependency>",
        )
        self.assertEqual(self.deps_of(path), ("compiler-ir",))

    def test_wrapper_is_route_a_only_when_it_depends_on_route_a(self) -> None:
        self.tree.write(
            "code/packages/go/nib-compiler/go.mod",
            "module x/nib-compiler\n\nrequire x/code/packages/go/compiler-ir v0.0.0\n",
        )
        self.tree.write(
            "code/packages/go/user/go.mod",
            "module x/user\n\nrequire x/code/packages/go/nib-compiler v0.0.0\n",
        )
        self.tree.write("code/packages/ruby/nib-compiler/Gemfile", 'source "x"\n')
        self.tree.write("code/packages/ruby/user/Gemfile", 'gem "coding_adventures_nib_compiler"\n')
        self.tree.commit()
        found = self.tree.entries()
        self.assertEqual(found["code/packages/go/user"].depends_on, ("nib-compiler",))
        self.assertNotIn("code/packages/ruby/user", found)

    def test_route_a_package_without_dependencies_is_listed(self) -> None:
        self.pkg("rust", "ir-to-foo", "Cargo.toml", "[package]\nname = 'ir-to-foo'\n")
        self.assertEqual(
            self.tree.entries(), {"code/packages/rust/ir-to-foo": freeze.Entry(True, ())}
        )

    def test_unclassified_ir_compiler_is_reported(self) -> None:
        self.pkg("rust", "lisp-ir-compiler", "Cargo.toml", "[package]\nname = 'lisp-ir-compiler'\n")
        _, problems = freeze.analyse(freeze.collect_packages(self.tree.root))
        self.assertEqual(len(problems), 1)
        self.assertIn("lisp-ir-compiler", problems[0])

    def test_deep_fixture_manifests_are_ignored(self) -> None:
        self.tree.write(
            "code/packages/rust/a/tests/fixtures/deep/Cargo.toml",
            '[dependencies]\ncompiler-ir = { path = "../x" }\n',
        )
        self.tree.commit()
        self.assertEqual(self.tree.entries(), {})

    def test_symlinked_manifest_is_an_error(self) -> None:
        self.tree.write("code/packages/rust/a/real.toml", "")
        (self.tree.root / "code/packages/rust/a/Cargo.toml").symlink_to("real.toml")
        self.tree.commit()
        with self.assertRaises(freeze.FreezeError):
            freeze.collect_packages(self.tree.root)

    def test_invalid_toml_is_an_error(self) -> None:
        self.pkg("rust", "a", "Cargo.toml", "[dependencies\n")
        with self.assertRaises(freeze.FreezeError):
            freeze.collect_packages(self.tree.root)

    # -- Security-review regressions: each of these spellings used to make
    # -- the dependency vanish, so the gate passed when it should fail.

    def test_dot_and_dotdot_path_spellings_still_name_the_target(self) -> None:
        for raw in (
            "file:../compiler-ir/.",
            "file:../compiler-ir/../compiler-ir/.",
            "link:../compiler-ir/",
            "../x/./../compiler-ir",
        ):
            with self.subTest(raw=raw):
                self.assertEqual(freeze.canonical(raw), "compiler-ir")
        self.assertEqual(freeze.canonical("."), "")
        self.assertEqual(freeze.canonical(".."), "")

    def test_go_major_version_suffix_and_backtick_quotes(self) -> None:
        self.assertEqual(freeze.canonical("example.com/x/compiler-ir/v2"), "compiler-ir")
        self.assertEqual(freeze.canonical("`compiler-ir`"), "compiler-ir")
        # A bare ``v2`` module name is still its own name.
        self.assertEqual(freeze.canonical("v2"), "v2")

    def test_npm_alias_values_name_the_real_package(self) -> None:
        self.assertEqual(freeze.canonical("npm:@coding-adventures/compiler-ir@1"), "compiler-ir")
        self.assertEqual(freeze.canonical("npm:ir-optimizer@^2.0.0"), "ir-optimizer")
        self.pkg(
            "typescript",
            "a",
            "package.json",
            json.dumps({"dependencies": {
                "alias-one": "file:../compiler-ir/.",
                "alias-two": "npm:@coding-adventures/ir-optimizer@1",
                "alias-three": "link:../ir-to-wasm-compiler",
            }}),
        )
        deps = self.deps_of("code/packages/typescript/a")
        for name in ("compiler-ir", "ir-optimizer", "ir-to-wasm-compiler"):
            self.assertIn(name, deps)

    def test_comment_markers_inside_strings_do_not_hide_dependencies(self) -> None:
        self.assertIn(
            "coding-adventures-compiler-ir",
            freeze.parse_rockspec('dependencies = { "x--", "coding-adventures-compiler-ir" }', "l"),
        )
        self.assertIn("ir_to_beam", freeze.parse_mix('["#", {:ir_to_beam, path: "../ir-to-beam"}]', "l"))
        self.assertIn(
            "CodingAdventures::CompilerIr",
            freeze.parse_perl("my $x = '#'; PREREQ_PM => { 'CodingAdventures::CompilerIr' => 0 }", "l", "Makefile.PL"),
        )
        self.assertIn(
            "compiler-ir",
            freeze.parse_cabal("build-depends: base, foo--bar, compiler-ir\n", "l"),
        )
        # A real go.mod comment is still stripped; a ``//`` inside quotes is not.
        self.assertEqual(
            freeze.parse_go_mod('require "a//b" v1.0.0 // example.com/compiler-ir v1.0.0\n', "l"),
            ['"a//b"'],
        )

    def test_whole_line_cabal_comment_is_still_ignored(self) -> None:
        self.assertEqual(
            freeze.parse_cabal("-- build-depends: compiler-ir\nbuild-depends: base\n", "l"),
            ["base"],
        )

    def test_gemfile_regex_is_linear_on_blank_lines(self) -> None:
        import time

        started = time.monotonic()
        freeze.parse_ruby("\n" * freeze.MAX_MANIFEST_BYTES, "l")
        self.assertLess(time.monotonic() - started, 5.0)
        self.assertEqual(freeze.parse_ruby("\n\n  gem 'compiler-ir'\n", "l"), ["compiler-ir"])

    def test_go_tabs_and_quoted_versions(self) -> None:
        text = (
            "require\texample.com/x/compiler-ir v1.0.0\n"
            "replace\tx/y => ../ir-optimizer\n"
            'require example.com/x/ir-to-wasm-compiler "v1.0.0"\n'
            "require (\n\t\"example.com/x/cir-to-compiler-ir\" `v1.0.0`\n)\n"
        )
        names = {freeze.canonical(raw) for raw in freeze.parse_go_mod(text, "l")}
        for name in ("compiler-ir", "ir-optimizer", "ir-to-wasm-compiler", "cir-to-compiler-ir"):
            self.assertIn(name, names)

    def test_npm_bare_relative_path_values_are_read(self) -> None:
        self.pkg(
            "typescript",
            "a",
            "package.json",
            json.dumps({"dependencies": {"alias": "../compiler-ir", "other": "./x/../ir-optimizer"}}),
        )
        deps = self.deps_of("code/packages/typescript/a")
        self.assertIn("compiler-ir", deps)
        self.assertIn("ir-optimizer", deps)

    def test_pep503_separator_runs_collapse(self) -> None:
        for raw in ("coding-adventures-compiler_-ir", "compiler.-ir", "compiler__ir", "ir--optimizer"):
            with self.subTest(raw=raw):
                self.assertIn(freeze.canonical(raw), ("compiler-ir", "ir-optimizer"))

    def test_gemspec_regex_is_linear_and_gem_paren_form_is_read(self) -> None:
        import time

        started = time.monotonic()
        freeze.parse_ruby("add_dependency" + " " * 200_000 + "x", "l")
        self.assertLess(time.monotonic() - started, 5.0)
        self.assertEqual(
            freeze.parse_ruby('gem("coding_adventures_compiler_ir")\n', "l"),
            ["coding_adventures_compiler_ir"],
        )

    def test_tracked_symlink_under_a_package_root_is_an_error(self) -> None:
        self.tree.write("code/packages/typescript/compiler-ir/package.json", "{}")
        (self.tree.root / "code/packages/typescript/alias").symlink_to("compiler-ir")
        run_git(self.tree.root, "add", "-A")
        with self.assertRaisesRegex(freeze.FreezeError, "tracked symlink"):
            freeze.collect_packages(self.tree.root)


class RatchetTests(TreeCase):
    def setUp(self) -> None:
        super().setUp()
        self.tree.write("code/packages/rust/compiler-ir/Cargo.toml", "[package]\nname = 'compiler-ir'\n")
        self.tree.write(
            "code/packages/rust/old/Cargo.toml",
            '[dependencies]\ncompiler-ir = { path = "../compiler-ir" }\n',
        )
        self.tree.write("code/packages/rust/clean/Cargo.toml", "[package]\nname = 'clean'\n")
        self.tree.commit("base")
        self.tree.seed()
        self.tree.commit("allowlist")

    def test_clean_tree_passes(self) -> None:
        code, out, err = self.tree.run("check")
        self.assertEqual(code, 0, err)
        self.assertIn("2 frozen packages", out)

    def test_new_dependent_fails_and_names_package_dependency_and_spec(self) -> None:
        self.tree.write(
            "code/packages/rust/newcomer/Cargo.toml",
            '[dependencies]\nir-optimizer = { path = "../ir-optimizer" }\n',
        )
        code, _, err = self.tree.run("check")
        self.assertEqual(code, 1)
        self.assertIn("code/packages/rust/newcomer", err)
        self.assertIn("depends on ir-optimizer", err)
        self.assertIn("LANG106", err)

    def test_new_dependent_in_every_ecosystem_fails(self) -> None:
        cases = {
            "python": ("pyproject.toml", '[project]\nname="x"\ndependencies=["coding-adventures-compiler-ir"]\n'),
            "typescript": ("package.json", '{"dependencies":{"@coding-adventures/compiler-ir":"file:../compiler-ir"}}'),
            "go": ("go.mod", "module x\nrequire a/b/compiler-ir v0.0.0\n"),
            "ruby": ("x.gemspec", 'spec.add_dependency "coding_adventures_compiler_ir"\n'),
            "perl": ("cpanfile", "requires 'coding-adventures-compiler-ir';\n"),
            "lua": ("x-1.rockspec", 'dependencies = { "coding-adventures-compiler-ir >= 0" }\n'),
            "elixir": ("mix.exs", '[{:coding_adventures_compiler_ir, path: "../c"}]\n'),
            "haskell": ("x.cabal", "library\n  build-depends: base, compiler-ir\n"),
        }
        for lang, (filename, text) in cases.items():
            with self.subTest(lang=lang):
                target = f"code/packages/{lang}/newcomer/{filename}"
                self.tree.write(target, text)
                code, _, err = self.tree.run("check")
                self.assertEqual(code, 1)
                self.assertIn(f"code/packages/{lang}/newcomer", err)
                (self.tree.root / target).unlink()

    def test_listed_package_gaining_another_dependency_fails(self) -> None:
        self.tree.write(
            "code/packages/rust/old/Cargo.toml",
            '[dependencies]\ncompiler-ir = { path = "../compiler-ir" }\n'
            'ir-to-beam = { path = "../ir-to-beam" }\n',
        )
        code, _, err = self.tree.run("check")
        self.assertEqual(code, 1)
        self.assertIn("gained a dependency on ir-to-beam", err)

    def test_iir_naming_traps_do_not_fail(self) -> None:
        self.tree.write(
            "code/packages/rust/trap/Cargo.toml",
            '[dependencies]\niir-to-wasm = { path = "../iir-to-wasm" }\n'
            'twig-ir-compiler = { path = "../twig-ir-compiler" }\n'
            'semantic-ir-to-c = { path = "../semantic-ir-to-c" }\n',
        )
        self.tree.write(
            "code/packages/ruby/trap/Gemfile", 'gem "coding_adventures_dartmouth_basic_ir_compiler"\n'
        )
        code, _, err = self.tree.run("check")
        self.assertEqual(code, 0, err)

    def test_stale_entry_when_dependency_removed(self) -> None:
        self.tree.write("code/packages/rust/old/Cargo.toml", "[package]\nname = 'old'\n")
        code, _, err = self.tree.run("check")
        self.assertEqual(code, 1)
        self.assertIn("Stale", err)
        self.assertIn("code/packages/rust/old", err)

    def test_stale_entry_when_package_deleted(self) -> None:
        (self.tree.root / "code/packages/rust/old/Cargo.toml").unlink()
        code, _, err = self.tree.run("check")
        self.assertEqual(code, 1)
        self.assertIn("no longer exists", err)

    def test_planted_stale_entry_for_clean_package_fails(self) -> None:
        path = self.tree.root / ALLOWLIST
        document = json.loads(path.read_text())
        document["packages"]["code/packages/rust/clean"] = {
            "language": "rust", "route_a": False, "depends_on": ["compiler-ir"],
        }
        path.write_text(json.dumps(document))
        code, _, err = self.tree.run("check")
        self.assertEqual(code, 1)
        self.assertIn("code/packages/rust/clean", err)

    def test_growth_against_base_ref_fails(self) -> None:
        self.tree.write(
            "code/packages/rust/newcomer/Cargo.toml",
            '[dependencies]\ncompiler-ir = { path = "../compiler-ir" }\n',
        )
        self.tree.seed()  # the "fix": add the newcomer to the allowlist
        code, _, err = self.tree.run("check")
        self.assertEqual(code, 0, err)  # consistent on its own...
        code, _, err = self.tree.run("check", "--base-ref", "HEAD")
        self.assertEqual(code, 1)  # ...but rejected against the base
        self.assertIn("grew", err)
        self.assertIn("code/packages/rust/newcomer", err)

    def test_dependency_growth_of_listed_package_against_base_fails(self) -> None:
        self.tree.write(
            "code/packages/rust/old/Cargo.toml",
            '[dependencies]\ncompiler-ir = { path = "../compiler-ir" }\n'
            'ir-optimizer = { path = "../x" }\n',
        )
        self.tree.seed()
        code, _, err = self.tree.run("check", "--base-ref", "HEAD")
        self.assertEqual(code, 1)
        self.assertIn("allowlist gained ir-optimizer", err)

    def test_shrinking_against_base_passes(self) -> None:
        self.tree.write("code/packages/rust/old/Cargo.toml", "[package]\nname = 'old'\n")
        self.tree.seed()
        code, _, err = self.tree.run("check", "--base-ref", "HEAD")
        self.assertEqual(code, 0, err)

    def test_missing_base_allowlist_is_bootstrap(self) -> None:
        run_git(self.tree.root, "branch", "early", "HEAD~1")
        code, out, err = self.tree.run("check", "--base-ref", "early")
        self.assertEqual(code, 0, err)
        self.assertIn("bootstrap", out)

    def test_option_like_and_unknown_base_refs_are_rejected(self) -> None:
        for ref in ("--output=x", "-x", "no-such-ref", "a b"):
            code, _, err = self.tree.run("check", f"--base-ref={ref}")
            self.assertEqual(code, 1, ref)
            self.assertIn("base ref", err)

    def test_allowlist_validation(self) -> None:
        path = self.tree.root / ALLOWLIST
        good = json.loads(path.read_text())
        old = "code/packages/rust/old"
        for mutate in (
            lambda d: d.update(schema=2),
            lambda d: d["packages"][old].update(language="go"),
            lambda d: d["packages"][old].update(depends_on=["B", "a"]),
            lambda d: d["packages"][old].update(depends_on=[], route_a=False),
            lambda d: d["packages"].update(
                {"../escape": {"language": "x", "route_a": True, "depends_on": []}}
            ),
        ):
            document = json.loads(json.dumps(good))
            mutate(document)
            path.write_text(json.dumps(document))
            code, _, err = self.tree.run("check")
            self.assertEqual(code, 1)
            self.assertTrue(err)

    def test_duplicate_json_keys_rejected(self) -> None:
        (self.tree.root / ALLOWLIST).write_text('{"schema": 1, "schema": 1, "packages": {}}')
        code, _, err = self.tree.run("check")
        self.assertEqual(code, 1)
        self.assertIn("duplicate", err)

    def test_seed_refuses_unclassified_packages(self) -> None:
        self.tree.write("code/packages/rust/lisp-ir-compiler/Cargo.toml", "[package]\n")
        self.tree.commit()
        code, _, err = self.tree.run("seed")
        self.assertEqual(code, 1)
        self.assertIn("lisp-ir-compiler", err)


class RealTreeTests(unittest.TestCase):
    def test_real_tree_passes_check(self) -> None:
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = freeze.main(["check", "--root", str(REPO_ROOT)])
        self.assertEqual(code, 0, err.getvalue())

    def test_real_allowlist_is_exactly_the_tree(self) -> None:
        found, problems = freeze.analyse(freeze.collect_packages(REPO_ROOT))
        self.assertEqual(problems, [])
        self.assertEqual(found, freeze.load_allowlist(REPO_ROOT / ALLOWLIST))

    def test_real_tree_known_facts(self) -> None:
        found = freeze.load_allowlist(REPO_ROOT / ALLOWLIST)
        # LANG106: these Route-B crates still reach Route A directly.
        for name in (
            "iir-to-beam", "iir-to-cil-bytecode", "twig-to-cil", "twig-to-beam", "twig-demo",
        ):
            self.assertIn(f"code/packages/rust/{name}", found)
        # Phase 1 decoupled codegen-core (#21103); the ratchet keeps it out.
        self.assertNotIn("code/packages/rust/codegen-core", found)
        # Naming traps: Route B despite the name.
        self.assertNotIn("code/packages/rust/twig-ir-compiler", found)
        self.assertNotIn("code/packages/rust/iir-to-wasm", found)
        for language in ("typescript", "ruby", "perl", "lua"):
            for name in ("dartmouth-basic-ir-compiler", "dartmouth_basic_ir_compiler"):
                self.assertNotIn(f"code/packages/{language}/{name}", found)


if __name__ == "__main__":
    unittest.main()
