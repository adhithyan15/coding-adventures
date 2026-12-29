#!/usr/bin/env python3
"""The size gate must refuse: each way of passing without having measured."""

import contextlib
import io
import tempfile
import unittest
from collections import Counter
from pathlib import Path

from fast_size import (
    BOTH,
    FAST_ONLY,
    PORTS,
    Budget,
    Sections,
    Unmeasured,
    added,
    against_baseline,
    baseline_file,
    build,
    build_environment,
    cargo_configs,
    main,
    misplaced,
    over_budget,
    read_sections,
    hot_code,
    relocation_targets,
    write_baseline,
)


def listing(*sections, member="board_vm_esp32_bench_firmware-1.o"):
    lines = [f"{member}   (ex lib.a):", "section   size   addr"]
    lines += [f"{name}   {size}   0" for name, size in sections]
    return "\n".join(lines + ["Total   1"]) + "\n"


def built(flash, data=100, instr=0, symbols=(), named=(), targets=()):
    values = dict(symbols)
    kinds = {"flash": flash, "instr_ram": instr, "data_ram": data}
    return Sections(kinds, values, dict(named), dict(targets))


def hot(port, run=("bvm_hook_now_ms",), call=("bvm_hook_gpio_open",)):
    """The stack interpreter's RAM sections and what they reach, for a port
    that has them; hand it to ``built`` as keyword arguments."""
    prefix = (port.loop_section or ".text.board_vm_fast_run").removesuffix("board_vm_fast_run")
    reached = {prefix + "board_vm_run": run, prefix + "board_vm_call": call}
    return {
        "named": {name: 100 for name in reached},
        "targets": {name: Counter(to) for name, to in reached.items()},
    }


PICO = next(port for port in PORTS if port.name == "pico")
# Targets as their symbols read after normalising: a runtime helper, the one
# HAL method ``call`` may newly reach, and each kind of thing it may not.
HELPER = ".text._RNvMsa_C_16board_vm_runtimeINtB_7RuntimeE13pop_gpio_mode"
HAL = ".text._RNvXC_fwNtB_8BenchHalNtC_16board_vm_runtime8BoardHal9gpio_open"
ESCAPES = {
    "a HAL method on the per-write path": HAL.replace("9gpio_open", "10gpio_write"),
    "a HAL method on the per-read path": HAL.replace("9gpio_open", "9gpio_read"),
    "another HAL's gpio_open": HAL.replace("8BenchHal", "8OtherHal"),
    "another crate's function": ".text._RNvNtC_11board_vm_ir9signature14call_signature",
    "the C library": "memcpy",
    "a core panic": ".text.unlikely._RNvNtC_4core9panicking18panic_bounds_check",
    "the runtime's own trait implementation":
        ".text._RNvXs_C_16board_vm_runtimeNtB_4SlotNtC_4core5Clone5clone",
}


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

    def test_every_board_has_a_budget(self):
        self.assertEqual({port.name for port in PORTS}, {"esp32", "pico", "uno-r4"})
        self.assertTrue(all(isinstance(port.budget, Budget) for port in PORTS))


def symbols_in(section, name="_RNv7Runtime12execute_fast"):
    return f"00000000 l     F {section}\t00000ca0 {name}\n"


class HotCode(unittest.TestCase):
    """What runs from RAM reaches in the fast build what it reached before."""

    def judged(self, **fast):
        return hot_code(PICO, built(0, **hot(PICO)), built(0, **hot(PICO, **fast)))

    def test_the_same_targets_pass(self):
        self.assertEqual(self.judged(), [])

    def test_the_loop_may_neither_gain_nor_lose_a_target(self):
        self.assertEqual(len(self.judged(run=("bvm_hook_now_ms", HAL))), 1)
        self.assertEqual(len(self.judged(run=("another",))), 2)

    def test_the_loop_may_not_reach_the_same_target_more_often(self):
        (failure,) = self.judged(run=("bvm_hook_now_ms", "bvm_hook_now_ms"))
        self.assertIn("2 times, not 1", failure)

    def test_call_may_not_reach_a_runtime_helper_it_did_not(self):
        self.assertEqual(len(self.judged(call=("bvm_hook_gpio_open", HELPER))), 1)

    def test_call_gains_nothing_that_is_not_named(self):
        for why, target in ESCAPES.items():
            with self.subTest(why):
                (failure,) = self.judged(call=("bvm_hook_gpio_open", target))
                self.assertIn(target, failure)

    def test_call_may_reach_the_named_method(self):
        self.assertEqual(self.judged(call=(HAL,)), [])

    def test_a_section_that_is_gone_or_reaches_nothing_fails(self):
        full = built(0, **hot(PICO))
        self.assertEqual(len(hot_code(PICO, full, built(0))), 2)
        self.assertEqual(len(hot_code(PICO, built(0), full)), 2)
        self.assertEqual(len(self.judged(run=())), 1)

    def test_a_port_without_a_loop_section_may_have_nothing_in_ram(self):
        uno = next(port for port in PORTS if port.name == "uno-r4")
        self.assertEqual(hot_code(uno, built(0), built(0)), [])
        for name in (".data.board_vm_run", ".data.board_vm_fast_run"):
            placed = built(0, named={name: 4})
            self.assertEqual(len(hot_code(uno, built(0), placed)), 1)
            self.assertEqual(len(hot_code(uno, placed, built(0))), 1)

    def test_each_use_of_a_literal_counts(self):
        def listing(*uses):
            lines = [
                "RELOCATION RECORDS FOR [.iram1.board_vm_run.literal]:",
                "00000000 R_XTENSA_32      push",
                "00000004 R_XTENSA_32      pop",
                "RELOCATION RECORDS FOR [.iram1.board_vm_run]:",
            ]
            lines += [f"0000001{n} R_XTENSA_SLOT0_OP .iram1.board_vm_run{use}"
                      for n, use in enumerate(uses)]
            return "\n".join(lines)

        def reached(*uses):
            return relocation_targets(listing(*uses))[".iram1.board_vm_run"]

        once = reached(".literal", ".literal+0x4", "+0x40")
        self.assertEqual(once, Counter(("push", "pop")))
        # A second call to a function already called adds no pool entry.
        self.assertEqual(reached(".literal", ".literal", ".literal+0x4")["push"], 2)
        # A literal with no relocation is a number and reaches nothing.
        self.assertEqual(reached(".literal", ".literal+0x4", ".literal+0x8"), once)

    def test_targets_are_read_without_what_differs_between_builds(self):
        listing = "\n".join(
            (
                "RELOCATION RECORDS FOR [.iram1.board_vm_run.literal]:",
                "OFFSET   TYPE             VALUE",
                "00000000 R_XTENSA_32      .text._RNvNtCsAAAAAAAAAAAAA_1a1f+0x10",
                "00000004 R_XTENSA_32      .rodata..Lanon.0123abc.5",
                "00000008 R_XTENSA_32      .iram1.board_vm_run.literal+0x4",
                "RELOCATION RECORDS FOR [.iram1.board_vm_run]:",
                "00000000 R_XTENSA_32      <a::B as c::D>::e",
                "RELOCATION RECORDS FOR [.ARM.exidx.data.board_vm_run]:",
                "00000000 R_ARM_PREL31     unwinding",
            )
        )
        self.assertEqual(
            relocation_targets(listing),
            {
                ".iram1.board_vm_run": Counter(
                    (".text._RNvNtC_1a1f", ".rodata..Lanon", "<a::B as c::D>::e")
                )
            },
        )


