"""Tests for code/scripts/portfolio_packages.py, run against a fixture repository.

The fixture is a real git repository in a temporary directory with a stub
``release_gate.py`` (the real one is loaded from git the same way), so every
assertion is about the same bytes on every machine.  It holds:

    rust/alpha         full evidence: README sections, LICENSE, review, bench, report, docs/
    rust/beta          a dependency of alpha, no README
    rust/beta-thing    merges with python/Beta_Thing and ruby/beta_thing under one page
    typescript/alpha   a lane of alpha's report (live), with the property and fuzz scripts
    go, python, ruby, elixir, dart, swift, csharp, fsharp, java, kotlin, lua, ocaml, perl, haskell, c
                       one small manifest per ecosystem, so each reader runs
    mosaic/pad         a project directory that is not a host language
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import types
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import portfolio_packages as pp

GATE_STUB = '''
BUCKETS_REL = "code/assumptions/buckets-v1.json"
CATALOGUE_REL = "code/assumptions/catalogue-v1.json"


class GateError(Exception):
    pass


def load_buckets(buckets, catalogue):
    return {"buckets": buckets.name, "catalogue": catalogue.name}


def claim_rung(claim, buckets, signed):
    if claim.get("id") == "bad":
        raise GateError("LADDER: claim bad is malformed")
    return {"rung": claim.get("rung", "tested")}


def weakest(rungs):
    rungs = list(rungs)
    if not rungs:
        raise GateError("LADDER: a package with no claims has no tier")
    return sorted(rungs)[0]
'''

MIT = "MIT License\n\nCopyright (c) 2026 Somebody\n"

README_ALPHA = """# alpha

[![badge](x.svg)](y)

Alpha does one thing: it adds numbers, and it does it [well](docs/guide.md).
It has a second sentence that stays in the paragraph.

## Install

```sh
# not a heading, only a comment inside a fence
## also not a heading
cargo add alpha
```

### Sub heading stays in the section

More install text.

## Usage

Call `alpha::add(1, 2)`.

<div>raw html is dropped by the renderer</div>

## Design

See [the spec](../../../specs/10-alpha.md) and also code/specs/PF00-extra.md.
"""

BACKLOG = """# VER delivery backlog

Prose that mentions alpha but is not a table row.

