#!/usr/bin/env python3
"""BVM27 2.2: the timed-slice tests must catch each known way the clock
accounting could be wrong.

The twin of ``check_board_vm_fast_mutants.py``, whose copying and failure
parsing it reuses. It copies the runtime into an owned scratch directory,
breaks one thing at a time by exact source text, and requires a named test to
fail each time. It never edits the checkout.

It fails closed: every anchor must occur exactly once, the unmutated copy must
pass first, and a compile error or a hang is not a catch. The source-hash test
is skipped, because it fails on any edit inside its markers and so would
"catch" a mutant no test of behaviour notices.

Left out as equivalent (each has a comment at its line in ``timed.rs``): the
``+ 1`` of the instruction clamp, saturation of ``slept_ms``, ``ip < len`` in
the wake test, and clearing ``stuck`` when an untimed run takes a cursor over.

Run: ``python3 code/scripts/check_board_vm_timed_mutants.py --check``
"""
from __future__ import annotations

import argparse
import sys
import tempfile
from pathlib import Path
import importlib.util
import subprocess

_spec = importlib.util.spec_from_file_location(
    "fast_mutants", Path(__file__).with_name("check_board_vm_fast_mutants.py"))
fast = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(fast)

T = "src/timed.rs"
L = "src/lib.rs"


def wrap(name: str, path: str, anchor: str) -> tuple[str, str, str, str]:
    """A wrapping operation made saturating: wrong only across the wrap."""
    assert "wrapping_" in anchor
    return name, path, anchor, anchor.replace("wrapping_", "saturating_")


SUM = "if slice.stuck.slept_ms > 2 * u32::from(slice.poll_ms()) {"
CLAMP = ".min((limits.stuck_clock_instructions - since).saturating_add(1));"
WALL = "wall_passed: now.wrapping_sub(slice.start_ms) >= slice.limits.wall_ms,"
RESET = ("                slept_ms: 0,\n                count_at: count,\n"
         "            };\n        }\n    }")

