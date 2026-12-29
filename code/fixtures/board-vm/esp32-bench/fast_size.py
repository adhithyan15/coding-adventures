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
a lost ``link_section`` would otherwise read as a saving. A negative figure
fails too. And the stack interpreter must not have become slower behind the
new code, by something it runs often moving to flash. That is checked as a
property of the relocations of its RAM sections, the list of what they reach::

    board_vm_run    the same targets, each as many times, in both builds
    board_vm_call   no target it did not reach before, the named ones apart

(Named today: the probe HAL's ``gpio_open``, which the compiler stops inlining
once the fast bridge calls it too. It runs when a pin is opened.) A port that runs nothing from RAM has no
loop section, and fails if a build of it has a ``board_vm_*`` section after
all, so a port cannot start placing loops in RAM unnoticed. Only sections of
that name are seen: a port that placed code in RAM under another (a
``.ramfunc`` of its own linker script) would not be. Code placed in
``.data`` counts as data RAM here; the copy of it in flash is not counted.

Those two rules are relative: they guard *the fast feature must not slow the
stack interpreter*, and a call added to a hot path in both builds passes them.
Changes to the hot paths in general are held by a **baseline**, one committed
file per port with a loop section (``hot_path_<port>.txt``): every target the
fast build's ``board_vm_run`` and ``board_vm_call`` reach, and how often. Any
difference fails, naming the entry. ``--update-baseline`` rewrites the files, so
an intended change is a reviewed diff in its commit. It accepts nothing else:
budgets and the relative rules still judge. The baseline counts calls and
addresses; it does not see a hot path get slower without reaching anything new.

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
from collections import Counter
from dataclasses import dataclass, field, replace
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