| ID | Status | Work |
|---|---|---|
| VP-1 | open | Prove `alpha` against the oracle |
| VP-2 | done | Finished `alpha` work |
| VP-3 | open | Plain beta-thing mention in prose |
| VP-4 | open | The word graph alone is not matched |
| VP-5 | open | A path rust/alpha counts |
| VP-6 | merged | beta-thing is closed here |
| Group | Operations |
"""


def run(repo: Path, *args: str) -> str:
    env = {
        **os.environ,
        "GIT_AUTHOR_NAME": "A Person", "GIT_AUTHOR_EMAIL": "dev@example.com",
        "GIT_COMMITTER_NAME": "A Person", "GIT_COMMITTER_EMAIL": "dev@example.com",
        "GIT_AUTHOR_DATE": "1700000000 +0000", "GIT_COMMITTER_DATE": "1700000000 +0000",
        "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull,
    }
    done = subprocess.run(["git", "-C", str(repo), *args], check=True, capture_output=True, text=True, env=env)
    return done.stdout


def write(repo: Path, rel: str, text: str | bytes) -> None:
    path = repo / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(text, bytes):
        path.write_bytes(text)
    else:
        path.write_text(text, encoding="utf-8")


def sha(text: str) -> str:
    return hashlib.sha256(text.encode()).hexdigest()


def commit_all(repo: Path, files: dict[str, str | bytes], message: str = "fixture") -> None:
    for rel, text in files.items():
        write(repo, rel, text)
    run(repo, "add", "-A")
    run(repo, "commit", "-q", "-m", message)


def alpha_report() -> dict[str, object]:
    ok = {"status": "pass"}
    return {
        "package": "rust/alpha", "verdict": "report-only", "version": "0.1.0",
        "claims": [
            {"id": "c1", "example": "pass", "fuzz": ok, "property": ok, "rung": "tested"},
            {"id": "c2", "example": "pass", "fuzz": ok, "property": ok, "rung": "bounded(8)"},
        ],
        "lanes": [
            {"package": "typescript/alpha", "rung": "live"},
            {"package": "go/alpha", "rung": "absent"},
            {"package": "python/alpha", "rung": "live"},
        ],
    }


def fixture_files() -> dict[str, str | bytes]:
    lib = "pub fn add(a: i32, b: i32) -> i32 { a + b }\n#[cfg(test)]\nmod tests { #[test] fn t() {} }\n"
    review_files = {"code/packages/rust/alpha/src/lib.rs": sha(lib)}
    files: dict[str, str | bytes] = {
        "LICENSE_NOTES.txt": "not a licence\n",
        "code/scripts/release_gate.py": GATE_STUB,
        "code/assumptions/buckets-v1.json": "{}",
        "code/assumptions/catalogue-v1.json": "{}",
        "code/specs/10-alpha.md": "# alpha\n",
        "code/specs/PF00-extra.md": "# extra\n",
        "code/specs/alpha-notes.md": "# notes\n",
        "code/specs/beta-thing-spec.md": "# beta thing\n",
        "code/specs/nested/deep.md": "# not a top-level spec\n",
        "code/specs/VER-BACKLOG.md": BACKLOG,
        "code/specs/VER-BACKLOG.d/lane.md": "| LG-1 | open | `alpha` lane note |\n",
        # rust/alpha: everything
        "code/packages/rust/alpha/Cargo.toml": (
            '[package]\nname = "coding_adventures_alpha"\nversion = "0.1.0"\nlicense = "MIT"\n\n'
            '[dependencies]\ncoding_adventures_beta = { path = "../beta" }\nserde = "1"\n\n'
            '[build-dependencies]\ncc = "1"\n\n[target.x86_64.dependencies]\nlibc = "0.2"\n\n'
            '[dev-dependencies]\nproptest = "1"\n'
        ),
        "code/packages/rust/alpha/README.md": README_ALPHA,
        "code/packages/rust/alpha/CHANGELOG.md": "# changelog\n",
        "code/packages/rust/alpha/LICENSE": MIT,
        "code/packages/rust/alpha/src/lib.rs": lib,
        "code/packages/rust/alpha/docs/guide.md": "# The guide\n\nHow to use alpha in anger.\n",
        "code/packages/rust/alpha/docs/notes.md": "No title here, just words that explain.\n",
        "code/packages/rust/alpha/assurance_report.json": json.dumps(alpha_report()),
        "code/packages/rust/alpha/security-review.json": json.dumps({
            "outcome": "pass", "files": review_files, "findings": [{"id": "s1", "severity": "low", "status": "fixed"}],
        }),
        "code/packages/rust/alpha/evidence/bench-manifest.json": json.dumps({
            "schema": "warrant-bench-evidence-v1", "tests": [{"id": "b", "verdict": "pass"}]}),
        # rust/beta: no README, no changelog, no tests, empty dependencies
        "code/packages/rust/beta/Cargo.toml": '[package]\nname = "coding_adventures_beta"\nversion = "0.2.0"\nlicense = "Apache-2.0"\n',
        "code/packages/rust/beta/src/lib.rs": "pub fn b() {}\n",
        "code/packages/rust/beta/LICENSE": "Apache License\n",
        "code/packages/rust/.cargo/config.toml": "[build]\n",
        # rust/beta-thing: merges with python/Beta_Thing and ruby/beta_thing
        "code/packages/rust/beta-thing/Cargo.toml": '[package]\nname = "bt"\nversion = "1.0.0"\n[dependencies]\ncoding_adventures_alpha = { path = "../alpha" }\n',
        "code/packages/rust/beta-thing/README.md": "# bt\n\nThe merged beta thing, spelled with a hyphen in Rust.\n\n## Limitations\n\nNone known.\n",
        "code/packages/rust/beta-thing/CHANGELOG.d/_meta.md": "# meta\n",
        "code/packages/python/Beta_Thing/pyproject.toml": (
            '[project]\nname = "coding-adventures-beta-thing"\nversion = "0.3.0"\nlicense = {text = "MIT"}\n'
            'dependencies = ["coding-adventures-alpha", "requests>=2", "coding-adventures-ghost"]\n'),
        "code/packages/python/Beta_Thing/README.md": "# Beta\n\nPython flavour of the beta thing, which merges by name.\n\n## Install\n\n```sh\npip install x\n```\n",
        "code/packages/python/Beta_Thing/tests/test_x.py": "def test():\n    pass\n",
        "code/packages/ruby/beta_thing/coding_adventures_beta_thing.gemspec": (
            'Gem::Specification.new do |spec|\n  spec.name = "coding_adventures_beta_thing"\n  spec.license = "MIT"\n'
            '  spec.add_dependency "coding_adventures_alpha"\n  spec.add_runtime_dependency "json"\n'
            '  spec.add_development_dependency "minitest"\nend\n'),
        "code/packages/ruby/beta_thing/test/test_x.rb": "x\n",
        "code/packages/ruby/beta_thing/LICENSE": MIT,
        # typescript/alpha: a lane with property and fuzz scripts
        "code/packages/typescript/alpha/package.json": json.dumps({
            "name": "@coding-adventures/alpha", "version": "0.2.0", "license": "MIT",
            "scripts": {"test:property": "x", "test:fuzz": "y"},
            "dependencies": {"@coding-adventures/beta": "file:../beta", "left-pad": "1"},
            "peerDependencies": {"react": "18"}, "bundleDependencies": ["zlib-thing"],
            "devDependencies": {"vitest": "4"}}),
        "code/packages/typescript/alpha/tests/alpha.test.ts": "x\n",
        "code/packages/typescript/beta/package.json": json.dumps({"name": "@coding-adventures/beta", "version": "0.1.0", "license": "ISC"}),
        "code/packages/typescript/beta/src/index.ts": "x\n",
        # python/alpha: a lane the report lists as live, but without TypeScript's scripts rule
        "code/packages/python/alpha/pyproject.toml": '[project]\nname = "coding-adventures-alpha"\nversion = "0.1.0"\nlicense = "MIT"\ndependencies = []\n',
        "code/packages/python/alpha/README.md": "# a\n",
        # go
        "code/packages/go/alpha/go.mod": (
            "module github.com/adhithyan15/coding-adventures/code/packages/go/alpha\n\ngo 1.26\n\n"
            "require (\n\tgithub.com/adhithyan15/coding-adventures/code/packages/go/beta v0.0.0 // local\n"
            "\tgithub.com/x/y v1.0.0\n)\n\nrequire github.com/z/w v1.0.0\n"),
        "code/packages/go/alpha/alpha_test.go": "package alpha\n",
        "code/packages/go/beta/go.mod": "module github.com/adhithyan15/coding-adventures/code/packages/go/beta\n\ngo 1.26\n",
        # elixir
        "code/packages/elixir/alpha/mix.exs": (
            'defmodule A.MixProject do\n  def project do\n    [app: :coding_adventures_alpha, version: "0.4.0", deps: deps(),\n'
            '     package: [licenses: ["MIT"]]]\n  end\n\n  defp deps do\n    [\n'
            '      {:coding_adventures_beta, path: "../beta"},\n      {:jason, "~> 1.4"},\n      {:ex_doc, "~> 0.3", only: :dev},\n    ]\n  end\nend\n'),
        "code/packages/elixir/alpha/test/a_test.exs": "x\n",
        "code/packages/elixir/beta/mix.exs": 'defmodule B do\n  def project do\n    [app: :coding_adventures_beta, version: "0.1.0"]\n  end\nend\n',
        # dart
        "code/packages/dart/alpha/pubspec.yaml": (
            "name: coding_adventures_alpha\nversion: 0.1.0\ndependencies:\n  flutter:\n    sdk: flutter\n"
            "  coding_adventures_beta:\n    path: ../beta\n  collection: ^1.0.0\n  inline_dep: {path: ../beta}\n\n# comment\ndev_dependencies:\n  test: ^1.0.0\n"),
        "code/packages/dart/beta/pubspec.yaml": "name: coding_adventures_beta\nversion: 0.1.0\n",
        # swift
        "code/packages/swift/alpha/Package.swift": (
            'let package = Package(name: "alpha", dependencies: [\n  .package(path: "../beta"),\n'
            '  .package(url: "https://example.com/x.git", from: "1.0.0"),\n])\n'),
        "code/packages/swift/beta/Package.swift": 'let package = Package(name: "beta")\n',
        "code/packages/swift/alpha/Tests/AlphaTests/AlphaTests.swift": "x\n",
        # dotnet
        "code/packages/csharp/alpha/Alpha.csproj": (
            '<Project>\n<PropertyGroup><PackageId>Alpha.CSharp</PackageId><Version>0.1.0</Version>'
            '<PackageLicenseExpression>MIT</PackageLicenseExpression></PropertyGroup>\n'
            '<ItemGroup><ProjectReference Include="..\\beta\\Beta.csproj" /><PackageReference Include="Newtonsoft.Json" /></ItemGroup></Project>\n'),
        "code/packages/csharp/alpha/LICENSE": MIT,
        "code/packages/csharp/beta/Beta.csproj": "<Project></Project>\n",
        "code/packages/fsharp/alpha/Alpha.fsproj": "<Project><PropertyGroup><Version>0.2.0</Version></PropertyGroup></Project>\n",
        # gradle
        "code/packages/java/alpha/build.gradle.kts": (
            'version = "1.2.3"\ndependencies {\n    implementation("com.fasterxml:jackson:2.0")\n    api("org.x:y:1")\n'
            '    testImplementation("junit:junit:4")\n}\n'),
        "code/packages/java/alpha/settings.gradle.kts": 'rootProject.name = "alpha"\nincludeBuild("../beta")\n',
        "code/packages/java/beta/build.gradle.kts": 'version = "0.1.0"\n',
        "code/packages/kotlin/alpha/src/test/kotlin/A.kt": "x\n",
        "code/packages/kotlin/alpha/build.gradle.kts": 'dependencies {}\n',
        # lua
        "code/packages/lua/alpha/coding-adventures-alpha-0.1.0-1.rockspec": (
            'package = "coding-adventures-alpha"\nversion = "0.1.0-1"\ndescription = {\n  license = "MIT",\n}\n'
            'dependencies = {\n  "lua >= 5.4",\n  "coding-adventures-beta",\n  "luasocket",\n}\n'),
        "code/packages/lua/beta/coding-adventures-beta-0.1.0-1.rockspec": 'package = "coding-adventures-beta"\nversion = "0.1.0-1"\n',
        # ocaml
        "code/packages/ocaml/alpha/coding-adventures-alpha.opam": (
            'opam-version: "2.0"\nname: "coding-adventures-alpha"\nversion: "0.1.0"\nlicense: "MIT"\n'
            'depends: [\n  "ocaml" {= "5.2.1"}\n  "dune" {= "3.0"}\n  "alcotest" {with-test}\n  "zarith"\n  "coding-adventures-beta"\n]\n'),
        "code/packages/ocaml/alpha/LICENSE": MIT,
        "code/packages/ocaml/beta/coding-adventures-beta.opam": 'name: "coding-adventures-beta"\n',
        # perl, haskell, c: no dependency reader
        "code/packages/perl/alpha/cpanfile": "requires 'Scalar::Util';\nrequires 'perl', '5.30';\non 'test' => sub {\n    requires 'Test2::V0';\n};\n",
        "code/packages/perl/alpha/Makefile.PL": "WriteMakefile(LICENSE => 'perl');\n",
        "code/packages/perl/beta/cpanfile": "# nothing\n",
        "code/packages/haskell/alpha/alpha.cabal": "name: alpha\nversion: 0.1.0\nlicense: MIT\n",
        "code/packages/haskell/alpha/LICENSE": MIT,
        "code/packages/c/alpha/README.md": "# c alpha\n\nThe C flavour.\n",
        # a project directory
        "code/packages/mosaic/pad/Cargo.toml": '[package]\nname = "pad"\n',
        "code/packages/mosaic/pad/README.md": "# pad\n\nA mosaic package that is not a host language lane.\n",
        # files directly under code/packages/<lane> are not packages
        "code/packages/python/README.md": "# lane readme\n",
    }
    return files


class Fixture(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.tmp = tempfile.TemporaryDirectory()
        cls.repo = Path(cls.tmp.name)
        run(cls.repo, "init", "-q", "-b", "main")
        commit_all(cls.repo, fixture_files())
        cls.data = json.loads(pp.generate(cls.repo, "HEAD"))
        cls.by_slug = {p["slug"]: p for p in cls.data["packages"]}

    @classmethod
    def tearDownClass(cls) -> None:
        cls.tmp.cleanup()

    def lane(self, slug: str, lane: str) -> dict:
        return next(r for r in self.by_slug[slug]["lanes"] if r["lane"] == lane)

    def cell(self, slug: str, lane: str, check: str) -> tuple[str, str]:
        state, index = self.lane(slug, lane)["floor"][check]
        return ("met", "not met", "not computed yet")[state], self.data["details"][index]


class TestPrograms(unittest.TestCase):
    """A TypeScript package's tests may live in its ``<name>-test-cli`` program."""

    BASE = "code/packages/typescript/beta"
    FILES = frozenset({"package.json", "src/index.ts"})

    def verdict(self, *paths: str, lane: str = "typescript") -> str:
        repo = types.SimpleNamespace(entries={p: ("100644", "0") for p in paths}, text=lambda _path: None)
        return pp.has_tests(repo, self.BASE, self.FILES, lane)[0]

    def test_the_matching_program_counts(self) -> None:
        self.assertEqual(self.verdict("code/programs/typescript/beta-test-cli/tests/a.test.ts"), pp.MET)

    def test_no_other_program_counts(self) -> None:
        self.assertEqual(self.verdict(
            "code/programs/typescript/bet-test-cli/tests/a.test.ts",
            "code/programs/typescript/beta-extra-test-cli/tests/a.test.ts",
            "code/programs/typescript/beta/tests/a.test.ts",
        ), pp.NOT_MET)

    def test_a_program_without_test_files_does_not_count(self) -> None:
        self.assertEqual(self.verdict("code/programs/typescript/beta-test-cli/README.md"), pp.NOT_MET)

    def test_only_typescript_lanes_look_there(self) -> None:
        self.assertEqual(self.verdict("code/programs/typescript/beta-test-cli/tests/a.test.ts", lane="python"),
                         pp.NOT_MET)

    def test_generate_reads_the_program_from_the_commit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            commit_all(repo, {**fixture_files(),
                              "code/programs/typescript/beta-test-cli/tests/a.test.ts": "x\n"})
            data = json.loads(pp.generate(repo, "HEAD"))
        lane = next(r for p in data["packages"] if p["slug"] == "beta"
                    for r in p["lanes"] if r["lane"] == "typescript")
        state, index = lane["floor"]["tests"]
        self.assertEqual(state, 0)
        self.assertIn("code/programs/typescript/beta-test-cli/tests/a.test.ts", data["details"][index])


