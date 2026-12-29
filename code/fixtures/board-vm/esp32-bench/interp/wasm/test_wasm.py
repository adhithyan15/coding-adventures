"""BVM21: the WebAssembly workloads and runtimes, checked on the host.

    BVM_WASI_SDK=... BVM_WASM3_DIR=... BVM_WAMR_DIR=... \
        python3 test_wasm.py <emit-dir>

<emit-dir> is where `bvm-bench emit` wrote bvm_native.h. With no board:

* each workload (workloads/<wl>.c) is compiled exactly as build_wasm.sh
  compiles it, passes wasm_module.py's check, and, run by each runtime's
  host glue (hosts/) with the host's C compiler, produces the oracle's
  events and result (oracle.py, the same check as check_host.py);
* the glue fails closed: a workload whose effect is refused, or that calls
  an effect with an argument out of range, ends faulted; a module that
  does not export "workload" fails to load and every trial is faulted;
* wasm_module.py refuses modules a workload must not be: other imports, a
  wrong signature, memory, data, a start function, other exports.

The trace comes from ../../host_check.c, the recording hooks check_host.py
uses, so these runs are checked by the same code as BVM20's simulated stage.
Each runtime is configured as on the boards (wasm3's embedded defaults;
WAMR's interpreter with the definitions build_wasm.sh gives the ESP32), on
WAMR's own platform layer for this host.
A runtime whose source variable is unset is reported as skipped and the
script exits 1: a missing runtime is never a pass.
"""

from __future__ import annotations

import importlib.util
import os
import platform
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parents[1]


def _load(name: str, path: Path):
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


oracle = _load("oracle", BENCH / "oracle.py")
wasm_module = _load("wasm_module", HERE / "wasm_module.py")

EMIT = None  # set by main()
WASI = os.environ.get("BVM_WASI_SDK")
WASM3 = os.environ.get("BVM_WASM3_DIR")
WAMR = os.environ.get("BVM_WAMR_DIR")

WASM3_SOURCES = [
    "m3_bind",
    "m3_code",
    "m3_compile",
    "m3_core",
    "m3_env",
    "m3_exec",
    "m3_function",
    "m3_info",
    "m3_module",
    "m3_parse",
    "m3_validate",
]


def compile_wasm(source: Path, out: Path) -> Path:
    """Compile one C file as build_wasm.sh does."""
    subprocess.run(
        [
            str(Path(WASI) / "bin" / "clang"),
            "--target=wasm32-unknown-unknown",
            "-mcpu=mvp",
            "-O2",
            "-nostdlib",
            "-Wl,--no-entry",
            "-Wl,-z,stack-size=0",
            "-Wl,--initial-memory=0",
            "-Wl,--strip-all",
            "-I",
            str(HERE / "workloads"),
            "-o",
            str(out),
            str(source),
        ],
        check=True,
    )
    return out


def cc_objects(workdir: Path, sources: list[Path], flags: list[str]) -> list[Path]:
    """Compile a runtime's sources (not ours: no warnings) into workdir."""
    objects = []
    for source in sources:
        obj = workdir / f"{len(objects):02d}_{source.stem}.o"
        subprocess.run(
            [
                "cc",
                "-std=gnu11",
                "-O2",
                "-w",
                *flags,
                "-c",
                str(source),
                "-o",
                str(obj),
            ],
            check=True,
        )
        objects.append(obj)
    return objects


def parse_trace(text: str):
    lines = text.strip().splitlines()
    head = next(line for line in lines if line.startswith("return"))
    events = [
        tuple(int(x) for x in line.split())
        for line in lines
        if not line.startswith("return")
    ]
    fields = dict(f.split("=") for f in head.split()[1:])
    return events, (int(fields["kind"]), int(fields["value"])), int(fields["status"])


