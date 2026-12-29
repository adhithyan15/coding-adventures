"""BVM21: what every interpreter sweep shares, and what a cell must show.

`micropython/sweep.py` and `espruino/sweep.py` run a board's cells and record
the run in <run-dir>/meta.json, as a BVM20 run does: the interpreter, the
commit, the files of the bench and the Rust crates that differed from it, the
SHA-256 of the image flashed (<image-dir>/firmware.sha256) and of the host
tool, and the status: "running" until the end, then "complete" only if every
cell succeeded. compare_interp.py refuses a run that is not complete or was
made from a dirty tree. The record names no port and holds no tool output: a
port's path can carry the adapter's serial number. Why a cell failed, in
full, goes to standard output only. <run-dir> must be new or empty, as for
bench.py, so a run's raw files are all from that run.

The rules a cell's boot chunk must meet live here too, because the sweep and
the comparison both apply them: the flash clock and read mode, the core the
bench runs on and, for the engines of BVM21a, the integer width. Before its
cells a sweep flashes the controls of controls.py and records that each was
refused.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import re
import subprocess
import time
from collections.abc import Callable
from pathlib import Path

BENCH = Path(__file__).resolve().parents[1]
WORKLOADS = ("toggle", "mix", "pulse")


def _load(name: str, path: Path):
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# board_text.py and analyze.py live one directory up, controls.py beside this.
printable = _load("board_text", BENCH / "board_text.py").printable
analyze = _load("analyze", BENCH / "analyze.py")
controls = _load("controls", Path(__file__).resolve().parent / "controls.py")


def line_fields(line: bytes) -> dict[str, str]:
    """A boot line's key=value words, escaped for printing."""
    pairs = (f.split(b"=", 1) for f in line.split() if b"=" in f)
    return {
        printable(k.decode("latin-1")): printable(v.decode("latin-1")) for k, v in pairs
    }


# What a build may record as dispatch_region (placement.py; "none" is what
# build.sh writes for Board VM's native builds, which have no loop to place).
DISPATCH_REGIONS = ("iram", "flash", "ram", "mixed", "none")
# The only modes with no dispatch loop.
NO_DISPATCH_MODES = ("native", "handwritten")
# How each interpreter's variants are named in the chunks and the raw files.
INTERPRETERS = {
    "micropython": ("mpy", ("bytecode", "native", "viper")),
    "espruino": ("espruino", ("source", "ram", "flash")),
    # The same tree and library with the interpreter itself compiled -O2
    # (build_espruino.sh, BVM_ESPRUINO_OPT=O2): its own engine, so a stock
    # figure is never replaced by an optimised one, only set beside it.
    "espruino_o2": ("espruino_o2", ("source", "ram", "flash")),
    # WebAssembly (interp/wasm): one runtime build per run, so one variant.
    "wasm3": ("wasm3", ("interp",)),
    "wamr_classic": ("wamr", ("classic",)),
    "wamr_fast": ("wamr", ("fast",)),
    # BVM21a's engines, in their base forms. Each engine's work item adds its
    # variant rows (_iram, _o2) with the build that makes them.
    "lua": ("lua", ("source", "luac")),
    "lua32": ("lua32", ("source", "luac")),
    "berry": ("berry", ("source", "bytecode")),
    "berry32": ("berry32", ("source", "bytecode")),
    "jerry": ("jerry", ("source", "snapshot", "snapshot_ram")),
    "atomvm": ("atomvm", ("beam",)),
}
# Engines hosted in Board VM's own bench firmware (build.sh <board> hosted):
# the program is loaded inside the first trial and the glue reports the cost.
HOSTED = frozenset(
    ("wasm3", "wamr_classic", "wamr_fast", "lua", "lua32", "berry", "berry32", "jerry")
)
# The integer width every boot chunk of an engine must report (int_bits=).
INT_BITS = {
    "lua": "64",
    "lua32": "32",
    "berry": "64",
    "berry32": "32",
    "jerry": "f64",
    "atomvm": "i64",
}
# The ESP32 engines whose core is recorded and printed but not held to core 1:
# Espruino pins its task to core 0 in its own source (BVM21a, "The headline
# rule").
CORE_UNGATED = frozenset(("espruino", "espruino_o2"))


