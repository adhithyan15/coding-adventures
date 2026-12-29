#!/usr/bin/env python3
"""The size gate must refuse: each way of passing without having measured."""

import contextlib
import io
import tempfile
import unittest
from pathlib import Path

from fast_size import (
    BOTH,
    FAST_ONLY,
    PORTS,
    Budget,
    Sections,
    Unmeasured,
    added,
    build,
    build_environment,
    main,
    misplaced,
    over_budget,
    read_sections,
)


def listing(*sections, member="board_vm_esp32_bench_firmware-1.o"):
    lines = [f"{member}   (ex lib.a):", "section   size   addr"]
    lines += [f"{name}   {size}   0" for name, size in sections]
    return "\n".join(lines + ["Total   1"]) + "\n"


def built(flash, data=100, instr=0, symbols=()):
    values = dict(symbols)
    return Sections({"flash": flash, "instr_ram": instr, "data_ram": data}, values)


FAST_SYMBOLS = {
    "BVM_SIZE_CACHE": 2048,
    "BVM_SIZE_FORM": 320,
    "BVM_SIZE_WORKSPACE": 1204,
    "BVM_SIZE_FRAME": 256,
}


class Reading(unittest.TestCase):
    def test_sections_are_counted_by_kind_and_builtins_are_not(self):
        text = listing(
            (".text.a", 10),
            (".literal.a", 1),
            (".rodata.b", 4),
            (".iram1.run", 3),
            (".data.x", 5),
            (".bss.y", 7),
            (".debug_info", 999),
            (".rodata.BVM_SIZE_CURSOR", 80),
        ) + listing((".text.memcpy", 5000), member="compiler_builtins-9.o")
        read = read_sections(text, ("BVM_SIZE_CURSOR",))
        self.assertEqual(read.kinds, {"flash": 15, "instr_ram": 3, "data_ram": 12})
        self.assertEqual(read.symbols, {"BVM_SIZE_CURSOR": 80})

    def test_an_unknown_loaded_section_is_refused(self):
        with self.assertRaisesRegex(Unmeasured, "no known kind"):
            read_sections(listing((".rwtext.run", 2)), ())

    def test_a_section_without_a_leading_dot_is_refused(self):
        for name in ("ramfunc", "IRAM0"):
            with self.subTest(name), self.assertRaisesRegex(Unmeasured, "no known kind"):
                read_sections(listing((".text.a", 1), (name, 64)), ())

    def test_a_line_that_is_not_understood_is_refused(self):
        for line in ("two words 4 0", "name x 0", "stray"):
            with self.subTest(line), self.assertRaisesRegex(Unmeasured, "not understood"):
                read_sections(listing((".text.a", 1)) + line + "\n", ())

    def test_a_missing_size_symbol_is_refused(self):
        with self.assertRaisesRegex(Unmeasured, "BVM_SIZE_WORKSPACE"):
            read_sections(listing((".text.a", 1)), ("BVM_SIZE_WORKSPACE",))

    def test_an_empty_listing_is_refused(self):
        with self.assertRaises(Unmeasured):
            read_sections("", BOTH + FAST_ONLY)


class Gate(unittest.TestCase):
    def test_the_cost_is_the_difference_plus_the_statics(self):
        cost = added(built(1_000), built(31_000, data=156, symbols=FAST_SYMBOLS))
        self.assertEqual(cost, {"flash": 30_000, "instr_ram": 0, "data_ram": 3628})

    def test_a_fast_build_with_no_fast_code_is_refused(self):
        with self.assertRaisesRegex(Unmeasured, "kept no fast code"):
            added(built(1_000), built(1_000, symbols=FAST_SYMBOLS))

    def test_each_budget_fails_on_its_own_one_byte_over(self):
        for port in PORTS:
            at = vars(port.budget).copy()
            self.assertEqual(over_budget(port, at), [])
            for kind in at:
                over = dict(at, **{kind: at[kind] + 1})
                self.assertEqual(len(over_budget(port, over)), 1, (port.name, kind))

    def test_every_board_has_a_budget(self):
        self.assertEqual({port.name for port in PORTS}, {"esp32", "pico", "uno-r4"})
        self.assertTrue(all(isinstance(port.budget, Budget) for port in PORTS))


def symbols_in(section, name="_RNv7Runtime12execute_fast"):
    return f"00000000 l     F {section}\t00000ca0 {name}\n"