class Host:
    """A runtime and its glue (hosts/<glue>), built for the host."""

    glue = ""
    writable = False

    def __init__(self, workdir: Path):
        self.workdir = workdir
        self.objects: list[Path] = []
        self.includes: list[str] = []

    def run(self, module: Path) -> str:
        """Link the glue around `module` and run one trial."""
        build = self.workdir / module.stem
        build.mkdir(exist_ok=True)
        header = build / "bvm_wasm_module.h"
        header.write_text(wasm_module.header(module.read_bytes(), self.writable))
        exe = build / "run"
        # The glue is the bench's own code: the strictest warnings, as the
        # Pico compiles it.
        subprocess.run(
            [
                "cc",
                "-std=gnu11",
                "-O2",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-I",
                str(build),
                "-I",
                str(self.workdir),
                "-I",
                str(EMIT),
                # bench_port.h and bench_result.h, which the glue includes.
                "-I",
                str(BENCH / "core"),
                *self.includes,
                str(BENCH / "host_check.c"),
                str(HERE / "hosts" / self.glue),
                *map(str, self.objects),
                "-o",
                str(exe),
            ],
            check=True,
        )
        r = subprocess.run([str(exe)], capture_output=True, text=True, check=False)
        return r.stdout


class Wasm3Host(Host):
    """wasm3 v0.9.0 and hosts/wasm3_host.c."""

    glue = "wasm3_host.c"

    def __init__(self, workdir: Path):
        super().__init__(workdir)
        # wasm3 once, with the embedded defaults the Pico build uses (the
        # Arduino boards get the same ones from wasm3's own platform file).
        config = workdir / "bvm_wasm_config.h"
        config.write_text(
            "#define d_m3CascadedOpcodes 0\n#define d_m3VerboseErrorMessages 0\n"
            "#define d_m3MaxConstantTableSize 64\n#define d_m3MaxFunctionStackHeight 128\n"
            "#define d_m3MaxNativeStack 0\n#define d_m3CodePageAlignSize 1024\n"
            "#define BVM_WASM3_STACK_BYTES 1024u\n"
        )
        source = Path(WASM3) / "source"
        self.objects = cc_objects(
            workdir,
            [source / f"{name}.c" for name in WASM3_SOURCES],
            ["-include", str(config), "-I", str(source)],
        )
        (workdir / "wasm3").mkdir(exist_ok=True)
        for header in source.glob("*.h"):
            (workdir / "wasm3" / header.name).write_bytes(header.read_bytes())


# WAMR's sources for an interpreter build on this host, as its
# build-scripts/runtime_lib.cmake lists them for WAMR_BUILD_PLATFORM darwin
# or linux: build_wasm.sh's ESP32 list with the host's platform layer and
# call trampoline in place of the ESP-IDF ones.
WAMR_COMMON = [
    "core/shared/mem-alloc/ems/ems_alloc.c",
    "core/shared/mem-alloc/ems/ems_gc.c",
    "core/shared/mem-alloc/ems/ems_hmu.c",
    "core/shared/mem-alloc/ems/ems_kfc.c",
    "core/shared/mem-alloc/mem_alloc.c",
    "core/shared/utils/bh_assert.c",
    "core/shared/utils/bh_bitmap.c",
    "core/shared/utils/bh_common.c",
    "core/shared/utils/bh_hashmap.c",
    "core/shared/utils/bh_leb128.c",
    "core/shared/utils/bh_list.c",
    "core/shared/utils/bh_log.c",
    "core/shared/utils/bh_queue.c",
    "core/shared/utils/bh_vector.c",
    "core/shared/utils/runtime_timer.c",
    "core/iwasm/common/wasm_application.c",
    "core/iwasm/common/wasm_blocking_op.c",
    "core/iwasm/common/wasm_c_api.c",
    "core/iwasm/common/wasm_exec_env.c",
    "core/iwasm/common/wasm_loader_common.c",
    "core/iwasm/common/wasm_memory.c",
    "core/iwasm/common/wasm_native.c",
    "core/iwasm/common/wasm_runtime_common.c",
    "core/iwasm/common/wasm_shared_memory.c",
    "core/iwasm/interpreter/wasm_loader.c",
    "core/iwasm/interpreter/wasm_runtime.c",
    "core/shared/platform/common/memory/mremap.c",
    "core/shared/platform/common/posix/posix_blocking_op.c",
    "core/shared/platform/common/posix/posix_malloc.c",
    "core/shared/platform/common/posix/posix_memmap.c",
    "core/shared/platform/common/posix/posix_sleep.c",
    "core/shared/platform/common/posix/posix_thread.c",
    "core/shared/platform/common/posix/posix_time.c",
]
WAMR_HOSTS = {
    # sys.platform, machine: platform dir, its init file, target, trampoline
    ("darwin", "arm64"): (
        "darwin",
        "platform_init.c",
        "AARCH64",
        "invokeNative_aarch64.s",
    ),
    ("darwin", "x86_64"): (
        "darwin",
        "platform_init.c",
        "X86_64",
        "invokeNative_em64.s",
    ),
    ("linux", "x86_64"): ("linux", "platform_init.c", "X86_64", "invokeNative_em64.s"),
    ("linux", "aarch64"): (
        "linux",
        "platform_init.c",
        "AARCH64",
        "invokeNative_aarch64.s",
    ),
}
WAMR_HOST = WAMR_HOSTS.get((sys.platform, platform.machine()))


