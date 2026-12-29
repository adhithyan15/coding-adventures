#!/usr/bin/env python3
"""BVM25 5.4: what the fast form costs each board, held to a budget.

No board enables the fast form yet, so no shipped image contains it. This
builds the bench firmware's size probe (``firmware/src/size_probe.rs``) twice
for each port, with that port's limits, HAL and features::

    live,board-X,size-probe        the stack interpreter's entries only
    live,board-X,size-probe-fast   the same, plus the fast form's

and subtracts one from the other. Three figures come out of each port::

    data RAM   the image cache, the frame's owner, the workspace, and whatever
               the build's own .data and .bss grew by
    instr RAM  what the .iram sections grew by
    flash      what code, literals and read-only data grew by

Each has a budget below. Where a port places its loops in RAM
(``hot-path-in-ram``), the fast loop's symbol must also be in its RAM section:
a lost ``link_section`` would otherwise read as a saving. For the same reason
a negative figure fails, and so does the stack interpreter's own code in RAM
getting smaller in the fast build (something it runs often may have moved to
flash), except by an amount each port names with its cause. Code placed in
``.data`` counts as data RAM here; the copy of it in flash is not counted.

The script **fails closed**: a port it cannot build,
a toolchain it cannot find, a section it does not recognise, a size symbol
that is missing, or a fast build that holds no more code than the baseline
(the probe measured nothing) are all failures, never skips.

These are link-time-optimised static libraries, which is how the Pico's image
is linked; the two Arduino images link without it, so their flash figures
will differ somewhat. BVM25 5.5 records what the real images report.

Run: ``python3 code/fixtures/board-vm/esp32-bench/fast_size.py``. It needs the
Rust toolchains ``build.sh`` uses (1.100.0 with the two thumb targets and
llvm-tools, and espup's ``bvm-esp``). It builds only; it touches no board.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
from dataclasses import dataclass, field
from pathlib import Path

HERE = Path(__file__).resolve().parent
LIBRARY = "libboard_vm_esp32_bench_firmware.a"
STABLE = "1.100.0"


class Unmeasured(Exception):
    """A figure could not be taken. Never treated as within budget."""


@dataclass(frozen=True)
class Budget:
    data_ram: int
    instr_ram: int
    flash: int


@dataclass(frozen=True)
class Port:
    name: str
    toolchain: str
    target: str
    extra: tuple[str, ...]
    budget: Budget
    # Where the fast loop must land; None where the port runs it from flash.
    loop_section: str | None
    # How much smaller each of the stack interpreter's RAM sections may be in
    # the fast build, in bytes. Every entry needs its cause beside it.
    may_shrink: tuple[tuple[str, int], ...] = ()


# The budgets: BVM27 1.4's measured figures with little slack in RAM (the Uno
# R4 has no more to give) and about a tenth in flash. The fast loop takes about
# 3.2 KB of the ESP32's IRAM and 2.5 KB of the Pico's SRAM.
PORTS = (
    Port("esp32", "bvm-esp", "xtensa-esp32-none-elf", ("-Zbuild-std=core",),
         Budget(data_ram=9_900, instr_ram=3_072, flash=38_500),
         ".iram1.board_vm_fast_run",
         may_shrink=(
             # The Xtensa back end lays the loop out differently (362 bytes);
             # it calls the same functions, compared relocation by relocation
             # on 2026-12-29.
             ("board_vm_run", 400),
             # BenchHal::gpio_open gains a second caller, the fast bridge,
             # and is no longer inlined (105 bytes). It runs when a pin is
             # opened, not per write.
             ("board_vm_call", 128),
         )),
    Port("pico", STABLE, "thumbv6m-none-eabi", (),
         Budget(data_ram=12_300, instr_ram=0, flash=33_000),
         ".data.board_vm_fast_run",
         # BenchHal::gpio_open, as on the ESP32 (92 bytes).
         may_shrink=(("board_vm_call", 128),)),
    Port("uno-r4", STABLE, "thumbv7em-none-eabihf", (),
         Budget(data_ram=3_700, instr_ram=0, flash=33_000),
         None),
)

# A fast build that added less than this did not keep the translator and the
# loop: the probe is broken, and a small figure would pass every budget.
LEAST_FLASH = 12_000

# The symbols the probe exports, and which build has them.
BOTH = ("BVM_SIZE_RUNTIME", "BVM_SIZE_CURSOR")
FAST_ONLY = ("BVM_SIZE_CACHE", "BVM_SIZE_FORM", "BVM_SIZE_WORKSPACE", "BVM_SIZE_FRAME")

# Section name prefixes: what each is counted as. None is not loaded.
KINDS = (
    (".ARM.attributes", None),
    (".ARM.exidx", "flash"),
    (".ARM.extab", "flash"),
    (".text", "flash"),
    (".literal", "flash"),
    (".rodata", "flash"),
    (".iram", "instr_ram"),
    (".data", "data_ram"),
    (".bss", "data_ram"),
    (".comment", None),
    (".debug", None),
    (".note", None),
    (".llvmbc", None),
    (".llvmcmd", None),
    (".xtensa.info", None),
    (".xt.", None),
)


@dataclass(frozen=True)
class Sections:
    """One build: bytes loaded by kind, and the size symbols' values."""

    kinds: dict[str, int]
    symbols: dict[str, int]
    # The runtime's own named sections (``…board_vm_run`` and the like).
    named: dict[str, int] = field(default_factory=dict)