# The Espruino engines, and what each image's boot chunk says of itself (opt=).
ESPRUINO_OPT = {"espruino": "Og", "espruino_o2": "O2"}

# What a build's footprint.txt must say before a run of it starts.
BUILD_KEYS = (
    "engine",
    "opt_flags",
    "idf_version",
    "flash_hz",
    "flash_mode",
    "dispatch_region",
)
# Kept too when an image has them; analyze.py requires a Pico's boot stage.
OPTIONAL_BUILD_KEYS = (
    "flash_boot2",
    "flash_boot2_sha256",
    "dispatch_symbol",
    "dispatch_address",
    "dispatch_section",
)
# Keys one engine's build on one board must also carry. MicroPython's ESP32
# image compiles in components no commit pins, so their hashes are required.
BOARD_BUILD_KEYS = {("micropython", "esp32"): ("managed_components",)}
# "<name>:<sha256>[,...]", one entry per component directory.
COMPONENTS = re.compile(
    r"(?:[A-Za-z0-9_.-]+:[0-9a-f]{64})(?:,[A-Za-z0-9_.-]+:[0-9a-f]{64})*"
)


def build_problems(build: dict, engine: str | None, board: str | None) -> list[str]:
    """What a build record lacks or cannot be read."""
    need = BUILD_KEYS + BOARD_BUILD_KEYS.get((engine, board), ())
    missing = [k for k in need if not build.get(k)]
    problems = [f"lacks {', '.join(missing)}"] if missing else []
    named = build.get("managed_components")
    if named and not (isinstance(named, str) and COMPONENTS.fullmatch(named)):
        problems.append("has an unreadable managed_components")
    return problems


def read_build(
    image: Path, engine: str | None = None, board: str | None = None
) -> dict[str, str]:
    """An image directory's footprint.txt, as far as the build record's keys;
    ValueError if a line is missing, so an image that does not say how it was
    built is never measured. `engine` and `board` add BOARD_BUILD_KEYS."""
    extra = BOARD_BUILD_KEYS.get((engine, board), ())
    build = {}
    for line in (image / "footprint.txt").read_text().splitlines():
        key, eq, value = line.partition("=")
        if eq and key in BUILD_KEYS + OPTIONAL_BUILD_KEYS + extra:
            build[key] = value
    problems = build_problems(build, engine, board)
    if problems:
        raise ValueError(f"footprint.txt {'; '.join(problems)}")
    return build


def boot_flash_problem(path: Path, build: dict[str, str]) -> str | None:
    """Why a cell's boot chunks do not show the flash clock the image was
    built with. Every boot line must carry both fields; a board that says
    nothing is not measured, and one that disagrees ran another image."""
    lines = [
        line for line in path.read_bytes().split(b"\n") if line.startswith(b"#BVMBOOT ")
    ]
    if not lines:
        return "no boot chunk, so no flash clock"
    for line in lines:
        boot = line_fields(line)
        for key in ("flash_hz", "flash_mode"):
            if key not in boot:
                return f"boot chunk has no {key}"
            if boot[key] != build[key]:
                return f"boot chunk says {key}={boot[key]}, built for {build[key]}"
    return None


def gate_problems(interpreter: str | None, board: str, boot: dict) -> list[str]:
    """Why a boot chunk does not show the core and integer width the mode
    must run with. `interpreter` is None for Board VM's own builds."""
    problems = []
    core = boot.get("core", "")
    if not (core.isascii() and core.isdigit()):
        problems.append("boot chunk has no readable core")
    elif board == "esp32" and interpreter not in CORE_UNGATED and core != "1":
        problems.append(f"boot chunk says core={core}, not 1")
    want = INT_BITS.get(interpreter)
    if want is not None and boot.get("int_bits") != want:
        problems.append(
            f"boot chunk says int_bits={boot.get('int_bits', '?')}, not {want}"
        )
    return problems