class Names(Fixture):
    def test_norm_keys_pages_and_merges_case_and_separator_variants(self) -> None:
        self.assertEqual(pp.norm("Beta_Thing"), "beta-thing")
        self.assertEqual(pp.norm("Code128"), "code128")
        self.assertEqual(sorted(self.by_slug), ["alpha", "beta", "beta-thing", "pad"])
        lanes = [(r["lane"], r["dir"]) for r in self.by_slug["beta-thing"]["lanes"]]
        self.assertEqual(lanes, [("python", "Beta_Thing"), ("ruby", "beta_thing"), ("rust", "beta-thing")])

    def test_every_directory_maps_to_exactly_one_page(self) -> None:
        total = sum(len(p["lanes"]) for p in self.data["packages"])
        self.assertEqual(total, self.data["directories"])
        self.assertNotIn(".cargo", {r["dir"] for p in self.data["packages"] for r in p["lanes"]})

    def test_unclassified_lane_directory_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            commit_all(repo, {**fixture_files(), "code/packages/cobol/x/README.md": "x\n"})
            with self.assertRaises(pp.PackagesError):
                pp.generate(repo, "HEAD")

    def test_header_facts(self) -> None:
        self.assertEqual(self.data["hostLanes"][0], "c")
        self.assertEqual(len(self.data["hostLanes"]), 18)
        self.assertEqual(self.data["projectDirs"], ["mosaic"])
        self.assertFalse(self.data["rootLicence"])
        self.assertEqual(self.data["floorNotComputed"], ["F1", "F2", "F3", "F11", "F12"])
        self.assertEqual(self.data["details"], sorted(self.data["details"]))