class Placement(unittest.TestCase):
    def test_the_loop_in_its_section_passes(self):
        for port in PORTS:
            table = symbols_in(port.loop_section or ".text.x")
            self.assertEqual(misplaced(port, table), [], port.name)

    def test_a_loop_in_flash_fails_where_it_belongs_in_ram(self):
        for port in PORTS:
            table = symbols_in(".text._RNv7Runtime12execute_fast")
            self.assertEqual(len(misplaced(port, table)), int(port.loop_section is not None))

    def test_a_closure_left_in_flash_fails(self):
        pico = next(port for port in PORTS if port.name == "pico")
        table = symbols_in(pico.loop_section) + symbols_in(".text.c", "_RNCNv12execute_fast0")
        self.assertEqual(len(misplaced(pico, table)), 1)

    def test_no_loop_symbol_fails(self):
        pico = next(port for port in PORTS if port.name == "pico")
        # A section symbol of the right name is not a function.
        table = "00000000 l    d  .data.board_vm_fast_run\t00000000 .data.x12execute_fast\n"
        self.assertEqual(len(misplaced(pico, table)), 1)


INJECTED = (
    "RUSTFLAGS",
    "CARGO_ENCODED_RUSTFLAGS",
    "CARGO_BUILD_RUSTFLAGS",
    "CARGO_BUILD_RUSTC_WRAPPER",
    "CARGO_TARGET_THUMBV6M_NONE_EABI_RUSTFLAGS",
    "CARGO_TARGET_XTENSA_ESP32_NONE_ELF_RUSTFLAGS",
    "CARGO_PROFILE_RELEASE_OPT_LEVEL",
    "CARGO_PROFILE_RELEASE_STRIP",
    "CARGO_UNSTABLE_BUILD_STD",
    "RUSTC",
    "RUSTC_WRAPPER",
    "RUSTC_WORKSPACE_WRAPPER",
)


class Environment(unittest.TestCase):
    def test_nothing_the_caller_sets_reaches_the_build(self):
        clean = {"PATH": "/bin", "HOME": "/home/x"}
        injected = clean | dict.fromkeys(INJECTED, "-Copt-level=0")
        self.assertEqual(build_environment(injected), build_environment(clean))
        self.assertEqual(build_environment(clean)["PATH"], "/bin")

    def test_the_build_runs_in_the_firmware_workspace_with_that_environment(self):
        calls = []

        def runner(command, env, cwd):
            calls.append((command, env, cwd))
            library = Path(env["CARGO_TARGET_DIR"], PORTS[1].target, "release")
            library.mkdir(parents=True)
            (library / "libboard_vm_esp32_bench_firmware.a").touch()

        with tempfile.TemporaryDirectory() as directory:
            build(PORTS[1], "size-probe", Path(directory), runner=runner)
        (_, env, cwd), = calls
        self.assertEqual(cwd.name, "firmware")
        self.assertEqual(env["CARGO_PROFILE_RELEASE_OPT_LEVEL"], "s")
        self.assertEqual(env["CARGO_ENCODED_RUSTFLAGS"], "")


class ExitStatus(unittest.TestCase):
    """The whole gate, with the build replaced by figures."""

    def status(self, flash, find_tool=lambda: "llvm-size", fails_for=(), in_flash=()):
        def take(port, _tool, _directory):
            if port.name in fails_for:
                raise Unmeasured("no toolchain")
            symbols = dict.fromkeys(BOTH, 100) | FAST_SYMBOLS
            section = ".text.x" if port.name in in_flash else port.loop_section or ".text.x"
            return built(0, symbols=symbols), built(flash, symbols=symbols), symbols_in(section)

        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            return main([], find_tool=find_tool, take=take)

    def test_within_every_budget_passes(self):
        self.assertEqual(self.status(20_000), 0)

    def test_one_loop_in_flash_fails(self):
        self.assertEqual(self.status(20_000, in_flash=("esp32",)), 1)

    def test_one_port_over_fails(self):
        self.assertEqual(self.status(34_000), 1)

    def test_one_port_unmeasured_fails(self):
        self.assertEqual(self.status(20_000, fails_for=("pico",)), 1)

    def test_no_size_tool_fails(self):
        def missing():
            raise Unmeasured("no llvm-size")

        self.assertEqual(self.status(20_000, find_tool=missing), 1)


if __name__ == "__main__":
    unittest.main()
