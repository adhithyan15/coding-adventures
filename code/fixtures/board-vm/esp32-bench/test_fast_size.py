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
    cargo_configs,
    main,
    misplaced,
    over_budget,
    read_sections,
    shrunk,
)


def listing(*sections, member="board_vm_esp32_bench_firmware-1.o"):
    lines = [f"{member}   (ex lib.a):", "section   size   addr"]
    lines += [f"{name}   {size}   0" for name, size in sections]
    return "\n".join(lines + ["Total   1"]) + "\n"


def built(flash, data=100, instr=0, symbols=(), named=()):
    values = dict(symbols)
    kinds = {"flash": flash, "instr_ram": instr, "data_ram": data}
    return Sections(kinds, values, dict(named))


def hot(port, run=4000, call=1000):
    """The stack interpreter's RAM sections, as a port that has them."""
    prefix = (port.loop_section or ".text.board_vm_fast_run").removesuffix("board_vm_fast_run")
    return {prefix + "board_vm_run": run, prefix + "board_vm_call": call}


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

    def test_the_runtimes_named_sections_are_recorded(self):
        read = read_sections(listing((".data.board_vm_run", 9), (".data.other", 1)), ())
        self.assertEqual(read.named, {".data.board_vm_run": 9})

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

    def test_a_negative_figure_fails(self):
        for port in PORTS:
            for kind in vars(port.budget):
                cost = dict(vars(port.budget), **{kind: -1})
                self.assertEqual(len(over_budget(port, cost)), 1, (port.name, kind))

    def test_hot_code_may_shrink_only_by_what_is_named(self):
        for port in PORTS:
            if port.loop_section is None:
                self.assertEqual(shrunk(port, built(0), built(0)), [])
                continue
            allowed = dict(port.may_shrink)
            base = built(0, named=hot(port))
            for short, size in (("run", 4000), ("call", 1000)):
                named = allowed.get(f"board_vm_{short}", 0)
                at = built(0, named=hot(port, **{short: size - named}))
                over = built(0, named=hot(port, **{short: size - named - 1}))
                self.assertEqual(shrunk(port, base, at), [], (port.name, short))
                self.assertEqual(len(shrunk(port, base, over)), 1, (port.name, short))

    def test_hot_code_that_left_its_section_fails(self):
        pico = next(port for port in PORTS if port.name == "pico")
        base = built(0, named=hot(pico))
        self.assertEqual(len(shrunk(pico, base, built(0))), 2)
        self.assertEqual(len(shrunk(pico, built(0), base)), 2)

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
            environ = {"CARGO_HOME": directory}
            build(PORTS[1], "size-probe", Path(directory), runner=runner, environ=environ)
        (_, env, cwd), = calls
        self.assertEqual(cwd.name, "firmware")
        self.assertEqual(env["CARGO_PROFILE_RELEASE_OPT_LEVEL"], "s")
        self.assertEqual(env["CARGO_ENCODED_RUSTFLAGS"], "")


class ConfigFiles(unittest.TestCase):
    """No cargo config file may apply to a measured build."""

    def test_one_in_cargo_home_stops_the_build(self):
        for name in ("config.toml", "config"):
            with self.subTest(name), tempfile.TemporaryDirectory() as directory:
                Path(directory, name).write_text('[build]\nrustc = "/bin/false"\n')

                def runner(*_args, **_kwargs):
                    self.fail("the build ran")

                with self.assertRaisesRegex(Unmeasured, "config file"):
                    build(
                        PORTS[1], "size-probe", Path(directory), runner=runner,
                        environ={"CARGO_HOME": directory},
                    )

    def test_one_above_the_working_directory_or_under_home_is_found(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            for place in (root / "a" / ".cargo", root / "home" / ".cargo"):
                place.mkdir(parents=True)
                (place / "config.toml").touch()
            found = cargo_configs({"HOME": str(root / "home")}, root / "a" / "b")
            self.assertEqual(
                found,
                [root / "a" / ".cargo" / "config.toml", root / "home" / ".cargo" / "config.toml"],
            )


class ExitStatus(unittest.TestCase):
    """The whole gate, with the build replaced by figures."""

    def status(self, flash, find_tool=lambda: "llvm-size", fails_for=(), in_flash=()):
        def take(port, _tool, _directory):
            if port.name in fails_for:
                raise Unmeasured("no toolchain")
            symbols = dict.fromkeys(BOTH, 100) | FAST_SYMBOLS
            section = ".text.x" if port.name in in_flash else port.loop_section or ".text.x"
            named = hot(port)
            return (
                built(0, symbols=symbols, named=named),
                built(flash, symbols=symbols, named=named),
                symbols_in(section),
            )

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