class Determinism(Fixture):
    def test_same_commit_same_bytes_and_check_roundtrip(self) -> None:
        first = pp.generate(self.repo, "HEAD")
        self.assertEqual(first, pp.generate(self.repo, "HEAD"))
        out = self.repo / "out.json"
        self.assertEqual(pp.main(["--repo", str(self.repo), "--out", str(out)]), 0)
        self.assertEqual(out.read_text(), first)
        self.assertEqual(pp.main(["--repo", str(self.repo), "--out", str(out), "--check"]), 0)

    def test_check_detects_stale_missing_and_commitless_files(self) -> None:
        out = self.repo / "stale.json"
        self.assertEqual(pp.main(["--repo", str(self.repo), "--out", str(out), "--check"]), 1)
        self.assertEqual(pp.main(["--repo", str(self.repo), "--out", str(out)]), 0)
        out.write_text(out.read_text().replace('"alpha"', '"alphb"', 1))
        self.assertEqual(pp.main(["--repo", str(self.repo), "--out", str(out), "--check"]), 1)
        out.write_text("{}")
        self.assertEqual(pp.main(["--repo", str(self.repo), "--out", str(out), "--check"]), 1)

    def test_unreadable_commit_is_a_usage_error(self) -> None:
        self.assertEqual(pp.main(["--repo", str(self.repo), "--as-of", "no-such-rev", "--out", str(self.repo / "x.json")]), 2)

    def test_one_package_per_line(self) -> None:
        lines = pp.generate(self.repo, "HEAD").splitlines()
        self.assertEqual(sum(1 for line in lines if line.startswith(('{"backlog"', '{"backlogTotal"'))), 4)

    def test_reads_git_not_the_working_tree(self) -> None:
        (self.repo / "code/packages/rust/alpha/README.md").write_text("# changed in the working tree only\n\nNot committed.\n")
        try:
            data = json.loads(pp.generate(self.repo, "HEAD"))
        finally:
            run(self.repo, "checkout", "--", "code/packages/rust/alpha/README.md")
        alpha = next(p for p in data["packages"] if p["slug"] == "alpha")
        self.assertIn("adds numbers", alpha["what"])


class ReadmeText(Fixture):
    def test_what_it_is_is_the_first_prose_paragraph(self) -> None:
        what = self.by_slug["alpha"]["what"]
        self.assertTrue(what.startswith("Alpha does one thing: it adds numbers"))
        self.assertIn("a second sentence", what)
        self.assertNotIn("[well]", what)
        self.assertEqual(self.by_slug["alpha"]["whatFrom"], "rust/alpha")

    def test_sections_come_from_the_canonical_readme_and_fences_hide_headings(self) -> None:
        pkg = pp.read_readme(README_ALPHA)
        self.assertIn("## also not a heading", pkg["install"]["md"])
        self.assertIn("### Sub heading stays in the section", pkg["install"]["md"])
        self.assertNotIn("Design", pkg["usage"]["md"])
        self.assertNotIn("limitations", pkg)

    def test_canonical_lane_is_the_first_in_preference_order_with_a_paragraph(self) -> None:
        # python/alpha's README has no paragraph, so the next lane in the order speaks for the package.
        self.assertEqual(self.by_slug["alpha"]["whatFrom"], "rust/alpha")
        self.assertEqual(self.by_slug["beta-thing"]["whatFrom"], "python/Beta_Thing")
        self.assertEqual(self.by_slug["pad"]["whatFrom"], "mosaic/pad")
        self.assertEqual(self.by_slug["beta"]["whatFrom"], None)
        self.assertEqual(self.by_slug["beta"]["what"], "")

    def test_what_it_is_section_wins_over_the_first_paragraph(self) -> None:
        got = pp.read_readme("# x\n\nIntro paragraph that is long enough.\n\n## What it is\n\nThe section paragraph, long enough too.\n")
        self.assertEqual(got["what"], "The section paragraph, long enough too.")

    def test_install_and_installation_headings_and_limitations(self) -> None:
        got = pp.read_readme("# x\n\nA paragraph that is long enough.\n\n## Installation\n\nrun it\n\n## Known Limitations\n\n- one\n")
        self.assertEqual(got["install"]["md"], "run it")
        self.assertEqual(got["limitations"]["md"], "- one")
        beta = self.by_slug["beta-thing"]
        self.assertEqual(beta["install"]["md"], "```sh\npip install x\n```")
        self.assertNotIn("limitations", beta)  # python's README speaks; the Rust one is not canonical

    def test_first_paragraph_skips_non_prose_and_caps(self) -> None:
        text = "# t\n\n![x](y.png)\n\n| a | b |\n|---|---|\n\n```\ncode\n```\n\n- a list item that is long\n\n<div>html html html</div>\n\nTiny.\n\nReal prose paragraph here.\n"
        self.assertEqual(pp.first_paragraph(text.splitlines()), "Real prose paragraph here.")
        self.assertEqual(pp.first_paragraph(["# only a heading"]), "")
        self.assertEqual(pp.first_paragraph(["> A tagline that is a quote."]), "A tagline that is a quote.")
        long = "Sentence one is here. " + "word " * 200
        self.assertLessEqual(len(pp.cap(long, 100)), 100)
        self.assertTrue(pp.cap("a" * 50 + " " + "b" * 500, 100).endswith("..."))
        self.assertEqual(pp.cap("First sentence here. And then a much longer second sentence that overflows.", 36), "First sentence here.")
        self.assertEqual(pp.cap("short", 100), "short")

    def test_section_cap_never_leaves_an_open_fence(self) -> None:
        body = ["```", *["line " + "x" * 50 for _ in range(100)], "```", "after"]
        text, truncated = pp.cap_section(body)
        self.assertTrue(truncated)
        self.assertEqual(text.count("```") % 2, 0)
        text2, truncated2 = pp.cap_section(["", "a", "", "b", ""])
        self.assertEqual((text2, truncated2), ("a\n\nb", False))
        prose = ["paragraph " + "y" * 80 for _ in range(60)]
        text3, truncated3 = pp.cap_section(prose)
        self.assertTrue(truncated3 and len(text3) <= pp.MAX_SECTION)

    def test_docs_files_get_a_title_and_summary(self) -> None:
        docs = self.by_slug["alpha"]["docs"]
        self.assertEqual([d["title"] for d in docs], ["The guide", "notes"])
        self.assertEqual(docs[0]["summary"], "How to use alpha in anger.")
        self.assertEqual(docs[1]["summary"], "No title here, just words that explain.")

    def test_spec_links_come_from_names_and_readme_references(self) -> None:
        specs = self.by_slug["alpha"]["specs"]
        self.assertIn("code/specs/10-alpha.md", specs)
        self.assertIn("code/specs/PF00-extra.md", specs)
        self.assertNotIn("code/specs/nested/deep.md", specs)
        self.assertEqual(self.by_slug["beta-thing"]["specs"], ["code/specs/beta-thing-spec.md"])

    def test_readme_sections_listing_keeps_only_lanes_with_sections(self) -> None:
        self.assertEqual(self.by_slug["alpha"]["readmeSections"], {"rust/alpha": ["install", "usage"]})
        self.assertEqual(self.by_slug["beta-thing"]["readmeSections"]["python/Beta_Thing"], ["install"])