# (name, file, anchor, replacement)
MUTANTS: list[tuple[str, str, str, str]] = [
    # The clock's wrap, and the instruction counter's.
    wrap("owed-elapsed-wrap", T, "let elapsed = t.wrapping_sub(owed.start_ms);"),
    wrap("owed-done-wrap", T,
         "if t.wrapping_sub(owed.start_ms) < u32::from(owed.duration_ms) {"),
    wrap("woke-wall-wrap", T, "t.wrapping_sub(now) >= limits.wall_ms"),
    wrap("call-owed-wrap", T,
         "if now.wrapping_sub(start_ms) < u32::from(duration_ms) {"),
    wrap("call-wall-wrap", T, WALL),
    wrap("leave-wrap", T,
         "let elapsed = self.hal.now_ms().wrapping_sub(owed.start_ms);"),
    wrap("since-wrap", T,
         "Some(slice) => count.wrapping_sub(slice.stuck.count_at),"),
    wrap("exact-wrap", T, "let count = self.counter.wrapping_add(executed);"),
    wrap("counter-wrap", L,
         "self.counter = self.counter.wrapping_add(meter.add_executed_to(0));"),
    # The stopped clock: the sleep sum.
    ("sum-off", T, SUM, "if slice.stuck.slept_ms > u32::MAX - 1 {"),
    ("sum-ge", T, SUM, SUM.replace(">", ">=")),
    ("sum-1x", T, SUM, SUM.replace("2 *", "1 *")),
    ("sum-3x", T, SUM, SUM.replace("2 *", "3 *")),
    ("sum-counts-moving-sleeps", T, "if before == Some(now) {",
     "if true || before == Some(now) {"),
    ("sum-not-reset", T, RESET,
     RESET.replace("slept_ms: 0", "slept_ms: self.stuck.slept_ms")),
    ("count-not-reset", T, RESET,
     RESET.replace("count_at: count", "count_at: self.stuck.count_at")),
    # The stopped clock: the instruction count.
    ("since-off", T, "if since > limits.stuck_clock_instructions {",
     "if false {"),
    ("since-ge", T, "if since > limits.stuck_clock_instructions {",
     "if since >= limits.stuck_clock_instructions {"),
    ("clamp-off", T, CLAMP, ".min(u32::MAX);"),
    ("clamp-plus2", T, CLAMP, CLAMP.replace("saturating_add(1)", "saturating_add(2)")),
    ("clamp-wraps", T, CLAMP, CLAMP.replace("saturating_add(1)", "wrapping_add(1)")),
    ("count-not-exact", T, "let count = self.counter.wrapping_add(executed);",
     "let count = self.counter;\n        let _ = executed;"),
    ("since-test-while-owed", T,
     "                return Ok(self.paused(cursor));\n            }\n"
     "            if let Some(slice) = self.active.as_mut() {\n"
     "                slice.owed = None;",
     "                if count.wrapping_sub(self.active.unwrap().stuck.count_at)\n"
     "                    > limits.stuck_clock_instructions\n                {\n"
     "                    return Err(RuntimeError { ip: cursor.ip, kind: RuntimeErrorKind::ClockStuck });\n"
     "                }\n"
     "                return Ok(self.paused(cursor));\n            }\n"
     "            if let Some(slice) = self.active.as_mut() {\n"
     "                slice.owed = None;"),
    ("entry-clock-unseen", T,
     "        slice.saw(now, count);\n        self.active = Some(slice);",
     "        self.active = Some(slice);"),
    ("entry-resets-count", T,
     "        slice.saw(now, count);\n        self.active = Some(slice);",
     "        slice.saw(now, count);\n        slice.stuck.count_at = count;\n"
     "        self.active = Some(slice);"),
    ("entry-error-ip", T,
     "                ip: cursor.ip,\n                kind: RuntimeErrorKind::ClockStuck,",
     "                ip: 0,\n                kind: RuntimeErrorKind::ClockStuck,"),
    ("program-now-unseen", T,
     "slice.saw(now, count);\n                    }",
     "let _ = now;\n                    }"),
    ("stuck-not-kept", T, "stuck: Some(slice.stuck),", "stuck: None,"),
    # Owed sleeps.
    ("start-is-slice-start", T, "let start_ms = self.read_clock(count);",
     "let start_ms = {\n            self.read_clock(count);\n            slice.start_ms\n        };"),
    ("quantum-is-whole", T,
     "let quantum = u32::from(slice.poll_ms()).min(left) as u16;",
     "let quantum = slice.poll_ms();\n            let _ = left;"),
    ("split-le", T, "if duration_ms <= slice.poll_ms() {", "if true {"),
    ("split-lt", T, "if duration_ms <= slice.poll_ms() {",
     "if duration_ms < slice.poll_ms() {"),
    ("owed-never-checked", T,
     "if t.wrapping_sub(owed.start_ms) < u32::from(owed.duration_ms) {",
     "if false {"),
    ("owed-does-not-pause", T, "AfterCall::SleepOwed => true,",
     "AfterCall::SleepOwed => code_remains,"),
    ("owed-not-kept", T,
     "owed: slice.owed,\n            };\n        }\n        self.finish",
     "owed: None,\n            };\n        }\n        self.finish"),
    ("sleep-error-ip", T, "t = self.hal_sleep(quantum, count, owed.ip)?;",
     "t = self.hal_sleep(quantum, count, cursor.ip)?;"),
    # The wall limit.
    ("wall-off", T, WALL, "wall_passed: false,"),
    ("wall-gt", T, WALL, WALL.replace(">=", ">")),
    ("wall-ignored", T, "&& (meter.budget_is_spent() || wall_passed)",
     "&& (meter.budget_is_spent() || (wall_passed && false))"),
    ("wall-at-any-call", T,
     "!returns_at_once(capability_id)\n                        && code_remains",
     "code_remains"),
    ("woke-wall-off", T,
     "cursor.ip < code.len() && t.wrapping_sub(now) >= limits.wall_ms", "false"),
    ("poll-zero", T, "self.limits.poll_interval_ms.max(1)",
     "self.limits.poll_interval_ms"),
    # Leaving timing, and the entry points' guards.
    ("active-not-cleared", T, "if let Some(slice) = self.active.take() {",
     "if let Some(slice) = self.active {"),
    ("leave-no-sleep", T, "if left == 0 {", "if left < u16::MAX {"),
    ("leave-sleeps-all", T,
     "let left = u32::from(owed.duration_ms).saturating_sub(elapsed) as u16;",
     "let left = owed.duration_ms;\n        let _ = elapsed;"),
    ("leave-not-called", L, "let outcome = match self.leave_timing(cursor) {",
     "let outcome = match Ok::<(), RuntimeError>(()) {"),
    ("validate-off", T,
     "if validate(module, self.hal.capabilities(), MAX_STACK as u8).is_err() {",
     "if false && validate(module, self.hal.capabilities(), MAX_STACK as u8).is_err() {"),
    ("keep-ignored", T,
     "background: true,\n                keep,\n            },",
     "background: true,\n                keep: true,\n            },"),
    ("cleanup-unchecked", T,
     "    ) -> Result<RunReport, RuntimeError> {\n        self.ensure_cleanup_complete()?;\n        let end = module_end(",
     "    ) -> Result<RunReport, RuntimeError> {\n        let end = module_end("),
    ("cleanup-unchecked-code", T,
     "self.ensure_cleanup_complete()?;\n        let end = RunEnd {",
     "let end = RunEnd {"),
    ("entry-depth-off", T,
     "if is_fresh(cursor) && self.stack_len != entry_depth {",
     "if false && is_fresh(cursor) && self.stack_len != entry_depth {"),
]