class WamrHost(Host):
    """WAMR 2.4.6's classic or fast interpreter and hosts/wamr_host.c."""

    glue = "wamr_host.c"
    writable = True

    def __init__(self, workdir: Path, fast: bool):
        super().__init__(workdir)
        root = Path(WAMR)
        plat, init, target, trampoline = WAMR_HOST
        interp = "fast" if fast else "classic"
        # build_wasm.sh's ESP32 definitions, but for this host's platform
        # and target. The hardware bound check (guard pages and a signal
        # handler) is off: the ESP32 build has none, so the host runs the
        # same software-checked code.
        config = workdir / "bvm_wasm_config.h"
        config.write_text(
            f"#define BH_PLATFORM_{plat.upper()} 1\n#define BUILD_TARGET_{target} 1\n"
            f'#define BUILD_TARGET "{target}"\n#define WASM_ENABLE_INTERP 1\n'
            f"#define WASM_ENABLE_FAST_INTERP {int(fast)}\n#define WASM_ENABLE_AOT 0\n"
            "#define WASM_ENABLE_JIT 0\n#define WASM_ENABLE_LIBC_BUILTIN 0\n"
            "#define WASM_ENABLE_LIBC_WASI 0\n#define WASM_ENABLE_MULTI_MODULE 0\n"
            "#define WASM_ENABLE_BULK_MEMORY 1\n#define WASM_ENABLE_SHARED_MEMORY 0\n"
            "#define WASM_ENABLE_MINI_LOADER 0\n#define WASM_DISABLE_HW_BOUND_CHECK 1\n"
            "#define WASM_DISABLE_STACK_HW_BOUND_CHECK 1\n"
            "#define WASM_DISABLE_WAKEUP_BLOCKING_OP 0\n"
            "#define WASM_GLOBAL_HEAP_SIZE 10485760\n#define WASM_ENABLE_QUICK_AOT_ENTRY 0\n"
            "#define WASM_ENABLE_AOT_INTRINSICS 0\n#define WASM_ENABLE_SHRUNK_MEMORY 1\n"
            "#define WASM_ENABLE_EXTENDED_CONST_EXPR 0\n#define WASM_HAVE_MREMAP 0\n"
            "#define BH_MALLOC wasm_runtime_malloc\n#define BH_FREE wasm_runtime_free\n"
            "#define BVM_WAMR_STACK_BYTES 1024u\n"
        )
        core = root / "core"
        self.includes = [
            f"-I{core / d}"
            for d in (
                "iwasm/interpreter",
                "iwasm/include",
                f"shared/platform/{plat}",
                "shared/platform/include",
                "shared/mem-alloc",
                "iwasm/common",
                "shared/utils",
            )
        ]
        sources = [root / f for f in WAMR_COMMON] + [
            core / "iwasm/interpreter" / f"wasm_interp_{interp}.c",
            core / "shared/platform" / plat / init,
            core / "iwasm/common/arch" / trampoline,
        ]
        self.objects = cc_objects(
            workdir, sources, ["-include", str(config), *self.includes]
        )