class Privacy(Fixture):
    def test_scrub_removes_emails_and_home_prefixes_and_counts_them(self) -> None:
        before = pp.REDACTIONS[0]
        text = pp.scrub("mail a.b+c@example.co.uk, cd ~/src, open /home/x and C:\\Users\\me and /Users/q")
        self.assertEqual(text, "mail [email removed], cd [home]/src, open [home]/x and [home]/me and [home]/q")
        self.assertEqual(pp.REDACTIONS[0] - before, 5)

    def test_no_published_string_carries_an_email_or_home_path(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            files = dict(fixture_files())
            files["code/packages/rust/leaky/Cargo.toml"] = '[package]\nname = "leaky"\n'
            files["code/packages/rust/leaky/README.md"] = "# leaky\n\nWrite to me@example.com from ~/src please.\n\n## Usage\n\n```\ncat /home/me/file\n```\n"
            files["code/packages/rust/leaky/docs/a.md"] = "# Mail me@example.com\n\nUnder ~/src.\n"
            files["code/specs/VER-BACKLOG.md"] = BACKLOG + "| VP-9 | open | `leaky` row for me@example.com |\n"
            commit_all(repo, files)
            text = pp.generate(repo, "HEAD")
        data = json.loads(text)
        leaky = next(p for p in data["packages"] if p["slug"] == "leaky")
        self.assertEqual(leaky["what"], "Write to [email removed] from [home]/src please.")
        self.assertIn("cat [home]/me/file", leaky["usage"]["md"])
        self.assertEqual(leaky["docs"][0]["title"], "Mail [email removed]")
        self.assertIn("[email removed]", leaky["backlog"][0]["text"])
        self.assertNotIn("me@example.com", text)
        self.assertEqual(data["redactions"], 6)


class Floor(Fixture):
    def test_tests_present_by_path_and_inline_rust(self) -> None:
        self.assertEqual(self.cell("alpha", "rust", "tests")[0], "met")
        self.assertEqual(self.cell("alpha", "rust", "tests")[1], "unit tests inside src/lib.rs")
        self.assertEqual(self.cell("alpha", "python", "tests")[0], "not met")
        self.assertEqual(self.cell("alpha", "go", "tests")[0], "met")
        self.assertEqual(self.cell("alpha", "swift", "tests")[0], "met")
        self.assertEqual(self.cell("alpha", "kotlin", "tests")[0], "met")
        self.assertEqual(self.cell("beta", "rust", "tests")[0], "not met")

    def test_f7_readme_and_changelog(self) -> None:
        self.assertEqual(self.cell("alpha", "rust", "F7")[0], "met")
        self.assertEqual(self.cell("beta-thing", "rust", "F7")[0], "met")  # CHANGELOG.d/_meta.md counts
        state, why = self.cell("beta", "rust", "F7")
        self.assertEqual(state, "not met")
        self.assertIn("README.md", why)
        self.assertIn("CHANGELOG", why)
        self.assertIn("missing CHANGELOG", self.cell("alpha", "python", "F7")[1])

    def test_f8_zero_third_party_runtime_dependencies(self) -> None:
        state, why = self.cell("alpha", "rust", "F8")
        self.assertEqual(state, "not met")
        self.assertEqual(why, "third-party runtime dependencies: cc, libc, serde")
        self.assertEqual(self.cell("beta", "rust", "F8")[0], "met")
        self.assertEqual(self.cell("alpha", "typescript", "F8")[1], "third-party runtime dependencies: left-pad, react, zlib-thing")
        self.assertEqual(self.cell("alpha", "python", "F8")[0], "met")
        self.assertEqual(self.cell("beta-thing", "python", "F8")[1], "third-party runtime dependencies: requests")
        self.assertEqual(self.cell("alpha", "go", "F8")[1], "third-party runtime dependencies: github.com/x/y, github.com/z/w")
        self.assertEqual(self.cell("alpha", "elixir", "F8")[1], "third-party runtime dependencies: jason")
        self.assertEqual(self.cell("alpha", "dart", "F8")[1], "third-party runtime dependencies: collection")
        self.assertEqual(self.cell("alpha", "swift", "F8")[1], "third-party runtime dependencies: https://example.com/x.git")
        self.assertEqual(self.cell("alpha", "csharp", "F8")[1], "third-party runtime dependencies: Newtonsoft.Json")
        self.assertEqual(self.cell("alpha", "java", "F8")[1], "third-party runtime dependencies: com.fasterxml:jackson:2.0, org.x:y:1")
        self.assertEqual(self.cell("alpha", "lua", "F8")[1], "third-party runtime dependencies: luasocket")
        self.assertEqual(self.cell("alpha", "ocaml", "F8")[1], "third-party runtime dependencies: zarith")
        self.assertEqual(self.cell("beta-thing", "ruby", "F8")[1], "third-party runtime dependencies: json")

    def test_f8_is_not_computed_where_no_reader_exists(self) -> None:
        for lane in ("perl", "haskell", "c"):
            self.assertEqual(self.cell("alpha", lane, "F8")[0], "not computed yet", lane)
        self.assertIn("core module", pp.cpan_manifest.__doc__ or "")
        self.assertEqual(self.cell("alpha", "haskell", "F8")[1], "no dependency reader for this lane yet")
        self.assertEqual(self.cell("alpha", "c", "F8")[1], "no dependency reader for this lane yet")

    def test_missing_manifest_and_broken_manifest_are_not_computed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            files = dict(fixture_files())
            files["code/packages/rust/broken/Cargo.toml"] = "[package\n"
            files["code/packages/typescript/broken/package.json"] = "{"
            files["code/packages/go/nomod/README.md"] = "# x\n\nNo manifest in this one at all.\n"
            for lane, name in (("python", "pyproject.toml"), ("ruby", "x.gemspec"), ("elixir", "mix.exs"), ("dart", "pubspec.yaml"),
                               ("swift", "Package.swift"), ("csharp", "x.csproj"), ("java", "build.gradle.kts"), ("lua", "x.rockspec"),
                               ("ocaml", "x.opam"), ("perl", "cpanfile")):
                files[f"code/packages/{lane}/empty/README.md"] = "# e\n\nAn empty one with no manifest.\n"
                del name
            commit_all(repo, files)
            data = json.loads(pp.generate(repo, "HEAD"))
        broken = next(p for p in data["packages"] if p["slug"] == "broken")
        for lane in broken["lanes"]:
            self.assertIn("did not parse", lane["manifestProblem"])
            self.assertEqual(data["details"][lane["floor"]["F8"][1]], lane["manifestProblem"])
        nomod = next(p for p in data["packages"] if p["slug"] == "nomod")
        self.assertEqual(nomod["lanes"][0]["manifestProblem"], "no go.mod")
        empty = next(p for p in data["packages"] if p["slug"] == "empty")
        problems = {lane["lane"]: lane["manifestProblem"] for lane in empty["lanes"]}
        self.assertEqual(problems["python"], "no pyproject.toml")
        self.assertEqual(problems["perl"], "no cpanfile")
        self.assertEqual(problems["java"], "no build.gradle.kts")

    def test_f9_licence_needs_manifest_and_a_licence_file(self) -> None:
        self.assertEqual(self.cell("alpha", "rust", "F9"), ("met", "manifest licence MIT and LICENSE present"))
        self.assertEqual(self.cell("alpha", "typescript", "F9")[1], "no LICENSE file in the package")
        self.assertEqual(self.cell("beta", "rust", "F9"), ("not met", "LICENSE is not an MIT licence text"))
        self.assertEqual(self.cell("alpha", "csharp", "F9")[0], "met")
        self.assertEqual(self.cell("alpha", "ocaml", "F9")[0], "met")
        self.assertEqual(self.cell("beta-thing", "ruby", "F9")[0], "met")
        # A licence file with a manifest that says something else, and an ecosystem with no licence field.
        self.assertEqual(self.cell("alpha", "haskell", "F9")[0], "not computed yet")

    def test_f9_manifest_licence_mismatch_and_symlink(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            files = dict(fixture_files())
            files["code/packages/rust/gamma/Cargo.toml"] = '[package]\nname = "g"\nlicense = "GPL-3.0"\n'
            files["code/packages/rust/gamma/LICENSE"] = MIT
            files["code/packages/rust/delta/Cargo.toml"] = '[package]\nname = "d"\nlicense = "MIT"\n'
            commit_all(repo, files)
            os.symlink("../gamma/LICENSE", repo / "code/packages/rust/delta/LICENSE")
            run(repo, "add", "-A")
            run(repo, "commit", "-q", "-m", "symlink")
            data = json.loads(pp.generate(repo, "HEAD"))
        details = data["details"]

        def cell(slug: str) -> tuple[int, str]:
            lane = next(p for p in data["packages"] if p["slug"] == slug)["lanes"][0]
            state, index = lane["floor"]["F9"]
            return state, details[index]

        self.assertEqual(cell("gamma"), (1, "manifest licence is 'GPL-3.0', not 'MIT'"))
        self.assertEqual(cell("delta"), (1, "LICENSE is not an MIT licence text"))

    def test_f4_security_review_is_checked_against_the_bytes(self) -> None:
        self.assertEqual(self.cell("alpha", "rust", "F4")[0], "met")
        self.assertEqual(self.cell("alpha", "typescript", "F4"), ("not met", "no security-review.json"))

    def test_f4_variants(self) -> None:
        def review(record: object, extra: dict[str, str] | None = None) -> tuple[str, str]:
            with tempfile.TemporaryDirectory() as tmp:
                repo = Path(tmp)
                run(repo, "init", "-q", "-b", "main")
                files = {"code/packages/rust/r/Cargo.toml": '[package]\nname = "r"\n',
                         "code/packages/rust/r/src/lib.rs": "pub fn f() {}\n",
                         "code/packages/rust/r/security-review.json": record if isinstance(record, str) else json.dumps(record)}
                files.update(extra or {})
                commit_all(repo, files)
                data = json.loads(pp.generate(repo, "HEAD"))
            state, index = data["packages"][0]["lanes"][0]["floor"]["F4"]
            return ("met", "not met", "not computed yet")[state], data["details"][index]

        good = sha("pub fn f() {}\n")
        path = "code/packages/rust/r/src/lib.rs"
        self.assertEqual(review({"outcome": "pass", "files": {path: good}})[0], "met")
        self.assertIn("changed or missing", review({"outcome": "pass", "files": {path: "0" * 64}})[1])
        self.assertIn("changed or missing", review({"outcome": "pass", "files": {"code/nope": good}})[1])
        self.assertIn("outcome is 'fail'", review({"outcome": "fail", "files": {}})[1])
        self.assertIn("open high or critical", review({"outcome": "pass", "files": {}, "findings": [{"severity": "high", "status": "open"}]})[1])
        self.assertEqual(review({"outcome": "pass", "files": {}, "findings": [{"severity": "low", "status": "open"}]})[0], "met")
        derived = review({"outcome": "pass", "files": {path: good, "code/packages/rust/Cargo.toml#settings": "1" * 64}})
        self.assertEqual(derived[0], "not computed yet")
        self.assertIn("workspace-settings digest", derived[1])
        self.assertIn("does not parse", review("not json")[1])
        self.assertIn("does not parse", review({"outcome": "pass"})[1])
        self.assertIn("outcome is", review({"outcome": "pass", "files": []})[1])

    def test_f6_bench_manifest(self) -> None:
        self.assertEqual(self.cell("alpha", "rust", "F6"), ("met", "1 passing benchmark entries"))
        self.assertEqual(self.cell("alpha", "typescript", "F6")[0], "not met")

        def bench(text: str) -> str:
            with tempfile.TemporaryDirectory() as tmp:
                repo = Path(tmp)
                run(repo, "init", "-q", "-b", "main")
                commit_all(repo, {"code/packages/rust/r/Cargo.toml": '[package]\nname = "r"\n',
                                  "code/packages/rust/r/evidence/bench-manifest.json": text})
                data = json.loads(pp.generate(repo, "HEAD"))
            return data["details"][data["packages"][0]["lanes"][0]["floor"]["F6"][1]]

        self.assertIn("wrong schema", bench(json.dumps({"schema": "other", "tests": [{"verdict": "pass"}]})))
        self.assertIn("no passing entry", bench(json.dumps({"schema": "warrant-bench-evidence-v1", "tests": [{"verdict": "fail"}]})))
        self.assertIn("does not parse", bench("{"))

    def test_f5_and_f10_follow_the_report(self) -> None:
        self.assertEqual(self.cell("alpha", "rust", "F5")[0], "met")
        self.assertEqual(self.cell("alpha", "rust", "F10")[0], "not computed yet")
        self.assertEqual(self.cell("alpha", "typescript", "F5")[0], "met")
        self.assertEqual(self.cell("alpha", "python", "F5")[0], "not computed yet")
        self.assertEqual(self.cell("alpha", "go", "F5")[0], "not computed yet")  # listed as absent, but it IS listed
        self.assertEqual(self.cell("beta", "rust", "F5"), ("not met", "no assurance report"))
        self.assertEqual(self.cell("beta", "rust", "F10"), ("not met", "no assurance report"))

    def test_f5_names_claims_without_fuzz_and_property_evidence(self) -> None:
        report = alpha_report()
        report["claims"][1]["fuzz"] = {"status": "fail"}  # type: ignore[index]
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            files = dict(fixture_files())
            files["code/packages/rust/alpha/assurance_report.json"] = json.dumps(report)
            commit_all(repo, files)
            data = json.loads(pp.generate(repo, "HEAD"))
        alpha = next(p for p in data["packages"] if p["slug"] == "alpha")
        rust = next(r for r in alpha["lanes"] if r["lane"] == "rust")
        self.assertEqual(rust["floor"]["F5"][0], 1)
        self.assertIn("c2", data["details"][rust["floor"]["F5"][1]])

    def test_typescript_lane_without_the_property_and_fuzz_scripts_fails_f5(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            files = dict(fixture_files())
            files["code/packages/typescript/alpha/package.json"] = json.dumps({"name": "a", "scripts": {"test:fuzz": "x"}})
            commit_all(repo, files)
            data = json.loads(pp.generate(repo, "HEAD"))
        alpha = next(p for p in data["packages"] if p["slug"] == "alpha")
        ts = next(r for r in alpha["lanes"] if r["lane"] == "typescript")
        self.assertEqual(ts["floor"]["F5"][0], 1)
        self.assertIn("test:property", data["details"][ts["floor"]["F5"][1]])


class Ladder(Fixture):
    def test_rung_is_the_gates_weakest_claim_and_lanes_say_tested(self) -> None:
        rust = self.lane("alpha", "rust")["rung"]
        self.assertEqual(rust["tier"], "bounded(8)")  # the stub's weakest() is a sort: "b" < "t"
        self.assertEqual(rust["verdict"], "report-only")
        self.assertEqual(rust["claims"], 2)
        ts = self.lane("alpha", "typescript")["rung"]
        self.assertEqual((ts["tier"], ts["lane"], ts["report"]), ("tested", True, "code/packages/rust/alpha/assurance_report.json"))
        absent = self.lane("alpha", "go")["rung"]
        self.assertIsNone(absent["tier"])
        self.assertIn("'absent'", absent["why"])

    def test_no_report_means_no_rung(self) -> None:
        self.assertNotIn("rung", self.lane("beta", "rust"))
        self.assertNotIn("rung", self.lane("beta-thing", "rust"))

    def test_unavailable_gate_and_broken_reports_are_said_not_guessed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            files = {k: v for k, v in fixture_files().items() if k != "code/scripts/release_gate.py"}
            files["code/packages/rust/gone/Cargo.toml"] = '[package]\nname = "gone"\n'
            files["code/packages/rust/gone/assurance_report.json"] = "{"
            files["code/packages/rust/array/Cargo.toml"] = '[package]\nname = "array"\n'
            files["code/packages/rust/array/assurance_report.json"] = "[]"
            files["code/packages/rust/empty/Cargo.toml"] = '[package]\nname = "empty"\n'
            files["code/packages/rust/empty/assurance_report.json"] = json.dumps({"claims": []})
            commit_all(repo, files)
            data = json.loads(pp.generate(repo, "HEAD"))
        by = {p["slug"]: p for p in data["packages"]}
        rung = next(r for r in by["alpha"]["lanes"] if r["lane"] == "rust")["rung"]
        self.assertIsNone(rung["tier"])
        self.assertIn("could not be loaded", rung["why"])
        self.assertIn("does not parse", by["gone"]["lanes"][0]["rung"]["why"])
        self.assertIn("does not parse", by["array"]["lanes"][0]["rung"]["why"])
        self.assertIsNone(by["empty"]["lanes"][0]["rung"]["tier"])

    def test_gate_sibling_imports_load_from_the_snapshot_not_the_caller(self) -> None:
        # Regression: the real gate imports ``ver35_candidate`` from its own
        # directory.  The snapshot must carry that sibling (at the same commit),
        # load it even when the caller's sys.path cannot see it (python3 -I),
        # and ignore a same-named module the caller already imported.
        helper_gate = (
            "import sys\n"
            "from pathlib import Path\n"
            "sys.path.insert(0, str(Path(__file__).resolve().parent))\n"
            "import pp_gate_helper as helper\n"
            + GATE_STUB.replace('return {"rung": claim.get("rung", "tested")}', 'return {"rung": helper.RUNG}')
        )
        impostor = types.ModuleType("pp_gate_helper")
        impostor.RUNG = "from-the-caller"  # type: ignore[attr-defined]
        sys.modules["pp_gate_helper"] = impostor
        path_before = list(sys.path)
        try:
            with tempfile.TemporaryDirectory() as tmp:
                repo = Path(tmp)
                run(repo, "init", "-q", "-b", "main")
                files = dict(fixture_files())
                files["code/scripts/release_gate.py"] = helper_gate
                files["code/scripts/pp_gate_helper.py"] = 'RUNG = "from-the-snapshot"\n'
                commit_all(repo, files)
                data = json.loads(pp.generate(repo, "HEAD"))
            self.assertIs(sys.modules["pp_gate_helper"], impostor)
            self.assertEqual(sys.path, path_before)
        finally:
            sys.modules.pop("pp_gate_helper", None)
        alpha = next(p for p in data["packages"] if p["slug"] == "alpha")
        rung = next(r for r in alpha["lanes"] if r["lane"] == "rust")["rung"]
        self.assertEqual(rung["tier"], "from-the-snapshot", rung.get("why"))

    def test_gate_whose_sibling_is_missing_says_so(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            files = dict(fixture_files())
            files["code/scripts/release_gate.py"] = "import pp_gate_helper_absent\n" + GATE_STUB
            commit_all(repo, files)
            data = json.loads(pp.generate(repo, "HEAD"))
        alpha = next(p for p in data["packages"] if p["slug"] == "alpha")
        rung = next(r for r in alpha["lanes"] if r["lane"] == "rust")["rung"]
        self.assertIsNone(rung["tier"])
        self.assertIn("pp_gate_helper_absent", rung["why"])

    def test_gate_errors_become_a_reason_not_a_rung(self) -> None:
        report = alpha_report()
        report["claims"].append({"id": "bad", "example": "pass"})  # type: ignore[attr-defined]
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            files = dict(fixture_files())
            files["code/packages/rust/alpha/assurance_report.json"] = json.dumps(report)
            files["code/packages/rust/noclaims/Cargo.toml"] = '[package]\nname = "n"\n'
            files["code/packages/rust/noclaims/assurance_report.json"] = json.dumps({"claims": []})
            commit_all(repo, files)
            data = json.loads(pp.generate(repo, "HEAD"))
        alpha = next(p for p in data["packages"] if p["slug"] == "alpha")
        rung = next(r for r in alpha["lanes"] if r["lane"] == "rust")["rung"]
        self.assertIsNone(rung["tier"])
        self.assertIn("claim bad is malformed", rung["why"])
        none = next(p for p in data["packages"] if p["slug"] == "noclaims")["lanes"][0]["rung"]
        self.assertIn("no claims", none["why"])


class Pending(Fixture):
    def test_backlog_rows_name_the_package_and_skip_done_ones(self) -> None:
        rows = self.by_slug["alpha"]["backlog"]
        ids = [row["id"] for row in rows]
        self.assertEqual(ids, ["LG-1", "VP-1", "VP-5"])
        self.assertEqual(rows[1]["file"], "code/specs/VER-BACKLOG.md")
        self.assertEqual(self.by_slug["alpha"]["backlogTotal"], 3)
        self.assertEqual([row["id"] for row in self.by_slug["beta-thing"]["backlog"]], ["VP-3"])
        self.assertEqual(self.by_slug["beta"]["backlog"], [])

    def test_short_plain_names_are_not_matched_in_prose(self) -> None:
        rows = pp.parse_backlog_rows("| VP | open | Plain graph mention |\n| VP2 | open | `graph` in ticks |\n", "f.md")
        self.assertEqual([r["id"] for r in pp.backlog_matches(rows, {"graph"}, "graph")], ["VP2"])
        self.assertEqual([r["id"] for r in pp.backlog_matches(rows, {"plain-graph"}, "plain-graph")], [])

    def test_missing_host_lanes(self) -> None:
        self.assertNotIn("rust", self.by_slug["alpha"]["missingLanes"])
        self.assertIn("swift", self.by_slug["beta-thing"]["missingLanes"])
        self.assertEqual(len(self.by_slug["pad"]["missingLanes"]), 18)


class Install(Fixture):
    def test_local_dependencies_leaf_to_root(self) -> None:
        self.assertEqual(self.lane("alpha", "rust")["local"], ["beta"])
        self.assertEqual(self.lane("alpha", "rust")["fromSource"], ["beta"])
        self.assertEqual(self.lane("beta-thing", "rust")["fromSource"], ["beta", "alpha"])
        self.assertEqual(self.lane("alpha", "typescript")["fromSource"], ["beta"])
        self.assertEqual(self.lane("alpha", "go")["local"], ["beta"])
        self.assertEqual(self.lane("alpha", "elixir")["local"], ["beta"])
        self.assertEqual(self.lane("alpha", "dart")["local"], ["beta"])
        self.assertEqual(self.lane("alpha", "swift")["local"], ["beta"])
        self.assertEqual(self.lane("alpha", "csharp")["local"], ["beta"])
        self.assertEqual(self.lane("alpha", "java")["local"], ["beta"])
        self.assertEqual(self.lane("alpha", "lua")["local"], ["beta"])
        self.assertEqual(self.lane("alpha", "ocaml")["local"], ["beta"])
        self.assertEqual(self.lane("beta-thing", "ruby")["unresolvedLocal"], ["alpha"])  # no ruby/alpha directory

    def test_an_in_repo_name_with_no_directory_in_the_lane_is_listed_apart(self) -> None:
        self.assertEqual(self.lane("beta-thing", "python")["unresolvedLocal"], ["ghost"])
        self.assertEqual(self.lane("beta-thing", "python")["local"], ["alpha"])

    def test_self_contained_lane_has_no_dependency_fields(self) -> None:
        beta = self.lane("beta", "rust")
        for key in ("thirdParty", "local", "unresolvedLocal", "fromSource", "cycle", "registry"):
            self.assertNotIn(key, beta)

    def test_order_leaf_to_root_cuts_cycles(self) -> None:
        graph = {"a": ["b"], "b": ["c"], "c": ["a"], "d": ["a", "b"]}
        order, cyclic = pp.order_leaf_to_root(["d"], graph)
        self.assertTrue(cyclic)
        self.assertEqual(order[-1], "d")
        order, cyclic = pp.order_leaf_to_root(["x", "y"], {"x": ["y"]})
        self.assertEqual((order, cyclic), (["y", "x"], False))

    def test_a_recorded_publication_is_carried_to_the_lane(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            files = dict(fixture_files())
            files[pp.PUBLICATIONS_REL] = json.dumps({"rust/alpha": {"version": "0.1.0", "url": "https://crates.io/crates/x", "provenance": "https://example.com/p"}})
            commit_all(repo, files)
            data = json.loads(pp.generate(repo, "HEAD"))
        alpha = next(p for p in data["packages"] if p["slug"] == "alpha")
        self.assertEqual(next(r for r in alpha["lanes"] if r["lane"] == "rust")["registry"]["version"], "0.1.0")
        self.assertNotIn("registry", next(r for r in alpha["lanes"] if r["lane"] == "go"))
        self.assertEqual(next(r for r in alpha["lanes"] if r["lane"] == "rust")["manifestName"], "coding_adventures_alpha")


class Manifests(unittest.TestCase):
    def test_slug_of_path(self) -> None:
        self.assertEqual(pp.slug_of_path("../test-bootstrap"), "test-bootstrap")
        self.assertEqual(pp.slug_of_path("..\\Aes\\Aes.csproj"), "aes")
        self.assertEqual(pp.slug_of_path("file.txt"), "file-txt")
        self.assertEqual(pp.slug_of_path(".."), "")
        self.assertEqual(pp.slug_of_path("../../fsharp/Foo.Bar/Foo.Bar.fsproj"), "foo-bar")
        self.assertEqual(pp.slug_of_path("Alone.csproj"), "alone-csproj")

    def test_classify(self) -> None:
        manifest = pp.Manifest(deps=[("@coding-adventures/a", None), ("coding_adventures_b", None), ("left-pad", None), ("x", "c")])
        self.assertEqual(pp.classify(manifest, {"a", "c"}), (["left-pad"], ["a", "c"], ["b"]))

    def test_python_license_forms_and_table_forms(self) -> None:
        self.assertEqual(pp.python_manifest('[project]\nlicense = "MIT"\n').licence, "MIT")
        self.assertEqual(pp.python_manifest('[project]\nlicense = {text = "MIT"}\n').licence, "MIT")
        self.assertIsNone(pp.python_manifest('[project]\nlicense = {file = "L"}\n').licence)
        self.assertIsNone(pp.python_manifest("[tool.x]\na = 1\n").licence)

    def test_cargo_target_tables_and_npm_bundled(self) -> None:
        manifest = pp.cargo_manifest('[package]\nname = "x"\n[target.a.build-dependencies]\nq = "1"\n[target.b]\nfoo = 1\n')
        self.assertEqual([d[0] for d in manifest.deps], ["q"])
        self.assertEqual(pp.npm_manifest('{"bundledDependencies": ["b"]}').deps, [("b", None)])

    def test_cpan_core_modules_are_not_judged(self) -> None:
        manifest = pp.cpan_manifest("requires 'Scalar::Util';\n", None)
        self.assertFalse(manifest.parsed)
        self.assertFalse(manifest.licence_field)

    def test_pubspec_edge_cases(self) -> None:
        manifest = pp.pubspec_manifest("name: x\nversion: 1.0.0\ndependencies:\n  # c\n\n  a:\n    sdk: flutter\n  b: {path: ../b}\n  c:\n    path: ../c\n  d: ^1\nflutter:\n  x: y\n")
        self.assertEqual(manifest.deps, [("b", "b"), ("c", "c"), ("d", None)])
        self.assertEqual(pp.pubspec_manifest("name: x\n").deps, [])

    def test_mix_deps_with_only_lists_are_development_only(self) -> None:
        manifest = pp.mix_manifest('def project, do: [app: :a, version: "1"]\ndefp deps do\n  [\n    {:x, "~> 1", only: [:dev, :test]},\n    {:y, "~> 1"}\n  ]\nend\n')
        self.assertEqual(manifest.deps, [("y", None)])


class Plumbing(unittest.TestCase):
    def test_repo_reports_a_bad_revision_and_a_missing_blob(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            commit_all(repo, {"a.txt": "x\n"})
            with self.assertRaises(pp.PackagesError):
                pp.Repo(repo, "nope")
            r = pp.Repo(repo, "HEAD")
            r.load("a.txt")
            self.assertEqual(r.text("a.txt"), "x\n")
            self.assertIsNone(r.blob("missing.txt"))
            self.assertIsNone(r.text("missing.txt"))
            self.assertFalse(r.is_symlink("a.txt"))
            self.assertEqual(r.top_level(), ["a.txt"])
            self.assertEqual(len(r.sha), 40)
            r.close()
            r.close()

    def test_json_rendering_has_one_package_per_line(self) -> None:
        text = pp.render_json({"a": 1, "packages": [{"slug": "x"}, {"slug": "y"}]})
        self.assertEqual(json.loads(text)["packages"], [{"slug": "x"}, {"slug": "y"}])
        self.assertIn('{"slug":"x"},\n{"slug":"y"}\n', text)


if __name__ == "__main__":
    unittest.main()
