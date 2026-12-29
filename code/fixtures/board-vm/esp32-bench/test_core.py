#!/usr/bin/env python3
"""Host tests of the bench core's text protocol (core/bench_core.c).

    python3 test_core.py [--coverage] <emit-dir> [<reference-core.c>]

<emit-dir> is where `bvm-bench emit` wrote bvm_native.h. The core is built
with a fake board port (core_check.c) in the C compiler of this machine, fed
the bytes a host would send, and its output is checked:

* every chunk the core sends is sealed with a sum that verifies (the same
  rule analyze.py applies);
* `#I` answers with a boot chunk, `#T 2` with two traces and `#BVMDONE`, a
  bad count with `#BVMERR`, and `#R` resets;
* the interpreter build (BVM_MODE_INTERP, BVM21) reports the names its port
  gives, runs the workload the same way, and `#X` answers `#BVMEXIT` and
  ends serve(); in a firmware build `#X` is ignored.

With --coverage first, the core is built by clang with coverage, and the run
fails unless the tests reach 95% of the lines and of the branches of
bench_core.c and of bench_w0.c, across every build mode.

With <reference-core.c> (for example the core at the commit a published run
used), the native build of both cores must also produce identical bytes, so
a change to the core cannot silently change what an earlier run measured.
The reference core is built against today's bvm_native.h, so a core from
before `bvm_hook_now_ms` took a pointer (#24264) no longer compiles here.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import analyze

HERE = Path(__file__).resolve().parent
EMIT: Path
REFERENCE: Path | None = None
# With --coverage: where the built programs and their profiles are kept.
COVERAGE: Path | None = None
COVERAGE_PERCENT = 95.0

CONFIG = """#define BVM_MODE_LIVE 1
#define BVM_MODE_EMBEDDED 2
#define BVM_MODE_NATIVE 3
#define BVM_MODE_HANDWRITTEN 4
#define BVM_MODE_INTERP 5
#define BVM_BENCH_MODE BVM_MODE_{mode}
#define BVM_BENCH_MODE_NAME "{name}"
#define BVM_BENCH_WORKLOAD "toggle"
#define BENCH_BOARD "fake"
#define BENCH_BAUD 115200
"""

# Every hook with every kind of bad argument, then each done properly. It
# halts only if every call answered as the ABI says.
HOOKS_WORKLOAD = """#include "bvm_native.h"
bvm_native_result_t bench_workload(void) {
  bvm_native_result_t result = {BVM_NATIVE_FAULTED, BVM_NATIVE_UNIT, 0u};
  uint32_t now = 0u;
  int ok = bvm_hook_gpio_open(3, 1) < 0;      /* no such pin */
  ok &= bvm_hook_gpio_open(2, 4) < 0;         /* no such mode */
  ok &= bvm_hook_gpio_open(4, 3) < 0;         /* the port refuses */
  ok &= bvm_hook_gpio_open(2, 1) == 0;
  ok &= bvm_hook_gpio_open(4, 2) == 0;
  ok &= bvm_hook_gpio_write(3, 1) < 0;
  ok &= bvm_hook_gpio_write(2, 0) == 0;
  ok &= bvm_hook_gpio_write(2, 7) == 0;
  ok &= bvm_hook_gpio_read(3) < 0;
  ok &= bvm_hook_gpio_read(4) >= 0;
  ok &= bvm_hook_gpio_read(4) >= 0;
  ok &= bvm_hook_gpio_read(4) >= 0;
  ok &= bvm_hook_gpio_close(3) < 0;
  ok &= bvm_hook_gpio_close(2) == 0;
  ok &= bvm_hook_sleep_ms(1) == 0;
  ok &= bvm_hook_now_ms(&now) == 0;
  if (ok) result.status = BVM_NATIVE_HALTED;
  return result;
}
"""

# Command lines that must do nothing or answer #BVMERR, one rule each.
BAD_COMMANDS = [
    b"#T\n",
    b"#T \n",
    b"#T 123456\n",
    b"#T 10001\n",
    b"#T 3x\n",
    b"#T /\n",
    b"#T 3 :\n",
]

# What a host sends: each command preceded by 0x00 (see bench_core.c).
SESSION = b"\x00#I\n\x00#T 2\n\x00#T 0x\n\x00#X\n\x00#R\n"


# A workload that reads the time, as ejected code does: it fails if the hook
# does, or if the second reading is not later than the first.
CLOCK_WORKLOAD = """#include "bvm_native.h"
bvm_native_result_t bench_workload(void) {
  bvm_native_result_t result = {BVM_NATIVE_FAULTED, BVM_NATIVE_UNIT, 0u};
  uint32_t first = 0u, second = 0u;
  if (bvm_hook_now_ms(&first) < 0) return result;
  if (bvm_hook_now_ms(&second) < 0) return result;
  if (second <= first) return result;
  result.status = BVM_NATIVE_HALTED;
  return result;
}
"""


def build(
    workdir: Path, mode: str, core: Path, extra: str = "", workload: Path | None = None
) -> Path:
    """Compile the core, the fake port and a workload (the hand-written toggle
    unless another is given)."""
    config = CONFIG.format(mode=mode.upper(), name=mode) + extra
    (workdir / "bench_config.h").write_text(config)
    exe = workdir / f"core-{mode}"
    cc = ["cc"]
    if COVERAGE is not None:
        cc = [llvm_tool("clang"), "-fprofile-instr-generate", "-fcoverage-mapping"]
        if sys.platform == "darwin":
            sdk = subprocess.run(
                ["xcrun", "--show-sdk-path"], capture_output=True, check=True, text=True
            )
            cc += ["-isysroot", sdk.stdout.strip()]
    subprocess.run(
        cc
        + [
            "-std=c11",
            "-O1",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-I",
            str(workdir),
            "-I",
            str(HERE / "core"),
            "-I",
            str(EMIT),
            str(core),
            str(HERE / "core_check.c"),
            str(workload or HERE / "handwritten" / "toggle.c"),
            *([str(HERE / "core" / "bench_w0.c")] if "BVM_BENCH_W0" in extra else []),
            "-o",
            str(exe),
        ],
        check=True,
    )
    if COVERAGE is not None:
        shutil.copy(exe, COVERAGE / f"exe-{len(list(COVERAGE.glob('exe-*')))}")
    return exe


def llvm_tool(name: str) -> str:
    """An LLVM tool, from Xcode or the PATH. Coverage cannot be skipped."""
    if shutil.which("xcrun"):
        found = subprocess.run(["xcrun", "-f", name], capture_output=True, text=True)
        if found.returncode == 0:
            return found.stdout.strip()
    path = shutil.which(name)
    if path is None:
        raise SystemExit(f"--coverage needs {name}, which was not found")
    return path


def check_coverage(directory: Path) -> bool:
    """Whether the runs reached enough of the shipped C."""
    data = directory / "all.profdata"
    profiles = [str(p) for p in directory.glob("*.profraw")]
    subprocess.run(
        [llvm_tool("llvm-profdata"), "merge", "-sparse", *profiles, "-o", str(data)],
        check=True,
    )
    first, *rest = sorted(str(p) for p in directory.glob("exe-*"))
    objects = [arg for exe in rest for arg in ("-object", exe)]
    enough = True
    for name in ("bench_core.c", "bench_w0.c"):
        report = subprocess.run(
            [llvm_tool("llvm-cov"), "export", first, *objects]
            + [f"-instr-profile={data}", "-summary-only", str(HERE / "core" / name)],
            capture_output=True,
            check=True,
            text=True,
        )
        totals = json.loads(report.stdout)["data"][0]["totals"]
        for kind in ("lines", "branches"):
            covered, count = totals[kind]["covered"], totals[kind]["count"]
            percent = 100.0 * covered / count if count else 0.0
            print(f"{name} {kind}: {covered}/{count} = {percent:.2f}%")
            enough &= percent >= COVERAGE_PERCENT
    return enough


def run(exe: Path, data: bytes) -> bytes:
    env = dict(os.environ)
    if COVERAGE is not None:
        env["LLVM_PROFILE_FILE"] = str(COVERAGE / "%m-%p.profraw")
    return subprocess.run(
        [str(exe)], input=data, capture_output=True, check=True, timeout=30, env=env
    ).stdout


def chunks(out: bytes) -> list[str]:
    """The text chunks, each checked against its #SUM line."""
    texts = []
    for raw in out.split(b"\x00"):
        raw = raw.replace(b"<reset>", b"").replace(b"<exit>", b"")
        if not raw:
            continue
        body, _, sum_line = raw.rstrip(b"\n").rpartition(b"\n")
        assert sum_line.startswith(b"#SUM "), raw
        assert int(sum_line[5:]) == analyze.fnv1a(body + b"\n"), raw
        texts.append(body.decode())
    return texts


class CoreTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        root = Path(cls.tmp.name)
        cls.exe = {}
        for mode in ("native", "interp"):
            d = root / mode
            d.mkdir()
            cls.exe[mode] = build(d, mode, HERE / "core" / "bench_core.c")

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def test_the_boot_line_names_the_extra_features_the_build_was_given(self):
        d = Path(self.tmp.name) / "features"
        d.mkdir()
        define = '#define BVM_BENCH_EXTRA_FEATURES_NAME "small-endpoint"\n'
        exe = build(d, "native", HERE / "core" / "bench_core.c", define)
        boot = [t for t in chunks(run(exe, b"\x00#I\n")) if t.startswith("#BVMBOOT")]
        self.assertIn(" extra_features=small-endpoint", boot[0])

    def test_native_answers_every_command_with_sealed_chunks(self):
        out = run(self.exe["native"], SESSION)
        texts = chunks(out)
        kinds = [t.split()[0] for t in texts]
        self.assertEqual(
            kinds,
            ["#BVMRESET", "#BVMBOOT", "#BVMTRACE", "#BVMTRACE", "#BVMDONE", "#BVMERR"],
        )
        self.assertIn("mode=native wl=toggle", texts[1])
        self.assertTrue(out.endswith(b"<reset>"))
        self.assertNotIn(b"#BVMEXIT", out)

    def test_interp_reports_its_names_and_exits_on_x(self):
        out = run(self.exe["interp"], SESSION)
        texts = chunks(out)
        kinds = [t.split()[0] for t in texts]
        self.assertEqual(
            kinds,
            [
                "#BVMRESET",
                "#BVMBOOT",
                "#BVMTRACE",
                "#BVMTRACE",
                "#BVMDONE",
                "#BVMERR",
                "#BVMEXIT",
            ],
        )
        self.assertIn("board=fake mode=mpy wl=toggle", texts[1])
        self.assertIn("board=fake mode=mpy wl=toggle", texts[2])
        # #X ends serve() before the #R that follows it is read.
        self.assertTrue(out.endswith(b"<exit>"))
        self.assertNotIn(b"<reset>", out)

    def test_interp_traces_equal_native_traces_apart_from_the_mode(self):
        native = [
            t
            for t in chunks(run(self.exe["native"], SESSION))
            if t.startswith("#BVMTRACE")
        ]
        interp = [
            t
            for t in chunks(run(self.exe["interp"], SESSION))
            if t.startswith("#BVMTRACE")
        ]
        self.assertEqual([t.replace("mode=mpy", "mode=native") for t in interp], native)

    def test_a_trace_holds_the_workload_effects(self):
        trace = next(
            t
            for t in chunks(run(self.exe["native"], SESSION))
            if t.startswith("#BVMTRACE")
        )
        # toggle: open, 500 writes, close.
        self.assertEqual(len(trace.splitlines()) - 1, 502)

    def test_the_time_hook_writes_the_time_and_is_traced(self):
        d = Path(self.tmp.name) / "clock"
        d.mkdir()
        workload = d / "clock.c"
        workload.write_text(CLOCK_WORKLOAD)
        exe = build(d, "native", HERE / "core" / "bench_core.c", workload=workload)
        trace = next(
            t for t in chunks(run(exe, b"\x00#T 1\n")) if t.startswith("#BVMTRACE")
        )
        # Two readings recorded, and the workload reached its end.
        self.assertEqual(len(trace.splitlines()) - 1, 2)
        self.assertIn("status=0", trace.splitlines()[0])

    def build_in(self, name: str, mode: str, extra: str = "", workload: str = "") -> Path:
        d = Path(self.tmp.name) / name
        d.mkdir()
        source = None
        if workload:
            source = d / "workload.c"
            source.write_text(workload)
        return build(d, mode, HERE / "core" / "bench_core.c", extra, source)

    def test_every_hook_answers_bad_arguments_and_records_them(self):
        exe = self.build_in("hooks", "native", workload=HOOKS_WORKLOAD)
        trace = next(
            t for t in chunks(run(exe, b"\x00#T 1\n")) if t.startswith("#BVMTRACE")
        )
        self.assertIn("status=0", trace.splitlines()[0])
        kinds = [line.split()[0] for line in trace.splitlines()[1:]]
        # Six refusals (kind 7) among the sixteen calls.
        self.assertEqual((len(kinds), kinds.count("7")), (16, 6))

    def test_a_full_trace_is_flagged_not_cut_silently(self):
        small = "#define BENCH_TRACE_MAX 4u\n"
        exe = self.build_in("small", "native", small)
        trace = next(
            t for t in chunks(run(exe, b"\x00#T 1\n")) if t.startswith("#BVMTRACE")
        )
        self.assertIn(" n=4 overflow=498", trace.splitlines()[0])

    def test_bad_counts_are_errors_and_damaged_lines_never_run(self):
        for command in BAD_COMMANDS:
            texts = chunks(run(self.exe["native"], b"\x00" + command))
            self.assertEqual(texts[-1].split()[0], "#BVMERR", command)
        # A count of nothing to do, with spaces after it, is a good count.
        self.assertIn("#BVMDONE", chunks(run(self.exe["native"], b"#T 0 \n"))[-1])
        # No newline, cut by a zero, too long, empty, unknown, or not a
        # command at all: nothing runs.
        for data in (
            b"#T 2",
            b"#T 2\x00",
            b"#T 2" + b" " * 40 + b"\n",
            b"#\n",
            b"#Z\n",
            b"x",
            b"#",
        ):
            kinds = [t.split()[0] for t in chunks(run(self.exe["native"], data))]
            self.assertEqual(kinds, ["#BVMRESET"], data)

    def test_b_enters_the_bootloader(self):
        self.assertTrue(run(self.exe["native"], b"\x00#B\n").endswith(b"<bootloader>"))

    def test_an_embedded_build_reports_its_module_and_releases_each_trial(self):
        exe = self.build_in("embedded", "embedded")
        texts = chunks(run(exe, b"\x00#I\n\x00#T 1\n"))
        self.assertIn(" module_len=42", texts[1])
        trace = texts[2].splitlines()
        self.assertIn("status=0", trace[0])
        # The open the run made, then the release's close.
        self.assertEqual([line.split()[0] for line in trace[1:3]], ["1", "4"])

    def test_live_mode_separates_commands_from_frames(self):
        exe = self.build_in("live", "live")
        # A run with effects is traced; a frame without any is not.
        out = run(exe, b"RE\x00#I\n#T 1\n")
        self.assertIn(b"ran", out)
        texts = [t for t in chunks(out.replace(b"ran", b"\x00"))]
        self.assertEqual(
            [t.split()[0] for t in texts], ["#BVMRESET", "#BVMTRACE", "#BVMBOOT"]
        )
        # '#' inside a frame is data, and so is '#' then 0x01 at its start:
        # neither is read as a command.
        for data in (b"x#I\n", b"#\x01#I\n"):
            kinds = [t.split()[0] for t in chunks(run(exe, data))]
            self.assertEqual(kinds, ["#BVMRESET"], data)

    def w0(self, name: str, data: bytes) -> list[str]:
        """The chunks after the reset line of a W0 build fed one command."""
        exe = self.build_in(name, "live", "#define BVM_BENCH_W0 1\n")
        return chunks(run(exe, data))[1:]

    def test_a_w0_command_runs_after_the_poll(self):
        texts = self.w0("w0-turn", b"\x00#M turn 3\nEE")
        lines = texts[0].splitlines()
        self.assertEqual(lines[0], "#BVMW0 turn")
        self.assertEqual(lines[1:], ["t turns=3 serve=9 poll=6 min=1 max=4"] * 30)

    def test_w0_measures_the_clock(self):
        lines = self.w0("w0-clock", b"\x00#M clock 2\nE")[0].splitlines()
        self.assertEqual((lines[0], len(lines)), ("#BVMW0 clock", 31))
        self.assertRegex(lines[1], r"^t n=2 empty=14 millis=14 hook=\d+$")
        lines = self.w0("w0-tick", b"\x00#M tick 4\nE")[0].splitlines()
        self.assertEqual((lines[0], len(lines)), ("#BVMW0 tick", 31))
        self.assertRegex(lines[1], r"^t window_ms=4 max_step=1 changes=\d+$")

    def test_w0_counts_what_the_transport_held(self):
        # The alphabet and its wrap, then a lost byte: the unbroken prefix
        # ends there though later bytes match again.
        sent = bytes(range(ord("A"), ord("Z") + 1)) + b"ABDD"
        # The command runs in the loop turn that read it, so what follows its
        # newline is what the transport held.
        ready, got = self.w0("w0-rx", b"\x00#M rx 9999999999\n" + sent)
        self.assertEqual(ready, "#BVMW0 rxready")
        self.assertEqual(got, "#BVMW0 rx got=30 in_order=28")

    def test_w0_sends_and_drifts(self):
        tx = self.w0("w0-tx", b"\x00#M tx 5\nE")[0].splitlines()
        self.assertEqual(tx[:2], ["#BVMW0 tx n=5", "uuuuu"])
        self.assertRegex(tx[2], r"^#BVMW0 txms ms=\d+$")
        start, end = self.w0("w0-drift", b"\x00#M drift 20\nE")
        self.assertEqual((start, end), ("#BVMW0 driftstart", "#BVMW0 driftend ms=20"))

    def test_w0_names_what_it_does_not_know(self):
        for command in (b"#M what 1", b"#M tz x", b"#M", b"#M  "):
            texts = self.w0(f"w0-{command.hex()}", b"\x00" + command + b"\nE")
            self.assertEqual(texts, ["#BVMW0 unknown"], command)

    def test_a_closed_pin_is_left_undriven(self):
        # BVM22: closing returns the pin to the safe state. The toggle
        # workload opens pin 2 as an output (mode 1) and closes it; the fake
        # port reports the last mode each pin was put in.
        before = next(
            t for t in chunks(run(self.exe["native"], b"\x00#I\n")) if "fake=1" in t
        )
        self.assertIn("pin2=- pin4=-", before)
        after = [
            t
            for t in chunks(run(self.exe["native"], b"\x00#T 1\n\x00#I\n"))
            if "fake=1" in t
        ]
        self.assertIn("pin2=0", after[-1])

    def test_the_core_compiles_in_every_build_mode(self):
        # Live and embedded need the VM's Rust symbols to link, so compile only.
        for mode in ("live", "embedded", "native", "handwritten", "interp"):
            with tempfile.TemporaryDirectory() as tmp:
                d = Path(tmp)
                (d / "bench_config.h").write_text(
                    CONFIG.format(mode=mode.upper(), name=mode)
                )
                subprocess.run(
                    ["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-c"]
                    + ["-I", str(d), "-I", str(HERE / "core"), "-I", str(EMIT)]
                    + [str(HERE / "core" / "bench_core.c"), "-o", str(d / "core.o")],
                    check=True,
                )

    def test_native_output_is_byte_identical_to_the_reference_core(self):
        if REFERENCE is None:
            self.skipTest("no reference core given")
        with tempfile.TemporaryDirectory() as tmp:
            ref = build(Path(tmp), "native", REFERENCE)
            for data in (SESSION, b"\x00#I\n", b"\x00#T 30\n", b"#T 3\n\x00#T 10001\n"):
                self.assertEqual(run(ref, data), run(self.exe["native"], data), data)


if __name__ == "__main__":
    coverage = "--coverage" in sys.argv[1:2]
    if coverage:
        del sys.argv[1]
    if len(sys.argv) < 2 or shutil.which("cc") is None:
        sys.exit("usage: test_core.py <emit-dir> [<reference-core.c>] (needs cc)")
    EMIT = Path(sys.argv[1]).resolve()
    if len(sys.argv) > 2:
        REFERENCE = Path(sys.argv[2]).resolve()
    if not coverage:
        unittest.main(argv=sys.argv[:1])
    with tempfile.TemporaryDirectory() as kept:
        COVERAGE = Path(kept)
        program = unittest.main(argv=sys.argv[:1], exit=False)
        enough = check_coverage(COVERAGE)
    sys.exit(0 if program.result.wasSuccessful() and enough else 1)