class RuntimeTests:
    """The checks every runtime must pass; mixed into one class per runtime."""

    host: Host
    dir: Path

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def module(self, name: str, source: str | None = None) -> Path:
        path = HERE / "workloads" / f"{name}.c"
        if source is not None:
            path = self.dir / f"{name}.c"
            path.write_text('#include "bvm_imports.h"\n' + source)
        return compile_wasm(path, self.dir / f"{name}.wasm")

    def test_workloads_match_the_oracle(self):
        for name in oracle.WORKLOADS:
            with self.subTest(workload=name):
                module = self.module(name)
                self.assertEqual(wasm_module.problems(module.read_bytes()), [])
                events, ret, status = parse_trace(self.host.run(module))
                want_events, want_ret = oracle.expected(name)
                self.assertEqual(status, 0)
                self.assertEqual(events, want_events)
                self.assertEqual(ret, want_ret)

    def test_a_refused_effect_faults_the_trial(self):
        # Pin 3 is outside the bench's pin policy: the hook refuses it.
        module = self.module(
            "bad_pin",
            'BVM_EXPORT("workload") void workload(void)'
            " { gpio_open(3, 1); gpio_write(2, 1); }",
        )
        events, _, status = parse_trace(self.host.run(module))
        self.assertEqual(status, 1)
        self.assertEqual(events, [])  # nothing after the trap ran

    def test_an_argument_out_of_range_faults_before_the_hook(self):
        # 65538 would wrap to pin 2 if it were narrowed instead of checked.
        module = self.module(
            "wide_pin",
            'BVM_EXPORT("workload") void workload(void) { gpio_open(65538, 1); }',
        )
        events, _, status = parse_trace(self.host.run(module))
        self.assertEqual((events, status), ([], 1))
        module = self.module(
            "negative_sleep",
            'BVM_EXPORT("workload") void workload(void) { sleep_ms(-1); }',
        )
        events, _, status = parse_trace(self.host.run(module))
        self.assertEqual((events, status), ([], 1))

    def test_a_module_without_workload_never_runs(self):
        module = self.module(
            "no_workload", 'BVM_EXPORT("other") void other(void) { gpio_open(2, 1); }'
        )
        self.assertIn(
            'no exported function "workload"', wasm_module.problems(module.read_bytes())
        )
        events, _, status = parse_trace(self.host.run(module))
        self.assertEqual((events, status), ([], 1))


