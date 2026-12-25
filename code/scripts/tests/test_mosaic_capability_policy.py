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
from pathlib import Path
from typing import ClassVar

REPO = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO / "code" / "scripts"))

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
    return policy.Baseline(sorted(crates), excluded or {}, findings or {})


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


class DataFile(unittest.TestCase):
    GOOD: ClassVar[dict] = {"schema_version": 1, "_comment": "c", "crates": ["a", "b"], "excluded": {"e": "why"},
            "findings": {"a": {FS: 2, "CAP003:$..::..": 1}}}

    def test_good(self) -> None:
        self.assertEqual(policy.parse_baseline(json.dumps(self.GOOD)).findings["a"][FS], 2)

    def test_every_typo_is_rejected(self) -> None:
        def with_(**changes: object) -> str:
            return json.dumps({**self.GOOD, **changes})

        bad = [
            "", "[]", "{", "null", '{"crates": []}', "[" * 100000,
            with_(extra=1), with_(schema_version=2), with_(schema_version=True), with_(schema_version="1"),
            with_(crates="a"), with_(crates=[1]), with_(crates=["b", "a"]), with_(crates=["a", "a"]),
            with_(excluded=[]), with_(excluded={"e": " "}), with_(findings=[]),
            with_(findings={"z": {FS: 1}}), with_(findings={"a": {}}), with_(findings={"a": 1}),
            with_(findings={"a": {"CAP01:fs:read:*": 1}}), with_(findings={"a": {"CAP001:fs:read": 1}}),
            with_(findings={"a": {FS: 0}}), with_(findings={"a": {FS: -1}}), with_(findings={"a": {FS: True}}),
            with_(findings={"a": {FS: 1.0}}),
            json.dumps(self.GOOD).replace('"findings":', '"excluded": {}, "findings":'),
        ]
        for text in bad:
            with self.subTest(text[:80]), self.assertRaises(policy.PolicyError):
                policy.parse_baseline(text)


class Verdict(unittest.TestCase):
    A = R + "mosaic-a"

    def judge(self, run: tuple[int, str], recorded: int, *, manifest: bool = True) -> list[str]:
        entry = {self.A: {FS: recorded}} if recorded else {}
        errors, _ = policy.evaluate(
            {self.A: crate("mosaic-a")}, baseline([self.A], entry), lambda _: manifest, lambda _: run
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
                baseline(names, {c: v for c, v in entries.items() if v}),
                lambda _: True,
                lambda c, table=measured: report([k for k, n in table[c].items() for _ in range(n)]),
            )
            wrong = [(c, k) for c in names for k in kinds if measured[c][k] != recorded[c][k]]
            with self.subTest(case=case):
                self.assertEqual(len(errors), len(wrong), errors)

    def test_the_list_must_match_the_computed_set(self) -> None:
        manifests = {self.A: crate("mosaic-a")}
        missing, _ = policy.evaluate(manifests, baseline([]), lambda _: True, lambda _: report([]))
        self.assertIn("add it", missing[0])
        extra, _ = policy.evaluate(manifests, baseline([self.A, "gone"]), lambda _: True, lambda _: report([]))
        self.assertIn("remove it", extra[0])

    def test_a_new_crate_with_findings_and_no_entry_fails(self) -> None:
        manifests = {self.A: crate("mosaic-a"), R + "mosaic-new": crate("mosaic-new")}
        errors, _ = policy.evaluate(
            manifests, baseline([self.A]), lambda _: True,
            lambda c: report([FS] if c.endswith("new") else []),
        )
        self.assertEqual(len(errors), 2, errors)  # not listed, and unrecorded finding

    def test_a_failing_analyzer_fails_and_the_rest_are_still_judged(self) -> None:
        def analyze(name: str) -> tuple[int, str]:
            if name.endswith("-a"):
                raise policy.PolicyError("timed out")
            return report([FS])

        names = [self.A, R + "mosaic-b"]
        errors, measured = policy.evaluate(
            {c: crate(c.removeprefix(R)) for c in names}, baseline(names), lambda _: True, analyze
        )
        self.assertEqual(len(errors), 2, errors)
        self.assertEqual(list(measured), [R + "mosaic-b"])

    def test_harness_crates_need_no_manifest_and_allow_no_finding(self) -> None:
        harness = "code/programs/mosaic/app"
        manifests = {harness: crate("app")}
        clean, _ = policy.evaluate(manifests, baseline([]), lambda _: False, lambda _: report([]))
        self.assertEqual(clean, [])
        dirty, _ = policy.evaluate(manifests, baseline([]), lambda _: False, lambda _: report([NET]))
        self.assertIn("harness", dirty[0])


class BaseRef(unittest.TestCase):
    def test_growth_is_judged_only_for_crates_that_existed(self) -> None:
        old = baseline(["a"], {"a": {FS: 1}})
        new = baseline(["a", "b"], {"a": {FS: 2, NET: 1}, "b": {FS: 1}}, {"x": "why"})
        self.assertEqual(len(policy.compare_base(new, old, lambda c: c != "b")), 3)
        self.assertEqual(len(policy.compare_base(new, old, lambda _: True)), 4)
        self.assertEqual(policy.compare_base(old, new, lambda _: True), [])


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
            self.run_python("print('x' * 100)", limit=10)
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


MANIFEST = {"version": 1, "package": "rust/mosaic-fixture", "capabilities": [],
            "justification": "A pure fixture crate with no capability."}
CLEAN_SOURCE = "pub fn add(a: u8, b: u8) -> u8 { a.wrapping_add(b) }\n"
TCP_SOURCE = CLEAN_SOURCE + 'pub fn dial() { let _ = std::net::TcpStream::connect("example.com:80"); }\n'
FIXTURE = R + "mosaic-fixture"