# The budgets: BVM27 1.4's measured figures with little slack in RAM (the Uno
# R4 has no more to give) and about a tenth in flash. The fast loop takes about
# 3.2 KB of the ESP32's IRAM and 2.5 KB of the Pico's SRAM.
PORTS = (
    Port("esp32", "bvm-esp", "xtensa-esp32-none-elf", ("-Zbuild-std=core",),
         Budget(data_ram=9_900, instr_ram=3_072, flash=38_500),
         ".iram1.board_vm_fast_run"),
    Port("pico", STABLE, "thumbv6m-none-eabi", (),
         Budget(data_ram=12_300, instr_ram=0, flash=33_000),
         ".data.board_vm_fast_run"),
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
    # What each of those sections' relocations reach, and how many times.
    targets: dict[str, Counter[str]] = field(default_factory=dict)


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


def normalised(target: str) -> str:
    """A relocation target without what differs between two builds of the same
    code: an offset, a crate's hash, a back-reference's position and the name
    of an anonymous constant."""
    target = re.sub(r"[+-]0x[0-9a-f]+$", "", target)
    target = re.sub(r"Cs[0-9A-Za-z]{8,}_", "C_", target)
    target = re.sub(r"B[0-9A-Za-z]{0,2}_", "B_", target)
    return re.sub(r"\.Lanon\.[0-9a-f]+\.\d+", ".Lanon", target)


def relocation_targets(output: str) -> dict[str, Counter[str]]:
    """``llvm-objdump -r``: what each ``board_vm_*`` section reaches outside
    itself, and from how many places.

    On Thumb a call site is its own relocation. On Xtensa an address is held
    once in the section's literal pool and each use of it is a relocation
    against the pool, so a second call to a function already called adds no
    pool entry: the uses are what is counted.
    """
    pools: dict[str, dict[int, str]] = {}
    uses: dict[str, list[str]] = {}
    section = literal = None
    for line in output.splitlines():
        header = re.match(r"^RELOCATION RECORDS FOR \[(.+)\]:$", line)
        if header:
            named = re.match(r"^(.*\.board_vm_[a-z_]+?)(\.literal)?$", header[1])
            # Unwind and debug tables name a section; they do not run it.
            runs = named and named[1].startswith((".data.", ".iram"))
            section = named[1] if runs else None
            literal = runs and named[2]
            continue
        fields = line.split(None, 2)
        if section is None or len(fields) != 3 or fields[0] == "OFFSET":
            continue
        value = fields[2].strip()
        if literal:
            pools.setdefault(section, {})[int(fields[0], 16)] = value
        else:
            uses.setdefault(section, []).append(value)

    found: dict[str, Counter[str]] = {}
    for name in pools.keys() | uses.keys():
        pool = pools.get(name, {})
        counted: Counter[str] = Counter()
        used: set[int] = set()
        for value in uses.get(name, []):
            entry = re.match(rf"^{re.escape(name)}\.literal(?:\+0x([0-9a-f]+))?$", value)
            if entry:
                offset = int(entry[1] or "0", 16)
                # A pool entry with no relocation is a number, not an address:
                # it reaches nothing.
                if offset not in pool:
                    continue
                used.add(offset)
                value = pool[offset]
            counted[normalised(value)] += 1
        # An entry no instruction names still reaches its target.
        counted.update(normalised(value) for offset, value in pool.items() if offset not in used)
        for target in [target for target in counted if target.startswith(name)]:
            del counted[target]
        if counted:
            found[name] = counted
    return found


# What ``call`` may reach in a fast build that it did not in a stack build:
# the end of the target's name, each with why.
CALL_MAY_GAIN = (
    # The probe HAL's method, outlined once the fast bridge is its second
    # caller. It runs when a pin is opened, not per read or write.
    "8BenchHalNtC_16board_vm_runtime8BoardHal9gpio_open",
)


def hot_code(port: Port, base: Sections, fast: Sections) -> list[str]:
    """What the port runs from RAM, compared between the two builds."""
    if port.loop_section is None:
        placed = sorted(set(base.named) | set(fast.named))
        return [
            f"{port.name}: {name} is in a build, but the port names no loop section"
            for name in placed
        ]
    failures = []
    prefix = port.loop_section.removesuffix("board_vm_fast_run")
    for short in ("board_vm_run", "board_vm_call"):
        section = prefix + short
        reached = [build.targets.get(section, Counter()) for build in (base, fast)]
        if not all(build.named.get(section) for build in (base, fast)) or not all(reached):
            failures.append(f"{port.name}: no {section}, or nothing it reaches, in a build")
            continue
        before, after = reached
        if short == "board_vm_run":
            changed = [
                f"reaches {name} {after[name]} times, not {before[name]},"
                for name in sorted(before.keys() | after.keys())
                if before[name] != after[name]
            ]
        else:
            changed = [
                f"gained {name}"
                for name in sorted(after.keys() - before.keys())
                if not name.endswith(CALL_MAY_GAIN)
            ]
        failures += [f"{port.name}: {section} {change} in the fast build" for change in changed]
    return failures


# The sections whose targets are written down.
BASELINED = ("board_vm_run", "board_vm_call")


def baseline_file(directory: Path, port: Port) -> Path:
    return directory / f"hot_path_{port.name}.txt"


def hot_paths(port: Port, fast: Sections) -> dict[tuple[str, str], int]:
    """``(section, target) -> times`` for the port's baselined sections."""
    prefix = port.loop_section.removesuffix("board_vm_fast_run")
    return {
        (prefix + short, target): times
        for short in BASELINED
        for target, times in fast.targets.get(prefix + short, Counter()).items()
    }


def write_baseline(path: Path, port: Port, fast: Sections) -> None:
    lines = [
        f"# What {port.name}'s fast build reaches from its hot RAM sections, and how often.",
        "# Written by: python3 fast_size.py --update-baseline. Review the diff.",
        "# section times target",
    ]
    lines += [
        f"{section} {times} {target}"
        for (section, target), times in sorted(hot_paths(port, fast).items())
    ]
    path.write_text("\n".join(lines) + "\n")


def read_baseline(path: Path) -> dict[tuple[str, str], int]:
    try:
        text = path.read_text()
    except OSError as error:
        raise Unmeasured(f"no baseline: {error} (see --update-baseline)") from error
    found: dict[tuple[str, str], int] = {}
    for number, line in enumerate(text.splitlines(), 1):
        if not line or line.startswith("#"):
            continue
        entry = re.match(r"^(\S+) ([1-9][0-9]*) (\S.*)$", line)
        if not entry or (entry[1], entry[3]) in found:
            raise Unmeasured(f"{path.name} line {number}: not an entry, or a repeat: {line!r}")
        found[entry[1], entry[3]] = int(entry[2])
    return found


def against_baseline(path: Path, port: Port, fast: Sections) -> list[str]:
    """Every difference between the fast build's hot paths and the file."""
    try:
        expected = read_baseline(path)
    except Unmeasured as error:
        return [f"{port.name}: {error}"]
    found = hot_paths(port, fast)
    failures = []
    for section, target in sorted(expected.keys() | found.keys()):
        before, after = expected.get((section, target)), found.get((section, target))
        if before == after:
            continue
        if before is None:
            change = f"added {target} ({after} times)"
        elif after is None:
            change = f"removed {target} ({before} times)"
        else:
            change = f"changed {target} from {before} to {after} times"
        failures.append(f"{port.name}: {section} {change}, against {path.name}")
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
    objdump = str(Path(size_tool).with_name("llvm-objdump"))

    def read(library: str, symbols: tuple[str, ...]) -> Sections:
        sections = read_sections(run([size_tool, "-A", library]), symbols)
        reached = relocation_targets(run([objdump, "-r", library]))
        return replace(sections, targets=reached)

    base = read(str(build(port, "size-probe", target_dir)), BOTH)
    library = str(build(port, "size-probe-fast", target_dir))
    fast = read(library, BOTH + FAST_ONLY)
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


def main(
    argv: list[str] | None = None,
    ports=PORTS,
    find_tool=llvm_size,
    take=measure,
    baselines: Path = HERE,
) -> int:
    """Measure and judge every port. The defaults are the real ones; the
    tests pass their own."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--target-dir", type=Path, default=HERE / "firmware" / "target" / "fast-size"
    )
    parser.add_argument(
        "--update-baseline", action="store_true", help="rewrite the hot_path_<port>.txt files"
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
        failures += hot_code(port, base, fast)
        if port.loop_section is not None:
            path = baseline_file(baselines, port)
            if args.update_baseline:
                write_baseline(path, port, fast)
            failures += against_baseline(path, port, fast)
    for failure in failures:
        print(f"FAIL: {failure}", file=sys.stderr)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
