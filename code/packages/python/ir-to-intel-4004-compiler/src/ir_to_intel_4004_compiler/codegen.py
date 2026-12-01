"""CodeGenerator — translates IrProgram into Intel 4004 assembly text.

Intel 4004 Architecture Primer
-------------------------------

The Intel 4004 (1971) is a 4-bit microprocessor — the world's first
commercially available single-chip CPU.  Its register file is tiny:

  Accumulator (ACC)  — 4-bit implicit result register for all arithmetic
  R0–R15             — 16 × 4-bit general-purpose registers
  R0:R1 = P0, R2:R3 = P1, ...  (8 register pairs for 8-bit operations)

The instruction set is also tiny — about 45 instructions.  Key ones:

  LDM k         Load 4-bit immediate into ACC        (k in 0..15)
  FIM Pn, k     Load 8-bit immediate into pair Pn    (k in 0..255)
  LD  Rn        Load Rn into ACC
  XCH Rn        Exchange ACC with Rn (ACC↔Rn)
  ADD Rn        ACC = ACC + Rn + carry
  SUB Rn        ACC = ACC - Rn - borrow (two's complement)
  TCS           Transfer carry subtract: ACC = carry ? 10 : 0; resets carry
  CMA           Complement ACC (bitwise NOT, 4-bit)
  IAC           Increment ACC
  SRC Pn        Set RAM Character address from pair Pn
  RDM           Read RAM data character into ACC
  WRM           Write ACC to RAM data character
  JCN cond, lbl Conditional jump (8-bit PC)
  JUN lbl       Unconditional jump (12-bit PC)
  JMS lbl       Jump to subroutine (pushes to 3-level stack)
  BBL k         Branch back and load: pop stack, load k into ACC (≈ RET)
  NOP           No operation

Physical Register Assignment
-----------------------------

We assign virtual registers (v0, v1, ...) to physical registers using a
fixed mapping (no dynamic allocator needed — backends guarantee ≤ 12 vRegs):

  v0  → R0   (zero constant, kept 0 by convention)
  v1  → R1   (scratch — not intended for user variables)
  v2  → R2   (u4 scalar variable #0)
  v3  → R3   (u4 scalar variable #1)
  v4  → R4   (u8 variable low nibble / P2 low)
  v5  → R5   (u8 variable high nibble / P2 high)
  v6  → R6   (u8 variable #2 low / P3 low)
  v7  → R7   (u8 variable #2 high / P3 high)
  v8  → R8
  v9  → R9
  v10 → R10
  v11 → R11
  v12 → R12  (RAM address, dedicated for SRC)

Register pairs:
  P0 = R0:R1   P1 = R2:R3   P2 = R4:R5   P3 = R6:R7
  P4 = R8:R9   P5 = R10:R11 P6 = R12:R13 P7 = R14:R15 (scratch)

Output Format
-------------

The output is a plain text string with one instruction per line:

  - The file starts with ``    ORG 0x000`` (4-space indent)
  - Labels are NOT indented: ``loop_start:``
  - Instructions are indented with 4 spaces: ``    LDM 5``
  - Comments use ``;``: ``; this is a comment``
  - HALT becomes the simulator halt instruction: ``    HLT``
  - Syscalls (and any other op with no 4004 lowering) raise an error

Example output::

        ORG 0x000
    _start:
        LDM 5
        XCH R2
        JUN $
"""

from __future__ import annotations

from compiler_ir import (
    IrImmediate,
    IrInstruction,
    IrLabel,
    IrOp,
    IrProgram,
    IrRegister,
)
from intel_4004_ir_validator import IrValidationError

# ---------------------------------------------------------------------------
# Fail closed: a backend must never turn semantics into a comment
# ---------------------------------------------------------------------------
#
# An earlier version of this file answered "I cannot lower this op" by
# emitting an assembly *comment* (``; CMP_NE -- no direct 4004 equivalent``).
# The assembler accepts comments, so the program assembled, ran, and silently
# computed the wrong answer.  A comment is the one output that can never be
# right: the instruction it replaced had meaning, and the comment has none.
#
# Rule: every IR op either lowers to real instructions or raises.  Comments
# are only ever emitted for the IR ``COMMENT`` op itself (and for the
# ``NOP``-like cases where the lowering is *provably* empty, such as masking a
# 4-bit register with 0xF).


def _unsupported(what: str, why: str) -> IrValidationError:
    """Build the error raised for an IR construct the 4004 cannot express."""
    return IrValidationError(rule="unsupported_op", message=f"{what}: {why}")


def _malformed(op_name: str, why: str) -> IrValidationError:
    """Build the error raised for an instruction with bad operands."""
    return IrValidationError(rule="malformed_instruction", message=f"{op_name}: {why}")


# ---------------------------------------------------------------------------
# Physical register name tables
# ---------------------------------------------------------------------------

# vReg index → physical register name
# v0=R0, v1=R1, v2=R2, ..., v12=R12
_VREG_TO_PREG: dict[int, str] = {i: f"R{i}" for i in range(13)}

