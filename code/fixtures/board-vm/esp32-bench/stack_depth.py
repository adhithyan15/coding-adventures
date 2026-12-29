#!/usr/bin/env python3
"""BVM25 5.4: an estimate, on the host, of the translator's deepest stack.

A static walk of the Thumb code in one of ``fast_size.py``'s libraries: each
function's frame is what its prologue takes from ``sp``, and a chain's depth is
the sum of the frames along the deepest path of direct calls::

    python3 stack_depth.py <library.a> <root symbol>

What it is **not**: a measurement. The library is link-time optimised, so its
inlining differs from the Arduino images'; interrupts add their own frames;
and functions outside the library (the C bench's hooks) count as nothing and
are listed. BVM25 5.5 paints the stack on the board.

It **fails closed** on anything it cannot follow: an indirect call, recursion,
a write to ``sp`` it does not recognise, or a root that is not there. It reads
Arm code only; the ESP32 is measured on the board.
"""

from __future__ import annotations

import re
import subprocess
import sys
from dataclasses import dataclass, field
from pathlib import Path

from fast_size import Unmeasured, llvm_size, run


@dataclass
class Function:
    frame: int = 0
    calls: set[str] = field(default_factory=set)
    # Instructions the walk cannot follow.
    unknown: list[str] = field(default_factory=list)


def registers(listed: str) -> int:
    """How many registers ``{r4, r5, lr}`` or ``{d8, d9}`` names."""
    count = 0
    for part in listed.strip("{}").split(","):
        first, _, last = part.strip().partition("-")
        count += int(last[1:]) - int(first[1:]) + 1 if last else 1
    return count


def parse(listing: str) -> dict[str, Function]:
    """``llvm-objdump -d -r --no-show-raw-insn``."""
    functions: dict[str, Function] = {}
    current = None
    # ``mov sp, rN`` is an epilogue when a pop follows it at once; anything
    # else it could be (realigning, a frame sized in a register) is not read.
    restoring = None
    for line in listing.splitlines():
        header = re.match(r"^[0-9a-f]+ <(.+)>:$", line)
        if header:
            current = functions.setdefault(header[1], Function())
            continue
        if current is None:
            continue
        relocation = re.match(r"^\s+[0-9a-f]+:\s+R_ARM_THM_(?:CALL|JUMP\d+)\s+(\S+)$", line)
        if relocation:
            current.calls.add(relocation[1].removeprefix(".text."))
            continue
        instruction = re.match(r"^\s+[0-9a-f]+:\s+([a-z][a-z0-9.]*)\s*([^@<]*)", line)
        if not instruction:
            continue
        mnemonic, operands = instruction[1].removesuffix(".w"), instruction[2].strip()
        if restoring is not None:
            if mnemonic != "pop":
                current.unknown.append(restoring)
            restoring = None
        immediate = re.match(r"^sp, (?:sp, )?#(0x[0-9a-f]+|\d+)$", operands)
        if mnemonic in ("push", "vpush"):
            each = 8 if operands.startswith("{d") else 4
            current.frame += each * registers(operands)
        elif mnemonic in ("stmdb", "vstmdb") and operands.startswith("sp!"):
            listed = operands.partition(", ")[2]
            current.frame += (8 if listed.startswith("{d") else 4) * registers(listed)
        elif pre := re.search(r"\[sp, #-(0x[0-9a-f]+|\d+)\]!", operands):
            current.frame += int(pre[1], 0)
        elif mnemonic in ("sub", "subw") and immediate:
            current.frame += int(immediate[1], 0)
        elif mnemonic in ("add", "addw") and immediate:
            continue
        elif mnemonic == "mov" and re.match(r"^sp, r\d+$", operands):
            restoring = f"{mnemonic} {operands}"
        elif operands.startswith("sp,") and mnemonic not in (
            "str", "strb", "strh", "strd", "stm", "cmp",
        ):
            current.unknown.append(f"{mnemonic} {operands}")
        elif (mnemonic == "blx" and operands.startswith("r")) or (
            mnemonic == "bx" and operands != "lr"
        ):
            current.unknown.append(f"{mnemonic} {operands}")
    return functions


def deepest(functions: dict[str, Function], root: str) -> tuple[int, list[str], set[str]]:
    """The deepest chain from ``root``: its bytes, its functions, and the
    callees that are not in the library."""
    external: set[str] = set()
    done: dict[str, tuple[int, list[str]]] = {}
    walking: set[str] = set()

    def walk(name: str) -> tuple[int, list[str]]:
        if name in done:
            return done[name]
        function = functions.get(name)
        if function is None:
            external.add(name)
            return 0, []
        if name in walking:
            raise Unmeasured(f"recursion through {name}")
        if function.unknown:
            raise Unmeasured(f"{name}: cannot follow {', '.join(function.unknown)}")
        walking.add(name)
        depth, chain = max((walk(callee) for callee in sorted(function.calls)), default=(0, []))
        walking.discard(name)
        done[name] = function.frame + depth, [name, *chain]
        return done[name]

    if root not in functions:
        raise Unmeasured(f"no function {root}")
    depth, chain = walk(root)
    return depth, chain, external


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        objdump = str(Path(llvm_size()).with_name("llvm-objdump"))
        functions = parse(run([objdump, "-d", "-r", "--no-show-raw-insn", argv[0]]))
        depth, chain, external = deepest(functions, argv[1])
        names = subprocess.run(
            ["c++filt"], input="\n".join(chain), capture_output=True, text=True, check=False
        ).stdout.splitlines() or chain
    except (Unmeasured, OSError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1
    print(f"{argv[1]}: at least {depth} bytes of stack")
    for name, shown in zip(chain, names):
        print(f"  {functions[name].frame:5}  {shown}")
    print(f"  not counted (outside the library): {', '.join(sorted(external)) or 'none'}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
