"""Where a function ended up in a linked image: the placement record.

    python3 -I placement.py <objdump> <elf> <board> <symbol-regex>

Prints footprint.txt lines naming the function (an engine's dispatch loop),
its address, its section and the memory it runs from:

    dispatch_symbol=luaV_execute
    dispatch_address=0x400d9f30
    dispatch_section=.flash.text
    dispatch_region=flash

A loop fetched from flash through a cache costs what the flash bus costs (on
the ESP32, 1.7 times between 40 and 80 MHz, BVM21); a loop in RAM does not.
So every build records where its loop is (BVM21a, "Placement").

It fails closed: no function matching, or an address outside every memory
the board has, is an error and not a guess. Several matches (a compiler's
clones, Rust's instantiations of one generic) are all listed, and the region
is "mixed" if they differ.
"""

from __future__ import annotations

import re
import subprocess
import sys
from collections.abc import Callable

# Each board's code memories, as (first address, end, name).
REGIONS = {
    "esp32": ((0x4007_0000, 0x400C_0000, "iram"), (0x400C_2000, 0x40C0_0000, "flash")),
    "pico": ((0x1000_0000, 0x2000_0000, "flash"), (0x2000_0000, 0x2004_2000, "ram")),
    # The RA4M1's internal flash and SRAM.
    "uno_r4": ((0x0000_0000, 0x0004_0000, "flash"), (0x2000_0000, 0x2000_8000, "ram")),
}
# A linker's veneer (a trampoline to reach a function further away than one
# branch can) carries the function's name but is not the function: on the Pico
# the Board VM's loop runs from RAM and its flash-side veneer would otherwise
# make the region read "mixed".
VENEER = re.compile(r"Thunk|veneer|^__.*_from_(arm|thumb)$")
# An objdump -t line of a function:
#   400d1234 l     F .flash.text	00000123 name
# (binutils may print "g     F", "l     F" or "w     F", with .hidden before
# the name.)
LINE = re.compile(
    r"^([0-9a-f]{8})\s.{6}F\s+(\S+)\s+[0-9a-f]{8}\s+(?:\.hidden\s+)?(\S+)$"
)


def region(board: str, address: int) -> str:
    for first, end, name in REGIONS[board]:
        if first <= address < end:
            return name
    raise ValueError(f"{address:#010x} is in no code memory of the {board}")


def find(symbols: str, board: str, pattern: str) -> list[tuple[str, int, str, str]]:
    """(name, address, section, region) of each function matching `pattern`
    in `objdump -t` output, sorted by address."""
    want = re.compile(pattern)
    found = []
    for line in symbols.splitlines():
        m = LINE.match(line)
        if m and want.search(m.group(3)) and not VENEER.search(m.group(3)):
            address = int(m.group(1), 16)
            found.append((m.group(3), address, m.group(2), region(board, address)))
    if not found:
        raise ValueError(f"no function matches {pattern!r}")
    return sorted(found, key=lambda f: (f[1], f[0]))


def lines(found: list[tuple[str, int, str, str]]) -> list[str]:
    regions = {f[3] for f in found}
    return [
        "dispatch_symbol=" + ",".join(f[0] for f in found),
        "dispatch_address=" + ",".join(f"{f[1]:#010x}" for f in found),
        "dispatch_section=" + ",".join(dict.fromkeys(f[2] for f in found)),
        "dispatch_region=" + (regions.pop() if len(regions) == 1 else "mixed"),
    ]


def main(argv: list[str], run: Callable = subprocess.run) -> int:
    if len(argv) != 5 or argv[3] not in REGIONS:
        print(__doc__, file=sys.stderr)
        return 2
    objdump, elf, board, pattern = argv[1:]
    r = run([objdump, "-t", elf], capture_output=True, text=True, check=False)
    if r.returncode:
        print(
            f"placement.py: {objdump} failed: {r.stderr.strip()[-300:]}",
            file=sys.stderr,
        )
        return 1
    try:
        print("\n".join(lines(find(r.stdout, board, pattern))))
    except ValueError as e:
        print(f"placement.py: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