# vReg index → register pair name
# Pair Pn covers R(2n):R(2n+1)
# v0→P0 (R0:R1), v2→P1 (R2:R3), v4→P2 (R4:R5), ...
def _vreg_to_pair(vreg_index: int) -> str:
    """Return the register pair name for a virtual register index.

    The 4004 organises registers into pairs: P0=R0:R1, P1=R2:R3, etc.
    A virtual register at index n belongs to pair n // 2.

    Args:
        vreg_index: Virtual register index (0–12).

    Returns:
        The pair name, e.g. ``"P2"`` for vReg 4 or 5.
    """
    return f"P{vreg_index // 2}"


def _preg(vreg_index: int) -> str:
    """Return the physical register name for a virtual register index.

    Args:
        vreg_index: Virtual register index (0–12).

    Returns:
        Physical register name, e.g. ``"R4"`` for vReg 4.
    """
    return _VREG_TO_PREG.get(vreg_index, f"R{vreg_index}")


# ---------------------------------------------------------------------------
# Instruction indent
# ---------------------------------------------------------------------------

_INDENT = "    "  # 4 spaces — standard assembly indentation


# ---------------------------------------------------------------------------
# CodeGenerator class
# ---------------------------------------------------------------------------


class CodeGenerator:
    """Translates a validated IrProgram into Intel 4004 assembly text.

    The code generator is a simple one-pass translator.  It iterates over
    the instruction list and emits assembly lines for each opcode.  There is
    no optimization pass — the IR is already in a form suitable for direct
    translation.

    The output is a Python string.  You can write it to a file or pass it
    to an assembler.

    Usage::

        gen = CodeGenerator()
        asm = gen.generate(prog)
        print(asm)
    """

    def generate(self, program: IrProgram) -> str:
        """Translate an IrProgram into Intel 4004 assembly.

        Args:
            program: A validated ``IrProgram``.  Calling generate() on an
                     unvalidated program may produce incorrect assembly.

        Returns:
            A multi-line string containing Intel 4004 assembly text.
        """
        lines: list[str] = []

        # Every 4004 program starts at address 0x000 in ROM.
        # ORG tells the assembler where to place subsequent code.
        lines.append(f"{_INDENT}ORG 0x000")

        for instr in program.instructions:
            lines.extend(self._emit(instr))

        return "\n".join(lines) + "\n"

    # ------------------------------------------------------------------
    # Instruction dispatch
    # ------------------------------------------------------------------

    def _emit(self, instr: IrInstruction) -> list[str]:
        """Emit assembly lines for a single IR instruction.

        Dispatches to the appropriate handler based on opcode.

        Args:
            instr: The IR instruction to translate.

        Returns:
            A list of assembly lines (strings without trailing newline).
        """
        op = instr.opcode
        ops = instr.operands

        match op:
            case IrOp.LABEL:
                return self._emit_label(ops)
            case IrOp.LOAD_IMM:
                return self._emit_load_imm(ops)
            case IrOp.LOAD_ADDR:
                return self._emit_load_addr(ops)
            case IrOp.LOAD_BYTE:
                return self._emit_load_byte(ops)
            case IrOp.STORE_BYTE:
                return self._emit_store_byte(ops)
            case IrOp.ADD:
                return self._emit_add(ops)
            case IrOp.ADD_IMM:
                return self._emit_add_imm(ops)
            case IrOp.SUB:
                return self._emit_sub(ops)
            case IrOp.AND_IMM:
                return self._emit_and_imm(ops)
            case IrOp.AND:
                return self._emit_and(ops)
            case IrOp.CMP_EQ:
                return self._emit_cmp_eq(ops)
            case IrOp.CMP_LT:
                return self._emit_cmp_lt(ops)
            case IrOp.CMP_NE:
                return self._emit_cmp_ne(ops)
            case IrOp.CMP_GT:
                return self._emit_cmp_gt(ops)
            case IrOp.JUMP:
                return self._emit_jump(ops)
            case IrOp.BRANCH_Z:
                return self._emit_branch_z(ops)
            case IrOp.BRANCH_NZ:
                return self._emit_branch_nz(ops)
            case IrOp.CALL:
                return self._emit_call(ops)
            case IrOp.RET:
                return self._emit_ret()
            case IrOp.HALT:
                return self._emit_halt()
            case IrOp.NOP:
                return self._emit_nop()
            case IrOp.COMMENT:
                return self._emit_comment(ops)
            case IrOp.SYSCALL:
                return self._emit_syscall(ops)
            case _:
                # Fail closed: never emit a comment in place of semantics.
                raise _unsupported(op.name, "no Intel 4004 lowering for this IR opcode")

    # ------------------------------------------------------------------
    # LABEL lbl  →  lbl:
    # ------------------------------------------------------------------
    #
    # Labels are NOT indented — they sit at column 0.
    # This matches the convention of most assemblers where labels at column
    # 0 mark addressable positions.

    def _emit_label(self, ops: list) -> list[str]:
        """Emit a bare label line (no indent, colon suffix)."""
        if ops and isinstance(ops[0], IrLabel):
            return [f"{ops[0].name}:"]
        return []

    # ------------------------------------------------------------------
    # LOAD_IMM vN, k
    # ------------------------------------------------------------------
    #
    # The 4004 has two ways to load a constant into a register:
    #
    #   k ≤ 15:  LDM k    — loads 4-bit immediate into ACC
    #            XCH Rn   — swaps ACC with Rn (net: Rn = k)
    #
    #   k ≤ 255: FIM Pn, k — loads 8-bit immediate into pair Pn
    #            (Rn = k >> 4 high nibble, R(n+1) = k & 0xF low nibble)
    #
    # Using FIM for large immediates is more compact (1 instruction vs 2).

    def _emit_load_imm(self, ops: list) -> list[str]:
        """Emit LOAD_IMM: LDM+XCH for small k, FIM for larger k."""
        if len(ops) < 2:
            raise _malformed("LOAD_IMM", "missing operands")
        dst, imm = ops[0], ops[1]
        if not isinstance(dst, IrRegister) or not isinstance(imm, IrImmediate):
            raise _malformed("LOAD_IMM", "unexpected operand types")

        k = imm.value
        rn = _preg(dst.index)
        pn = _vreg_to_pair(dst.index)

        if k <= 15:
            # Small immediate: 4-bit load via accumulator
            return [
                f"{_INDENT}LDM {k}",
                f"{_INDENT}XCH {rn}",
            ]
        else:
            # Large immediate: 8-bit pair load (more compact)
            return [
                f"{_INDENT}FIM {pn}, {k}",
            ]

    # ------------------------------------------------------------------
    # LOAD_ADDR vN, lbl  →  FIM Pn, lbl
    # ------------------------------------------------------------------
    #
    # The 4004 SRC instruction uses a register pair as the RAM address.
    # To load the address of a label into a register pair, we use FIM with
    # a symbolic operand — the assembler resolves it to the label's address.

    def _emit_load_addr(self, ops: list) -> list[str]:
        """Emit LOAD_ADDR: FIM Pn, symbol_name."""
        if len(ops) < 2:
            raise _malformed("LOAD_ADDR", "missing operands")
        dst, lbl = ops[0], ops[1]
        if not isinstance(dst, IrRegister) or not isinstance(lbl, IrLabel):
            raise _malformed("LOAD_ADDR", "unexpected operand types")

        pn = _vreg_to_pair(dst.index)
        return [f"{_INDENT}FIM {pn}, {lbl.name}"]

    # ------------------------------------------------------------------
    # LOAD_BYTE dst, base, off  →  SRC Pbase; RDM; XCH Rdst
    # ------------------------------------------------------------------
    #
    # Memory access on the 4004 requires setting the RAM character address
    # first via SRC (Set RAM Character).  Then RDM reads the addressed byte
    # into ACC.  Finally XCH stores ACC into the destination register.
    #
    # The "offset" operand in the IR is implicit — on the 4004, the full
    # address is in the pair register.  If base+offset addressing is needed,
    # the IR should pre-compute the address into the pair register.

    def _emit_load_byte(self, ops: list) -> list[str]:
        """Emit LOAD_BYTE: SRC Pbase, RDM, XCH Rdst."""
        if len(ops) < 2:
            raise _malformed("LOAD_BYTE", "missing operands")
        dst, base = ops[0], ops[1]
        if not isinstance(dst, IrRegister) or not isinstance(base, IrRegister):
            raise _malformed("LOAD_BYTE", "unexpected operand types")

        rdst = _preg(dst.index)
        pbase = _vreg_to_pair(base.index)
        return [
            f"{_INDENT}SRC {pbase}",
            f"{_INDENT}RDM",
            f"{_INDENT}XCH {rdst}",
        ]

    # ------------------------------------------------------------------
    # STORE_BYTE src, base, off  →  LD Rsrc; SRC Pbase; WRM
    # ------------------------------------------------------------------
    #
    # To write a byte: load the source value into ACC (LD), set the
    # target RAM address (SRC), then write ACC to RAM (WRM).

    def _emit_store_byte(self, ops: list) -> list[str]:
        """Emit STORE_BYTE: LD Rsrc, SRC Pbase, WRM."""
        if len(ops) < 2:
            raise _malformed("STORE_BYTE", "missing operands")
        src, base = ops[0], ops[1]
        if not isinstance(src, IrRegister) or not isinstance(base, IrRegister):
            raise _malformed("STORE_BYTE", "unexpected operand types")

        rsrc = _preg(src.index)
        pbase = _vreg_to_pair(base.index)
        return [
            f"{_INDENT}LD {rsrc}",
            f"{_INDENT}SRC {pbase}",
            f"{_INDENT}WRM",
        ]

    # ------------------------------------------------------------------
    # ADD vR, vA, vB  →  LD Ra; ADD Rb; XCH Rr
    # ------------------------------------------------------------------
    #
    # The 4004 ADD instruction adds the contents of a register to the
    # accumulator (ACC = ACC + Rn + carry).  So we: load A into ACC,
    # add B to it, then store the result in Rr.
    #
    # The "+ carry" is the trap.  The carry flag is a 1-bit register that
    # *any* earlier arithmetic instruction may have left set (15 + 1 overflows
    # and sets it).  The IR ADD means plain "a + b", so we must clear carry
    # first with CLC; otherwise an overflow in one statement silently adds an
    # extra 1 to the next, unrelated addition.

    def _emit_add(self, ops: list) -> list[str]:
        """Emit ADD: CLC, LD Ra, ADD Rb, XCH Rr."""
        if len(ops) < 3:
            raise _malformed("ADD", "missing operands")
        dst, a, b = ops[0], ops[1], ops[2]
        if not all(isinstance(o, IrRegister) for o in [dst, a, b]):
            raise _malformed("ADD", "unexpected operand types")

        rr = _preg(dst.index)
        ra = _preg(a.index)
        rb = _preg(b.index)
        return [
            f"{_INDENT}CLC",
            f"{_INDENT}LD {ra}",
            f"{_INDENT}ADD {rb}",
            f"{_INDENT}XCH {rr}",
        ]

    # ------------------------------------------------------------------
    # ADD_IMM vN, vN, k  →  LD Rn; LDM k; ADD; XCH Rn
    # ------------------------------------------------------------------
    #
    # For adding a small constant (k ≤ 15), we can use LDM to load k into
    # ACC, then ADD to sum it with Rn.  Wait — ADD uses a register as the
    # second operand, not ACC.  So the sequence is:
    #
    #   1. LD Rn       — ACC = Rn (current value)
    #   2. LDM k       — we can't do this after LD without a scratch reg
    #
    # Better approach (matching the spec):
    #   LD Rn\n  LDM k\n  ADD\n  XCH Rn  — this doesn't quite work either
    #   because ADD needs a register operand.
    #
    # The spec says: "ADD Rtmp" for AND_IMM.  For ADD_IMM we emit:
    #   LD Rn; LDM k; ADD R0; XCH Rn  — but ADD R0 would add 0 (since
    #   R0 is the zero register).
    #
    # Actually on 4004, ADD Rn adds Rn to ACC.  So to do ACC += k:
    #   LDM k        — ACC = k (lose current Rn)
    #   XCH Rn       — ACC = Rn (old), Rn = k
    #   ADD Rn       — ACC = old_Rn + k
    #   XCH Rn       — Rn = old_Rn + k
    #
    # But this trashes Rn temporarily.  We use R1 as scratch instead:
    #   LDM k        — ACC = k
    #   XCH R1       — R1 = k (scratch)
    #   LD Rn        — ACC = Rn
    #   ADD R1       — ACC = Rn + k
    #   XCH Rn       — Rn = Rn + k

    def _emit_add_imm(self, ops: list) -> list[str]:
        """Emit ADD_IMM: dest = src + k.

        Special cases:
        - k == 0: pure register copy — ``LD Rsrc; XCH Rdst`` (no scratch needed,
          avoids the R1-corruption bug where R1 is used as both source and scratch).
        - k > 0 and src == R1: use R14 as scratch instead of R1, since R1 IS the source.
        - k > 0 otherwise: use R1 as scratch for the immediate nibble.
        """
        if len(ops) < 3:
            raise _malformed("ADD_IMM", "missing operands")
        dst, src, imm = ops[0], ops[1], ops[2]
        if not isinstance(dst, IrRegister) or not isinstance(src, IrRegister):
            raise _malformed("ADD_IMM", "unexpected operand types")
        if not isinstance(imm, IrImmediate):
            raise _malformed("ADD_IMM", "immediate operand expected")

        k = imm.value
        rn = _preg(src.index)
        rr = _preg(dst.index)

        if k == 0:
            # Pure register copy: no arithmetic needed, no scratch register needed.
            # ``LD Rn`` loads Rn into ACC; ``XCH Rr`` stores ACC into Rr.
            # This is correct even when src == dst (nop) or src == R1.
            return [
                f"{_INDENT}LD {rn}",
                f"{_INDENT}XCH {rr}",
            ]

        if k <= 15:
            # When src is R1, we cannot use R1 as scratch — the LDM/XCH R1 sequence
            # would overwrite the source value before we read it.
            # Use R14 (part of scratch pair P7) as the scratch register instead.
            scratch = "R1" if src.index != 1 else "R14"
            return [
                f"{_INDENT}LDM {k}",
                f"{_INDENT}XCH {scratch}",
                f"{_INDENT}CLC",  # ADD adds the carry flag too; start clean
                f"{_INDENT}LD {rn}",
                f"{_INDENT}ADD {scratch}",
                f"{_INDENT}XCH {rr}",
            ]
        else:
            # For larger immediates, use FIM into P7 (scratch pair R14:R15)
            # then ADD R14 (low nibble of pair)
            return [
                f"{_INDENT}FIM P7, {k}",
                f"{_INDENT}CLC",  # ADD adds the carry flag too; start clean
                f"{_INDENT}LD {rn}",
                f"{_INDENT}ADD R14",
                f"{_INDENT}XCH {rr}",
            ]

    # ------------------------------------------------------------------
    # SUB vR, vA, vB  →  CLC; LD Ra; SUB Rb; XCH Rr
    # ------------------------------------------------------------------
    #
    # The 4004 subtracts by complement-add: ACC = ACC + ~Rn + (1 - carry).
    # The carry flag going *in* is a borrow-in in disguise: carry = 0 adds the
    # extra +1 that makes the two's-complement result exactly a - b, while
    # carry = 1 gives a - b - 1.  So a plain a - b needs carry = 0, which is
    # what CLC provides.  Without it the result depends on whatever the
    # previous instruction left in carry.  (Coming *out*, carry = 1 means "no
    # borrow occurred", i.e. a >= b; CMP_LT below relies on that.)

    def _emit_sub(self, ops: list) -> list[str]:
        """Emit SUB: CLC, LD Ra, SUB Rb, XCH Rr."""
        if len(ops) < 3:
            raise _malformed("SUB", "missing operands")
        dst, a, b = ops[0], ops[1], ops[2]
        if not all(isinstance(o, IrRegister) for o in [dst, a, b]):
            raise _malformed("SUB", "unexpected operand types")

        rr = _preg(dst.index)
        ra = _preg(a.index)
        rb = _preg(b.index)
        return [
            f"{_INDENT}CLC",
            f"{_INDENT}LD {ra}",
            f"{_INDENT}SUB {rb}",
            f"{_INDENT}XCH {rr}",
        ]

    # ------------------------------------------------------------------
    # AND_IMM vR, vA, mask
    # ------------------------------------------------------------------
    #
    # Every virtual register on the 4004 is ONE nibble (4 bits).  So the
    # *effective* mask is ``mask & 0xF``: bits 4 and up of the mask can never
    # select anything.  That gives three cases:
    #
    #   effective mask 0xF  (this covers the 15 and 255 that Nib emits for
    #                        wrapping adds): the value is already in range.
    #                        Nothing to compute -- only a register copy if
    #                        dst and src differ.
    #   anything else      : a genuine bit-mask.  Load the mask into R15 and
    #                        run the same bit-serial AND sequence as ``AND``.
    #
    # (An earlier version emitted a *comment* for every other mask, so the
    # program assembled and silently skipped the masking.  See the "fail
    # closed" note at the top of this file.)

    def _emit_and_imm(self, ops: list) -> list[str]:
        """Emit AND_IMM: mask a 4-bit register by an immediate."""
        if len(ops) < 3:
            raise _malformed("AND_IMM", "missing operands")
        dst, src, imm = ops[0], ops[1], ops[2]
        if not isinstance(dst, IrRegister) or not isinstance(src, IrRegister):
            raise _malformed("AND_IMM", "unexpected operand types")
        if not isinstance(imm, IrImmediate):
            raise _malformed("AND_IMM", "immediate operand expected")

        effective = imm.value & 0xF
        rr = _preg(dst.index)
        ra = _preg(src.index)

        if effective == 0xF:
            if rr == ra:
                # The 4004 accumulator and every register are 4-bit, so the
                # value is already inside the mask: provably empty lowering.
                return [f"{_INDENT}; AND_IMM {imm.value} on a 4-bit register: no-op"]
            return [f"{_INDENT}LD {ra}", f"{_INDENT}XCH {rr}"]

        return self._and_sequence(
            rr,
            load_a=[f"{_INDENT}LD {ra}", f"{_INDENT}XCH R14"],
            load_b=[f"{_INDENT}LDM {effective}", f"{_INDENT}XCH R15"],
        )

    # ------------------------------------------------------------------
    # AND vR, vA, vB  →  bit-serial AND (the 4004 has NO "AND" instruction)
    # ------------------------------------------------------------------
    #
    # An earlier version emitted ``AND Rb``.  There is no such opcode on the
    # 4004 (the assembler rightly rejects it), so any program using ``&`` or
    # ``&&`` failed to assemble.  We build AND from what the chip does have:
    # rotate-through-carry (RAL), transfer-carry (TCC) and add.
    #
    # Idea: walk the four bits from most significant to least significant.
    # For each bit position we ask "are BOTH operand bits 1?" and shift the
    # answer into a result register.
    #
    #   RAL  with carry cleared:  ACC <<= 1, and the old bit 3 lands in carry.
    #   TCC                    :  ACC = carry (0 or 1), carry = 0.
    #
    # So ``CLC; LD Ra; RAL; XCH Ra; TCC`` consumes the top bit of A and leaves
    # it, as 0 or 1, in ACC.  Do the same for B, add the two single bits
    # (0, 1 or 2) and shift right once with RAR (carry is 0 after the add):
    #
    #       bitA + bitB :  0    1    2
    #       RAR         :  0    0    1      <- 1 only when both bits were 1
    #
    # The result is doubled then incremented by that bit (CLC; ADD).  After
    # four rounds R1 holds A & B.  The sequence is branch-free, so it needs no
    # labels and runs in constant time.
    #
    # Scratch registers: R14 = copy of A, R15 = copy of B, R13 = A's current
    # bit, R1 = the result under construction.  A and B are copied first
    # because vA or vB may itself *be* R1 (v1 is the expression temporary),
    # and the destination Rr is only written at the very end.  R12:R13 is the
    # RAM-address pair, but only R12 is ever allocated to a vreg, and R13 is
    # idle outside LOAD_BYTE/STORE_BYTE, which finish before we run.
    #
    # Operand width: this is a *4-bit* AND, which is exactly Nib's ``u4`` (and
    # the 0/1 booleans of ``&&``).

    def _emit_and(self, ops: list) -> list[str]:
        """Emit AND as four rounds of rotate/transfer-carry/add (no AND opcode)."""
        if len(ops) < 3:
            raise _malformed("AND", "missing operands")
        dst, a, b = ops[0], ops[1], ops[2]
        if not all(isinstance(o, IrRegister) for o in [dst, a, b]):
            raise _malformed("AND", "unexpected operand types")

        rr = _preg(dst.index)
        ra = _preg(a.index)
        rb = _preg(b.index)
        return self._and_sequence(
            rr,
            load_a=[f"{_INDENT}LD {ra}", f"{_INDENT}XCH R14"],  # R14 = A (private copy)
            load_b=[f"{_INDENT}LD {rb}", f"{_INDENT}XCH R15"],  # R15 = B (private copy)
        )

    def _and_sequence(self, rr: str, load_a: list[str], load_b: list[str]) -> list[str]:
        """The shared bit-serial AND: R14 & R15 -> ``rr`` (see the block above).

        ``load_a`` / ``load_b`` are the lines that put the two operands into
        R14 and R15; everything after that is operand-independent.
        """
        lines = [
            *load_a,
            *load_b,
            f"{_INDENT}CLB",  # ACC = 0, carry = 0
            f"{_INDENT}XCH R1",  # R1 = 0 (result so far)
        ]
        for _ in range(4):
            lines += [
                # result <<= 1
                f"{_INDENT}CLC",
                f"{_INDENT}LD R1",
                f"{_INDENT}ADD R1",
                f"{_INDENT}XCH R1",
                # ACC = top bit of A (0/1); keep it in R13
                f"{_INDENT}CLC",
                f"{_INDENT}LD R14",
                f"{_INDENT}RAL",
                f"{_INDENT}XCH R14",
                f"{_INDENT}TCC",
                f"{_INDENT}XCH R13",
                # ACC = top bit of B (0/1)
                f"{_INDENT}CLC",
                f"{_INDENT}LD R15",
                f"{_INDENT}RAL",
                f"{_INDENT}XCH R15",
                f"{_INDENT}TCC",
                # bitA + bitB is 0..2 with carry 0; RAR turns 2 into 1, else 0
                f"{_INDENT}ADD R13",
                f"{_INDENT}RAR",
                # result += (bitA AND bitB)
                f"{_INDENT}CLC",
                f"{_INDENT}ADD R1",
                f"{_INDENT}XCH R1",
            ]
        lines += [
            f"{_INDENT}LD R1",
            f"{_INDENT}XCH {rr}",
        ]
        return lines

    # ------------------------------------------------------------------
    # CMP_LT vR, vA, vB  →  CLC; LD Ra; SUB Rb; CMC; TCC; XCH Rr
    # ------------------------------------------------------------------
    #
    # Result: 1 if A < B, else 0 (a real boolean).
    #
    # SUB leaves carry = 1 when there was NO borrow (A >= B) and 0 when A < B.
    # We want the opposite, so CMC (complement carry) flips it, and TCC
    # (transfer carry to accumulator) copies carry into ACC as 0 or 1.
    #
    # The earlier lowering used TCS instead of CMC;TCC.  TCS is "transfer
    # carry *subtract*": ACC = 9 + carry, i.e. 9 or 10, **never 0**.  A
    # ``for`` loop tests this value with BRANCH_Z ("exit if zero"), so it could
    # never exit.  (The old comment believed TCS gave 0 or 10.)

    def _emit_cmp_lt(self, ops: list) -> list[str]:
        """Emit CMP_LT: CLC, LD Ra, SUB Rb, CMC, TCC, XCH Rr."""
        if len(ops) < 3:
            raise _malformed("CMP_LT", "missing operands")
        dst, a, b = ops[0], ops[1], ops[2]
        if not all(isinstance(o, IrRegister) for o in [dst, a, b]):
            raise _malformed("CMP_LT", "unexpected operand types")

        rr = _preg(dst.index)
        ra = _preg(a.index)
        rb = _preg(b.index)
        return [
            f"{_INDENT}CLC",  # no borrow in (see SUB)
            f"{_INDENT}LD {ra}",
            f"{_INDENT}SUB {rb}",  # carry = 1 iff A >= B
            f"{_INDENT}CMC",  # carry = 1 iff A <  B
            f"{_INDENT}TCC",  # ACC = carry (0 or 1)
            f"{_INDENT}XCH {rr}",
        ]

    # ------------------------------------------------------------------
    # CMP_EQ vR, vA, vB  →  CLC; LD Ra; SUB Rb; CMA; IAC; TCC; XCH Rr
    # ------------------------------------------------------------------
    #
    # Result: 1 if A == B, else 0.  (The earlier lowering returned 0 for
    # equal and non-zero for unequal -- inverted -- so ``if a == b`` took the
    # else arm when the operands matched.)
    #
    # Let d = (A - B) mod 16.  d is 0 exactly when A == B.  Then:
    #
    #   CMA   ACC = 15 - d        (15 exactly when d == 0)
    #   IAC   ACC = 16 - d        and carry is set only if ACC was 15,
    #                             i.e. carry = 1 exactly when d == 0
    #   TCC   ACC = carry         ->  1 if equal, 0 otherwise
    #
    # We read the answer out of the *carry flag* of IAC, which is the one
    # place the 4-bit accumulator can express "was it zero?" as 0/1.

    def _emit_cmp_eq(self, ops: list) -> list[str]:
        """Emit CMP_EQ: CLC, LD Ra, SUB Rb, CMA, IAC, TCC, XCH Rr."""
        if len(ops) < 3:
            raise _malformed("CMP_EQ", "missing operands")
        dst, a, b = ops[0], ops[1], ops[2]
        if not all(isinstance(o, IrRegister) for o in [dst, a, b]):
            raise _malformed("CMP_EQ", "unexpected operand types")

        rr = _preg(dst.index)
        ra = _preg(a.index)
        rb = _preg(b.index)
        return [
            f"{_INDENT}CLC",
            f"{_INDENT}LD {ra}",
            f"{_INDENT}SUB {rb}",  # ACC = d = (A - B) mod 16
            f"{_INDENT}CMA",  # 15 - d
            f"{_INDENT}IAC",  # carry = 1 iff d == 0
            f"{_INDENT}TCC",  # ACC = carry (1 if equal)
            f"{_INDENT}XCH {rr}",
        ]

    # ------------------------------------------------------------------
    # CMP_NE vR, vA, vB  →  CLC; LD Ra; SUB Rb; CMA; IAC; CMC; TCC; XCH Rr
    # ------------------------------------------------------------------
    #
    # CMP_EQ reads "A == B" out of the carry flag left by ``CMA; IAC``
    # (carry = 1 exactly when (A-B) mod 16 == 0).  "Not equal" is the
    # complement of that carry, so one extra CMC before TCC negates it.
    #
    # CMP_GT vR, vA, vB  is  CMP_LT vR, vB, vA  -- "A > B" is "B < A".  The
    # operands are swapped; the lowering is exactly the CMP_LT sequence.

    def _emit_cmp_ne(self, ops: list) -> list[str]:
        """Emit CMP_NE: CLC, LD Ra, SUB Rb, CMA, IAC, CMC, TCC, XCH Rr."""
        rr, ra, rb = self._three_regs("CMP_NE", ops)
        return [
            f"{_INDENT}CLC",
            f"{_INDENT}LD {ra}",
            f"{_INDENT}SUB {rb}",  # ACC = d = (A - B) mod 16
            f"{_INDENT}CMA",  # 15 - d
            f"{_INDENT}IAC",  # carry = 1 iff d == 0 (equal)
            f"{_INDENT}CMC",  # carry = 1 iff not equal
            f"{_INDENT}TCC",  # ACC = carry (0 or 1)
            f"{_INDENT}XCH {rr}",
        ]

    def _emit_cmp_gt(self, ops: list) -> list[str]:
        """Emit CMP_GT as CMP_LT with swapped operands."""
        rr, ra, rb = self._three_regs("CMP_GT", ops)
        return [
            f"{_INDENT}CLC",
            f"{_INDENT}LD {rb}",
            f"{_INDENT}SUB {ra}",  # carry = 1 iff B >= A
            f"{_INDENT}CMC",  # carry = 1 iff B <  A, i.e. A > B
            f"{_INDENT}TCC",
            f"{_INDENT}XCH {rr}",
        ]

    @staticmethod
    def _three_regs(name: str, ops: list) -> tuple[str, str, str]:
        """Validate ``dst, a, b`` register operands and return physical names."""
        if len(ops) < 3:
            raise _malformed(name, "missing operands")
        if not all(isinstance(o, IrRegister) for o in ops[:3]):
            raise _malformed(name, "unexpected operand types")
        return _preg(ops[0].index), _preg(ops[1].index), _preg(ops[2].index)

    # ------------------------------------------------------------------
    # JUMP lbl  →  JUN lbl
    # ------------------------------------------------------------------
    #
    # JUN (Jump UNconditional) is the 4004 unconditional branch.
    # It takes a 12-bit address — enough for the full 4KB ROM space.

    def _emit_jump(self, ops: list) -> list[str]:
        """Emit JUMP: JUN label."""
        if ops and isinstance(ops[0], IrLabel):
            return [f"{_INDENT}JUN {ops[0].name}"]
        raise _malformed("JUMP", "missing label operand")

    # ------------------------------------------------------------------
    # BRANCH_Z vN, lbl  →  LD Rn; JCN 0x4, lbl
    # ------------------------------------------------------------------
    #
    # JCN (Jump on CoNdition) tests four condition bits:
    #   Bit 3 (0x8): invert the test
    #   Bit 2 (0x4): branch if ACC == 0 (zero condition)
    #   Bit 1 (0x2): branch if carry == 1
    #   Bit 0 (0x1): branch if test == 1 (test pin — not used here)
    #
    # JCN 0x4 = branch if ACC == 0 (after LD Rn, ACC = Rn)

    def _emit_branch_z(self, ops: list) -> list[str]:
        """Emit BRANCH_Z: LD Rn, JCN 0x4, label."""
        if len(ops) < 2:
            raise _malformed("BRANCH_Z", "missing operands")
        reg, lbl = ops[0], ops[1]
        if not isinstance(reg, IrRegister) or not isinstance(lbl, IrLabel):
            raise _malformed("BRANCH_Z", "unexpected operand types")

        rn = _preg(reg.index)
        return [
            f"{_INDENT}LD {rn}",
            f"{_INDENT}JCN 0x4, {lbl.name}",
        ]

    # ------------------------------------------------------------------
    # BRANCH_NZ vN, lbl  →  LD Rn; JCN 0xC, lbl
    # ------------------------------------------------------------------
    #
    # JCN 0xC = 0x8 | 0x4 = invert + zero condition
    #         = branch if ACC != 0 (non-zero condition)

    def _emit_branch_nz(self, ops: list) -> list[str]:
        """Emit BRANCH_NZ: LD Rn, JCN 0xC, label."""
        if len(ops) < 2:
            raise _malformed("BRANCH_NZ", "missing operands")
        reg, lbl = ops[0], ops[1]
        if not isinstance(reg, IrRegister) or not isinstance(lbl, IrLabel):
            raise _malformed("BRANCH_NZ", "unexpected operand types")

        rn = _preg(reg.index)
        return [
            f"{_INDENT}LD {rn}",
            f"{_INDENT}JCN 0xC, {lbl.name}",
        ]

    # ------------------------------------------------------------------
    # CALL lbl  →  JMS lbl
    # ------------------------------------------------------------------
    #
    # JMS (Jump to Main Subroutine) pushes the return address onto the
    # 3-level hardware stack and jumps to the subroutine.

    def _emit_call(self, ops: list) -> list[str]:
        """Emit CALL: JMS label."""
        if ops and isinstance(ops[0], IrLabel):
            return [f"{_INDENT}JMS {ops[0].name}"]
        raise _malformed("CALL", "missing label operand")

    # ------------------------------------------------------------------
    # RET  →  BBL 0
    # ------------------------------------------------------------------
    #
    # BBL (Branch Back and Load) pops the return address and loads a
    # literal into the accumulator.  BBL 0 is the conventional return.

    def _emit_ret(self) -> list[str]:
        """Emit RET: BBL 0."""
        return [f"{_INDENT}BBL 0"]

    # ------------------------------------------------------------------
    # HALT  →  HLT   (simulator halt instruction)
    # ------------------------------------------------------------------
    #
    # The original Intel 4004 has no halt instruction — the canonical way
    # to stop is an infinite self-loop (JUN $).  However, our simulator
    # adds a synthetic ``HLT`` opcode (0x01) that causes a clean halt and
    # sets ``halted=True``, which is required for ``result.ok`` to be True.
    #
    # When targeting real EPROM hardware instead of the simulator, replace
    # HLT with ``JUN $`` in the assembler output.

    def _emit_halt(self) -> list[str]:
        """Emit HALT: HLT (simulator halt, opcode 0x01)."""
        return [f"{_INDENT}HLT"]

    # ------------------------------------------------------------------
    # NOP  →  NOP
    # ------------------------------------------------------------------

    def _emit_nop(self) -> list[str]:
        """Emit NOP."""
        return [f"{_INDENT}NOP"]

    # ------------------------------------------------------------------
    # COMMENT text  →  ; text
    # ------------------------------------------------------------------

    def _emit_comment(self, ops: list) -> list[str]:
        """Emit COMMENT: ; text."""
        if ops and isinstance(ops[0], IrLabel):
            return [f"{_INDENT}; {ops[0].name}"]
        if ops and isinstance(ops[0], IrImmediate):
            return [f"{_INDENT}; {ops[0].value}"]
        return [f"{_INDENT};"]

    # ------------------------------------------------------------------
    # SYSCALL n  →  compile-time error
    # ------------------------------------------------------------------
    #
    # The Intel 4004 has no operating system, no I/O syscall layer, and no
    # interrupt mechanism; I/O is external hardware on the data bus.  A
    # syscall therefore has no lowering.  It used to become a comment, which
    # made a program that "printed" something assemble and print nothing.

    def _emit_syscall(self, ops: list) -> list[str]:
        """Reject SYSCALL: the 4004 has no syscall mechanism."""
        n = ops[0].value if ops and isinstance(ops[0], IrImmediate) else "?"
        raise _unsupported(f"SYSCALL {n}", "the Intel 4004 has no syscall mechanism")
