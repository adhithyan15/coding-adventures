"""Compare two linked images function by function.

Prints how many functions are identical instruction for instruction, and for
each function that is not, how many instructions an edit script touches.
Branch targets are compared as "this function + offset" or as the name of the
function they reach, so that code which merely moved compares equal. Offsets
inside a function are ignored when counting edits (one instruction more or
fewer shifts every later offset).

Usage: compare.py LLVM_OBJDUMP IMAGE_A IMAGE_B
"""

import bisect
import difflib
import re
import subprocess
import sys


def functions(objdump, image):
    text = subprocess.run(
        [objdump, "-d", "--no-show-raw-insn", "--demangle", image],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    starts, rows = [], []
    for line in text.splitlines():
        label = re.match(r"^([0-9a-f]+) <(.*)>:$", line)
        if label:
            # The two images are different crates; drop the crate name.
            name = re.sub(r"image_(plain|guarded)_(all|blink)", "IMAGE", label.group(2))
            starts.append((int(label.group(1), 16), name))
            continue
        row = re.match(r"^\s+([0-9a-f]+):\s+(.*)$", line)
        if row:
            rows.append((int(row.group(1), 16), row.group(2)))
    addresses = [address for address, _ in starts]

    def where(address):
        index = bisect.bisect_right(addresses, address) - 1
        return starts[index][1], address - starts[index][0]

    out = {}
    for address, instruction in rows:
        own, _ = where(address)
        instruction = re.sub(r"@.*$", "", instruction)
        if ".word" in instruction:
            instruction = ".word"  # a literal pool entry: an address

        def target(match):
            name, offset = where(int(match.group(1), 16))
            return f"[self+{offset}]" if name == own else f"[{name}]"

        instruction = re.sub(r"0x([0-9a-f]{5,})\s*<.*$", target, instruction)
        out.setdefault(own, []).append(" ".join(instruction.split()))
    return out


def main():
    objdump, image_a, image_b = sys.argv[1:4]
    a, b = functions(objdump, image_a), functions(objdump, image_b)
    shared = [name for name in a if name in b]
    identical = [name for name in shared if a[name] == b[name]]
    print(f"  functions: {len(a)} and {len(b)}; in both: {len(shared)}; identical: {len(identical)}")
    for name in shared:
        if a[name] == b[name]:
            continue
        no_offsets = lambda lines: [re.sub(r"\[self\+\d+\]", "[self]", l) for l in lines]
        edits = [
            op
            for op in difflib.SequenceMatcher(
                None, no_offsets(a[name]), no_offsets(b[name]), autojunk=False
            ).get_opcodes()
            if op[0] != "equal"
        ]
        touched = sum(max(op[2] - op[1], op[4] - op[3]) for op in edits)
        short = name.split(">>::")[-1][-40:]
        print(f"    {short}: {len(a[name])} and {len(b[name])} instructions, {touched} touched by the edit")
    for name in ("call", "run_loop", "_start"):
        hits = [n for n in identical if n == name or n.endswith(">>::" + name)]
        if hits:
            print(f"    identical: {name} ({len(a[hits[0]])} instructions)")


if __name__ == "__main__":
    main()
