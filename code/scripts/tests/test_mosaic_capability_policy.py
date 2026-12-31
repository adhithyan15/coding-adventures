"""Tests for the CI-S18 Mosaic capability gate (mosaic_capability_policy.py).

Three tiers:

* **unit** - the pure core (report parser, crate set, data file, verdict), with
  every collaborator passed in as a value or a function;
* **process** - the bounded runner against real misbehaving children;
* **integration** - the real analyzer, built once from this checkout, on small
  crates written into a temporary git repository.  It needs cargo and fails
  without it: a skip here would read as coverage.
"""

from __future__ import annotations

import io
import json
import random
import stat
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from copy import deepcopy
from pathlib import Path
from typing import ClassVar

REPO = Path(__file__).resolve().parents[3]
sys.path.append(str(REPO / "code" / "scripts"))

import mosaic_capability_policy as policy

R = "code/packages/rust/"
PASS_HEAD = "PASS: package 'rust/x' capability check succeeded (1 files scanned, 2 bytes)"
SUMMARY = "SUMMARY unsafe_code=absent ffi=absent"


def site(kind: str, line: int = 1) -> str:
    """One violation line, spelled as the analyzer spells it."""

    code, what = kind.split(":", 1)
    where = f"detected at src/lib.rs:{line}:1"
    if code == "CAP001":
        return f"  CAP001: Undeclared capability '{what}' {where} ('std::fs::read')"
    if code == "CAP002":
        return f"  CAP002: Banned construct '{what}' {where} ('unsafe')"
    return f"  CAP003: Unanalysable construct {where} ('{what}'): not analysed"


def report(kinds: list[str]) -> tuple[int, str]:
    """``(exit code, output)`` of an analyzer run that found ``kinds``."""

    if not kinds:
        return 0, f"{PASS_HEAD}\n{SUMMARY}\n"
    body = [site(k, n) for n, k in enumerate(kinds, 1)]
    head = f"FAIL: package 'rust/x' has {len(kinds)} capability violation(s):"
    return 1, "\n".join([head, *body, SUMMARY]) + "\n"


def crate(name: str, **tables: object) -> dict:
    return {"package": {"name": name}, **tables}


def baseline(crates: list[str], findings: dict | None = None, excluded: dict | None = None) -> policy.Baseline:
    entries = {c: policy.Entry(dict((findings or {}).get(c, {}))) for c in crates}
    return policy.Baseline(entries, excluded or {})


def declaring(name: str, **more: object) -> str:
    """The text of a manifest for ``code/packages/rust/<name>``."""

    data = {"version": 1, "package": f"rust/{name}", "capabilities": [], "justification": "A test manifest."}
    return json.dumps({**data, **more})


def manifest_of(crate_dir: str) -> str:
    return declaring(crate_dir.rsplit("/", 1)[-1])


def no_odd_paths(_: str) -> list[str]:
    return []


NET_GRANT = {"category": "net", "action": "connect", "target": "*", "justification": "A test grant."}


FS = "CAP001:fs:read:*"
NET = "CAP001:net:connect:*"