def read_sections(size_output: str, symbol_names: tuple[str, ...]) -> Sections:
    """``llvm-size -A`` of a static library.

    ``compiler_builtins`` is left out: a static library carries all of it,
    whatever is used, so it says nothing about either build.

    Only the member headings, the column headings and the totals are passed
    over. Every other line must be a section of a known kind: a section need
    not be named with a leading dot (``ramfunc``, ``IRAM0``), and one passed
    over for its name would be RAM counted nowhere.
    """
    kinds = {"flash": 0, "instr_ram": 0, "data_ram": 0}
    symbols: dict[str, int] = {}
    named: dict[str, int] = {}
    member = None
    for line in size_output.splitlines():
        header = re.match(r"^(\S+)\s+\(ex .*\):$", line)
        if header:
            member = header[1]
            continue
        fields = line.split()
        if not fields or fields == ["section", "size", "addr"]:
            continue
        if len(fields) == 2 and fields[0] == "Total" and fields[1].isdigit():
            continue
        if len(fields) != 3 or not fields[1].isdigit():
            raise Unmeasured(f"a line of llvm-size's output is not understood: {line!r}")
        if member is None:
            raise Unmeasured("a section before any archive member")
        if member.startswith("compiler_builtins-"):
            continue
        name, size = fields[0], int(fields[1])
        marker = re.search(r"\.(BVM_SIZE_[A-Z]+)$", name)
        if marker:
            # The probe's own carrier: its size is the figure, not a cost.
            symbols[marker[1]] = size
            continue
        if re.search(r"\.board_vm_[a-z_]+$", name):
            named[name] = named.get(name, 0) + size
        for prefix, kind in KINDS:
            if name.startswith(prefix):
                if kind:
                    kinds[kind] += size
                break
        else:
            if size:
                raise Unmeasured(f"section {name} ({size} bytes) is of no known kind")
    missing = [name for name in symbol_names if not symbols.get(name)]
    if missing:
        raise Unmeasured(f"no size symbol {', '.join(missing)}")
    return Sections(kinds, symbols, named)


def added(base: Sections, fast: Sections) -> dict[str, int]:
    """What the fast build costs over the baseline."""
    cost = {kind: fast.kinds[kind] - base.kinds[kind] for kind in base.kinds}
    if cost["flash"] < LEAST_FLASH:
        raise Unmeasured(
            f"the fast build added {cost['flash']} bytes of flash: the probe kept no fast code"
        )
    # The statics a board must own for the fast form. The frame is a field of
    # the form, so it is not added a second time; the runtime's and the
    # cursor's growth is in .data already, where the firmware keeps them.
    cost["data_ram"] += sum(
        fast.symbols[name]
        for name in ("BVM_SIZE_CACHE", "BVM_SIZE_FORM", "BVM_SIZE_WORKSPACE")
    )
    return cost