def boot_gates_problem(path: Path, interpreter: str, board: str) -> str | None:
    """gate_problems over every boot line of a collect file."""
    lines = [
        line for line in path.read_bytes().split(b"\n") if line.startswith(b"#BVMBOOT ")
    ]
    if not lines:
        return "no boot chunk, so no core or integer width"
    for line in lines:
        problems = gate_problems(interpreter, board, line_fields(line))
        if problems:
            return problems[0]
    return None


def modes(interpreter: str) -> list[str]:
    prefix, variants = INTERPRETERS[interpreter]
    return [f"{prefix}_{v}" for v in variants]


def boot_fields(path: Path) -> dict[str, str] | None:
    """The "key=value" fields of a collect file's first boot chunk."""
    for line in path.read_bytes().split(b"\n"):
        if line.startswith(b"#BVMBOOT "):
            return line_fields(line)
    return None


def boot_cpu_hz(path: Path) -> int | None:
    value = (boot_fields(path) or {}).get("cpu_hz", "")
    # Board-sent text: a malformed clock fails the cell.
    return int(value) if value.isascii() and value.isdigit() else None


def espruino_boot_problems(
    boot: dict[str, str], variant: str, opt: str = "Og"
) -> list[str]:
    """Why a boot chunk does not show the Espruino cell that was asked for.

    The radios must be off, as no other contender has one running; the image
    must be the engine asked for (opt=: stock and -O2 boards look alike); and the
    board must report the workload's code where the variant puts it, so a
    "ram" or "flash" row cannot be some other way of loading the program.
    The host build used in tests (impl=espruino-linux) is never a
    measurement.
    """
    want = {
        "impl": "espruino",
        "ble": "0",
        "wifi": "0",
        "opt": opt,
        "code": "flash" if variant == "flash" else "ram",
        "tokens": "1" if variant == "ram" else "0",
    }
    return [
        f"boot chunk says {key}={boot.get(key, '?')}, not {value}"
        for key, value in want.items()
        if boot.get(key) != value
    ]


def git(*args: str) -> str:
    r = subprocess.run(
        ["git", "-C", str(BENCH), *args],
        capture_output=True,
        text=True,
        check=True,
    )
    return r.stdout.strip()


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def start_run(
    run_dir: Path,
    interpreter: str,
    board: str,
    cpu_hz: int,
    trials: int,
    image: Path,
    host: Path,
) -> dict | None:
    """Make <run-dir> and its meta.json; None if the directory is not empty.

    Raises ValueError, making nothing, if <image-dir>/footprint.txt does not
    say how the image was built (read_build).
    """
    if run_dir.exists() and any(run_dir.iterdir()):
        return None
    build = read_build(image, interpreter, board)
    (run_dir / "raw").mkdir(parents=True, exist_ok=True)
    # The same scope bench.py records: this bench and the Rust crates.
    dirty = git(
        "status", "--porcelain", "--", ".", "../../../packages/rust"
    ).splitlines()
    meta = {
        "interpreter": interpreter,
        "board": board,
        "cpu_hz": cpu_hz,
        "trials": trials,
        "commit": git("rev-parse", "HEAD"),
        "dirty_files_at_start": len(dirty),
        "dirty_at_start": dirty,
        "firmware_sha256": (image / "firmware.sha256").read_text().split()[0],
        "build": build,
        "host_sha256": sha256(host),
        "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "status": "running",
    }
    write_meta(run_dir, meta)
    return meta


def write_meta(run_dir: Path, meta: dict) -> None:
    (run_dir / "meta.json").write_text(json.dumps(meta, indent=1) + "\n")