@unittest.skipUnless(WASI and WASM3, "needs BVM_WASI_SDK and BVM_WASM3_DIR")
class TestWasm3(RuntimeTests, unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = Path(cls.tmp.name)
        cls.host = Wasm3Host(cls.dir)


@unittest.skipUnless(
    WASI and WAMR and WAMR_HOST, "needs BVM_WASI_SDK, BVM_WAMR_DIR, a known host"
)
class TestWamrClassic(RuntimeTests, unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = Path(cls.tmp.name)
        cls.host = WamrHost(cls.dir, fast=False)


@unittest.skipUnless(
    WASI and WAMR and WAMR_HOST, "needs BVM_WASI_SDK, BVM_WAMR_DIR, a known host"
)
class TestWamrFast(RuntimeTests, unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = Path(cls.tmp.name)
        cls.host = WamrHost(cls.dir, fast=True)


# A stand-in for build.sh: writes the files a real build leaves in its
# output directory, except those named in $BVM_TEST_OMIT.
FAKE_BUILD = """#!/bin/bash
set -eu
out=$4
mkdir -p "$out"
for f in bvm_bench.ino.bootloader.bin bvm_bench.ino.partitions.bin boot_app0.bin \\
    bvm_bench.ino.bin; do
    case " ${BVM_TEST_OMIT:-} " in *" $f "*) continue ;; esac
    echo "$3 $f" > "$out/$f"
done
printf 'program_bytes=1\\nstatic_ram_bytes=1\\nimage_bytes=1\\nimage_sha256=x\\n' \\
    > "$out/footprint.txt"
printf 'flash_hz=80000000\\nflash_mode=qio\\nidf_version=5.5.6\\n' >> "$out/footprint.txt"
printf 'dispatch_region=iram\\ndispatch_symbol=f\\n' >> "$out/footprint.txt"
printf 'dispatch_address=0x1\\ndispatch_section=.x\\n' >> "$out/footprint.txt"
"""


@unittest.skipUnless(WASI and WASM3, "needs BVM_WASI_SDK and BVM_WASM3_DIR")
class TestBuildRecords(unittest.TestCase):
    """build_wasm.sh's records, with build.sh replaced by FAKE_BUILD."""

    def build(self, omit: str) -> tuple[subprocess.CompletedProcess, Path]:
        holder = tempfile.TemporaryDirectory()
        self.addCleanup(holder.cleanup)
        tmp = Path(holder.name)
        fake = tmp / "fake_build.sh"
        fake.write_text(FAKE_BUILD)
        fake.chmod(0o755)
        out = tmp / "out"
        env = dict(os.environ, BVM_BENCH_BUILD=str(fake), BVM_TEST_OMIT=omit)
        r = subprocess.run(
            [str(HERE / "build_wasm.sh"), "wasm3", "esp32", str(EMIT), str(out)],
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        return r, out

    def test_every_flashed_file_is_recorded(self):
        r, out = self.build("")
        self.assertEqual(r.returncode, 0, r.stderr)
        lines = (out / "images.sha256").read_text().splitlines()
        self.assertEqual(len(lines), 16)  # 3 workloads and 1 control x 4 files
        for line in lines:
            self.assertRegex(line, r"^[0-9a-f]{64}  (toggle|mix|pulse|control-mix255)/image/\S+$")
        # A stand-in builder never passes for a real build.
        self.assertIn("WARNING: BVM_BENCH_BUILD replaces build.sh", r.stderr)
        marker = (out / "firmware.sha256").read_text()
        self.assertEqual(marker, "test-stand-in-builder\n")
        record = (out / "build.txt").read_text().splitlines()
        self.assertIn("builder=override", record)
        self.assertNotIn("fake_build", (out / "build.txt").read_text())
        # The set's footprint, which a sweep holds every board to.
        foot = (out / "footprint.txt").read_text().splitlines()
        self.assertIn("engine=wasm3", foot)
        self.assertIn("flash_hz=80000000", foot)

    def test_a_missing_flashed_file_fails_the_build(self):
        r, out = self.build("boot_app0.bin")
        self.assertNotEqual(r.returncode, 0)
        self.assertFalse((out / "firmware.sha256").exists())
        listing = out / "images.sha256"
        text = listing.read_text() if listing.exists() else ""
        self.assertNotIn("boot_app0.bin", text)


@unittest.skipUnless(WASI, "needs BVM_WASI_SDK")
class TestModuleCheck(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def problems(self, source: str, *flags: str) -> list[str]:
        path = self.dir / "m.c"
        path.write_text('#include "bvm_imports.h"\n' + source)
        out = self.dir / "m.wasm"
        subprocess.run(
            [
                str(Path(WASI) / "bin" / "clang"),
                "--target=wasm32-unknown-unknown",
                "-mcpu=mvp",
                "-O2",
                "-nostdlib",
                "-Wl,--no-entry",
                "-Wl,--strip-all",
                "-I",
                str(HERE / "workloads"),
                *flags,
                "-o",
                str(out),
                str(path),
            ],
            check=True,
        )
        return wasm_module.problems(out.read_bytes())

    def test_refusals(self):
        other = (
            '__attribute__((import_module("env"), import_name("x"))) void x(void);\n'
            'BVM_EXPORT("workload") void workload(void) { x(); }'
        )
        self.assertIn("import env.x is not a bvm effect", self.problems(other))
        wrong = (
            '__attribute__((import_module("bvm"), import_name("gpio_read")))'
            " void r(int, int);\n"
            'BVM_EXPORT("workload") void workload(void) { r(1, 2); }'
        )
        self.assertTrue(
            any("bvm.gpio_read has type" in p for p in self.problems(wrong))
        )
        # Without -z stack-size=0 and --initial-memory=0 the linker gives
        # the module memory, and a static array gives it data.
        data = (
            "static volatile int table[4] = {1, 2, 3, 4};\n"
            'BVM_EXPORT("workload") int workload(void) { return table[gpio_read(4)]; }'
        )
        found = self.problems(data)
        self.assertTrue(any("linear memory" in p for p in found), found)
        self.assertIn("a data section", found)
        start = (
            'BVM_EXPORT("workload") void workload(void) {}\n'
            '__attribute__((export_name("extra"))) void extra(void) {}'
        )
        self.assertIn(
            "unexpected export 'extra'",
            self.problems(start, "-Wl,-z,stack-size=0", "-Wl,--initial-memory=0"),
        )
        two = 'BVM_EXPORT("workload") void workload(int pin) { gpio_open(pin, 1); }'
        self.assertTrue(
            any(
                '"workload" has type' in p
                for p in self.problems(
                    two, "-Wl,-z,stack-size=0", "-Wl,--initial-memory=0"
                )
            )
        )

    def test_leb128_must_be_a_u32(self):
        head = b"\0asm\x01\0\0\0"
        # Six bytes: a u32 takes at most five.
        self.assertEqual(
            wasm_module.problems(head + b"\x01\x80\x80\x80\x80\x80\x00"),
            ["malformed module: LEB128 number too long"],
        )
        # Five bytes whose last carries bits past 32: 0x7_FFFF_FFFF.
        self.assertEqual(
            wasm_module.problems(head + b"\x01\xff\xff\xff\xff\x7f"),
            ["malformed module: LEB128 number above 2^32 - 1"],
        )
        # The largest u32 itself still reads (then is too long a size).
        self.assertEqual(
            wasm_module.problems(head + b"\x01\xff\xff\xff\xff\x0f"),
            ["malformed module: truncated"],
        )

    def test_a_section_must_be_read_to_its_end(self):
        head = b"\0asm\x01\0\0\0"
        # A type section of zero types, with one byte more.
        self.assertEqual(
            wasm_module.problems(head + b"\x01\x02\x00\x00"),
            ["malformed module: bytes left over in the type section"],
        )
        # An empty global section with a stray byte is refused too.
        self.assertEqual(
            wasm_module.problems(head + b"\x06\x02\x00\x00"),
            ["malformed module: bytes left over in the global section"],
        )

    def test_an_export_name_may_appear_once(self):
        entry = b"\x08workload\x00\x00"
        module = b"\0asm\x01\0\0\0" + b"\x07" + bytes([1 + 2 * len(entry)])
        module += b"\x02" + entry + entry
        self.assertIn("export 'workload' appears twice", wasm_module.problems(module))

    def test_limits_flags_must_be_0_or_1(self):
        head = b"\0asm\x01\0\0\0"
        # A memory with flags 2 (shared) and a table with flags 3.
        self.assertEqual(
            wasm_module.problems(head + b"\x05\x03\x01\x02\x00"),
            ["malformed module: limits flags 0x2, not 0 or 1"],
        )
        self.assertEqual(
            wasm_module.problems(head + b"\x04\x04\x01\x70\x03\x00"),
            ["malformed module: limits flags 0x3, not 0 or 1"],
        )

    def test_malformed_input(self):
        self.assertEqual(
            wasm_module.problems(b"\0asm\x01\0\0\0\x01\x05\x01"),
            ["malformed module: truncated"],
        )
        self.assertEqual(
            wasm_module.problems(b"\x7fELF\x01\x01\x01\0"),
            ["not a WebAssembly version 1 module"],
        )
        self.assertEqual(
            wasm_module.problems(b"\0asm\x01\0\0\0\x0d\x00"),
            ["unknown section id 13", 'no exported function "workload"'],
        )


def main() -> int:
    global EMIT
    if len(sys.argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    EMIT = Path(sys.argv[1]).resolve()
    result = unittest.main(argv=[sys.argv[0], "-v"], exit=False).result
    # A runtime that could not be tested is not a pass.
    return 0 if result.wasSuccessful() and not result.skipped else 1


if __name__ == "__main__":
    sys.exit(main())