def over_budget(port: Port, cost: dict[str, int]) -> list[str]:
    failures = []
    for kind, limit in vars(port.budget).items():
        if cost[kind] > limit:
            failures.append(f"{port.name}: {kind} {cost[kind]} is over its budget of {limit}")
        elif cost[kind] < 0:
            failures.append(
                f"{port.name}: {kind} {cost[kind]} is negative: the fast build lost something"
            )
    return failures


def misplaced(port: Port, symbol_table: str) -> list[str]:
    """``llvm-objdump --syms`` of the fast build: is the fast loop where the
    port puts it? Every function of that name must be, closures included, and
    there must be one, so that a renamed or inlined loop does not pass."""
    if port.loop_section is None:
        return []
    sections = []
    for line in symbol_table.splitlines():
        fields = line.split()
        if "F" in fields[1:-3] and "12execute_fast" in fields[-1]:
            sections.append(fields[-3])
    if not sections:
        return [f"{port.name}: no fast loop symbol to place"]
    return [
        f"{port.name}: the fast loop is in {section}, not {port.loop_section}"
        for section in sections
        if section != port.loop_section
    ]


def shrunk(port: Port, base: Sections, fast: Sections) -> list[str]:
    """Where the port runs the stack interpreter from RAM, its sections there
    must be in both builds, and no smaller in the fast one than is named."""
    if port.loop_section is None:
        return []
    failures = []
    prefix = port.loop_section.removesuffix("board_vm_fast_run")
    allowed = dict(port.may_shrink)
    for short in ("board_vm_run", "board_vm_call"):
        before, after = (build.named.get(prefix + short, 0) for build in (base, fast))
        if not before or not after:
            failures.append(f"{port.name}: no {prefix + short} in a build ({before}, {after})")
        elif before - after > allowed.get(short, 0):
            failures.append(
                f"{port.name}: {prefix + short} is {before - after} bytes smaller in the "
                f"fast build, over the {allowed.get(short, 0)} named"
            )
    return failures


def run(command: list[str], env: dict[str, str] | None = None, cwd: Path | None = None) -> str:
    try:
        done = subprocess.run(command, capture_output=True, text=True, env=env, cwd=cwd)
    except OSError as error:
        raise Unmeasured(f"{command[0]}: {error}") from error
    if done.returncode != 0:
        raise Unmeasured(f"{' '.join(command)} failed:\n{done.stderr[-4000:]}")
    return done.stdout


def llvm_size() -> str:
    sysroot = run(["rustc", f"+{STABLE}", "--print", "sysroot"]).strip()
    found = sorted(Path(sysroot).glob("lib/rustlib/*/bin/llvm-size"))
    if len(found) != 1:
        raise Unmeasured(f"no llvm-size under {sysroot} (rustup component add llvm-tools)")
    return str(found[0])


# What a caller may have set that changes the machine code being weighed, or
# the compiler that makes it.
CALLER_SETTINGS = re.compile(
    r"^(RUSTFLAGS|RUSTC|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER"
    r"|CARGO_ENCODED_RUSTFLAGS|CARGO_BUILD_.*|CARGO_PROFILE_.*"
    r"|CARGO_TARGET_.*|CARGO_UNSTABLE_.*)$"
)

# Set, not merely cleared: an environment variable outranks a config file, so
# these also undo a ``config.toml`` in CARGO_HOME, which no working directory
# keeps cargo from reading. They restate firmware/Cargo.toml's release profile.
FIXED_SETTINGS = {
    "CARGO_ENCODED_RUSTFLAGS": "",
    "RUSTC_WRAPPER": "",
    "RUSTC_WORKSPACE_WRAPPER": "",
    "CARGO_PROFILE_RELEASE_OPT_LEVEL": "s",
    "CARGO_PROFILE_RELEASE_LTO": "true",
    "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "1",
    "CARGO_PROFILE_RELEASE_PANIC": "abort",
    "CARGO_PROFILE_RELEASE_DEBUG": "false",
    "CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS": "false",
    "CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS": "false",
    "CARGO_PROFILE_RELEASE_INCREMENTAL": "false",
}


def build_environment(environ: dict[str, str]) -> dict[str, str]:
    """The environment a measured build runs in."""
    kept = {
        name: value
        for name, value in environ.items()
        if not CALLER_SETTINGS.match(name)
    }
    return kept | FIXED_SETTINGS