class Repository(unittest.TestCase):
    """A throwaway git repository holding one Mosaic crate and its baseline."""

    def setUp(self) -> None:
        holder = tempfile.TemporaryDirectory()
        self.addCleanup(holder.cleanup)
        self.root = Path(holder.name)
        self.git("init", "-q")
        self.write(FIXTURE + "/Cargo.toml", '[package]\nname = "mosaic-fixture"\nversion = "0.1.0"\nedition = "2021"\n')
        self.write(FIXTURE + "/src/lib.rs", CLEAN_SOURCE)
        self.write(FIXTURE + "/required_capabilities.json", json.dumps(MANIFEST))
        self.record({})

    def git(self, *args: str) -> None:
        subprocess.run(
            ["git", "-C", str(self.root), "-c", "user.name=t", "-c", "user.email=t@example.invalid",
             "-c", "commit.gpgsign=false", *args], check=True, capture_output=True,
        )

    def write(self, name: str, text: str) -> None:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        self.git("add", name)

    def record(self, findings: dict, crates: list[str] | None = None) -> None:
        self.write(policy.DATA_FILE, json.dumps({
            "schema_version": 1, "_comment": "test", "crates": crates or [FIXTURE], "excluded": {},
            "findings": findings,
        }))

    def gate(self, analyzer: Path, *extra: str, command: str = "check") -> tuple[int, str]:
        sink = io.StringIO()
        with redirect_stdout(sink), redirect_stderr(sink):
            code = policy.main([command, "--root", str(self.root), "--analyzer", str(analyzer), *extra])
        return code, sink.getvalue()


class MisbehavingAnalyzer(Repository):
    """End to end through ``main`` with analyzers that do not work."""

    def fake(self, body: str) -> Path:
        return executable(self.root / "analyzer", body)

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
        self.write(policy.DATA_FILE, "{oops")
        code, out = self.gate(self.fake("pass"))
        self.assertEqual(code, 2, out)
        self.assertIn("not valid JSON", out)

    def test_malformed_cargo_toml(self) -> None:
        self.write(FIXTURE + "/Cargo.toml", "[package\n")
        self.assertEqual(self.gate(self.fake("pass"))[0], 2)

    def test_bad_base_ref(self) -> None:
        passing = self.fake(f"print({PASS_HEAD!r}); print({SUMMARY!r})")
        for ref in ("no-such-ref", "--all"):
            code, out = self.gate(passing, f"--base-ref={ref}")
            self.assertEqual(code, 2, out)

    def test_inventory_refuses_a_partial_answer(self) -> None:
        code, out = self.gate(self.fake("raise SystemExit(2)"), command="inventory")
        self.assertEqual(code, 1, out)
        self.assertIn("not measured", out)


class RealAnalyzer(Repository):
    """The analyzer built from this checkout: the gate's own negative controls."""

    binary: Path

    @classmethod
    def setUpClass(cls) -> None:
        target = tempfile.TemporaryDirectory()
        cls.addClassCleanup(target.cleanup)
        cls.binary = policy.build_analyzer(REPO, policy.cargo_command(REPO), target.name)

    def test_clean_crate_passes_and_a_socket_fails(self) -> None:
        self.assertEqual(self.gate(self.binary)[0], 0)
        self.write(FIXTURE + "/src/lib.rs", TCP_SOURCE)
        code, out = self.gate(self.binary)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"net:connect.*\n.*src/lib.rs:2:")

    def test_invalid_target_makes_the_analyzer_exit_2(self) -> None:
        bad = {**MANIFEST, "capabilities": [{"category": "net", "action": "connect", "target": "a b\n",
                                             "justification": "An invalid target."}]}
        self.write(FIXTURE + "/required_capabilities.json", json.dumps(bad))
        code, out = self.gate(self.binary)
        self.assertEqual(code, 1, out)
        self.assertIn("exit 2", out)
        self.assertIn("target", out)

    def test_missing_manifest(self) -> None:
        (self.root / FIXTURE / "required_capabilities.json").unlink()
        code, out = self.gate(self.binary)
        self.assertEqual(code, 1, out)
        self.assertIn("is missing", out)

    def test_stale_entry_new_crate_and_base_growth(self) -> None:
        self.record({FIXTURE: {NET: 1}})
        code, out = self.gate(self.binary)
        self.assertIn("shrink-only", out)
        self.assertEqual(code, 1)

        self.record({})
        self.git("commit", "-qm", "base")
        self.write(FIXTURE + "/src/lib.rs", TCP_SOURCE)
        code, out = self.gate(self.binary, command="inventory")
        counts = json.loads(out)
        self.record(counts)
        self.assertEqual(self.gate(self.binary)[0], 0)
        code, out = self.gate(self.binary, "--base-ref", "HEAD")
        self.assertEqual(code, 1, out)
        self.assertIn("grew from 0", out)

        self.write(R + "mosaic-second/Cargo.toml", '[package]\nname = "mosaic-second"\nversion = "0.1.0"\n')
        code, out = self.gate(self.binary)
        self.assertIn("mosaic-second: in the Mosaic set but not in 'crates'", out)


class TheRepository(unittest.TestCase):
    """The committed data file agrees with the committed tree."""

    def test_list_and_manifests(self) -> None:
        data = policy.parse_baseline(policy.read_text(REPO / policy.DATA_FILE))
        listed, _ = policy.crate_set(policy.load_manifests(REPO), set(data.excluded))
        self.assertEqual(listed, data.crates)
        for name in listed:
            self.assertTrue((REPO / name / "required_capabilities.json").is_file(), name)


if __name__ == "__main__":
    unittest.main()