class Baseline(unittest.TestCase):
    """The fast build's hot paths are what the committed file says."""

    def judged(self, **now):
        with tempfile.TemporaryDirectory() as directory:
            path = baseline_file(Path(directory), PICO)
            write_baseline(path, PICO, built(0, **hot(PICO)))
            return against_baseline(path, PICO, built(0, **hot(PICO, **now)))

    def test_the_same_passes(self):
        self.assertEqual(self.judged(), [])

    def test_an_added_target_fails_and_is_named(self):
        (failure,) = self.judged(call=("bvm_hook_gpio_open", HELPER))
        self.assertIn(f"board_vm_call added {HELPER} (1 times)", failure)

    def test_a_removed_target_fails_and_is_named(self):
        (failure,) = self.judged(call=())
        self.assertIn("board_vm_call removed bvm_hook_gpio_open (1 times)", failure)

    def test_a_changed_count_fails_and_is_named(self):
        (failure,) = self.judged(run=("bvm_hook_now_ms", "bvm_hook_now_ms"))
        self.assertIn("board_vm_run changed bvm_hook_now_ms from 1 to 2 times", failure)

    def test_a_missing_or_unreadable_baseline_fails(self):
        fast = built(0, **hot(PICO))
        with tempfile.TemporaryDirectory() as directory:
            path = baseline_file(Path(directory), PICO)
            (failure,) = against_baseline(path, PICO, fast)
            self.assertIn("no baseline", failure)
            write_baseline(path, PICO, fast)
            entry = path.read_text().splitlines()[-1]
            for extra in (entry, "nonsense", ".data.board_vm_run 0 memcpy"):
                with self.subTest(extra):
                    write_baseline(path, PICO, fast)
                    path.write_text(path.read_text() + extra + "\n")
                    (failure,) = against_baseline(path, PICO, fast)
                    self.assertIn("not an entry, or a repeat", failure)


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

    def status(
        self, flash, find_tool=lambda: "llvm-size", fails_for=(), in_flash=(),
        update=True, directory=None, run=("bvm_hook_now_ms",),
    ):
        def take(port, _tool, _directory):
            if port.name in fails_for:
                raise Unmeasured("no toolchain")
            symbols = dict.fromkeys(BOTH, 100) | FAST_SYMBOLS
            section = ".text.x" if port.name in in_flash else port.loop_section or ".text.x"
            placed = hot(port, run=run) if port.loop_section else {}
            return (
                built(0, symbols=symbols, **placed),
                built(flash, symbols=symbols, **placed),
                symbols_in(section),
            )

        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            with tempfile.TemporaryDirectory() as scratch:
                return main(
                    ["--update-baseline"] if update else [],
                    find_tool=find_tool,
                    take=take,
                    baselines=Path(directory or scratch),
                )

    def test_within_every_budget_passes(self):
        self.assertEqual(self.status(20_000), 0)

    def test_only_an_update_accepts_a_changed_hot_path(self):
        changed = ("bvm_hook_now_ms",) * 2
        with tempfile.TemporaryDirectory() as directory:
            same = {"directory": directory}
            self.assertEqual(self.status(20_000, update=False, **same), 1)
            self.assertEqual(self.status(20_000, **same), 0)
            self.assertEqual(self.status(20_000, update=False, **same), 0)
            self.assertEqual(self.status(20_000, update=False, run=changed, **same), 1)
            self.assertEqual(self.status(20_000, run=changed, **same), 0)
            self.assertEqual(self.status(20_000, update=False, run=changed, **same), 0)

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
