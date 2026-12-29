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


# Each form of indirect transfer that once passed unseen.
INDIRECT = {
    "a jump through a register": "mov\tpc, r3",
    "a jump through memory": "ldr.w\tpc, [r3]",
    "a computed jump": "add\tpc, r0",
    "a conditional jump through a register": "movne\tpc, r3",
    "a call through lr": "blx\tlr",
    "a call through ip": "blx\tip",
    "a conditional call": "blxne\tr3",
    "a conditional branch through a register": "bxne\tr3",
    "a branch through a register": "bx\tr3",
    "pc loaded from somewhere else": "ldm.w\tr0, {r1, pc}",
    "a table of another kind": "tbb\t[r0, r1]",
}


class IndirectTransfers(unittest.TestCase):
    def unknown(self, *lines, table_at="40"):
        """A function with some words of table after its code."""
        listing = function("a", *lines) + f"      {table_at}:      \t.word\t0x00000000\n"
        return parse(listing)["a"].unknown

    def test_each_form_is_refused(self):
        for why, line in INDIRECT.items():
            with self.subTest(why):
                self.assertEqual(len(self.unknown(line)), 1, line)

    def test_returns_are_followed(self):
        for line in ("bx\tlr", "bxeq\tlr", "pop\t{r4, pc}", "ldr\tpc, [sp], #0x4",
                     "ldmia.w\tsp!, {r4, pc}"):
            with self.subTest(line):
                self.assertEqual(self.unknown(line), [])

    def test_the_thumb_2_jump_tables_are_followed(self):
        self.assertEqual(self.unknown("tbb\t[pc, r0]"), [])
        self.assertEqual(self.unknown("tbh\t[pc, r0, lsl #0x1]"), [])

    # The two ways the Pico's code writes pc from a table, as the built
    # ``execute_fast`` has them.
    ABSOLUTE = ("lsls\tr0, r4, #0x2", "adr\tr1, #4", "ldr\tr0, [r1, r0]", "mov\tpc, r0")
    RELATIVE = ("add\tr1, pc", "ldrh\tr1, [r1, #0x4]", "lsls\tr1, r1, #0x1", "add\tpc, r1")
    BYTES = ("add\tr1, pc", "ldrb\tr1, [r1, #0x4]", "lsls\tr1, r1, #0x1", "add\tpc, r1")
    FROM_ADR = ("adr\tr2, #16", "lsls\tr1, r1, #0x1", "ldrh\tr1, [r2, r1]",
                "lsls\tr1, r1, #0x1", "add\tpc, r1")
    # The entry is read, then moved past other work.
    MOVED = ("adr\tr0, #8", "ldr\tr1, [r0, r1]", "str\tr1, [sp, #0x10]", "mov\tr3, r1",
             "mov\tpc, r3")

    def test_the_thumbv6m_jump_tables_are_followed(self):
        for lines in (self.ABSOLUTE, self.RELATIVE, self.BYTES, self.FROM_ADR, self.MOVED):
            with self.subTest(lines):
                self.assertEqual(self.unknown(*lines), [])

    def test_a_table_entry_that_changed_is_refused(self):
        load, jump = self.ABSOLUTE[:-1], self.ABSOLUTE[-1]
        for why, between in {
            "overwritten": "movs\tr0, #0x0",
            "after a call": "bl\t0x0 <x>",
            "after a jump": "b\t0x40 <x>",
        }.items():
            with self.subTest(why):
                self.assertEqual(len(self.unknown(*load, between, jump)), 1)

    def test_a_table_entry_is_forgotten_at_a_branch_target(self):
        # The last line, the jump, sits at offset 4 and is branched to.
        lines = self.ABSOLUTE[1:] + ("beq\t0x2 <a+0x2>",)
        self.assertEqual(len(self.unknown(*lines)), 1)

    def test_a_table_outside_the_function_is_no_table(self):
        # Each table starts at 0x8 or later: past the end of a function whose
        # last address is 0x6, inside one that reaches 0x80.
        for lines in (
            ("adr\tr1, #64", "ldr\tr0, [r1, r0]", "mov\tpc, r0"),
            ("add\tr1, pc", "ldrh\tr1, [r1, #0x4]", "lsls\tr1, r1, #0x1", "add\tpc, r1"),
        ):
            with self.subTest(lines):
                self.assertEqual(len(self.unknown(*lines, table_at="6")), 1)
                self.assertEqual(self.unknown(*lines, table_at="80"), [])

    def test_a_load_that_is_not_from_a_table_is_refused(self):
        self.assertEqual(len(self.unknown("ldr\tr0, [r1, r0]", "mov\tpc, r0")), 1)
        self.assertEqual(len(self.unknown("add\tr1, pc", "add\tpc, r1")), 1)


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
