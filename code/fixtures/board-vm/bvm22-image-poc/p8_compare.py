#!/usr/bin/env python3
"""Compare the machine code of two linked images, instruction by instruction.

Used by p8.sh. The two images are the same program with the dispatch written
two ways, so their code should be the same. "The same" is judged like this:

    1. both have the same number of code bytes;
    2. their disassemblies have the same number of lines;
    3. every line is identical, except for pairs of this one form:

           cmp rN, #K          cmp rN, #K+1
           bhi target    vs    bhs target

       "Unsigned higher than K" and "unsigned higher or same as K+1" are the
       same test on whole numbers, the two instructions are the same size,
       and the branch goes to the same place. LLVM picks either spelling
       depending on the order it met the blocks in.

Anything else is a difference, and the exit status is 1. The output says
which case was found, and how many such pairs, so that a reader is never told
"identical" about code that is not byte-for-byte identical.

Usage: p8_compare.py LLVM_OBJDUMP IMAGE_A IMAGE_B
"""

import re
import subprocess
import sys


def code_lines(objdump, image):
    """The instructions of `image`: one string per line, without symbol
    names (the two images name their functions differently) and without the
    decoded offset comment."""
    text = subprocess.run(
        [objdump, "-d", "--no-show-raw-insn", image],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    lines = []
    for line in text.splitlines():
        if not re.match(r"^\s+[0-9a-f]+:", line):
            continue  # a header, a symbol label or a blank line
        line = re.sub(r"<[^>]*>", "", line)
        line = re.sub(r"@.*$", "", line)
        lines.append(" ".join(line.split()))
    return lines


def same_test_differently_spelt(first, second):
    """Whether two (line, line) differences are the one accepted pair:
    `cmp rN, #K` / `bhi T` against `cmp rN, #K+1` / `bhs T`, either way
    round."""
    (cmp_a, cmp_b), (branch_a, branch_b) = first, second
    compare = re.compile(r"^([0-9a-f]+): cmp (r\d+), #0x([0-9a-f]+)$")
    branch = re.compile(r"^([0-9a-f]+): (bhi|bhs) (0x[0-9a-f]+)$")
    ca, cb = compare.match(cmp_a), compare.match(cmp_b)
    ba, bb = branch.match(branch_a), branch.match(branch_b)
    if not (ca and cb and ba and bb):
        return False
    if ca.group(1, 2) != cb.group(1, 2) or ba.group(1, 3) != bb.group(1, 3):
        return False  # another address, register or branch target
    ka, kb = int(ca.group(3), 16), int(cb.group(3), 16)
    spelt = {(ba.group(2), ka), (bb.group(2), kb)}
    low = min(ka, kb)
    return spelt == {("bhi", low), ("bhs", low + 1)}


def main():
    objdump, image_a, image_b = sys.argv[1:4]
    a, b = code_lines(objdump, image_a), code_lines(objdump, image_b)
    if not a:
        print("FAIL: no code to compare")
        return 1
    if len(a) != len(b):
        print(f"FAIL: {len(a)} instructions against {len(b)}")
        return 1
    differences = [(x, y) for x, y in zip(a, b) if x != y]
    if not differences:
        print(f"identical, all {len(a)} instructions")
        return 0
    if len(differences) % 2 == 0 and all(
        same_test_differently_spelt(differences[i], differences[i + 1])
        for i in range(0, len(differences), 2)
    ):
        pairs = len(differences) // 2
        print(
            f"identical in {len(a) - len(differences)} of {len(a)} instructions; "
            f"the other {len(differences)} are {pairs} compare-and-branch pairs "
            "that spell one test two ways (cmp #K, bhi against cmp #K+1, bhs)"
        )
        return 0
    print("FAIL: the code differs:")
    for x, y in differences[:20]:
        print(f"    {x}\n    {y}\n")
    return 1


if __name__ == "__main__":
    sys.exit(main())
