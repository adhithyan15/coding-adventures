#!/usr/bin/env python3
"""The stack estimate must refuse what it cannot follow."""

import unittest

from fast_size import Unmeasured
from stack_depth import deepest, parse


def function(name, *lines):
    body = "".join(f"       {index:x}:      \t{line}\n" for index, line in enumerate(lines))
    return f"00000000 <{name}>:\n{body}"


def call(target):
    return f"bl\t0x0 <x> @ imm = #-0x4\n\t\t\t00000000:  R_ARM_THM_CALL\t{target}"


class Frames(unittest.TestCase):
    def test_each_way_of_taking_stack_is_counted(self):
        listing = function(
            "f",
            "push\t{r4, r5, lr}",
            "push.w\t{r8, r9, r10, r11}",
            "vpush\t{d8, d9}",
            "str\tr8, [sp, #-4]!",
            "stmdb\tsp!, {r0, r1}",
            "sub\tsp, #0x10",
            "subw\tsp, sp, #0x400",
            "add\tsp, #0x10",
            "stm.w\tsp, {r1, r2}",
            "mov\tsp, r6",
            "pop\t{r4, r5, pc}",
        )
        parsed = parse(listing)["f"]
        self.assertEqual(parsed.frame, 12 + 16 + 16 + 4 + 8 + 16 + 1024)
        self.assertEqual(parsed.unknown, [])

    def test_the_deepest_chain_is_the_answer(self):
        listing = (
            function("a", "sub\tsp, #0x8", call("b"), call(".text.c"), call("hook"))
            + function("b", "sub\tsp, #0x10")
            + function("c", "sub\tsp, #0x20", "b.w\t0x0 <x>\n\t\t\t00000000:  R_ARM_THM_JUMP24\tb")
        )
        self.assertEqual(deepest(parse(listing), "a"), (8 + 32 + 16, ["a", "c", "b"], {"hook"}))


class Refusals(unittest.TestCase):
    def refused(self, listing, why):
        with self.assertRaisesRegex(Unmeasured, why):
            deepest(parse(listing), "a")

    def test_recursion(self):
        self.refused(function("a", call("b")) + function("b", call("a")), "recursion")

    def test_what_cannot_be_followed(self):
        for line in ("blx\tr3", "bx\tr12", "add\tsp, r4", "sub.w\tsp, sp, r0"):
            with self.subTest(line):
                self.refused(function("a", line), "cannot follow")

    def test_a_stack_pointer_moved_and_then_used(self):
        self.refused(function("a", "mov\tsp, r4", "movs\tr0, #0x0"), "cannot follow")

    def test_no_root(self):
        self.refused(function("b"), "no function a")


if __name__ == "__main__":
    unittest.main()
