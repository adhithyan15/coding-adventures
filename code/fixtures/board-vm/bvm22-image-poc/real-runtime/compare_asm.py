"""Compare two assembly listings (`rustc --emit asm`) function by function.

For a target whose images cannot be linked here (the ESP32's Xtensa LX6 needs
the vendor's linker), the compiler's assembly output is compared instead of a
disassembly. Functions are matched by their mangled names with the parts that
differ between two crates removed (crate hashes, the image crate's name, back
references); local labels are compared as "a label".

Usage: compare_asm.py A.s B.s
"""

import difflib
import re
import sys


def functions(path):
    out, current = {}, None
    for line in open(path):
        line = line.split("#")[0].strip()
        if not line:
            continue
        label = re.match(r"^([_A-Za-z$][\w.$]*):$", line)
        if label:
            name = re.sub(r"Cs[0-9A-Za-z]+?_(\d)", r"Cs_\1", label.group(1))
            name = re.sub(r"\d+(image_(plain|guarded)_(all|blink)|p8_\w+?_(witnessed|handwritten))", "IMAGE", name)
            name = re.sub(r"B[0-9A-Za-z]*_", "B_", name)
            key, copy = name, 0
            while key in out:
                copy += 1
                key = f"{name}#{copy}"
            current = key
            out[current] = []
            continue
        if current is None or (line.startswith(".") and not line.startswith(".L")):
            continue
        line = re.sub(r"_R[\w$.]+", "SYMBOL", line)
        line = re.sub(r"\.L[\w$]+", "LABEL", line)
        out[current].append(" ".join(line.split()))
    return out


def short(name):
    words = re.findall(r"\d+([a-z_]{4,})", name)
    return words[-1] if words else name[-24:]


def main():
    a, b = functions(sys.argv[1]), functions(sys.argv[2])
    total = lambda f: sum(len(body) for body in f.values())
    print(f"  instructions: {total(a)} and {total(b)}; functions: {len(a)} and {len(b)}")
    if set(a) != set(b) and len(a) == len(b):
        # Two programs whose functions are named differently (the witnessed
        # and the hand-written runtime are different types): the compiler
        # emits them in the same order, so match by position.
        b = dict(zip(a, b.values()))
        print("  functions matched by position")
    shared = [name for name in a if name in b]
    identical = [name for name in shared if a[name] == b[name]]
    print(f"  matched by name: {len(shared)}; identical: {len(identical)}")
    for name in shared:
        if a[name] == b[name]:
            continue
        edits = [
            op
            for op in difflib.SequenceMatcher(None, a[name], b[name], autojunk=False).get_opcodes()
            if op[0] != "equal"
        ]
        touched = sum(max(op[2] - op[1], op[4] - op[3]) for op in edits)
        print(f"    {short(name)}: {len(a[name])} and {len(b[name])} instructions, {touched} touched by the edit")
    for wanted in ("4call", "_start"):
        hits = [n for n in identical if wanted in n and "call_extended" not in n]
        if hits:
            print(f"    identical: {short(hits[0])} ({len(a[hits[0]])} instructions)")


if __name__ == "__main__":
    main()