def cargo_configs(environ: dict[str, str], cwd: Path) -> list[Path]:
    """Every config file cargo would read for a build run in ``cwd``: those of
    ``cwd`` and each directory above it, and CARGO_HOME's."""
    home = environ.get("CARGO_HOME") or str(Path(environ.get("HOME") or Path.home()) / ".cargo")
    directories = [above / ".cargo" for above in (cwd, *cwd.parents)]
    # A relative CARGO_HOME is relative to where cargo runs.
    directories.append(cwd / home)
    return sorted(
        {
            directory / name
            for directory in directories
            for name in ("config", "config.toml")
            if os.path.lexists(directory / name)
        }
    )


def build(
    port: Port,
    feature: str,
    target_dir: Path,
    runner=None,
    environ: dict[str, str] | None = None,
) -> Path:
    environ = dict(os.environ) if environ is None else environ
    env = build_environment(environ)
    # A config file can name another compiler or give one package its own
    # profile, and not every such setting has a variable that outranks it. So
    # there may be none: nothing this repository builds needs one.
    found = cargo_configs(env, HERE / "firmware")
    if found:
        raise Unmeasured(
            "a cargo config file would change the build; move it, or set "
            f"CARGO_HOME to a directory without one: {', '.join(map(str, found))}"
        )
    directory = target_dir / f"{port.name}-{feature}"
    env["CARGO_TARGET_DIR"] = str(directory)
    library = directory / port.target / "release" / LIBRARY
    library.unlink(missing_ok=True)
    (runner or run)(
        [
            "cargo", f"+{port.toolchain}", "rustc", "--locked", "--offline", "--release",
            "--manifest-path", str(HERE / "firmware" / "Cargo.toml"),
            "--crate-type", "staticlib", "--target", port.target, *port.extra,
            "--features", f"live,board-{port.name},{feature}",
        ],
        env=env,
        # Cargo reads .cargo/config from the working directory upwards.
        cwd=HERE / "firmware",
    )
    if not library.is_file():
        raise Unmeasured(f"the build made no {library}")
    return library


def measure(port: Port, size_tool: str, target_dir: Path) -> tuple[Sections, Sections, str]:
    """Both builds' sections, and the fast build's symbol table."""
    base = read_sections(
        run([size_tool, "-A", str(build(port, "size-probe", target_dir))]), BOTH
    )
    library = str(build(port, "size-probe-fast", target_dir))
    fast = read_sections(run([size_tool, "-A", library]), BOTH + FAST_ONLY)
    objdump = str(Path(size_tool).with_name("llvm-objdump"))
    return base, fast, run([objdump, "--syms", library])


def report(port: Port, base: Sections, fast: Sections, cost: dict[str, int]) -> str:
    sizes = " ".join(
        f"{name.removeprefix('BVM_SIZE_').lower()}={fast.symbols[name]}"
        for name in BOTH + FAST_ONLY
    )
    grew = " ".join(
        f"{name.removeprefix('BVM_SIZE_').lower()}+{fast.symbols[name] - base.symbols[name]}"
        for name in BOTH
    )
    figures = " ".join(
        f"{kind}={cost[kind]}/{limit}" for kind, limit in vars(port.budget).items()
    )
    return f"{port.name}: {figures}\n  {sizes} ({grew})"


def main(argv: list[str] | None = None, ports=PORTS, find_tool=llvm_size, take=measure) -> int:
    """Measure and judge every port. The defaults are the real ones; the
    tests pass their own."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--target-dir", type=Path, default=HERE / "firmware" / "target" / "fast-size"
    )
    args = parser.parse_args(argv)
    failures: list[str] = []
    try:
        size_tool = find_tool()
    except Unmeasured as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1
    for port in ports:
        try:
            base, fast, symbols = take(port, size_tool, args.target_dir.resolve())
            cost = added(base, fast)
        except Unmeasured as error:
            failures.append(f"{port.name}: not measured: {error}")
            continue
        print(report(port, base, fast, cost))
        failures += over_budget(port, cost) + misplaced(port, symbols)
        failures += shrunk(port, base, fast)
    for failure in failures:
        print(f"FAIL: {failure}", file=sys.stderr)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