# What espruino-put says of every upload that succeeds.
UPLOAD_LINE = re.compile(
    r"^espruino-put: took ([0-9]+) attempt\(s\), ([0-9]+) restart\(s\)$", re.MULTILINE
)


def _upload_cost(attempts: int, restarts: int) -> dict[str, int] | None:
    """The record of an upload that succeeded, or None if it cannot be one:
    it took at least one attempt, and the last attempt was not ended by a
    restart, so restarts are fewer than attempts."""
    if attempts < 1 or not 0 <= restarts < attempts:
        return None
    return {"attempts": attempts, "restarts": restarts}


def upload_record(said: str) -> dict[str, int] | None:
    """{"attempts", "restarts"} from espruino-put's error output: exactly one
    such line, saying something possible."""
    found = UPLOAD_LINE.findall(said)
    if len(found) != 1:
        return None
    return _upload_cost(int(found[0][0]), int(found[0][1]))


def recorded_upload(meta: dict, stem: str) -> dict[str, int] | None:
    """A run record's entry for the cell whose raw file is <stem>.txt, if it
    is whole and readable."""
    uploads = meta.get("uploads")
    entry = uploads.get(stem) if isinstance(uploads, dict) else None
    if not isinstance(entry, dict):
        return None
    attempts, restarts = entry.get("attempts"), entry.get("restarts")
    if type(attempts) is not int or type(restarts) is not int:
        return None
    return _upload_cost(attempts, restarts)


def run_controls(
    run_dir: Path,
    meta: dict,
    collect: Callable[[str], tuple[tuple[str, str] | None, Path]],
) -> int:
    """Flash and collect every control of meta's interpreter, require each to
    be refused, and record it. Returns 0 if all were, else 1 with the run
    recorded as failed: no cell is then measured.

    collect(control) flashes that control's image (or uploads its source),
    collects meta["trials"] trials and applies the boot checks of an ordinary
    cell; it returns (failure or None, the raw file).
    """
    recorded, failures = {}, []
    for name in controls.REQUIRED[meta["interpreter"]]:
        why, path = collect(name)
        if why is None:
            _, _, trials, _ = analyze.parse_collect(path)
            refusals = controls.judge(name, trials, meta["trials"])
            if refusals:
                why = ("control not refused", "; ".join(refusals[:3]))
        if why is None:
            recorded[name] = {
                "raw": path.relative_to(run_dir).as_posix(),
                "sha256": sha256(path),
                "trials": meta["trials"],
                "refused": meta["trials"],
            }
            print(f"{meta['board']} control {name}: refused, as it must be", flush=True)
            continue
        kind, detail = why
        print(
            f"{meta['board']} control {name}: {kind}: {printable(detail)}", flush=True
        )
        failures.append(f"control {name}: {kind}")
    meta["controls"] = recorded
    if not failures:
        write_meta(run_dir, meta)
        return 0
    meta["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    meta["status"] = "failed"
    meta["failures"] = failures
    write_meta(run_dir, meta)
    return 1


def run_cells(
    run_dir: Path,
    meta: dict,
    cell: Callable[[str, str], tuple[str, str] | None],
) -> int:
    """Run every cell of meta's interpreter and finish the record.

    cell(workload, variant) returns None on success, else (kind of failure,
    its full text); only the kind is recorded. Returns the exit code.
    """
    prefix, variants = INTERPRETERS[meta["interpreter"]]
    failures = []
    for workload in WORKLOADS:
        for variant in variants:
            why = cell(workload, variant)
            name = f"{prefix}_{variant} {workload}"
            if why is None:
                print(f"{meta['board']} {name}: ok", flush=True)
                continue
            kind, detail = why
            print(f"{meta['board']} {name}: {kind}: {printable(detail)}", flush=True)
            failures.append(f"{name}: {kind}")
    meta["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    meta["status"] = "failed" if failures else "complete"
    meta["failures"] = failures
    write_meta(run_dir, meta)
    return 1 if failures else 0
