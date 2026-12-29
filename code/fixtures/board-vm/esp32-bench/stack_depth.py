#!/usr/bin/env python3
"""BVM25 5.4: an estimate, on the host, of the translator's deepest stack.

A static walk of the Thumb code in one of ``fast_size.py``'s libraries: each
function's frame is what its prologue takes from ``sp``, and a chain's depth is
the sum of the frames along the deepest path of direct calls::

    python3 stack_depth.py <library.a> <root symbol>

**Reading the figure.** It is the deepest over every *static* path of direct
calls from the root, whether or not a program ever takes that path (the fast
slice's runs through ``call_extended`` and the DNS helpers, which the bench
never does). Along that path it is a lower bound: a function outside the
library (the C hooks) counts as zero, and so do interrupts. When the root is
one of the size probe's wrappers, the wrapper's own frame is included.

What it is **not**: a measurement. The library is link-time optimised, so its
inlining differs from the Arduino images'; interrupts add their own frames;
and functions outside the library (the C bench's hooks) count as nothing and
are listed. BVM25 5.5 paints the stack on the board.

It **fails closed** on anything it cannot follow: an indirect call or jump,
recursion, a write to ``sp`` it does not recognise, or a root that is not
there. It reads Arm code only; the ESP32 is measured on the board.

**The one indirect jump it follows** is a compiler's jump table, whose targets
are all inside the function, so none hides a call. Thumb-2 has its own
instruction for it (``tbb``/``tbh [pc, rN]``). Thumbv6-M has none, and the
Pico's code writes ``pc`` from a table in one of two ways::

    adr   rB, table            add   rI, pc
    ldr   rT, [rB, rI]         ldrb  rI, [rI, #4]     (or ldrh)
    ...                        lsls  rI, rI, #1
    mov   pc, rT               add   pc, rI

The second also reads its table through an ``adr`` register. A walk along the
function keeps what each register holds (a table's base, an entry read from
it) and forgets it at any other write, at a call, after a jump and at every
branch target. A table is taken for one only when the address the ``adr`` or
the ``add rI, pc`` names lies inside the function being walked. ``pc`` may be
written only from a register so filled; every other write to it, every ``blx`` and every ``bx`` but ``bx lr``, under any
condition, is refused.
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


# A condition a Thumb mnemonic may carry inside an ``it`` block.
CONDITION = "(eq|ne|cs|hs|cc|lo|mi|pl|vs|vc|hi|ls|ge|lt|gt|le|al)?"
# Instructions that read their first operand and write no core register.
READS_ONLY = re.compile(r"^(str|stm|vstr|cmp|cmn|tst|teq|it|nop|b$|bl$|cb|push)")
INSTRUCTION = re.compile(r"^\s+([0-9a-f]+):\s+([a-z][a-z0-9.]*)\s*([^@<]*)")


class Tables:
    """What the registers hold of a jump table, along straight-line code."""

    def __init__(self, end: int) -> None:
        self.held: dict[str, str] = {}
        # The function's last address: a table lies at or before it.
        self.end = end

    def forget(self) -> None:
        self.held.clear()

    def follow(self, mnemonic: str, operands: str, address: int) -> None:
        """One instruction, at ``address``, that does not itself jump."""
        first = operands.partition(",")[0]
        if mnemonic == "adr":
            self.held.pop(first, None)
            # ``pc`` reads four ahead, and ``adr`` rounds it down to a word.
            named = re.match(r"^r\d+, #(0x[0-9a-f]+|\d+)$", operands)
            if named and ((address + 4) & ~3) + int(named[1], 0) <= self.end:
                self.held[first] = "base"
        elif mnemonic == "add" and re.match(r"^r\d+, pc$", operands):
            # The pc it adds, kept until the load gives the table's offset.
            self.held[first] = f"from pc {address + 4}"
        elif mnemonic == "mov" and (copy := re.match(r"^(r\d+), (r\d+)$", operands)):
            state = self.held.pop(copy[2], None)
            self.held.pop(copy[1], None)
            if state:
                self.held[copy[1]] = self.held[copy[2]] = state
        elif mnemonic in ("ldr", "ldrh", "ldrb") and (
            load := re.match(r"^(r\d+), \[(r\d+), (r\d+|#0x4|#4)\]$", operands)
        ):
            target, base, index = load.groups()
            anchor = self.held.get(base, "")
            relative = (
                anchor.startswith("from pc ")
                and index.startswith("#")
                and int(anchor.split()[-1]) + int(index[1:], 0) <= self.end
            )
            absolute = self.held.get(base) == "base" and index.startswith("r")
            self.held.pop(target, None)
            if mnemonic == "ldr" and absolute:
                self.held[target] = "address"
            elif mnemonic != "ldr" and (absolute or (relative and target == base)):
                self.held[target] = "offset"
        elif (
            mnemonic == "lsls"
            and (shift := re.match(r"^(r\d+), (r\d+), #(0x1|1)$", operands))
            and self.held.get(shift[2]) == "offset"
        ):
            self.held[shift[1]] = "scaled"
        elif mnemonic.startswith(("pop", "ldm")):
            for name in re.findall(r"r\d+", operands):
                self.held.pop(name, None)
        elif not READS_ONLY.match(mnemonic):
            written = operands.split(", ")[: 2 if mnemonic.startswith(("ldrd", "umull", "smull", "umlal", "smlal")) else 1]
            for name in written:
                self.held.pop(name, None)
        if written_back := re.search(r"\[(r\d+)(?:, [^\]]*)?\](?:!|, )", operands):
            self.held.pop(written_back[1], None)


def transfer(mnemonic: str, operands: str, tables: Tables) -> tuple[bool, bool]:
    """Whether the instruction is an indirect transfer the walk cannot follow,
    and whether it ends the straight line."""
    first = operands.partition(",")[0].strip()
    if exchange := re.match(rf"^(bl?x)(ns)?{CONDITION}$", mnemonic):
        returns = exchange[1] == "bx" and not exchange[2] and operands == "lr"
        return not returns, exchange[1] == "bx"
    if re.match(r"^tb[bh]", mnemonic):
        return not operands.startswith("[pc, "), True
    if mnemonic.startswith(("pop", "ldm")) and re.search(r"\bpc\}", operands):
        # A return when it comes off the stack.
        return not (mnemonic.startswith("pop") or operands.startswith("sp!")), True
    if first == "pc" and not READS_ONLY.match(mnemonic):
        if mnemonic == "ldr" and re.match(r"^pc, \[sp\], #(0x[0-9a-f]+|\d+)$", operands):
            return False, True
        register = operands.partition(", ")[2]
        state = tables.held.get(register)
        table = (mnemonic, state) in (("mov", "address"), ("add", "scaled"))
        return not table, True
    return False, mnemonic == "b"


def branch_targets(lines: list[str]) -> set[int]:
    targets = set()
    for line in lines:
        instruction = INSTRUCTION.match(line)
        if instruction and re.match(rf"^(b{CONDITION}|cbn?z)(\.w)?$", instruction[2]):
            if found := re.search(r"0x([0-9a-f]+)\s*$", instruction[3].strip()):
                targets.add(int(found[1], 16))
    return targets


def parse(listing: str) -> dict[str, Function]:
    """``llvm-objdump -d -r --no-show-raw-insn``."""
    functions: dict[str, Function] = {}
    # Addresses restart in every function's section, so targets are per block.
    blocks: list[tuple[str, list[str]]] = []
    for line in listing.splitlines():
        header = re.match(r"^[0-9a-f]+ <(.+)>:$", line)
        if header:
            blocks.append((header[1], []))
        elif blocks:
            blocks[-1][1].append(line)
    for name, lines in blocks:
        walk_function(functions.setdefault(name, Function()), lines)
    return functions


def walk_function(current: Function, lines: list[str]) -> None:
    targets = branch_targets(lines)
    addresses = (re.match(r"^\s+([0-9a-f]+):", line) for line in lines)
    tables = Tables(max((int(found[1], 16) for found in addresses if found), default=0))
    # ``mov sp, rN`` is an epilogue when a pop follows it at once; anything
    # else it could be (realigning, a frame sized in a register) is not read.
    restoring = None
    for line in lines:
        relocation = re.match(r"^\s+[0-9a-f]+:\s+R_ARM_THM_(?:CALL|JUMP\d+)\s+(\S+)$", line)
        if relocation:
            current.calls.add(relocation[1].removeprefix(".text."))
            continue
        instruction = INSTRUCTION.match(line)
        if not instruction:
            continue
        if int(instruction[1], 16) in targets:
            tables.forget()
        mnemonic = instruction[2].removesuffix(".w")
        operands = instruction[3].strip()
        if restoring is not None:
            if mnemonic != "pop":
                current.unknown.append(restoring)
            restoring = None

        unfollowed, ends = transfer(mnemonic, operands, tables)
        if unfollowed:
            current.unknown.append(f"{mnemonic} {operands} (at {instruction[1]})")

        immediate = re.match(r"^sp, (?:sp, )?#(0x[0-9a-f]+|\d+)$", operands)
        if re.match(rf"^v?push{CONDITION}$", mnemonic):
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
            pass
        elif mnemonic == "mov" and re.match(r"^sp, r\d+$", operands):
            restoring = f"{mnemonic} {operands}"
        elif operands.startswith("sp,") and not mnemonic.startswith(("str", "stm", "cmp")):
            current.unknown.append(f"{mnemonic} {operands}")

        if ends or mnemonic in ("bl", "blx"):
            tables.forget()
        else:
            tables.follow(mnemonic, operands, int(instruction[1], 16))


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
    print(f"{argv[1]}: {depth} bytes of stack on the deepest static path")
    for name, shown in zip(chain, names):
        print(f"  {functions[name].frame:5}  {shown}")
    print(f"  not counted (outside the library): {', '.join(sorted(external)) or 'none'}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