def run_tests(crate: Path, toolchain: str | None) -> tuple[int, str]:
    argv = ["cargo"] + ([f"+{toolchain}"] if toolchain else [])
    argv += ["test", "--offline", "--release", "--no-fail-fast",
             "--manifest-path", str(crate / "Cargo.toml"),
             "--target-dir", str(crate.parent / "target"),
             "--lib", "--test", "timed_slices", "--",
             "--skip", "the_dispatch_loop_is_the_one_its_form_names"]
    try:
        done = subprocess.run(argv, cwd=crate, capture_output=True, text=True,
                              timeout=600, check=False, env=fast.CHECKED_ENV)
    except subprocess.TimeoutExpired:
        return -1, "timed out"
    return done.returncode, done.stdout + done.stderr


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--only", help="run one mutant by name")
    parser.add_argument("--toolchain", help="a rustup toolchain, e.g. 1.100.0")
    parser.add_argument("--scratch-parent", help="where to make the scratch copy")
    args = parser.parse_args()
    if not args.check:
        parser.error("--check is required")
    chosen = [m for m in MUTANTS if args.only in (None, m[0])]
    if not chosen:
        parser.error(f"no mutant named {args.only}")

    rust_root = Path(__file__).resolve().parents[1] / "packages" / "rust"
    with tempfile.TemporaryDirectory(prefix="board-vm-timed-mutants-",
                                     dir=args.scratch_parent) as name:
        crate = fast.copy_crates(rust_root, Path(name).resolve(strict=True))
        # Every anchor before any run, so a moved line is reported at once.
        for mutant, path, anchor, _ in chosen:
            found = (crate / path).read_text(encoding="utf-8").count(anchor)
            if found != 1:
                print(f"{mutant}: anchor found {found} times in {path}",
                      file=sys.stderr)
                return 1
        code, output = run_tests(crate, args.toolchain)
        if code != 0:
            print(output[-4000:])
            print("the unmutated copy does not pass", file=sys.stderr)
            return 1
        survivors = []
        for mutant, path, anchor, replacement in chosen:
            file = crate / path
            original = file.read_text(encoding="utf-8")
            file.write_text(original.replace(anchor, replacement), encoding="utf-8")
            try:
                code, output = run_tests(crate, args.toolchain)
            finally:
                file.write_text(original, encoding="utf-8")
            failures = fast.failed_tests(output)
            if code > 0 and failures:
                print(f"CAUGHT   {mutant}: {len(failures)} failed, e.g. {failures[0]}")
            else:
                survivors.append(mutant)
                print(f"SURVIVED {mutant} (exit {code})")
                print(output[-3000:])
            sys.stdout.flush()
    if survivors:
        print(f"survivors: {', '.join(survivors)}", file=sys.stderr)
        return 1
    print(f"all {len(chosen)} mutants caught")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
