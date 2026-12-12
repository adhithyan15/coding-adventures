"""Tests for the silent-skip policy gate (CI-S15).

Each detector has a positive fixture (must be caught) and a negative fixture
(must not be).  The GE-225 shape from #4915 is the negative control for the
whole gate: if it ever stops being caught, the gate is not doing its job.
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

import silent_skip_policy as policy

REPO_ROOT = SCRIPTS_DIR.parents[1]

# The shape that hid a broken BASIC -> GE-225 path for months (#4915).
GE225_OLD_PATTERN = '''
fn is_ge225_lowering_gap(msg: &str) -> bool {
    msg.contains("UnsupportedOp") || msg.contains("invalid operand")
}

#[test]
fn end_to_end_basic_let_a_5_emits_ge225_bin_via_lang_aot() {
    match lang_aot::compile_file_to_ge225_bin(&src, &bin, Language::DartmouthBasic) {
        Ok(()) => {}
        Err(e) => {
            let msg = format!("{e}");
            if is_ge225_lowering_gap(&msg) {
                eprintln!("skipping: BASIC GE-225 lowering gap (expected): {msg}");
                return;
            }
            panic!("unexpected error: {e}");
        }
    }
}
'''

# The repaired shape from #21092: the gap is a table row that must keep failing.
GE225_NEW_PATTERN = '''
const EXPECTED_GE225_UNSUPPORTED: &[(&str, &str, &str)] = &[
    ("brainfuck", "+.", "alloc_bytes"),
];

#[test]
fn unsupported_programs_fail_with_the_named_error() {
    for (name, source, fragment) in EXPECTED_GE225_UNSUPPORTED {
        let err = compile(source).expect_err(name);
        assert!(format!("{err}").contains(fragment), "{name}: {err}");
    }
}
'''


def scan(path: str, text: str, detector: str | None = None) -> list[policy.Finding]:
    found = policy.scan_text(path, text)
    return [f for f in found if detector is None or f.detector == detector]


class RustD1Tests(unittest.TestCase):
    def test_negative_control_old_ge225_pattern_is_caught(self) -> None:
        found = scan("code/packages/rust/lang-aot/tests/smoke.rs", GE225_OLD_PATTERN, "D1")
        enclosing = sorted(f.enclosing for f in found)
        self.assertIn("is_ge225_lowering_gap", enclosing)  # the classifier itself
        self.assertIn(
            "end_to_end_basic_let_a_5_emits_ge225_bin_via_lang_aot", enclosing
        )  # the print-and-return

    def test_repaired_expected_failure_table_is_clean(self) -> None:
        self.assertEqual(scan("code/packages/rust/lang-aot/tests/smoke.rs", GE225_NEW_PATTERN), [])

    def test_skip_print_in_match_arm_without_return_is_caught(self) -> None:
        text = '''
#[test]
fn cells() {
    match outcome {
        RunOutcome::Failed(msg) if msg.contains("UnsupportedFeature") => {
            eprintln!("skip {name}: refuses a constant assignment")
        }
        _ => {}
    }
}
'''
        self.assertEqual(len(scan("c/tests/x.rs", text, "D1")), 1)

    def test_known_bug_skip_print_with_comments_before_it_is_caught(self) -> None:
        text = '''
#[test]
fn oracle() {
    match case.known_bug {
        None => {}
        Some(reason) => {
            // KNOWN BUG: deliberately skipped.
            eprintln!(
                "{}: skipping compiled-side assertion (KNOWN BUG): {reason}",
                case.name
            );
        }
    }
}
'''
        self.assertEqual(len(scan("c/tests/oracle.rs", text, "D1")), 1)

    def test_missing_tool_skip_is_not_d1(self) -> None:
        text = '''
#[test]
fn needs_node() {
    let Ok(out) = Command::new("node").output() else {
        eprintln!("node not on PATH; skipping the runtime comparison");
        return;
    };
}
'''
        self.assertEqual(scan("c/tests/x.rs", text), [])

    def test_platform_skip_is_not_d1(self) -> None:
        text = '''
#[test]
fn links() {
    if let Err(e) = std::os::unix::fs::symlink("a", "b") {
        eprintln!("cannot create a symlink here: {e}; skipping");
        return;
    }
}
'''
        self.assertEqual(scan("c/tests/x.rs", text), [])

    def test_summary_print_without_action_is_not_d1(self) -> None:
        text = '''
#[test]
fn matrix() {
    let failed = 0;
    println!("{ran} ran, {skipped} skipped, {failed} failed");
}
'''
        self.assertEqual(scan("c/tests/x.rs", text), [])

    def test_non_test_code_is_ignored(self) -> None:
        text = 'fn run() { if let Err(e) = go() { eprintln!("skipping: unsupported {e}"); return; } }\n'
        self.assertEqual(scan("c/src/lib.rs", text), [])

    def test_catalogue_gap_predicate_on_data_is_not_a_helper(self) -> None:
        text = "#[cfg(test)]\nmod t {}\nimpl Row { pub fn is_lineage_gap(&self) -> bool { true } }\n"
        self.assertEqual(scan("c/src/lib.rs", text), [])


class RustD2D3D4Tests(unittest.TestCase):
    def test_error_mapped_to_skipped_is_d2(self) -> None:
        text = '''
fn run_c(module: &Module) -> RunOutcome {
    let artifact = match compile(module) {
        Err(e) if matches!(e.kind, Kind::UnsupportedFeature) => {
            return RunOutcome::Skipped(format!("c backend does not yet accept: {}", e.message))
        }
        Err(e) => return RunOutcome::Failed(format!("{e:?}")),
        Ok(a) => a,
    };
}
'''
        found = scan("c/src/lib.rs", text, "D2")
        self.assertEqual([f.enclosing for f in found], ["run_c"])

    def test_missing_tool_and_pattern_and_variant_are_not_d2(self) -> None:
        text = '''
enum RunOutcome {
    Skipped(String),
}
fn probe() -> RunOutcome {
    match spawn() {
        Err(e) => RunOutcome::Skipped(format!("rustc unavailable: {e}")),
        Ok(_) => RunOutcome::Failed(String::new()),
    }
}
fn consume(o: RunOutcome) {
    match o {
        RunOutcome::Skipped(_) => {}
        _ => {}
    }
}
'''
        self.assertEqual(scan("c/src/lib.rs", text, "D2"), [])

    def test_known_bug_some_is_d3_and_none_is_not(self) -> None:
        text = '''
const CORPUS: &[Case] = &[
    Case { name: "ok", known_bug: None },
    Case {
        name: "negation",
        known_bug: Some(
            "display convention gap (really a bug)",
        ),
    },
];
// known_bug: Some("a comment is not a case")
'''
        found = scan("c/tests/oracle.rs", text, "D3")
        self.assertEqual([f.enclosing for f in found], ["negation"])

    def test_bare_ignore_is_d4_but_reasoned_ignore_is_not(self) -> None:
        text = '''
#[test]
#[ignore]
fn slow() {}

#[test]
#[ignore = "stress: run with --ignored"]
fn slow_with_reason() {}

#[test]
#[ignore = ""]
fn empty_reason() {}
'''
        found = scan("c/tests/x.rs", text, "D4")
        self.assertEqual(sorted(f.enclosing for f in found), ["empty_reason", "slow"])


class PythonTests(unittest.TestCase):
    def test_reasonless_skip_markers_are_d4(self) -> None:
        text = '''
import pytest, unittest

@pytest.mark.skip
def test_a(): ...

@pytest.mark.skip()
def test_b(): ...

@pytest.mark.skipif(sys.platform == "win32")
def test_c(): ...

@pytest.mark.skip(reason="parser has no slices yet")
def test_ok1(): ...

@pytest.mark.skipif(sys.platform == "win32", reason="posix only")
def test_ok2(): ...

@unittest.skipIf(os.name == "nt", "symlinks need privileges")
def test_ok3(): ...

@unittest.skipIf(os.name == "nt")
def test_d(): ...

def test_e():
    pytest.skip()
'''
        found = scan("p/tests/test_x.py", text, "D4")
        self.assertEqual(sorted(f.enclosing for f in found), ["test_a", "test_b", "test_c", "test_d", "test_e"])

    def test_skip_in_error_handler_is_d1_but_import_idiom_is_not(self) -> None:
        text = '''
def test_compile(self):
    try:
        compile_program(SOURCE)
    except CompileError as error:
        self.skipTest(f"compiler rejected the program: {error}")

def test_optional(self):
    try:
        import numpy
    except ImportError:
        pytest.skip("numpy not installed")

def test_symlink(self):
    try:
        os.symlink("a", "b")
    except OSError as error:
        self.skipTest(f"symlink creation unavailable: {error}")
'''
        found = scan("p/tests/test_x.py", text, "D1")
        self.assertEqual([f.enclosing for f in found], ["test_compile"])

    def test_expected_exception_idiom_is_clean(self) -> None:
        text = '''
def test_rejects(self):
    with pytest.raises(CompileError):
        compile_program(BAD)
    with self.assertRaises(ValueError):
        parse("")
'''
        self.assertEqual(scan("p/tests/test_x.py", text), [])


class GoAndJsTests(unittest.TestCase):
    def test_unconditional_go_skip_is_d4_but_guarded_skip_is_not(self) -> None:
        text = '''package x

func TestDisabled(t *testing.T) {
	// TODO later
	t.Skip("flaky")
}

func TestGuarded(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("posix only")
	}
	for _, d := range drives {
		_ = d
	}
	t.Skip("every drive letter is mapped")
}
'''
        found = scan("g/x_test.go", text, "D4")
        self.assertEqual([f.enclosing for f in found], ["TestDisabled"])

    def test_go_error_skip_blaming_code_is_d1_but_setup_is_not(self) -> None:
        text = '''package x

func TestCompile(t *testing.T) {
	out, err := compile(src)
	if err != nil {
		t.Skipf("compiler refused the program: %v", err)
	}
	_ = out
}

func TestSetup(t *testing.T) {
	err := os.Mkdir("a", 0o700)
	if err != nil {
		t.Skipf("cannot create directory: %v", err)
	}
}
'''
        found = scan("g/x_test.go", text, "D1")
        self.assertEqual([f.enclosing for f in found], ["TestCompile"])

    def test_committed_js_skip_only_and_x_variants_are_d4(self) -> None:
        text = '''
describe("suite", () => {
  it.skip("disabled", () => {});
  it.only("focused", () => {});
  xit("also disabled", () => {});
  it("fine", () => {});
  fit(inputs, targets, epochs) { return 1; }
  // it.skip("commented", () => {});
});
'''
        found = scan("ts/src/x.test.ts", text, "D4")
        self.assertEqual(len(found), 3)


class KeyTests(unittest.TestCase):
    def test_key_is_stable_across_line_shifts_and_reformatting(self) -> None:
        a = scan("c/tests/x.rs", GE225_OLD_PATTERN)
        shifted = "// a new header comment\n\n\n" + GE225_OLD_PATTERN
        b = scan("c/tests/x.rs", shifted)
        self.assertEqual({f.key for f in a}, {f.key for f in b})
        self.assertNotEqual([f.line for f in a], [f.line for f in b])
        reflowed = GE225_OLD_PATTERN.replace(
            'eprintln!("skipping: BASIC GE-225 lowering gap (expected): {msg}");',
            'eprintln!(\n                    "skipping: BASIC GE-225 lowering gap (expected): {msg}"\n                );',
        )
        self.assertEqual({f.key for f in a}, {f.key for f in scan("c/tests/x.rs", reflowed)})

    def test_changed_message_changes_the_key(self) -> None:
        a = scan("c/tests/x.rs", GE225_OLD_PATTERN, "D1")
        b = scan("c/tests/x.rs", GE225_OLD_PATTERN.replace("(expected)", "(known)"), "D1")
        self.assertNotEqual({f.key for f in a}, {f.key for f in b})

    def test_identical_statements_in_one_function_get_ordinals(self) -> None:
        text = '''
#[test]
fn twice() {
    #[ignore]
    fn inner() {}
    #[ignore]
    fn inner() {}
}
'''
        keys = [f.key for f in scan("c/tests/x.rs", text, "D4")]
        self.assertEqual(len(keys), 2)
        self.assertEqual(len(set(keys)), 2)
        self.assertTrue(keys[1].endswith("#2"))

    def test_policy_files_are_excluded_from_scanning(self) -> None:
        self.assertEqual(policy.scan_text("code/scripts/silent_skip_policy.py", "#[ignore]\n"), [])


def make_allowlist(entries: list[dict[str, str]], cap: int | None = None) -> dict[str, object]:
    return {
        "schema": 1,
        "category_caps": {
            "intrinsic-platform": 0,
            "missing-tool-with-floor": 0,
            "tracked-follow-up": len(entries) if cap is None else cap,
        },
        "entries": entries,
    }


def entry(key: str, **overrides: str) -> dict[str, str]:
    base = {
        "key": key,
        "category": "tracked-follow-up",
        "reason": "hides a lowering gap; remove with the expected-failure table",
        "reference": "unfiled",
    }
    base.update(overrides)
    return base


class AllowlistTests(unittest.TestCase):
    def finding_keys(self) -> list[str]:
        return [f.key for f in scan("c/tests/x.rs", GE225_OLD_PATTERN)]

    def evaluate(self, entries: list[dict[str, str]], base=None, cap=None) -> policy.Verdict:
        findings = scan("c/tests/x.rs", GE225_OLD_PATTERN)
        allow = policy.validate_allowlist(make_allowlist(entries, cap), "t")
        return policy.evaluate(findings, allow, base)

    def test_exact_match_passes(self) -> None:
        verdict = self.evaluate([entry(k) for k in self.finding_keys()])
        self.assertTrue(verdict.ok, verdict)

    def test_unlisted_finding_fails(self) -> None:
        verdict = self.evaluate([entry(k) for k in self.finding_keys()[1:]])
        self.assertEqual(len(verdict.unlisted), 1)
        self.assertFalse(verdict.ok)

    def test_stale_entry_fails(self) -> None:
        stale = "c/tests/x.rs::gone::D1::" + "0" * 12
        verdict = self.evaluate([entry(k) for k in self.finding_keys()] + [entry(stale)])
        self.assertEqual(verdict.stale, [stale])
        self.assertFalse(verdict.ok)

    def test_category_cap_exceeded_fails(self) -> None:
        verdict = self.evaluate([entry(k) for k in self.finding_keys()], cap=1)
        self.assertTrue(verdict.over_cap)

    def test_growth_against_base_fails_and_shrink_passes(self) -> None:
        keys = self.finding_keys()
        base = policy.validate_allowlist(make_allowlist([entry(keys[0])]), "base")
        grown = self.evaluate([entry(k) for k in keys], base=base)
        self.assertEqual(len(grown.growth), len(keys) - 1 + 1)  # one new entry + raised cap
        self.assertFalse(grown.ok)
        wide_base = policy.validate_allowlist(make_allowlist([entry(k) for k in keys]), "base")
        self.assertTrue(self.evaluate([entry(k) for k in keys], base=wide_base).ok)
        shrunk = policy.evaluate(
            scan("c/tests/x.rs", GE225_NEW_PATTERN),
            policy.validate_allowlist(make_allowlist([]), "t"),
            wide_base,
        )
        self.assertTrue(shrunk.ok)

    def test_raising_a_cap_alone_fails(self) -> None:
        base = policy.validate_allowlist(make_allowlist([], cap=0), "base")
        verdict = policy.evaluate(
            [], policy.validate_allowlist(make_allowlist([], cap=3), "t"), base
        )
        self.assertTrue(verdict.growth)

    def test_validation_rejects_bad_entries(self) -> None:
        key = "a.rs::f::D1::" + "a" * 12
        cases = [
            entry(key, reason="too short"),
            entry(key, category="whatever"),
            entry("not-a-key"),
            entry(key, reference=""),
        ]
        for bad in cases:
            with self.subTest(bad=bad), self.assertRaises(policy.PolicyError):
                policy.validate_allowlist(make_allowlist([bad]), "t")
        with self.assertRaises(policy.PolicyError):
            policy.validate_allowlist(make_allowlist([entry(key), entry(key)]), "t")

    def test_duplicate_json_keys_are_rejected(self) -> None:
        with self.assertRaises(policy.PolicyError):
            json.loads('{"a": 1, "a": 2}', object_pairs_hook=policy.unique_json_object)

    def test_failure_text_tells_the_author_what_to_do(self) -> None:
        verdict = self.evaluate([])
        text = policy.render_failure(verdict)
        self.assertIn("expected-failure table", text)
        self.assertIn("key:", text)


def git(root: Path, *args: str) -> None:
    subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *args],
        cwd=root, check=True, capture_output=True,
    )


class EndToEndTests(unittest.TestCase):
    """The CLI against a throwaway repository, including `--base-ref`."""

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        git(self.root, "init", "-q", "-b", "main")
        self.test_file = self.root / "pkg" / "tests" / "smoke.rs"
        self.test_file.parent.mkdir(parents=True)
        self.test_file.write_text(GE225_OLD_PATTERN, encoding="utf-8")
        self.allow_path = self.root / policy.DEFAULT_ALLOWLIST
        self.allow_path.parent.mkdir(parents=True)

    def write_allowlist(self, entries: list[dict[str, str]]) -> None:
        self.allow_path.write_text(json.dumps(make_allowlist(entries)), encoding="utf-8")

    def run_cli(self, *args: str) -> tuple[int, str]:
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = policy.main([*args, "--root", str(self.root)])
        return code, out.getvalue() + err.getvalue()

    def current_keys(self) -> list[str]:
        return [f.key for f in policy.scan_tree(self.root)]

    def test_tracked_symlink_is_an_error_not_a_skip(self) -> None:
        # A PR could commit `x_test.py -> /dev/zero` (hang) or point at a host
        # file (leak lines into the log).  The gate refuses instead of reading.
        link = self.root / "pkg" / "tests" / "link_test.py"
        link.symlink_to("/etc/hostname")
        git(self.root, "add", "-A")
        with self.assertRaisesRegex(policy.PolicyError, "not a regular file"):
            policy.scan_tree(self.root)

    def test_oversized_source_is_an_error_not_a_skip(self) -> None:
        git(self.root, "add", "-A")
        original = policy.MAX_SCANNED_BYTES
        policy.MAX_SCANNED_BYTES = 16
        self.addCleanup(setattr, policy, "MAX_SCANNED_BYTES", original)
        with self.assertRaisesRegex(policy.PolicyError, "scan limit"):
            policy.scan_tree(self.root)

    def test_base_ref_that_looks_like_an_option_is_refused(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "invalid silent-skip base ref"):
            policy.load_base_allowlist(self.root, "--output=/tmp/x", policy.DEFAULT_ALLOWLIST)

    def test_check_passes_fails_and_detects_staleness(self) -> None:
        git(self.root, "add", "-A")
        keys = self.current_keys()
        self.assertTrue(keys)
        self.write_allowlist([entry(k) for k in keys])
        self.assertEqual(self.run_cli("check")[0], 0)
        self.write_allowlist([])
        code, text = self.run_cli("check")
        self.assertEqual(code, 1)
        self.assertIn("New silent skips", text)
        self.write_allowlist([entry(k) for k in keys] + [entry("pkg/tests/smoke.rs::x::D1::" + "b" * 12)])
        code, text = self.run_cli("check")
        self.assertEqual(code, 1)
        self.assertIn("Stale", text)

    def test_base_ref_rejects_growth_but_accepts_first_introduction(self) -> None:
        git(self.root, "add", "-A")
        git(self.root, "commit", "-q", "-m", "before the gate")
        keys = self.current_keys()
        self.write_allowlist([entry(k) for k in keys])
        git(self.root, "add", "-A")
        # The base predates the gate entirely: nothing to compare against.
        self.assertEqual(self.run_cli("check", "--base-ref", "HEAD")[0], 0)
        git(self.root, "commit", "-q", "-m", "introduce gate")
        # Same allowlist as base: fine.
        self.assertEqual(self.run_cli("check", "--base-ref", "HEAD")[0], 0)
        # A new silent skip added together with its allowlist entry: rejected.
        self.test_file.write_text(
            GE225_OLD_PATTERN + "\n#[test]\n#[ignore]\nfn newly_ignored() {}\n",
            encoding="utf-8",
        )
        git(self.root, "add", "-A")
        self.write_allowlist([entry(k) for k in self.current_keys()])
        code, text = self.run_cli("check", "--base-ref", "HEAD")
        self.assertEqual(code, 1)
        self.assertIn("may only shrink", text)

    def test_unknown_base_ref_is_an_error(self) -> None:
        git(self.root, "add", "-A")
        self.write_allowlist([entry(k) for k in self.current_keys()])
        code, text = self.run_cli("check", "--base-ref", "no-such-ref")
        self.assertEqual(code, 1)
        self.assertIn("cannot resolve", text)

    def test_inventory_lists_keys(self) -> None:
        git(self.root, "add", "-A")
        code, text = self.run_cli("inventory")
        self.assertEqual(code, 0)
        self.assertEqual({row["key"] for row in json.loads(text)}, set(self.current_keys()))


class RepositoryTests(unittest.TestCase):
    def test_committed_allowlist_matches_the_tree(self) -> None:
        """The real repository passes its own gate (no `--base-ref`: no git history needed)."""

        allow = policy.load_allowlist(REPO_ROOT / policy.DEFAULT_ALLOWLIST)
        verdict = policy.evaluate(policy.scan_tree(REPO_ROOT), allow, None)
        self.assertTrue(verdict.ok, policy.render_failure(verdict))

    def test_ge225_lowering_gap_excuse_stays_gone(self) -> None:
        # #21092 deleted ``is_ge225_lowering_gap`` (the excuse that hid a real
        # BASIC->GE-225 regression for months).  No GE-225 smoke-test skip may
        # come back into the allowlist.
        allow = policy.load_allowlist(REPO_ROOT / policy.DEFAULT_ALLOWLIST)
        smoke = [
            k for k in allow.entries
            if "ge225" in k.lower() and k.startswith("code/packages/rust/lang-aot/tests/end_to_end_smoke.rs")
        ]
        self.assertEqual(smoke, [])


if __name__ == "__main__":
    unittest.main()
