#!/usr/bin/env python3
"""Host tests of the bench core's text protocol (core/bench_core.c).

    python3 test_core.py <emit-dir> [<reference-core.c>]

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

With <reference-core.c> (for example the core at the commit a published run
used), the native build of both cores must also produce identical bytes, so
a change to the core cannot silently change what an earlier run measured.
"""

from __future__ import annotations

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
    subprocess.run(
        [
            "cc",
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
            "-o",
            str(exe),
        ],
        check=True,
    )
    return exe


def run(exe: Path, data: bytes) -> bytes:
    return subprocess.run(
        [str(exe)], input=data, capture_output=True, check=True, timeout=30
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
    if len(sys.argv) < 2 or shutil.which("cc") is None:
        sys.exit("usage: test_core.py <emit-dir> [<reference-core.c>] (needs cc)")
    EMIT = Path(sys.argv[1]).resolve()
    if len(sys.argv) > 2:
        REFERENCE = Path(sys.argv[2]).resolve()
    unittest.main(argv=sys.argv[:1])