class ParseReport(unittest.TestCase):
    def test_clean_and_failing_reports(self) -> None:
        self.assertEqual(policy.parse_report(*report([])), [])
        kinds = [FS, "CAP002:unsafe_code", "CAP003:$..::.."]
        self.assertEqual([f.kind for f in policy.parse_report(*report(kinds))], kinds)

    def test_real_shapes_with_notes(self) -> None:
        clean = f"{PASS_HEAD}\n  NOTE: 1 present\n    - unsafe_code at a:1:1 ('x')\n  WARN: dependency 'd'\n{SUMMARY}\n"
        self.assertEqual(policy.parse_report(0, clean), [])
        code, text = report([FS])
        noted = text.replace(SUMMARY, f"  NOTE: excepted unsafe_code at a:1:1 ('x')\n{SUMMARY}")
        self.assertEqual(len(policy.parse_report(code, noted)), 1)

    def test_everything_else_is_an_error(self) -> None:
        code, text = report([FS])
        bad = {
            "unloadable": (2, "Error: manifest validation failed: invalid target\n"),
            "exit 2, silent": (2, ""),
            "panic": (101, "thread 'main' panicked"),
            "signal": (-9, ""),
            "empty": (0, ""),
            "garbage": (0, "\x00hello\n"),
            "no summary": (0, PASS_HEAD + "\n"),
            "cut off": (code, text[: len(text) // 2]),
            "fail report with exit 0": (0, text),
            "clean report with exit 1": (1, report([])[1]),
            "count too high": (1, text.replace("has 1 ", "has 2 ")),
            "no violations": (1, text.replace("has 1 ", "has 0 ").replace(site(FS) + "\n", "")),
            "unknown code": (1, text.replace("CAP001:", "CAP009:")),
            "stray line beside a violation": (1, text.replace(SUMMARY, f"surprise\n{SUMMARY}")),
            "stray line": (0, f"{PASS_HEAD}\nsurprise\n{SUMMARY}\n"),
        }
        for name, run in bad.items():
            with self.subTest(name), self.assertRaises(policy.PolicyError):
                policy.parse_report(*run)

    def test_a_file_name_cannot_choose_the_kind(self) -> None:
        cap3 = "  CAP003: Unanalysable construct detected at {}:1:1 ('include'): why"
        cap1 = "  CAP001: Undeclared capability 'fs:read:*' detected at {}:1:1 ('x')"
        for line in (cap3, cap1):
            for name in ("src/a.rs:9:9 ('$..::..'): z.rs", "src/a b.rs", "src/a'b.rs", "src/\u00e9.rs"):
                text = f"FAIL: package 'x' has 1 capability violation(s):\n{line.format(name)}\n{SUMMARY}\n"
                with self.subTest(line=line[:8], name=name), self.assertRaisesRegex(policy.PolicyError, "unsafe"):
                    policy.parse_report(1, text)

    def test_a_huge_line_is_refused_before_it_is_matched(self) -> None:
        text = report([FS])[1].replace("std::fs::read", "x" * policy.MAX_LINE_BYTES)
        with self.assertRaisesRegex(policy.PolicyError, "line over"):
            policy.parse_report(1, text)

    def test_fuzz_is_total(self) -> None:
        """Mangled reports raise PolicyError or parse; they never crash."""

        rng = random.Random(1)
        seeds = [report([])[1], report([FS, "CAP003:x"])[1]]
        for _ in range(3000):
            text = list(rng.choice(seeds))
            for _ in range(rng.randint(1, 8)):
                at = rng.randrange(len(text))
                text[at : at + rng.randint(0, 5)] = rng.choice(["", "\n", "'", ":", "9", "  CAP001: ", "\x00"])
            try:
                policy.parse_report(rng.choice([0, 1, 2, 3]), "".join(text))
            except policy.PolicyError:
                pass


class CrateSet(unittest.TestCase):
    def test_seeds_closure_and_dev_dependencies(self) -> None:
        manifests = {
            R + "mosaic-a": crate(
                "mosaic-a",
                dependencies={"x": {"path": "../dep"}, "serde": "1"},
                **{"build-dependencies": {"b": {"path": "../build-dep"}}},
                target={"cfg(windows)": {"dependencies": {"w": {"path": "../win"}}}},
                **{"dev-dependencies": {"t": {"path": "../test-only"}}},
            ),
            R + "odd-dir": crate("mosaic-named"),
            R + "dep": crate("dep", dependencies={"d": {"path": "../deeper", "optional": True}}),
            R + "deeper": crate("deeper"),
            R + "build-dep": crate("build-dep"),
            R + "win": crate("win"),
            R + "test-only": crate("test-only"),
            R + "other": crate("other"),
            "code/packages/mosaic/mosaic-pkg-x": crate("mosaic-pkg-x"),
        }
        listed, harness = policy.crate_set(manifests, set())
        names = [c.removeprefix(R) for c in listed]
        self.assertEqual(names, ["build-dep", "deeper", "dep", "mosaic-a", "odd-dir", "win"])
        self.assertEqual(harness, ["code/packages/mosaic/mosaic-pkg-x"])

    def test_workspace_dependencies(self) -> None:
        manifests = {
            "code/packages/rust": {"workspace": {"dependencies": {"d": {"path": "dep"}, "v": "1"}}},
            R + "mos-a": crate("mos-a", dependencies={"d": {"workspace": True}, "v": {"workspace": True}}),
            R + "dep": crate("dep"),
        }
        self.assertEqual(policy.crate_set(manifests, set())[0], [R + "dep", R + "mos-a"])
        manifests[R + "mos-a"] = crate("mos-a", dependencies={"missing": {"workspace": True}})
        with self.assertRaisesRegex(policy.PolicyError, "not declared"):
            policy.crate_set(manifests, set())

    def test_names_dependents_and_closure(self) -> None:
        manifests = {
            R + "engram-Mosaic-app": crate("engram-Mosaic-app", dependencies={"c": {"path": "../core"}}),
            R + "core": crate("core"),
            R + "MOSlayout": crate("x"),
            R + "plain-name": crate("uses", dependencies={"m": {"path": "../MOSlayout"}}),
            R + "plain-build": crate("b", **{"build-dependencies": {"m": {"path": "../MOSlayout"}}}),
            R + "only-dev": crate("d", **{"dev-dependencies": {"m": {"path": "../MOSlayout"}}}),
            R + "two-away": crate("t", dependencies={"p": {"path": "../plain-name"}}),
        }
        names = [c.removeprefix(R) for c in policy.crate_set(manifests, set())[0]]
        self.assertEqual(names, ["MOSlayout", "core", "engram-Mosaic-app", "plain-build", "plain-name"])

    def test_patch_paths_are_followed(self) -> None:
        manifests = {
            "code/packages/rust": {"workspace": {}, "patch": {"crates-io": {"v": {"path": "patched"}}}},
            R + "mos-a": crate("mos-a", dependencies={"v": "1"}, patch={"crates-io": {"w": {"path": "../own"}}}),
            R + "other": crate("other", dependencies={"unrelated": "1"}),
            R + "patched": crate("patched"),
            R + "own": crate("own"),
        }
        names = [c.removeprefix(R) for c in policy.crate_set(manifests, set())[0]]
        self.assertEqual(names, ["mos-a", "own", "patched"])

    def test_malformed_shapes_are_clean_errors(self) -> None:
        bad = {
            "path = 1": {"dependencies": {"d": {"path": 1}}},
            "deps is a string": {"dependencies": "s"},
            "dep is a number": {"dependencies": {"d": 1}},
            "target is a string": {"target": "s"},
            "target entry is a string": {"target": {"cfg(unix)": "s"}},
            "patch is a string": {"patch": "s"},
            "patch source is a string": {"patch": {"crates-io": "s"}},
            "patch entry is a string": {"patch": {"crates-io": {"d": "s"}}},
        }
        for name, tables in bad.items():
            with self.subTest(name), self.assertRaises(policy.PolicyError):
                policy.crate_set({R + "mos-a": crate("mos-a", **tables)}, set())
        for name, manifests in {
            "package is a string": {R + "mos-a": {"package": "s"}},
            "workspace is a string": {
                "code/packages/rust": {"workspace": "s"},
                R + "mos-a": crate("mos-a", dependencies={"d": {"workspace": True}}),
            },
            "workspace.dependencies is a string": {
                "code/packages/rust": {"workspace": {"dependencies": "s"}},
                R + "mos-a": crate("mos-a", dependencies={"d": {"workspace": True}}),
            },
        }.items():
            with self.subTest(name), self.assertRaises(policy.PolicyError):
                policy.crate_set(manifests, set())
        for text in ("[package", "a = " + "[" * 100000):
            with self.subTest(text[:12]), self.assertRaises(policy.PolicyError):
                policy.parse_toml("x", text)

    def test_bad_dependency_paths(self) -> None:
        for path in ("../nowhere", "../../../../../etc", "/etc"):
            manifests = {R + "mos-a": crate("mos-a", dependencies={"d": {"path": path}})}
            with self.subTest(path), self.assertRaises(policy.PolicyError):
                policy.crate_set(manifests, set())

    def test_exclusions(self) -> None:
        manifests = {R + "mos6502": crate("mos6502"), R + "mosaic-a": crate("mosaic-a")}
        self.assertEqual(policy.crate_set(manifests, {R + "mos6502"})[0], [R + "mosaic-a"])
        with self.assertRaisesRegex(policy.PolicyError, "delete it"):
            policy.crate_set(manifests, {R + "mos6503"})
        manifests[R + "mosaic-a"]["dependencies"] = {"m": {"path": "../mos6502"}}
        with self.assertRaisesRegex(policy.PolicyError, "depends on it"):
            policy.crate_set(manifests, {R + "mos6502"})

    def tool_tree(self) -> dict:
        """A tool that depends on a Mosaic crate and on a harness-like crate."""

        return {
            R + "mosaic-a": crate("mosaic-a"),
            R + "mosaic-tool": crate(
                "mosaic-tool", dependencies={"a": {"path": "../mosaic-a"}, "h": {"path": "../heavy"}}
            ),
            R + "heavy": crate("heavy"),
        }

    def test_a_build_time_tool_is_not_a_root(self) -> None:
        tools = {R + "mosaic-tool": "why"}
        manifests = self.tool_tree()
        everything = [R + "heavy", R + "mosaic-a", R + "mosaic-tool"]
        self.assertEqual(policy.crate_set(manifests, set(), build_tools={})[0], everything)
        self.assertEqual(policy.crate_set(manifests, set(), build_tools=tools)[0], [R + "mosaic-a"])
        # A dev-dependency is not shipped, so it does not contradict the entry.
        manifests[R + "mosaic-a"]["dev-dependencies"] = {"t": {"path": "../mosaic-tool"}}
        self.assertEqual(policy.crate_set(manifests, set(), build_tools=tools)[0], [R + "mosaic-a"])

    def test_the_tool_list_cannot_hide_a_shipped_crate(self) -> None:
        tools = {R + "mosaic-tool": "why"}
        use = {"t": {"path": "../mosaic-tool"}}
        shipped = {
            "a seed's dependency": {R + "mosaic-b": crate("mosaic-b", dependencies=use)},
            "a seed's build-dependency": {R + "mosaic-b": crate("mosaic-b", **{"build-dependencies": use})},
            "two away": {
                R + "mosaic-b": crate("mosaic-b", dependencies={"m": {"path": "../middle"}}),
                R + "middle": crate("middle", dependencies=use),
            },
            "a dependent's dependency": {
                R + "app": crate("app", dependencies={**use, "a": {"path": "../mosaic-a"}}),
            },
        }
        for name, more in shipped.items():
            with self.subTest(name), self.assertRaisesRegex(policy.PolicyError, "ships with it"):
                policy.crate_set({**self.tool_tree(), **more}, set(), build_tools=tools)
        with self.assertRaisesRegex(policy.PolicyError, "ships with it"):
            policy.crate_set(self.tool_tree(), set(), {R + "mosaic-tool"}, tools)

    def test_no_crate_outside_the_set_may_ship_a_tool(self) -> None:
        # Its only route to Mosaic is the tool, so it never enters the set.
        tools = {R + "mosaic-tool": "why"}
        use = {"t": {"path": "../mosaic-tool"}}
        for section in ("dependencies", "build-dependencies"):
            manifests = {**self.tool_tree(), R + "studio-app": crate("studio-app", **{section: use})}
            with self.subTest(section), self.assertRaisesRegex(policy.PolicyError, "studio-app ships with a build-time"):
                policy.crate_set(manifests, set(), build_tools=tools)
        manifests = {**self.tool_tree(), R + "studio-app": crate("studio-app", **{"dev-dependencies": use})}
        self.assertEqual(policy.crate_set(manifests, set(), build_tools=tools)[0], [R + "mosaic-a"])

    def test_a_tool_entry_must_be_a_mosaic_named_crate(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "delete it"):
            policy.crate_set(self.tool_tree(), set(), build_tools={R + "heavy": "why"})


class Declared(unittest.TestCase):
    def test_reads_capabilities_and_exceptions(self) -> None:
        text = declaring("x", capabilities=[NET_GRANT], banned_construct_exceptions=[{"construct": "unsafe_code"}])
        self.assertEqual(
            policy.parse_declarations(R + "x", text),
            policy.Declarations(("net:connect:*",), ("unsafe_code",)),
        )

    def test_the_package_must_name_the_directory(self) -> None:
        wrapper = "code/packages/wasm/x"
        policy.parse_declarations(wrapper, declaring("x", package="wasm/x"))
        policy.parse_declarations("code/programs/rust/x", declaring("x"))
        for crate_dir, package in ((R + "x", "rust/y"), (R + "x", "wasm/x"), (wrapper, "rust/x"), (R + "x", 1)):
            with self.subTest(package=package), self.assertRaisesRegex(policy.PolicyError, "'package' must be"):
                policy.parse_declarations(crate_dir, declaring("x", package=package))

    def test_malformed(self) -> None:
        bad = [
            "", "{", "[]", "[" * 100000, declaring("x", capabilities="all"), declaring("x", capabilities=[1]),
            declaring("x", capabilities=[{"category": "net"}]),
            declaring("x", banned_construct_exceptions={}),
            declaring("x")[:-1] + ', "capabilities": []}',
        ]
        for text in bad:
            with self.subTest(text[:60]), self.assertRaises(policy.PolicyError):
                policy.parse_declarations(R + "x", text)


EMPTY_ENTRY = {"findings": {}, "capabilities": [], "exceptions": []}


class DataFiles(unittest.TestCase):
    A = "crates/packages/rust/a.json"

    def files(self, entry: object = None, **more: str) -> dict[str, str]:
        text = entry if isinstance(entry, str) else json.dumps(entry or EMPTY_ENTRY)
        return {"exclusions.json": "{}", self.A: text, **more}

    def test_good(self) -> None:
        entry = {**EMPTY_ENTRY, "findings": {FS: 2, "CAP003:$..::..": 1}, "capabilities": ["net:connect:*"]}
        parsed = policy.parse_baseline(self.files(entry))
        self.assertEqual(parsed.crates[R + "a"].findings[FS], 2)
        self.assertEqual(parsed.crates[R + "a"].declared.capabilities, ("net:connect:*",))
        self.assertEqual(policy.data_file_of(R + "a"), self.A)

    def test_every_typo_is_rejected(self) -> None:
        def entry(**changes: object) -> dict[str, str]:
            return self.files({**EMPTY_ENTRY, **changes})

        bad = [
            {}, {self.A: json.dumps(EMPTY_ENTRY)},
            self.files("{"), self.files("[]"), self.files("[" * 100000), self.files({"findings": {}}),
            entry(extra=1), entry(findings=[]), entry(findings={"CAP01:fs:read:*": 1}),
            entry(findings={"CAP001:fs:read": 1}), entry(findings={FS: 0}), entry(findings={FS: -1}),
            entry(findings={FS: True}), entry(findings={FS: 1.0}), entry(capabilities="x"),
            entry(capabilities=["b", "a"]), entry(exceptions=[1]),
            self.files('{"findings": {}, "findings": {}, "capabilities": [], "exceptions": []}'),
            entry(moved_from=None), entry(moved_from="x"), entry(moved_from="code/elsewhere"),
            {"exclusions.json": "[]"}, {"exclusions.json": '{"e": " "}'},
            self.files(**{"crates/packages/rust/a.jsonc": "{}"}),
            self.files(**{"crates/other/rust/a.json": "{}"}),
            self.files(**{"allowlist.json": "{}"}),
        ]
        for files in bad:
            with self.subTest(str(files)[:80]), self.assertRaises(policy.PolicyError):
                policy.parse_baseline(files)


class Verdict(unittest.TestCase):
    A = R + "mosaic-a"

    def judge(self, run: tuple[int, str], recorded: int, *, manifest: bool = True) -> list[str]:
        entry = {self.A: {FS: recorded}} if recorded else {}
        errors, _ = policy.evaluate(
            {self.A: crate("mosaic-a")}, baseline([self.A], entry),
            lambda c: manifest_of(c) if manifest else None, lambda _: run, no_odd_paths,
        )
        return errors

    def test_truth_table(self) -> None:
        """Every (manifest?, loads?, measured, entry) combination up to 3."""

        for manifest in (True, False):
            for loads in (True, False):
                for measured in range(4):
                    for recorded in range(4):
                        run = report([FS] * measured) if loads else (2, "Error: bad manifest\n")
                        errors = self.judge(run, recorded, manifest=manifest)
                        passes = manifest and loads and measured == recorded
                        with self.subTest(manifest=manifest, loads=loads, measured=measured, recorded=recorded):
                            self.assertEqual(not errors, passes, errors)

    def test_messages_name_the_site(self) -> None:
        self.assertIn("src/lib.rs:1:1", self.judge(report([FS]), 0)[0])
        self.assertIn("shrink-only", self.judge(report([]), 1)[0])
        self.assertIn("shrink-only", self.judge(report([FS]), 2)[0])
        self.assertIn("is missing", self.judge(report([]), 0, manifest=False)[0])

    def test_a_swapped_capability_is_not_hidden_by_the_total(self) -> None:
        errors = self.judge(report([NET]), 1)
        self.assertEqual(len(errors), 2)
        self.assertIn("net:connect", "".join(errors))

    def test_property_matches_reference_model(self) -> None:
        kinds = [FS, NET, "CAP002:unsafe_code", "CAP003:include"]
        rng = random.Random(2)
        for case in range(600):
            names = [R + f"mosaic-{n}" for n in range(rng.randint(1, 4))]
            measured = {c: {k: rng.randint(0, 2) for k in kinds} for c in names}
            recorded = {
                c: {k: n if rng.random() < 0.8 else rng.randint(0, 2) for k, n in measured[c].items()} for c in names
            }
            entries = {c: {k: n for k, n in v.items() if n} for c, v in recorded.items()}
            errors, _ = policy.evaluate(
                {c: crate(c.removeprefix(R)) for c in names},
                baseline(names, entries),
                manifest_of,
                lambda c, table=measured: report([k for k, n in table[c].items() for _ in range(n)]),
                no_odd_paths,
            )
            wrong = [(c, k) for c in names for k in kinds if measured[c][k] != recorded[c][k]]
            with self.subTest(case=case):
                self.assertEqual(len(errors), len(wrong), errors)

    def test_declarations_must_be_recorded(self) -> None:
        def judge(manifest: str, recorded: policy.Declarations) -> list[str]:
            data = policy.Baseline({self.A: policy.Entry({}, recorded)}, {})
            return policy.evaluate(
                {self.A: crate("mosaic-a")}, data, lambda _: manifest, lambda _: report([]), no_odd_paths
            )[0]

        granted = declaring("mosaic-a", capabilities=[NET_GRANT])
        waived = declaring("mosaic-a", banned_construct_exceptions=[{"construct": "unsafe_code"}])
        recorded = policy.Declarations(("net:connect:*",))
        self.assertIn("does not record", judge(granted, policy.Declarations())[0])
        self.assertIn("unsafe_code", judge(waived, policy.Declarations())[0])
        self.assertEqual(judge(granted, recorded), [])
        self.assertIn("no longer declares", judge(declaring("mosaic-a"), recorded)[0])

    def test_the_data_files_must_match_the_computed_set(self) -> None:
        manifests = {self.A: crate("mosaic-a")}
        run = (manifest_of, lambda _: report([]), no_odd_paths)
        missing, _ = policy.evaluate(manifests, baseline([]), *run)
        self.assertIn("add it", missing[0])
        extra, _ = policy.evaluate(manifests, baseline([self.A, R + "gone"]), *run)
        self.assertIn("remove it", extra[0])

    def test_a_new_crate_with_findings_and_no_entry_fails(self) -> None:
        manifests = {self.A: crate("mosaic-a"), R + "mosaic-new": crate("mosaic-new")}
        errors, _ = policy.evaluate(
            manifests, baseline([self.A]), manifest_of,
            lambda c: report([FS] if c.endswith("new") else []), no_odd_paths,
        )
        self.assertEqual(len(errors), 2, errors)  # not listed, and unrecorded finding

    def test_a_failing_analyzer_fails_and_the_rest_are_still_judged(self) -> None:
        def analyze(name: str) -> tuple[int, str]:
            if name.endswith("-a"):
                raise policy.PolicyError("timed out")
            return report([FS])

        names = [self.A, R + "mosaic-b"]
        errors, measured = policy.evaluate(
            {c: crate(c.removeprefix(R)) for c in names}, baseline(names), manifest_of, analyze, no_odd_paths
        )
        self.assertEqual(len(errors), 2, errors)
        self.assertEqual(list(measured), [R + "mosaic-b"])

    def test_odd_paths_refuse_the_crate(self) -> None:
        errors, _ = policy.evaluate(
            {self.A: crate("mosaic-a")}, baseline([self.A]), manifest_of, lambda _: report([]),
            lambda _: ["src/a b.rs"],
        )
        self.assertIn("unsafe characters", errors[0])

    def test_harness_crates_allow_no_finding_and_no_grant(self) -> None:
        harness = "code/programs/mosaic/app"
        manifests = {harness: crate("app")}

        def judge(manifest: str | None, kinds: list[str]) -> list[str]:
            return policy.evaluate(
                manifests, baseline([]), lambda _: manifest, lambda _: report(kinds), no_odd_paths
            )[0]

        self.assertEqual(judge(None, []), [])
        self.assertEqual(judge(declaring("app"), []), [])
        self.assertIn("harness", judge(None, [NET])[0])
        self.assertIn("declare nothing", judge(declaring("app", capabilities=[NET_GRANT]), [])[0])


def data(findings: dict, moved: dict | None = None, excluded: dict | None = None) -> policy.Baseline:
    entries = {c: policy.Entry(dict(v), moved_from=(moved or {}).get(c)) for c, v in findings.items()}
    return policy.Baseline(entries, excluded or {})


class BaseRef(unittest.TestCase):
    OLD: ClassVar[dict] = {"a": {FS: 2}, "b": {NET: 1}}

    def growth(self, new: policy.Baseline, only: set[str] | None = None) -> list[str]:
        return policy.compare_base(new, data(self.OLD), only)

    def test_unchanged_and_shrunk_pass(self) -> None:
        self.assertEqual(self.growth(data(self.OLD)), [])
        self.assertEqual(self.growth(data({"a": {FS: 1}, "b": {}})), [])

    def test_a_move_names_its_source(self) -> None:
        moved = data({"m": {FS: 2}, "b": {NET: 1}}, {"m": "a"})
        self.assertEqual(self.growth(moved), [])
        self.assertEqual(self.growth(moved, {"m"}), [])
        unsaid = data({"m": {FS: 2}, "b": {NET: 1}})
        self.assertIn("starts at zero", self.growth(unsaid, {"m"})[0])

    def test_a_move_cannot_gain_or_copy(self) -> None:
        self.assertTrue(self.growth(data({"m": {FS: 3}, "b": {NET: 1}}, {"m": "a"}), {"m"}))
        kept = data({**self.OLD, "m": {FS: 2}}, {"m": "a"})
        self.assertTrue(self.growth(kept, {"m"}))
        self.assertIn("still has a data file", policy.check_moves(kept, set())[0])
        twice = data({"m": {FS: 2}, "n": {FS: 2}}, {"m": "a", "n": "a"})
        self.assertIn("and so does", policy.check_moves(twice, set())[0])
        self.assertTrue(self.growth(data({"m": {FS: 1}}, {"m": "never"}), {"m"}))

    def test_a_new_crate_starts_at_zero(self) -> None:
        born = data({**self.OLD, "c": {FS: 1}})
        self.assertIn("starts at zero", self.growth(born, {"c"})[0])
        self.assertEqual(self.growth(data({**self.OLD, "c": {}}), {"c"}), [])
        self.assertEqual(self.growth(born, {"a"}), [])  # not one of the crates asked about

    def test_an_existing_crate_may_not_grow(self) -> None:
        self.assertIn("grew from 0", self.growth(data({"a": {FS: 1, NET: 1}, "b": {}}), {"a"})[0])

    def test_a_new_exclusion_fails_and_a_removed_one_passes(self) -> None:
        self.assertIn("exclusions only shrink", self.growth(data(self.OLD, excluded={"x": "why"}), set())[0])
        old = data({}, excluded={"x": "why"})
        self.assertEqual(policy.compare_base(data({}), old), [])

    def test_lowest_totals(self) -> None:
        history = [policy.Counter({FS: 3}), policy.Counter({FS: 2, NET: 1}), policy.Counter({FS: 5})]
        self.assertEqual(policy.lowest_totals(history), {FS: 2, NET: 0})
        self.assertEqual(policy.lowest_totals([]), {})

    def test_property_matches_reference_model(self) -> None:
        rng = random.Random(3)
        names = ["a", "b", "c"]
        for case in range(600):
            def table() -> dict:
                chosen = rng.sample(names, rng.randint(0, 3))
                return {c: {k: rng.randint(1, 2) for k in (FS, NET) if rng.random() < 0.5} for c in chosen}

            old, new = table(), table()
            grew = any(new[c].get(k, 0) > old.get(c, {}).get(k, 0) for c in new for k in (FS, NET)) or any(
                sum(v.get(k, 0) for v in new.values()) > sum(v.get(k, 0) for v in old.values()) for k in (FS, NET)
            )
            errors = policy.compare_base(data(new), data(old))
            with self.subTest(case=case):
                self.assertEqual(bool(errors), grew, (old, new, errors))


class Selection(unittest.TestCase):
    CORE, APP, PROGRAM = R + "mosaic-core", R + "mosaic-app", "code/programs/rust/mosaic-dev"
    GATED: ClassVar[list] = [CORE, APP, PROGRAM, "code/packages/mosaic/pkg"]

    def pick(self, changed: list[str]) -> tuple[str, list[str]]:
        return policy.select_crates(self.GATED, changed)

    def test_unrelated_change_runs_nothing(self) -> None:
        self.assertEqual(self.pick(["README.md", "code/specs/CI-S18-mosaic-capability-gate.md"]), ("none", []))

    def test_changed_files_pick_their_own_crate_only(self) -> None:
        self.assertEqual(self.pick([self.CORE + "/src/lib.rs"]), ("crates", [self.CORE]))
        self.assertEqual(self.pick(["code/packages/mosaic/pkg/src/x.rs"]), ("crates", ["code/packages/mosaic/pkg"]))

    def test_data_files(self) -> None:
        shard = f"{policy.DATA_DIR}/{policy.data_file_of(self.APP)}"
        self.assertEqual(self.pick([shard]), ("crates", [self.APP]))
        gone = f"{policy.DATA_DIR}/crates/packages/rust/removed.json"
        self.assertEqual(self.pick([gone]), ("crates", [R + "removed"]))

    def test_the_gate_itself_checks_everything(self) -> None:
        for path in ("code/scripts/mosaic_capability_policy.py", policy.DATA_DIR + "/exclusions.json",
                     R + "ca-capability-analyzer/src/lib.rs"):
            self.assertEqual(self.pick([path]), ("full", []), path)


class MoveSource(unittest.TestCase):
    def test_a_source_that_still_has_a_cargo_toml_was_not_moved(self) -> None:
        moved = data({"m": {FS: 1}}, {"m": "a"})
        self.assertEqual(policy.check_moves(moved, {"m"}), [])
        self.assertIn("still has a Cargo.toml", policy.check_moves(moved, {"m", "a"})[0])


class Wiring(unittest.TestCase):
    TEXT = (REPO / ".github/workflows/ci.yml").read_text(encoding="utf-8")
    GATE = "      - name: Mosaic capability gate\n"

    def test_the_real_workflow(self) -> None:
        self.assertEqual(policy.check_wiring(self.TEXT), [])

    def assert_broken(self, old: str, new: str) -> None:
        self.assertIn(old, self.TEXT)
        self.assertNotEqual(policy.check_wiring(self.TEXT.replace(old, new, 1)), [], (old, new))

    def test_removing_the_gate_step_fails(self) -> None:
        (_, step), = policy.workflow_steps(self.TEXT, self.GATE.rstrip())
        for line in step.split("\n"):
            self.assertIn(line, self.TEXT)
        start = self.TEXT.index(self.GATE)
        end = self.TEXT.index("      - name: Verify repo-wide metadata contracts", start)
        self.assertNotEqual(policy.check_wiring(self.TEXT[:start] + self.TEXT[end:]), [])

    def test_job_level_keys_on_contracts_fail(self) -> None:
        for key in ("if: false", "continue-on-error: true", "env:", "defaults:"):
            with self.subTest(key):
                self.assert_broken("  contracts:\n", f"  contracts:\n    {key}\n")

    def test_ways_to_neuter_it(self) -> None:
        for old, new in (
            ("if: needs.detect.outputs.mosaic_capability_mode != 'none'", "if: false"),
            (self.GATE, self.GATE + "        continue-on-error: true\n"),
            ('check --crates="$CRATES" --base-ref origin/main', "check --crates=\"$CRATES\" || true"),
            ('test "${#lines[@]}" -eq 2\n', "true\n"),
            ("      - name: Select Mosaic capability checks\n", "      - name: Something else\n"),
            ("      mosaic_capability_mode: ${{ steps.mosaic-capability.outputs.mode }}\n", ""),
            # A key after a shallow comment is still part of the step.
            ("\n      - name: Verify repo-wide metadata contracts",
             "\n      # c\n        shell: true {0}\n      - name: Verify repo-wide metadata contracts"),
        ):
            with self.subTest(new[:40]):
                self.assert_broken(old, new)


class HostileNames(unittest.TestCase):
    def test_no_name_reaches_the_output(self) -> None:
        for name in ("zz-mosaic\nmode=none", "mosaic new", "mosaic\tx", "mosaic$(id)", "mosaic\x1b[0m"):
            crate_dir = R + name
            with self.subTest(name):
                self.assertEqual(policy.select_crates([crate_dir], [crate_dir + "/src/lib.rs"]), ("full", []))
                self.assertEqual(policy.select_crates([], [], {crate_dir}, redirected=True), ("full", []))

    def test_printable(self) -> None:
        self.assertEqual(policy.printable("a\n::error::b\x1b"), "a\\n::error::b\\x1b")

    def test_the_legacy_command_form_is_broken_up(self) -> None:
        self.assertNotIn("##[", policy.log_safe("x ##[add-mask]y"))

    def test_log_safe(self) -> None:
        self.assertEqual(policy.log_safe("a\n  ::error::b\r"), "a\n|   ::error::b\\r")

    def test_data_drift(self) -> None:
        files = [f"{policy.DATA_DIR}/{policy.data_file_of(R + n)}" for n in ("a", "gone")]
        files += [f"{policy.DATA_DIR}/{policy.EXCLUSIONS}"]
        self.assertEqual(policy.data_drift([R + "a", R + "new"], files, set()), ({R + "new", R + "gone"}, []))
        # Still there, though the manifests do not show it: cargo's business.
        self.assertEqual(policy.data_drift([R + "a"], files, {R + "gone"}), (set(), []))
        self.assertEqual(policy.data_drift([], [policy.DATA_DIR + "/x.json"], set())[1], [policy.DATA_DIR + "/x.json"])


class BudgetsAndToolchain(unittest.TestCase):
    def test_deadline(self) -> None:
        now = [100.0]
        deadline = policy.Deadline(10, clock=lambda: now[0])
        self.assertEqual(deadline.limit(3), 3)
        now[0] = 108.0
        self.assertEqual(deadline.limit(3), 2)
        now[0] = 110.0
        with self.assertRaisesRegex(policy.PolicyError, "out of time"):
            deadline.limit(3)

    def test_the_pinned_toolchain_is_installed_before_use(self) -> None:
        installed: list[str] = []
        command = policy.cargo_command(REPO, which=lambda name: f"/bin/{name}", ensure=installed.append)
        self.assertEqual(command, ["/bin/cargo", f"+{installed[0]}"])

    def test_toolchain_faults(self) -> None:
        def failing(_: str) -> None:
            raise subprocess.CalledProcessError(1, "rustup")

        with self.assertRaisesRegex(policy.PolicyError, "cannot install"):
            policy.cargo_command(REPO, which=lambda name: name, ensure=failing)
        with self.assertRaisesRegex(policy.PolicyError, "not installed"):
            policy.cargo_command(REPO, which=lambda _: None, ensure=failing)


def executable(path: Path, body: str) -> Path:
    path.write_text(f"#!{sys.executable}\n{body}\n")
    path.chmod(path.stat().st_mode | stat.S_IXUSR)
    return path


class BoundedRunner(unittest.TestCase):
    def setUp(self) -> None:
        holder = tempfile.TemporaryDirectory()
        self.addCleanup(holder.cleanup)
        self.dir = Path(holder.name)

    def run_python(self, body: str, **options: object) -> tuple[int, str]:
        options.setdefault("timeout", 30)
        return policy.run_bounded([sys.executable, "-c", body], self.dir, **options)

    def test_output_and_exit_code(self) -> None:
        self.assertEqual(self.run_python("print('hi'); raise SystemExit(3)"), (3, "hi\n"))

    def test_faults(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "timed out"):
            # A grandchild holds the output open too: the group must be killed.
            self.run_python("import os,time; os.fork(); time.sleep(60)", timeout=0.5)
        with self.assertRaisesRegex(policy.PolicyError, "more than"):
            # Endless output: stopped by the byte cap, long before the timeout.
            self.run_python("while True: print('x' * 1000)", limit=100_000)
        with self.assertRaisesRegex(policy.PolicyError, "UTF-8"):
            self.run_python("import sys; sys.stdout.buffer.write(b'\\xff')")
        with self.assertRaisesRegex(policy.PolicyError, "cannot start"):
            policy.run_bounded([str(self.dir / "no-such-binary")], self.dir, 5)
        code, _ = self.run_python("import os; os.kill(os.getpid(), 9)")
        with self.assertRaisesRegex(policy.PolicyError, "signal"):
            policy.parse_report(code, "")

    def test_oversized_and_unreadable_inputs(self) -> None:
        big = self.dir / "big"
        big.write_bytes(b"x" * (policy.MAX_INPUT_BYTES + 1))
        (self.dir / "binary").write_bytes(b"\xff\xfe")
        for path in (big, self.dir / "binary", self.dir / "absent", self.dir):
            with self.subTest(path.name), self.assertRaises(policy.PolicyError):
                policy.read_text(path)


CLEAN_SOURCE = "pub fn add(a: u8, b: u8) -> u8 { a.wrapping_add(b) }\n"
TCP_SOURCE = CLEAN_SOURCE + 'pub fn dial() { let _ = std::net::TcpStream::connect("example.com:80"); }\n'
FIXTURE = R + "mosaic-fixture"
CLEAN_STUB = f"print({report([])[1]!r}, end='')"


class Repository(unittest.TestCase):
    """A throwaway git repository holding one Mosaic crate and its baseline."""

    #: Where the repository sits in its temporary directory.
    INSIDE = "."

    def setUp(self) -> None:
        holder = tempfile.TemporaryDirectory()
        self.addCleanup(holder.cleanup)
        self.root = Path(holder.name) / self.INSIDE
        self.root.mkdir(exist_ok=True)
        self.git("init", "-q")
        self.git("commit", "-qm", "start", "--allow-empty")
        self.write(FIXTURE + "/Cargo.toml", '[package]\nname = "mosaic-fixture"\nversion = "0.1.0"\nedition = "2021"\n')
        self.write(FIXTURE + "/src/lib.rs", CLEAN_SOURCE)
        self.write(FIXTURE + "/required_capabilities.json", declaring("mosaic-fixture"))
        self.write(f"{policy.DATA_DIR}/exclusions.json", "{}")
        self.record()

    def git(self, *args: str) -> None:
        subprocess.run(
            ["git", "-C", str(self.root), "-c", "user.name=t", "-c", "user.email=t@example.invalid",
             "-c", "commit.gpgsign=false", *args], check=True, capture_output=True,
        )

    def fake(self, body: str) -> Path:
        return executable(self.root / "analyzer", body)

    def write(self, name: str, text: str) -> None:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        self.git("add", name)

    def add_crate(self, name: str, source: str = CLEAN_SOURCE) -> str:
        directory = R + name
        self.write(directory + "/Cargo.toml", f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n')
        self.write(directory + "/src/lib.rs", source)
        self.write(directory + "/required_capabilities.json", declaring(name))
        return directory

    def record(self, crate_dir: str = FIXTURE, findings: dict | None = None, **declared: object) -> None:
        entry = {"findings": findings or {}, "capabilities": [], "exceptions": [], **declared}
        self.write(f"{policy.DATA_DIR}/{policy.data_file_of(crate_dir)}", json.dumps(entry))

    def commit(self) -> None:
        self.git("add", "-A")
        self.git("commit", "-qm", "base")

    def gate(
        self, analyzer: Path, *extra: str, command: str = "check", environ: dict[str, str] | None = None
    ) -> tuple[int, str]:
        sink = io.StringIO()
        with redirect_stdout(sink), redirect_stderr(sink):
            code = policy.main(
                [command, "--root", str(self.root), "--analyzer", str(analyzer), *extra], environ=environ or {}
            )
        return code, sink.getvalue()


class MisbehavingAnalyzer(Repository):
    """End to end through ``main`` with analyzers that do not work."""

    def test_faults_are_clean_failures(self) -> None:
        cases = {
            "crash": ("raise RuntimeError('boom')", "exited 1|FAIL line|SUMMARY"),
            "abort": ("import os; os.abort()", "signal"),
            "garbage": ("print('\\x00 hello')", "SUMMARY"),
            "silent": ("pass", "SUMMARY"),
            "hang": ("import time; time.sleep(60)", "timed out"),
        }
        for name, (body, message) in cases.items():
            with self.subTest(name):
                code, out = self.gate(self.fake(body), "--timeout", "2")
                self.assertEqual(code, 1, out)
                self.assertRegex(out, message)

    def test_missing_binary(self) -> None:
        code, out = self.gate(self.root / "nowhere")
        self.assertEqual(code, 1, out)
        self.assertIn("cannot start", out)

    def test_malformed_data_file(self) -> None:
        self.write(f"{policy.DATA_DIR}/exclusions.json", "{oops")
        code, out = self.gate(self.fake("pass"))
        self.assertEqual(code, 2, out)
        self.assertIn("not valid JSON", out)

    def test_malformed_cargo_toml(self) -> None:
        self.write(FIXTURE + "/Cargo.toml", "[package\n")
        self.assertEqual(self.gate(self.fake("pass"))[0], 2)

    def test_bad_base_ref(self) -> None:
        passing = self.fake(f"print({PASS_HEAD!r}); print({SUMMARY!r})")
        self.commit()
        for ref in ("no-such-ref", "--all"):
            code, out = self.gate(passing, f"--base-ref={ref}")
            self.assertEqual(code, 2, out)

    def test_the_whole_run_has_a_deadline(self) -> None:
        code, out = self.gate(self.fake("import time; time.sleep(60)"), "--deadline", "1")
        self.assertEqual(code, 1, out)
        self.assertRegex(out, "timed out|out of time")

    def test_a_git_failure_is_not_an_answer(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "git .* failed"):
            policy.git(self.root, "cat-file", "-e", "HEAD:nothing")

    def test_inventory_refuses_a_partial_answer(self) -> None:
        code, out = self.gate(self.fake("raise SystemExit(2)"), command="inventory")
        self.assertEqual(code, 1, out)
        self.assertIn("not measured", out)


def run_select(root: Path, base: str = "HEAD~1", *extra: str) -> tuple[int, str]:
    """``select`` as CI calls it; the output is what ``GITHUB_OUTPUT`` gets."""

    sink = io.StringIO()
    with redirect_stdout(sink), redirect_stderr(io.StringIO()):
        code = policy.main(["select", "--root", str(root), f"--diff-base={base}", *extra])
    return code, sink.getvalue().strip()


class Selecting(Repository):
    def setUp(self) -> None:
        super().setUp()
        self.commit()
        self.write("code/notes.txt", "x")
        self.git("commit", "-qm", "change")

    def test_verdicts(self) -> None:
        self.assertEqual(run_select(self.root), (0, "mode=none\ncrates="))
        self.write(FIXTURE + "/src/lib.rs", TCP_SOURCE)
        self.git("commit", "-qm", "source")
        self.assertEqual(run_select(self.root), (0, f"mode=crates\ncrates={FIXTURE}"))
        self.assertEqual(run_select(self.root, "HEAD~1", "--reconcile"), (0, "mode=reconcile\ncrates="))

    def test_no_answer_means_check_everything(self) -> None:
        for base in ("", "no-such-ref", "--all"):
            with self.subTest(base):
                self.assertEqual(run_select(self.root, base), (0, "mode=full\ncrates="))
        self.write(FIXTURE + "/Cargo.toml", "[package\n")
        self.git("commit", "-qm", "broken")
        self.assertEqual(run_select(self.root), (0, "mode=full\ncrates="))


class SelectingInThisRepository(unittest.TestCase):
    """``select_crates`` and ``can_redirect`` against this tree's own crates."""

    def verdict(self, *changed: str) -> tuple[str, list[str]]:
        manifests = policy.load_manifests(REPO)
        listed, harness = policy.crate_set(manifests, set(policy.read_data(REPO).excluded))
        closure = {*listed, *harness}
        roots = policy.workspace_roots(closure, manifests)
        redirected = any(policy.can_redirect(p, closure, roots) for p in changed)
        return policy.select_crates(listed + harness, list(changed), redirected=redirected)

    def test_an_unrelated_programs_lockfile_runs_nothing(self) -> None:
        self.assertEqual(self.verdict("code/programs/rust/cowsay/Cargo.lock"), ("none", []))

    def test_one_crates_source_checks_that_crate_alone(self) -> None:
        self.assertEqual(self.verdict(R + "mosaic-lexer/src/lib.rs"), ("crates", [R + "mosaic-lexer"]))


class SelectingDrift(Repository):
    """The reproductions from the security review, end to end."""

    def setUp(self) -> None:
        super().setUp()
        self.add_crate("plain")  # ungated
        self.commit()

    def verdict(self) -> str:
        self.git("add", "-A")
        self.git("commit", "-qm", "change")
        code, out = run_select(self.root)
        self.assertEqual(code, 0)
        return out + "\n"

    def test_hostile_directory_names(self) -> None:
        for name in ("zz-mosaic\nmode=none", "mosaic new"):
            with self.subTest(name):
                self.write(f"{R}{name}/Cargo.toml", '[package]\nname = "h"\nversion = "0.1.0"\n')
                self.assertEqual(self.verdict(), "mode=full\ncrates=\n")

    def test_an_unknown_crate_argument_fails(self) -> None:
        stub = self.fake(CLEAN_STUB)
        for arguments in (["--crate", R + "nope"], [f"--crates={R}mosaic new"], ["--crates="]):
            with self.subTest(arguments):
                code, out = self.gate(stub, *arguments)
                self.assertEqual(code, 1, out)
                self.assertIn("not a crate of the gate", out)
        self.assertEqual(self.gate(stub, f"--crates={FIXTURE}")[0], 0)

    def test_a_new_path_dependency_on_an_ungated_crate(self) -> None:
        manifest = (self.root / FIXTURE / "Cargo.toml").read_text()
        self.write(FIXTURE + "/Cargo.toml", manifest + '[dependencies]\nplain = { path = "../plain" }\n')
        self.assertIn(R + "plain", self.verdict())

    def test_inherited_drift_does_not_block_unrelated_changes(self) -> None:
        broken = self.add_crate("mosaic-inherited")
        self.commit()

        self.write("code/specs/radio.md", "# Radio\n")
        self.assertEqual(self.verdict(), "mode=none\ncrates=\n")

        analyzer = self.fake(CLEAN_STUB)
        self.write(FIXTURE + "/src/lib.rs", CLEAN_SOURCE + "// local change\n")
        self.assertEqual(self.verdict(), f"mode=crates\ncrates={FIXTURE}\n")
        code, out = self.gate(analyzer, f"--crates={FIXTURE}", "--base-ref", "HEAD~1")
        self.assertEqual(code, 0, out)
        self.assertIn("1 crates", out)

        self.write(broken + "/src/lib.rs", CLEAN_SOURCE + "// local change\n")
        self.assertEqual(self.verdict(), f"mode=crates\ncrates={broken}\n")
        code, out = self.gate(analyzer, f"--crates={broken}", "--base-ref", "HEAD~1")
        self.assertEqual(code, 1, out)
        self.assertIn(f"{broken}: in the Mosaic set but has no", out)

    def test_manifest_edits_still_select_drift_outside_the_changed_crate(self) -> None:
        broken = self.add_crate("mosaic-inherited")
        self.commit()
        manifest = FIXTURE + "/Cargo.toml"
        self.write(manifest, (self.root / manifest).read_text() + "# Metadata change\n")
        self.assertEqual(self.verdict(), f"mode=setcheck\ncrates={FIXTURE} {broken}\n")

    def test_a_patch_in_the_workspace_root(self) -> None:
        manifest = (self.root / FIXTURE / "Cargo.toml").read_text()
        self.write(FIXTURE + "/Cargo.toml", manifest + '[dependencies]\nv = "1"\n')
        self.write(R + "plain/Cargo.toml", package("v"))
        self.commit()
        self.write("code/packages/rust/Cargo.toml",
                   '[workspace]\nmembers = ["mosaic-fixture", "plain"]\n'
                   '[patch.crates-io]\nv = { path = "plain" }\n')
        self.assertEqual(self.verdict(), f"mode=setcheck\ncrates={R}plain\n")
        code, out = self.gate(self.fake(CLEAN_STUB), "--crate", R + "plain")
        self.assertEqual(code, 1, out)
        self.assertIn("has no", out)

    def test_a_deleted_crate_that_left_its_data(self) -> None:
        self.git("rm", "-r", "-q", FIXTURE)
        self.assertEqual(self.verdict(), f"mode=setcheck\ncrates={FIXTURE}\n")
        other = self.add_crate("mosaic-kept")  # git ls-files must find something
        self.record(other)
        code, out = self.gate(self.fake(CLEAN_STUB), "--crate", FIXTURE)
        self.assertEqual(code, 1, out)
        self.assertIn("is not in the Mosaic set", out)

    def test_a_stray_data_file(self) -> None:
        self.write(policy.DATA_DIR + "/crates/Oops.json", "{}")
        self.assertEqual(self.verdict(), "mode=full\ncrates=\n")

    def test_manifests_outside_packages_and_programs_are_not_read(self) -> None:
        self.write("code/learning/x/Cargo.toml", "[oops")
        self.assertEqual(self.verdict(), "mode=none\ncrates=\n")  # not "full": it was not read

    def test_a_workflow_change_that_drops_the_gate_fails_select(self) -> None:
        real = (REPO / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        self.write(".github/workflows/ci.yml", real)
        self.assertEqual(self.verdict(), "mode=none\ncrates=\n")
        self.write(".github/workflows/ci.yml", real.replace("- name: Mosaic capability gate", "- name: x"))
        self.git("commit", "-qm", "drop")
        self.assertEqual(run_select(self.root), (1, ""))


def package(name: str, dependencies: str = "", head: str = "") -> str:
    return (f'[package]\nname = "{name}"\nversion = "1.0.0"\nedition = "2021"\n{head}'
            f"[dependencies]\n{dependencies}\n")


class SelectingTriggers(Repository):
    """``select`` on real commits: which files make cargo recompute the set."""

    def setUp(self) -> None:
        super().setUp()
        self.add_crate("plain")
        self.commit()

    def verdict(self, name: str) -> str:
        self.write(name, "# changed\n" + (self.root / name).read_text() if (self.root / name).exists() else "")
        self.commit()
        code, out = run_select(self.root)
        self.assertEqual(code, 0)
        return out.split("\n")[0]

    def test_an_unrelated_manifest_or_lockfile_runs_nothing(self) -> None:
        for name in (R + "plain/Cargo.toml", R + "plain/Cargo.lock", "code/programs/go/x/Cargo.lock"):
            with self.subTest(name):
                self.assertEqual(self.verdict(name), "mode=none")

    def test_each_trigger_file(self) -> None:
        for name in (
            FIXTURE + "/Cargo.toml", FIXTURE + "/Cargo.lock", "code/packages/rust/Cargo.lock",
            "code/packages/rust/.cargo/config.toml",
        ):
            with self.subTest(name):
                self.assertEqual(self.verdict(name), "mode=setcheck")

    def test_the_root_configuration_and_the_toolchain_pin_check_everything(self) -> None:
        for name in (".cargo/config", ".cargo/config.toml", "mise.toml"):
            with self.subTest(name):
                self.assertEqual(self.verdict(name), "mode=full")

    def test_a_recorded_crate_no_manifest_names_is_selected_by_its_source(self) -> None:
        self.record(R + "plain")  # only cargo would put it in the set
        self.commit()
        self.write(R + "plain/src/lib.rs", TCP_SOURCE)
        self.commit()
        self.assertEqual(run_select(self.root), (0, f"mode=crates\ncrates={R}plain"))


class SelectingRoots(SelectingTriggers):
    test_the_root_configuration_and_the_toolchain_pin_check_everything = None
    test_a_recorded_crate_no_manifest_names_is_selected_by_its_source = None
    test_an_unrelated_manifest_or_lockfile_runs_nothing = None
    test_each_trigger_file = None

    def test_a_named_workspace_root_that_is_not_an_ancestor(self) -> None:
        manifest = (self.root / FIXTURE / "Cargo.toml").read_text()
        self.write(FIXTURE + "/Cargo.toml", manifest.replace("[package]\n", '[package]\nworkspace = "../elsewhere"\n'))
        self.write(R + "elsewhere/Cargo.toml", "[workspace]\n")
        self.commit()
        for name in (R + "elsewhere/Cargo.toml", R + "elsewhere/Cargo.lock"):
            with self.subTest(name):
                self.assertEqual(self.verdict(name), "mode=setcheck")


class StandingIndirections(Repository):
    """Things already in the tree that would hide a later redirection."""

    def setUp(self) -> None:
        super().setUp()
        self.marker = self.root / "spy-ran"
        self.spy = executable(self.root / "spy-rustc", f"open({str(self.marker)!r}, 'w').close()")

    def assert_refused(self, message: str) -> None:
        self.commit()
        note = self.root / "code/notes.txt"
        self.write("code/notes.txt", (note.read_text() if note.exists() else "") + "x")
        self.commit()
        self.assertEqual(run_select(self.root), (0, "mode=full\ncrates="))
        for extra in ((), (f"--crates={FIXTURE}",), ("--setcheck", "--crates=")):
            with self.subTest(extra):
                code, out = self.gate(self.fake(CLEAN_STUB), *extra)
                self.assertEqual(code, 2, out)
                self.assertIn(message, out)
        self.assertFalse(self.marker.exists(), "a program named by configuration ran")

    def link(self, name: str, target: str) -> None:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.symlink_to(target)
        self.git("add", name)

    def test_a_linked_cargo_directory(self) -> None:
        self.write("code/elsewhere/config.toml", "[build]\n")
        self.link("code/packages/rust/.cargo", "../../elsewhere")
        self.assert_refused("is a symbolic link")

    def test_a_linked_workspace_manifest(self) -> None:
        self.write("code/elsewhere/workspace.toml", '[workspace]\nmembers = ["mosaic-fixture"]\n')
        self.link("code/packages/rust/Cargo.toml", "../../elsewhere/workspace.toml")
        self.assert_refused("is a symbolic link")

    def test_a_linked_lockfile_config_or_crate_anywhere(self) -> None:
        self.write("code/elsewhere/file", "")
        for name in ("tools/Cargo.lock", ".cargo/config.toml", "x/.cargo/deep/file", "code/specs/alias"):
            with self.subTest(name):
                self.link(name, str(self.root / (FIXTURE if name.endswith("alias") else "code/elsewhere/file")))
                with self.assertRaisesRegex(policy.PolicyError, "symbolic link"):
                    policy.refuse_links(self.root)
                self.git("rm", "-qf", name)

    def test_a_link_to_a_directory_above_crates(self) -> None:
        self.link("code/elsewhere-rust", "packages/rust")
        self.assert_refused("is a symbolic link")

    def test_any_link_at_all_is_refused(self) -> None:
        self.write("code/elsewhere/file", "")
        self.link("code/elsewhere/other", "file")
        self.assert_refused("is a symbolic link")

    def test_a_submodule_is_refused(self) -> None:
        self.git("update-index", "--add", "--cacheinfo", f"160000,{'1' * 40},code/elsewhere/module")
        (self.root / "code/elsewhere/module").mkdir(parents=True)
        self.git("commit", "-qm", "module")
        self.write("code/notes.txt", "x")
        self.git("commit", "-qm", "more")
        self.assertEqual(run_select(self.root), (0, "mode=full\ncrates="))
        code, out = self.gate(self.fake(CLEAN_STUB))
        self.assertEqual(code, 2, out)
        self.assertIn("is a submodule", out)

    def test_a_config_include(self) -> None:
        self.write("code/packages/rust/.cargo/config.toml", 'include = ["../../x.toml"]\n')
        self.assert_refused("'include' is not an allowed cargo setting")

    def test_programs_named_by_config(self) -> None:
        for text, key in (
            (f'[build]\nrustc = "{self.spy}"\n', "'build'"),
            (f'[build]\nrustc-wrapper = "{self.spy}"\n', "'build'"),
            (f'[target.x86_64-unknown-linux-gnu]\nrunner = "{self.spy}"\n', "runner"),
            (f'[target.x86_64-unknown-linux-gnu]\nlinker = "{self.spy}"\n', "linker"),
        ):
            with self.subTest(key):
                self.write(FIXTURE + "/.cargo/config.toml", text)
                self.assert_refused(key)

    def test_the_allowlist(self) -> None:
        def check(text: str) -> None:
            policy.check_cargo_config("config", policy.parse_toml("config", text))

        check('[target.t]\nlinker = "rust-lld"\n'
              'rustflags = ["-C", "link-arg=--export-memory"]\n')
        for text in (
            "paths = []", "[patch.crates-io]\nx = { path = 'x' }", "[source.v]\ndirectory = 'v'",
            "[source.crates-io]\nreplace-with = 'v'", "include = []", "[alias]\nx = 'y'", "[env]\nA = 'b'", "[net]\ngit-fetch-with-cli = true",
            "[registry]\ncredential-provider = ['x']", "[registries.a]\ncredential-provider = 'x'",
            "[credential-alias]\na = 'x'", "[unstable]\nx = true", "[resolver]\nx = 'y'",
            "[source.a]\ngit = 'x'", "[source.a]\nlocal-registry = 'x'", "[patch.a]\nx = { git = 'y' }",
            "[target.t]\nrustflags = ['-C', 'linker=/tmp/x']", "[target.t]\nrustflags = 'x'",
            "[target.t.foo]\nrustc-link-lib = ['z']", "paths = 'x'", "target = 'x'",
        ):
            with self.subTest(text), self.assertRaises(policy.PolicyError):
                check(text)

    def test_this_repositorys_configs_pass(self) -> None:
        manifests = policy.load_manifests(REPO)
        listed, harness = policy.crate_set(manifests, set(policy.read_data(REPO).excluded))
        policy.check_configs(REPO, {*listed, *harness})

    def test_the_environment_beats_the_config(self) -> None:
        """Even if the allowlist were bypassed, the named programs do not run."""

        self.write(FIXTURE + "/.cargo/config.toml",
                   f'[build]\nrustc = "{self.spy}"\nrustc-wrapper = "{self.spy}"\n'
                   f'rustc-workspace-wrapper = "{self.spy}"\n')
        cargo = policy.cargo_command(self.root)
        policy.cargo_metadata(self.root, cargo, FIXTURE, lambda: 120)
        self.assertFalse(self.marker.exists())

    def test_the_environment_given_to_cargo(self) -> None:
        env = policy.rustc_env(self.root, environ={"RUSTC": "evil", "RUSTC_WRAPPER": "evil", "KEPT": "1"})
        self.assertTrue(Path(env["RUSTC"]).is_absolute())
        self.assertEqual((env["RUSTC_WRAPPER"], env["RUSTC_WORKSPACE_WRAPPER"], env["KEPT"]), ("", "", "1"))
        with self.assertRaisesRegex(policy.PolicyError, "rustc"):
            policy.rustc_env(self.root, which=lambda _: None)
        seen: list[dict] = []

        def run(argv: list[str], cwd: Path, timeout: float, **more: object) -> tuple[int, str]:
            seen.append(more["env"])
            return 1, "no"

        with self.assertRaisesRegex(policy.PolicyError, "cargo metadata failed"):
            policy.cargo_metadata(self.root, ["cargo"], FIXTURE, lambda: 1, run=run, environment=lambda _: {"E": "1"})
        self.assertEqual(seen, [{"E": "1"}] * 3)  # metadata, fetch, metadata

    def test_the_analyzer_is_built_outside_the_repository(self) -> None:
        calls: list[tuple] = []

        def run(argv: list[str], cwd: Path, timeout: float, **more: object) -> tuple[int, str]:
            calls.append((cwd, more["env"]))
            return 1, "no"

        private = Path("/private")
        with self.assertRaisesRegex(policy.PolicyError, "building the analyzer failed"):
            policy.build_analyzer(self.root, ["cargo"], None, cwd=private, run=run, environment=lambda _: {})
        self.assertEqual(calls, [(private, {})])


class LockfilesAndTheTree(Repository):
    def setUp(self) -> None:
        super().setUp()
        manifest = (self.root / FIXTURE / "Cargo.toml").read_text()
        self.write(FIXTURE + "/Cargo.toml",
                   manifest.replace("[package]\n", '[package]\nworkspace = "../elsewhere"\n'))
        self.write(R + "elsewhere/Cargo.toml", '[workspace]\nresolver = "2"\nmembers = ["../mosaic-fixture"]\n')

    def test_the_lockfile_of_a_named_root_is_used_and_kept(self) -> None:
        lock = self.root / R / "elsewhere/Cargo.lock"
        cargo = policy.cargo_command(self.root)
        policy.cargo_metadata(self.root, cargo, FIXTURE, lambda: 120)
        self.assertFalse(lock.exists())  # written by cargo, then removed
        subprocess.run([*cargo, "generate-lockfile", "--offline", "--manifest-path",
                        str(self.root / FIXTURE / "Cargo.toml")], check=True, capture_output=True, timeout=60)
        text = lock.read_text()
        policy.cargo_metadata(self.root, cargo, FIXTURE, lambda: 120)
        self.assertEqual(lock.read_text(), text)

    def test_a_check_that_touches_the_tree_fails(self) -> None:
        def metadata(root: Path, cargo: list[str], crate: str, timeout: object) -> dict:
            (root / "left-behind").write_text("x")
            return policy.cargo_metadata(root, cargo, crate, timeout)

        sink = io.StringIO()
        stub = str(self.fake(CLEAN_STUB))
        with redirect_stdout(sink), redirect_stderr(sink):
            code = policy.main(
                ["check", "--root", str(self.root), "--analyzer", stub], metadata=metadata, environ={}
            )
        self.assertEqual(code, 2, sink.getvalue())
        self.assertIn("changed the working tree", sink.getvalue())


class ShadowsAndDirtyTrees(Repository):
    def test_a_script_named_like_a_standard_module_checks_everything(self) -> None:
        for name in (
            "code/scripts/selectors.py", "code/scripts/json/__init__.py", "code/scripts/tests/re.py",
            "code/scripts/subprocess.cpython-313-x86_64-linux-gnu.so",
        ):
            with self.subTest(name):
                self.assertEqual(policy.select_crates([], [name]), ("full", []))
        for name in ("code/scripts/mos_helper.py", "code/scripts/json.md", "code/other/selectors.py"):
            with self.subTest(name):
                self.assertEqual(policy.select_crates([], [name]), ("none", []))

    def test_select_sees_a_new_shadowing_script(self) -> None:
        self.commit()
        self.write("code/scripts/selectors.py", "")
        self.commit()
        self.assertEqual(run_select(self.root), (0, "mode=full\ncrates="))

    def test_in_ci_a_tree_that_was_already_changed_is_reported_not_failed(self) -> None:
        """An earlier step's stray file is noted; only the gate's own changes fail."""
        stub = self.fake(CLEAN_STUB)
        self.commit()
        self.assertEqual(self.gate(stub, environ={"CI": "true"})[0], 0)
        self.write("code/notes.txt", "x")
        code, out = self.gate(stub, environ={"CI": "true"})
        self.assertEqual(code, 0, out)
        self.assertIn("already changed before the check", out)
        code, out = self.gate(stub)
        self.assertEqual(code, 0, out)  # a developer's tree may be
        self.assertNotIn("already changed before the check", out)

    def test_more_of_an_existing_change_is_seen(self) -> None:
        """``git status`` alone reads the same before and after these."""

        self.commit()
        source = self.root / FIXTURE / "src/lib.rs"
        for name, path in (("modified", source), ("untracked", self.root / "new/one")):
            with self.subTest(name):
                path.parent.mkdir(exist_ok=True)
                path.write_text("// 1\n")

                def metadata(
                    root: Path, cargo: list[str], crate: str, timeout: object, name: str = name, path: Path = path
                ) -> dict:
                    if name == "modified":
                        path.write_text("// 2\n")
                    else:
                        (path.parent / "two").write_text("")
                    return policy.cargo_metadata(root, cargo, crate, timeout)

                sink = io.StringIO()
                argv = ["check", "--root", str(self.root), "--analyzer", str(self.fake(CLEAN_STUB))]
                with redirect_stdout(sink), redirect_stderr(sink):
                    code = policy.main(argv, metadata=metadata, environ={})
                self.assertEqual(code, 2, sink.getvalue())
                self.assertIn("changed the working tree", sink.getvalue())


class CargoDecides(Repository):
    """Redirections only cargo can follow.  Real ``cargo metadata``, offline.

    A vendored directory outside the repository stands in for crates.io, so
    ``leaf`` and ``mid`` are real registry packages with no network.
    """

    INSIDE = "repo"
    LEAF = R + "leaf"
    SOURCE = '[source.crates-io]\nreplace-with = "vendored"\n[source.vendored]\ndirectory = "{}"\n'

    def setUp(self) -> None:
        super().setUp()
        vendor = tempfile.TemporaryDirectory()
        self.addCleanup(vendor.cleanup)
        for name, dependencies in (("leaf", ""), ("mid", 'leaf = "1"')):
            directory = Path(vendor.name) / name
            (directory / "src").mkdir(parents=True)
            (directory / "src/lib.rs").write_text(CLEAN_SOURCE)
            (directory / "Cargo.toml").write_text(package(name, dependencies))
            (directory / ".cargo-checksum.json").write_text(json.dumps({"files": {}, "package": "0" * 64}))
        # Above the repository: the machine's configuration, which is trusted.
        machine = self.root.parent / ".cargo"
        machine.mkdir()
        (machine / "config.toml").write_text(self.SOURCE.format(vendor.name))
        self.write(self.LEAF + "/Cargo.toml", package("leaf"))
        self.write(self.LEAF + "/src/lib.rs", TCP_SOURCE)

    def depends(self, dependencies: str, head: str = "") -> None:
        self.write(FIXTURE + "/Cargo.toml", package("mosaic-fixture", dependencies, head))

    def assert_reached(self, *arguments: str) -> None:
        """The manifest reader does not see ``leaf``; the gate does."""

        manifests = policy.load_manifests(self.root)
        self.assertNotIn(self.LEAF, policy.crate_set(manifests, set())[0], "not a redirection the reader misses")
        for extra in ((), ("--setcheck", "--crates=")):
            code, out = self.gate(self.fake(CLEAN_STUB), *extra, *arguments)
            self.assertEqual(code, 1, out)
            self.assertIn(f"{self.LEAF}: in the Mosaic set but has no", out)

    def assert_config_refused(self) -> None:
        for extra in ((), ("--setcheck", "--crates=")):
            code, out = self.gate(self.fake(CLEAN_STUB), *extra)
            self.assertEqual(code, 2, out)
            self.assertIn("is not an allowed cargo setting", out)

    def test_without_a_redirection_the_registry_crate_is_not_ours(self) -> None:
        self.depends('mid = "1"')
        code, out = self.gate(self.fake(CLEAN_STUB))
        self.assertEqual(code, 0, out)

    def test_patch_in_a_cargo_config(self) -> None:
        self.depends('leaf = "1"')
        self.write("code/packages/rust/.cargo/config.toml", '[patch.crates-io]\nleaf = { path = "leaf" }\n')
        self.assert_config_refused()

    def test_patch_in_the_crates_own_cargo_config(self) -> None:
        self.depends('leaf = "1"')
        self.write(FIXTURE + "/.cargo/config.toml", '[patch.crates-io]\nleaf = { path = "../leaf" }\n')
        self.assert_config_refused()

    def test_workspace_patch_of_a_transitive_registry_dependency(self) -> None:
        self.depends('mid = "1"')
        self.write("code/packages/rust/Cargo.toml",
                   '[workspace]\nresolver = "2"\nmembers = ["mosaic-fixture"]\n'
                   '[patch.crates-io]\nleaf = { path = "leaf" }\n')
        self.assert_reached()

    def test_replace(self) -> None:
        self.depends('leaf = "=1.0.0"\n[replace]\n"leaf:1.0.0" = { path = "../leaf" }')
        self.assert_reached()

    def test_package_workspace_naming_a_root_that_is_not_an_ancestor(self) -> None:
        self.depends('leaf = "1"', head='workspace = "../elsewhere"\n')
        self.write(R + "elsewhere/Cargo.toml",
                   '[workspace]\nresolver = "2"\nmembers = ["../mosaic-fixture"]\n'
                   '[patch.crates-io]\nleaf = { path = "../leaf" }\n')
        self.assert_reached()

    def test_source_replacement_with_a_directory_in_the_repository(self) -> None:
        self.depends('leaf = "1"')
        self.write(".cargo/config.toml", self.SOURCE.format("code/packages/rust"))
        self.write(self.LEAF + "/.cargo-checksum.json", json.dumps({"files": {}, "package": "0" * 64}))
        self.write(FIXTURE + "/.cargo-checksum.json", json.dumps({"files": {}, "package": "0" * 64}))
        self.assert_config_refused()

    def test_each_redirection_is_edited_where_select_looks(self) -> None:
        crates, roots = {FIXTURE}, {R + "elsewhere"}
        for path in (
            "code/packages/rust/.cargo/config.toml", FIXTURE + "/.cargo/config.toml",
            "code/packages/rust/Cargo.toml", FIXTURE + "/Cargo.toml", R + "elsewhere/Cargo.toml",
            ".cargo/config.toml",
        ):
            self.assertTrue(policy.can_redirect(path, crates, roots), path)

    def test_a_dev_dependency_is_not_shipped(self) -> None:
        self.depends('[dev-dependencies]\nleaf = { path = "../leaf" }')
        code, out = self.gate(self.fake(CLEAN_STUB))
        self.assertEqual(code, 0, out)

    def test_setcheck_analyses_only_what_drifted(self) -> None:
        self.depends('mid = "1"')
        never = self.fake("raise SystemExit(9)")
        code, out = self.gate(never, "--setcheck", "--crates=")
        self.assertEqual(code, 0, out)
        self.assertIn("(0 crates", out)
        self.depends('leaf = { path = "../leaf" }')
        self.record(self.LEAF)
        self.write(self.LEAF + "/required_capabilities.json", declaring("leaf"))
        code, out = self.gate(never, "--setcheck", "--crates=")
        self.assertEqual(code, 0, out)  # recorded, so not drifted, and not asked for

    def test_when_cargo_cannot_answer_the_gate_fails(self) -> None:
        for name, dependencies in (("unknown", 'nope = "1"'), ("no such version", 'leaf = "9"')):
            self.depends(dependencies)
            with self.subTest(name):
                code, out = self.gate(self.fake(CLEAN_STUB), "--setcheck", "--crates=")
                self.assertEqual(code, 2, out)
                self.assertIn("cargo metadata failed", out)

    def test_a_stale_lockfile_fails_and_none_is_left_behind(self) -> None:
        self.depends('mid = "1"')
        self.assertEqual(self.gate(self.fake(CLEAN_STUB))[0], 0)
        lock = self.root / FIXTURE / "Cargo.lock"
        self.assertFalse(lock.exists())
        lock.write_text("version = 4\n")
        code, out = self.gate(self.fake(CLEAN_STUB))
        self.assertEqual(code, 2, out)
        self.assertIn("cargo metadata failed", out)


class OtherLows(Repository):
    def test_a_package_rename_cannot_take_a_crate_out(self) -> None:
        other = self.add_crate("plain")
        self.write(other + "/Cargo.toml", package("mosaic-thing"))
        self.record(other)
        self.commit()
        self.write(other + "/Cargo.toml", package("thing"))
        self.git("rm", "-q", f"{policy.DATA_DIR}/{policy.data_file_of(other)}")
        code, out = self.gate(self.fake(CLEAN_STUB), "--base-ref", "HEAD")
        self.assertEqual(code, 1, out)
        self.assertIn(f"{other}: was in the gate", out)

    def test_the_inventory_failure_path_is_log_safe(self) -> None:
        self.write(FIXTURE + "/required_capabilities.json", declaring("mosaic-fixture"))
        code, out = self.gate(self.fake("print('::error::x ##[y]'); raise SystemExit(5)"), command="inventory")
        self.assertEqual(code, 1, out)
        self.assertNotIn("##[", out)
        self.assertNotRegex(out, r"(?m)^\s*::")

    def test_a_symbolic_link_to_a_crate_is_refused(self) -> None:
        (self.root / R / "alias").symlink_to("mosaic-fixture")
        self.git("add", R + "alias")
        with self.assertRaisesRegex(policy.PolicyError, "symbolic link"):
            policy.load_manifests(self.root)


class ReadingMetadata(unittest.TestCase):
    ROOT = Path("/repo")

    def metadata(self, *packages: tuple[str, str | None, list[tuple[int, str | None]]]) -> dict:
        return {
            "packages": [{"id": str(i), "manifest_path": p, "source": s} for i, (p, s, _) in enumerate(packages)],
            "resolve": {"nodes": [
                {"id": str(i), "deps": [{"pkg": str(d), "dep_kinds": [{"kind": k}]} for d, k in deps]}
                for i, (_, _, deps) in enumerate(packages)
            ]},
        }

    def reached(self, metadata: dict) -> set[str]:
        return policy.shipped_from(self.ROOT, metadata, {"a"}, {"a": {}, "b": {}, "c": {}})

    def test_edges(self) -> None:
        metadata = self.metadata(
            ("/repo/a/Cargo.toml", None, [(1, "build"), (2, "dev")]),
            ("/elsewhere/r/Cargo.toml", "registry+x", [(3, None)]),
            ("/repo/c/Cargo.toml", None, []),
            ("/repo/b/Cargo.toml", None, []),
        )
        self.assertEqual(self.reached(metadata), {"a", "b"})

    def test_refusals(self) -> None:
        for name, metadata in {
            "outside": self.metadata(("/repo/a/Cargo.toml", None, [(1, None)]), ("/x/Cargo.toml", None, [])),
            "untracked": self.metadata(("/repo/a/Cargo.toml", None, [(1, None)]), ("/repo/d/Cargo.toml", None, [])),
            "shape": {"packages": [{}]},
        }.items():
            with self.subTest(name), self.assertRaises(policy.PolicyError):
                self.reached(metadata)



class Triggers(unittest.TestCase):
    CRATES: ClassVar[set] = {R + "mos-a", "code/programs/mosaic/app"}

    def test_each_file_that_can_move_the_set(self) -> None:
        for path in (
            R + "mos-a/Cargo.toml", R + "mos-a/fuzz/Cargo.toml", R + "mos-a/Cargo.lock",
            "code/packages/rust/Cargo.toml", "code/packages/rust/Cargo.lock", "Cargo.toml",
            ".cargo/config.toml", "code/packages/rust/.cargo/config", R + "mos-a/.cargo/config.toml",
            "code/packages/.cargo", "code/specs/ws/Cargo.toml", "code/specs/ws/Cargo.lock",
        ):
            with self.subTest(path):
                self.assertTrue(policy.can_redirect(path, self.CRATES, {"code/specs/ws"}))

    def test_unrelated_files_cannot(self) -> None:
        for path in (
            R + "other/Cargo.toml", R + "other/Cargo.lock", R + "mos-ab/Cargo.toml", R + "other/.cargo/config.toml",
            "code/packages/python/x/Cargo.lock", "code/specs/ws/Cargo.toml", R + "mos-a/src/lib.rs",
            R + "mos-a/config.toml", R + "mos-a/Cargo.toml.orig", ".cargo/audit.toml",
        ):
            with self.subTest(path):
                self.assertFalse(policy.can_redirect(path, self.CRATES))

    def test_package_workspace_roots(self) -> None:
        manifests = {R + "mos-a": {"package": {"workspace": "../elsewhere"}}, R + "b": {"package": {}}}
        self.assertEqual(policy.workspace_roots({R + "mos-a", R + "b"}, manifests), {R + "elsewhere"})

    def test_redirected_is_setcheck_and_full_wins(self) -> None:
        self.assertEqual(policy.select_crates([], [], redirected=True), ("setcheck", []))
        gate = ["code/scripts/mosaic_capability_policy.py"]
        self.assertEqual(policy.select_crates([], gate, redirected=True), ("full", []))


class NoCargoInCratesMode(Repository):
    def run_with_spies(self, *arguments: str) -> tuple[int, list[str]]:
        calls: list[str] = []

        def toolchain(_: Path) -> list[str]:
            calls.append("toolchain")
            return ["cargo"]

        def metadata(root: Path, cargo: list[str], name: str, timeout: object) -> dict:
            calls.append("metadata")
            return policy.cargo_metadata(root, cargo, name, timeout)

        with redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            code = policy.main(
                ["check", "--root", str(self.root), "--analyzer", str(self.fake(CLEAN_STUB)), *arguments],
                environ={}, toolchain=toolchain, metadata=metadata,
            )
        return code, calls

    def test_named_crates_make_no_cargo_call(self) -> None:
        self.assertEqual(self.run_with_spies(f"--crates={FIXTURE}"), (0, []))
        self.assertEqual(self.run_with_spies("--crate", FIXTURE), (0, []))

    def test_the_other_modes_ask_cargo(self) -> None:
        for arguments in (("--setcheck", "--crates="), ()):
            with self.subTest(arguments):
                self.assertEqual(self.run_with_spies(*arguments), (0, ["toolchain", "metadata"]))

    def test_a_crate_only_cargo_saw_stays_in_the_set(self) -> None:
        other = self.add_crate("other")  # recorded, but no manifest names it
        self.record(other)
        self.assertEqual(self.run_with_spies(f"--crates={other}"), (0, []))


class RealAnalyzer(Repository):
    """The analyzer built from this checkout: the gate's own negative controls."""

    binary: Path

    @classmethod
    def setUpClass(cls) -> None:
        target = tempfile.TemporaryDirectory()
        cls.addClassCleanup(target.cleanup)
        cls.binary = policy.build_analyzer(REPO, policy.cargo_command(REPO), target.name, cwd=Path(target.name))

    def test_clean_crate_passes_and_a_socket_fails(self) -> None:
        self.assertEqual(self.gate(self.binary)[0], 0)
        self.write(FIXTURE + "/src/lib.rs", TCP_SOURCE)
        code, out = self.gate(self.binary)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"net:connect.*\n.*src/lib.rs:2:")

    def test_invalid_target_makes_the_analyzer_exit_2(self) -> None:
        bad = {**NET_GRANT, "target": "a b\n"}
        self.write(FIXTURE + "/required_capabilities.json", declaring("mosaic-fixture", capabilities=[bad]))
        self.record(capabilities=["net:connect:a b\n"])
        code, out = self.gate(self.binary)
        self.assertEqual(code, 1, out)
        self.assertIn("exit 2", out)
        self.assertIn("target", out)

    def test_missing_manifest(self) -> None:
        (self.root / FIXTURE / "required_capabilities.json").unlink()
        code, out = self.gate(self.binary)
        self.assertEqual(code, 1, out)
        self.assertIn("is missing", out)

    def counts(self, crate_dir: str) -> dict:
        _, out = self.gate(self.binary, command="inventory")
        return json.loads(out)[crate_dir]["findings"]

    def assert_base_rejects(self, message: str) -> None:
        """The tree agrees with its own data, and only ``--base-ref`` objects."""

        code, out = self.gate(self.binary)
        self.assertEqual(code, 0, out)
        code, out = self.gate(self.binary, "--base-ref", "HEAD")
        self.assertEqual(code, 1, out)
        self.assertIn(message, out)

    def test_stale_entry_and_unlisted_crate(self) -> None:
        self.record(findings={NET: 1})
        code, out = self.gate(self.binary)
        self.assertEqual(code, 1)
        self.assertIn("shrink-only", out)
        self.record()
        self.add_crate("mosaic-second")
        _, out = self.gate(self.binary)
        self.assertIn("mosaic-second: in the Mosaic set but has no", out)

    def test_only_the_asked_for_crate_is_checked(self) -> None:
        other = self.add_crate("mosaic-other", TCP_SOURCE)  # unrecorded: would fail
        self.record(other)
        code, out = self.gate(self.binary, "--crate", FIXTURE)
        self.assertEqual(code, 0, out)
        self.assertIn("(1 crates", out)
        self.assertEqual(self.gate(self.binary, "--crate", other)[0], 1)

    def test_growth_in_an_existing_crate(self) -> None:
        self.commit()
        self.write(FIXTURE + "/src/lib.rs", TCP_SOURCE)
        self.record(findings=self.counts(FIXTURE))
        self.assert_base_rejects("grew from 0")
        self.assertEqual(self.gate(self.binary, "--crate", FIXTURE, "--base-ref", "HEAD")[0], 1)

    def test_a_new_crate_born_with_findings(self) -> None:
        self.commit()
        born = self.add_crate("mosaic-born", TCP_SOURCE)
        self.record(born)
        self.record(born, self.counts(born))
        code, out = self.gate(self.binary, "--crate", born, "--base-ref", "HEAD")
        self.assertEqual(code, 1, out)
        self.assertIn("starts at zero", out)

    def move(self, source: str, name: str, findings: dict) -> str:
        """Copy ``source`` to a new crate that says it was moved from there."""

        moved = self.add_crate(name, TCP_SOURCE)
        self.record(moved, findings, moved_from=source)
        if (self.root / source).exists():
            self.git("rm", "-r", "-q", source, f"{policy.DATA_DIR}/{policy.data_file_of(source)}")
        return moved

    def test_a_crate_moves_with_its_findings(self) -> None:
        self.write(FIXTURE + "/src/lib.rs", TCP_SOURCE)
        found = self.counts(FIXTURE)
        self.record(findings=found)
        self.commit()
        moved = self.move(FIXTURE, "mosaic-renamed", found)
        for extra in (("--crate", moved), ()):
            code, out = self.gate(self.binary, *extra, "--base-ref", "HEAD")
            self.assertEqual(code, 0, out)
        self.record(moved, found)  # without moved_from it is a new crate
        self.assertIn("starts at zero", self.gate(self.binary, "--crate", moved, "--base-ref", "HEAD")[1])

    def test_reconciliation_catches_drift_that_each_change_passed(self) -> None:
        """Two branches each move the same crate; together they double it."""

        self.write(FIXTURE + "/src/lib.rs", TCP_SOURCE)
        found = self.counts(FIXTURE)
        self.record(findings=found)
        self.commit()
        self.git("branch", "-M", "main")
        for branch, name in (("one", "mosaic-one"), ("two", "mosaic-two")):
            self.git("checkout", "-q", "-b", branch, "main")
            moved = self.move(FIXTURE, name, found)
            self.commit()
            code, out = self.gate(self.binary, "--crate", moved, "--base-ref", "main")
            self.assertEqual(code, 0, out)
        self.git("checkout", "-q", "main")
        # Land both, as resolving their rename conflict by keeping both would.
        self.git("merge", "-q", "--no-ff", "one")
        second = R + "mosaic-two"
        self.git("checkout", "two", "--", second, f"{policy.DATA_DIR}/{policy.data_file_of(second)}")
        self.commit()
        code, out = self.gate(self.binary, "--reconcile")
        self.assertEqual(code, 1, out)
        self.assertIn("grew from 1 to 2 since an earlier commit", out)
        self.assertIn("and so does", out)

        # Without the claim, the totals alone still catch it.
        self.record(R + "mosaic-two", found)
        _, out = self.gate(self.binary, "--reconcile")
        self.assertIn("grew from 1 to 2", out)

        # Fixed forward, it is green again.
        self.write(R + "mosaic-two/src/lib.rs", CLEAN_SOURCE)
        self.record(R + "mosaic-two")
        code, out = self.gate(self.binary, "--reconcile")
        self.assertEqual(code, 0, out)

    def test_reconciliation_finds_orphan_and_missing_data(self) -> None:
        self.record(R + "gone")
        unrecorded = self.add_crate("mosaic-new")
        self.commit()
        _, out = self.gate(self.binary, "--reconcile")
        self.assertIn(f"{R}gone: has a data file but is not", out)
        self.assertIn(f"{unrecorded}: in the Mosaic set but has no", out)

    def test_reconciliation_in_a_blobless_clone(self) -> None:
        self.record(findings={FS: 2})
        self.commit()
        self.record(findings={FS: 1})
        self.commit()
        self.git("config", "uploadpack.allowFilter", "true")
        with tempfile.TemporaryDirectory() as scratch:
            clone = Path(scratch) / "clone"
            subprocess.run(
                ["git", "clone", "-q", "--filter=blob:none", f"file://{self.root}", str(clone)],
                check=True, capture_output=True, timeout=60,
            )
            history = policy.history_totals(clone)
            shallow = Path(scratch) / "shallow"
            subprocess.run(
                ["git", "clone", "-q", "--depth=1", f"file://{self.root}", str(shallow)],
                check=True, capture_output=True, timeout=60,
            )
            with self.assertRaisesRegex(policy.PolicyError, "shallow"):
                policy.history_totals(shallow)
        self.assertEqual([t[FS] for t in history], [1, 2])
        self.assertEqual(policy.lowest_totals(history), {FS: 1})

    def test_a_new_exclusion(self) -> None:
        self.commit()
        hidden = self.add_crate("mos-hidden", TCP_SOURCE)
        self.write(f"{policy.DATA_DIR}/exclusions.json", json.dumps({hidden: "not ours"}))
        self.assert_base_rejects("a new exclusion")

    def test_a_declaration_cannot_silence_a_finding_unseen(self) -> None:
        self.commit()
        self.write(FIXTURE + "/src/lib.rs", TCP_SOURCE)
        granted = declaring("mosaic-fixture", capabilities=[NET_GRANT])
        self.write(FIXTURE + "/required_capabilities.json", granted)
        for extra in ((), ("--base-ref", "HEAD")):
            code, out = self.gate(self.binary, *extra)
            self.assertEqual(code, 1, out)
            self.assertIn("declares capability 'net:connect:*'", out)
        self.record(capabilities=["net:connect:*"])  # now the data diff shows it
        self.assertEqual(self.gate(self.binary, "--base-ref", "HEAD")[0], 0)

    def test_a_crafted_file_name_is_refused(self) -> None:
        self.write(FIXTURE + "/src/a.rs:1:1 ('x').rs", "")
        code, out = self.gate(self.binary)
        self.assertEqual(code, 1, out)
        self.assertIn("unsafe characters", out)

    def test_base_without_data_is_not_a_comparison(self) -> None:
        self.git("rm", "-r", "-q", "--cached", policy.DATA_DIR)
        self.git("commit", "-qm", "before the gate")
        self.assertEqual(self.gate(self.binary, "--base-ref", "HEAD")[0], 0)


class TheRepository(unittest.TestCase):
    """The committed data files agree with the committed tree."""

    def test_the_build_time_tools_are_exactly_these(self) -> None:
        # Growing this list takes crates out of the gate: say so here too.
        self.assertEqual(list(policy.BUILD_TOOLS), [R + "mosaic-warrant-gate"])
        self.assertLessEqual(set(policy.BUILD_TOOLS), set(policy.load_manifests(REPO)))

    def test_set_manifests_and_declarations(self) -> None:
        data = policy.read_data(REPO)
        listed, _ = policy.crate_set(policy.load_manifests(REPO), set(data.excluded))
        self.assertEqual(listed, sorted(data.crates))
        for name in listed:
            text = policy.read_manifest_file(REPO, name)
            self.assertIsNotNone(text, name)
            self.assertEqual(policy.parse_declarations(name, text), data.crates[name].declared, name)
            self.assertEqual(policy.odd_source_paths(REPO, name), [], name)


class ExternContextTests(unittest.TestCase):
    def resolved_metadata(self, root: Path) -> dict:
        crate = root / (R + "owner")
        dependency = root / (R + "dependency")
        return {
            "workspace_root": str(crate),
            "packages": [
                {
                    "id": "owner", "source": None, "manifest_path": str(crate / "Cargo.toml"), "edition": "2021",
                    "targets": [{"kind": ["lib"], "crate_types": ["lib"], "edition": "2021", "name": "owner", "test": True,
                                 "src_path": str(crate / "src/lib.rs")}],
                },
                {"id": "dep", "source": None, "manifest_path": str(dependency / "Cargo.toml")},
            ],
            "resolve": {"root": "owner", "nodes": [
                {"id": "owner", "dependencies": ["dep"], "deps": [
                    {"name": "effective_library_name", "pkg": "dep", "dep_kinds": [
                        {"kind": None, "target": None}, {"kind": "dev", "target": "cfg(windows)"},
                    ]},
                ]},
                {"id": "dep", "dependencies": [], "deps": []},
            ]},
        }

    def test_cargo_effective_extern_names_and_target_are_bound(self) -> None:
        root = Path("/repo")
        target = policy.resolved_extern_target(root, R + "owner", self.resolved_metadata(root))
        self.assertEqual(target.extern_names, ("effective_library_name",))
        self.assertEqual(target.extern_bindings, (("effective_library_name", None, None),
                                                  ("effective_library_name", "dev", "cfg(windows)")))
        self.assertEqual(target.source, R + "owner/src/lib.rs")
        self.assertEqual(target.workspace, R + "owner")
        self.assertEqual(target.local_manifests, (R + "dependency/Cargo.toml", R + "owner/Cargo.toml"))

    def test_absent_partial_or_duplicate_resolution_is_refused(self) -> None:
        root = Path("/repo")
        for kind in ("absent", "partial", "duplicate"):
            with self.subTest(kind=kind):
                metadata = self.resolved_metadata(root)
                if kind == "absent":
                    metadata["resolve"] = None
                elif kind == "partial":
                    metadata["resolve"]["nodes"][0]["deps"] = []
                else:
                    metadata["resolve"]["nodes"].append(metadata["resolve"]["nodes"][0])
                with self.assertRaises(policy.PolicyError):
                    policy.resolved_extern_target(root, R + "owner", metadata)

    def test_external_paths_and_nonlibrary_targets_are_refused(self) -> None:
        root = Path("/repo")
        metadata = self.resolved_metadata(root)
        metadata["packages"][1]["manifest_path"] = "/elsewhere/Cargo.toml"
        with self.assertRaisesRegex(policy.PolicyError, "outside the checkout"):
            policy.resolved_extern_target(root, R + "owner", metadata)
        metadata = self.resolved_metadata(root)
        metadata["packages"][0]["targets"].append({"kind": ["custom-build"]})
        with self.assertRaisesRegex(policy.PolicyError, "one ordinary library"):
            policy.resolved_extern_target(root, R + "owner", metadata)

    def integration_target(self, root: Path) -> dict:
        return {"kind": ["test"], "crate_types": ["bin"], "edition": "2021", "name": "integration",
                "test": True, "doctest": False, "src_path": str(root / R / "owner/tests/integration.rs")}

    def test_integration_targets_do_not_replace_the_named_library(self) -> None:
        root = Path("/repo")
        entry, metadata = self.dependent_metadata(root)
        metadata["packages"][0]["targets"].insert(0, self.integration_target(root))
        target = policy.resolved_extern_target(root, R + "owner", metadata, entry=entry, native_metadata=metadata)
        self.assertEqual(target.source, R + "owner/src/lib.rs")
        self.assertEqual(target.library_name, "owner")
        self.assertEqual(target.auxiliary_tests, (R + "owner/tests/integration.rs",))
        self.assertEqual(target.extern_names, ("effective_library_name",))
        native = deepcopy(metadata)
        native["packages"][0]["targets"].pop(0)
        with self.assertRaisesRegex(policy.PolicyError, "native normal dependency graph"):
            policy.resolved_extern_target(root, R + "owner", metadata, entry=entry, native_metadata=native)

    def test_additional_targets_must_be_distinct_conventional_integration_tests(self) -> None:
        root = Path("/repo")
        test = self.integration_target(root)
        for changes in (
            {"kind": ["lib"], "crate_types": ["lib"]},
            {"kind": ["proc-macro"], "crate_types": ["proc-macro"]},
            {"kind": ["custom-build"]},
            {"kind": ["example"]},
            {"kind": ["bin"]},
            {"crate_types": ["lib"]},
            {"test": False},
            {"doctest": True},
            {"edition": "2018"},
            {"name": "owner"},
            {"src_path": str(root / R / "owner/src/lib.rs")},
            {"src_path": str(root / R / "owner/tests/subfolder/integration.rs")},
        ):
            with self.subTest(changes=changes):
                metadata = self.resolved_metadata(root)
                metadata["packages"][0]["targets"].append({**test, **changes})
                with self.assertRaises(policy.PolicyError):
                    policy.resolved_extern_target(root, R + "owner", metadata)
        metadata = self.resolved_metadata(root)
        metadata["packages"][0]["targets"].extend((test, deepcopy(test)))
        with self.assertRaisesRegex(policy.PolicyError, "distinct conventional"):
            policy.resolved_extern_target(root, R + "owner", metadata)

    def test_std_alias_is_preserved_as_an_external_binding(self) -> None:
        root = Path("/repo")
        metadata = self.resolved_metadata(root)
        metadata["resolve"]["nodes"][0]["deps"][0]["name"] = "std"
        target = policy.resolved_extern_target(root, R + "owner", metadata)
        self.assertEqual(target.extern_names, ("std",))

    def dependent_metadata(self, root: Path) -> tuple[str, dict]:
        entry = "code/programs/rust/example"
        metadata = self.resolved_metadata(root)
        metadata["workspace_root"] = str(root / entry)
        metadata["resolve"]["root"] = "program"
        metadata["packages"][0]["name"] = "repeated_display_name"
        metadata["packages"].extend([
            {"id": "program", "source": None, "manifest_path": str(root / entry / "Cargo.toml")},
            {"id": "another_library", "name": "repeated_display_name", "source": None,
             "manifest_path": str(root / R / "different/Cargo.toml")},
        ])
        metadata["resolve"]["nodes"].extend([
            {"id": "program", "dependencies": ["owner"], "deps": [
                {"pkg": "owner", "name": "selected_library", "dep_kinds": [{"kind": None, "target": None}]},
            ]},
            {"id": "another_library", "dependencies": [], "deps": []},
        ])
        return entry, metadata

    def test_dependent_selects_the_bound_manifest_instead_of_the_root_or_display_name(self) -> None:
        root = Path("/repo")
        entry, complete = self.dependent_metadata(root)
        native = deepcopy(complete)
        native["resolve"]["nodes"][0]["deps"][0]["dep_kinds"].pop()
        target = policy.resolved_extern_target(root, R + "owner", complete, entry=entry, native_metadata=native)
        self.assertEqual(target.manifest, R + "owner/Cargo.toml")
        self.assertEqual(target.workspace, entry)
        self.assertEqual(target.library_name, "owner")
        self.assertEqual(target.extern_bindings, (("effective_library_name", None, None),
                                                  ("effective_library_name", "dev", "cfg(windows)")))

    def test_dependent_refuses_duplicate_manifest_identity(self) -> None:
        root = Path("/repo")
        entry, complete = self.dependent_metadata(root)
        complete["packages"][-1]["manifest_path"] = complete["packages"][0]["manifest_path"]
        with self.assertRaisesRegex(policy.PolicyError, "one exact named library manifest"):
            policy.resolved_extern_target(root, R + "owner", complete, entry=entry, native_metadata=complete)

    def test_dependent_requires_native_normal_reach_and_matching_target(self) -> None:
        root = Path("/repo")
        entry, complete = self.dependent_metadata(root)
        for mismatch in ("missing native edge", "only dev edge", "different target", "additional extern binding"):
            with self.subTest(mismatch=mismatch), self.assertRaises(policy.PolicyError):
                native = deepcopy(complete)
                if mismatch == "missing native edge":
                    native["resolve"]["nodes"][-2].update(deps=[], dependencies=[])
                elif mismatch == "only dev edge":
                    native["resolve"]["nodes"][-2]["deps"][0]["dep_kinds"][0]["kind"] = "dev"
                elif mismatch == "different target":
                    native["packages"][0]["targets"][0]["name"] = "different"
                else:
                    native["resolve"]["nodes"][0]["deps"][0]["name"] = "additional"
                policy.resolved_extern_target(root, R + "owner", complete, entry=entry, native_metadata=native)
        with self.assertRaisesRegex(policy.PolicyError, "requires complete and native Cargo resolutions"):
            policy.resolved_extern_target(root, R + "owner", complete, entry=entry)

    def test_compiler_overrides_are_refused(self) -> None:
        for key in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
                    "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS"):
            with self.subTest(key=key), self.assertRaisesRegex(policy.PolicyError, key):
                policy._check_extern_environment({key: "unreviewed"})
        policy._check_extern_environment({"RUSTFLAGS": "", "CARGO_HOME": "/protected/cache"})

    def test_unchecked_environment_configuration_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            root = parent / "checkout"
            cargo_home = parent / "cache"
            root.mkdir()
            cargo_home.mkdir()
            (parent / ".cargo").mkdir()
            config = parent / ".cargo/config.toml"
            config.write_text("# a configuration outside the repository\n")
            with self.assertRaisesRegex(policy.PolicyError, "unverified Cargo configuration"):
                policy._extern_configs(root, root, cargo_home)
            config.unlink()
            (cargo_home / "config.toml").write_text("# an unreviewed cache configuration\n")
            with self.assertRaisesRegex(policy.PolicyError, "unverified Cargo home input"):
                policy._extern_configs(root, root, cargo_home)



if __name__ == "__main__":
    unittest.main()
