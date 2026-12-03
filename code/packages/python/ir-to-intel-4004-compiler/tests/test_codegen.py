"""Tests for CodeGenerator — IR → Intel 4004 assembly translation.

Each test verifies that one or more IR opcodes produce the correct assembly
output.  We test:
  - Instruction indentation (4 spaces)
  - Label format (bare identifier + colon, no indent)
  - Exact assembly mnemonics and operands
  - File header (ORG 0x000)
  - Multi-line instruction sequences (e.g., LOAD_IMM → LDM + XCH)
"""

from __future__ import annotations

from functools import partial

from _harness import raises, wrap_test
from coding_adventures_test_bootstrap import Suite
from compiler_ir import (
    IDGenerator,
    IrImmediate,
    IrInstruction,
    IrLabel,
    IrOp,
    IrProgram,
    IrRegister,
)
from intel_4004_ir_validator import IrValidationError

from intel_4004_backend.codegen import CodeGenerator

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def asm_lines(prog: IrProgram) -> list[str]:
    """Generate assembly and split into non-empty lines."""
    return [ln for ln in CodeGenerator().generate(prog).splitlines() if ln.strip()]


def single_instr(op: IrOp, operands: list) -> IrProgram:  # type: ignore[type-arg]
    """Build a minimal program with a single instruction."""
    g = IDGenerator()
    prog = IrProgram(entry_label="_start")
    prog.add_instruction(IrInstruction(op, operands, id=g.next()))
    return prog


def multi_instr(
    *pairs: tuple[IrOp, list],  # type: ignore[type-arg]
) -> IrProgram:
    """Build a program from (opcode, operands) pairs."""
    g = IDGenerator()
    prog = IrProgram(entry_label="_start")
    for op, operands in pairs:
        id_ = -1 if op == IrOp.LABEL else g.next()
        prog.add_instruction(IrInstruction(op, operands, id=id_))
    return prog


# ---------------------------------------------------------------------------
# Header
# ---------------------------------------------------------------------------


class TestHeader:
    """The generated file must start with ORG 0x000."""

    def test_org_directive_present(self) -> None:
        """Every generated program starts with '    ORG 0x000'."""
        prog = IrProgram(entry_label="_start")
        asm = CodeGenerator().generate(prog)
        first_line = asm.splitlines()[0]
        assert first_line == "    ORG 0x000"

    def test_output_ends_with_newline(self) -> None:
        """The output string should end with a newline."""
        prog = IrProgram(entry_label="_start")
        asm = CodeGenerator().generate(prog)
        assert asm.endswith("\n")


# ---------------------------------------------------------------------------
# LABEL
# ---------------------------------------------------------------------------


class TestLabel:
    """LABEL lbl → lbl: (at column 0, no indent)."""

    def test_label_at_column_zero(self) -> None:
        """Labels should have no leading whitespace."""
        prog = multi_instr((IrOp.LABEL, [IrLabel("_start")]))
        lines = asm_lines(prog)
        label_lines = [ln for ln in lines if ":" in ln and not ln.startswith(" ")]
        assert any("_start:" in ln for ln in label_lines)

    def test_label_has_colon_suffix(self) -> None:
        """Label line should be 'name:' exactly."""
        prog = multi_instr((IrOp.LABEL, [IrLabel("loop_start")]))
        lines = asm_lines(prog)
        assert "loop_start:" in lines

    def test_label_not_indented(self) -> None:
        """Label lines do not start with spaces."""
        prog = multi_instr((IrOp.LABEL, [IrLabel("my_func")]))
        lines = asm_lines(prog)
        for ln in lines:
            if "my_func" in ln:
                assert not ln.startswith(" ")


# ---------------------------------------------------------------------------
# LOAD_IMM
# ---------------------------------------------------------------------------


class TestLoadImm:
    """LOAD_IMM vN, k → LDM k + XCH Rn (small k) or FIM Pn, k (large k)."""

    def test_small_immediate_uses_ldm_xch(self) -> None:
        """k ≤ 15 should produce LDM k followed by XCH Rn."""
        prog = single_instr(IrOp.LOAD_IMM, [IrRegister(2), IrImmediate(5)])
        lines = asm_lines(prog)
        assert any("LDM 5" in ln for ln in lines)
        assert any("XCH R2" in ln for ln in lines)

    def test_large_immediate_uses_fim(self) -> None:
        """k > 15 should produce FIM Pn, k."""
        prog = single_instr(IrOp.LOAD_IMM, [IrRegister(4), IrImmediate(200)])
        lines = asm_lines(prog)
        assert any("FIM" in ln and "200" in ln for ln in lines)

    def test_zero_immediate(self) -> None:
        """k=0 should use LDM 0 + XCH R2."""
        prog = single_instr(IrOp.LOAD_IMM, [IrRegister(2), IrImmediate(0)])
        lines = asm_lines(prog)
        assert any("LDM 0" in ln for ln in lines)
        assert any("XCH R2" in ln for ln in lines)

    def test_boundary_15_uses_ldm(self) -> None:
        """k=15 is the boundary — should use LDM 15."""
        prog = single_instr(IrOp.LOAD_IMM, [IrRegister(2), IrImmediate(15)])
        lines = asm_lines(prog)
        assert any("LDM 15" in ln for ln in lines)

    def test_boundary_16_uses_fim(self) -> None:
        """k=16 crosses into FIM territory."""
        prog = single_instr(IrOp.LOAD_IMM, [IrRegister(4), IrImmediate(16)])
        lines = asm_lines(prog)
        assert any("FIM" in ln for ln in lines)
        assert not any("LDM 16" in ln for ln in lines)

    def test_instructions_are_indented(self) -> None:
        """Assembly instructions should be indented with 4 spaces."""
        prog = single_instr(IrOp.LOAD_IMM, [IrRegister(2), IrImmediate(5)])
        raw_lines = CodeGenerator().generate(prog).splitlines()
        instr_lines = [ln for ln in raw_lines if "LDM" in ln or "XCH" in ln]
        for ln in instr_lines:
            assert ln.startswith("    "), f"Expected 4-space indent, got: {ln!r}"

    def test_register_v3_maps_to_r3(self) -> None:
        """vReg 3 should map to physical register R3."""
        prog = single_instr(IrOp.LOAD_IMM, [IrRegister(3), IrImmediate(7)])
        lines = asm_lines(prog)
        assert any("XCH R3" in ln for ln in lines)


# ---------------------------------------------------------------------------
# LOAD_ADDR
# ---------------------------------------------------------------------------


class TestLoadAddr:
    """LOAD_ADDR vN, lbl → FIM Pn, lbl."""

    def test_load_addr_emits_fim_with_label(self) -> None:
        """FIM Pn, label_name should be emitted."""
        prog = single_instr(IrOp.LOAD_ADDR, [IrRegister(4), IrLabel("tape")])
        lines = asm_lines(prog)
        assert any("FIM" in ln and "tape" in ln for ln in lines)

    def test_load_addr_uses_correct_pair(self) -> None:
        """vReg 4 maps to pair P2 (registers R4:R5)."""
        prog = single_instr(IrOp.LOAD_ADDR, [IrRegister(4), IrLabel("buf")])
        lines = asm_lines(prog)
        assert any("FIM P2" in ln for ln in lines)


# ---------------------------------------------------------------------------
# LOAD_BYTE
# ---------------------------------------------------------------------------


class TestLoadByte:
    """LOAD_BYTE dst, base, off → SRC Pbase; RDM; XCH Rdst."""

    def test_load_byte_emits_src_rdm_xch(self) -> None:
        """Should emit SRC, RDM, and XCH in that order."""
        prog = single_instr(
            IrOp.LOAD_BYTE,
            [IrRegister(2), IrRegister(4), IrRegister(5)],
        )
        lines = asm_lines(prog)
        assert any("SRC" in ln for ln in lines)
        assert any("RDM" in ln for ln in lines)
        assert any("XCH R2" in ln for ln in lines)

    def test_load_byte_uses_base_pair(self) -> None:
        """SRC should use the pair register of the base register (v4 → P2)."""
        prog = single_instr(
            IrOp.LOAD_BYTE,
            [IrRegister(2), IrRegister(4), IrRegister(5)],
        )
        lines = asm_lines(prog)
        assert any("SRC P2" in ln for ln in lines)


# ---------------------------------------------------------------------------
# STORE_BYTE
# ---------------------------------------------------------------------------


class TestStoreByte:
    """STORE_BYTE src, base, off → LD Rsrc; SRC Pbase; WRM."""

    def test_store_byte_emits_ld_src_wrm(self) -> None:
        """Should emit LD, SRC, WRM in that order."""
        prog = single_instr(
            IrOp.STORE_BYTE,
            [IrRegister(2), IrRegister(4), IrRegister(5)],
        )
        lines = asm_lines(prog)
        assert any("LD R2" in ln for ln in lines)
        assert any("SRC" in ln for ln in lines)
        assert any("WRM" in ln for ln in lines)

    def test_store_byte_uses_base_pair(self) -> None:
        """SRC should reference the pair of the base register."""
        prog = single_instr(
            IrOp.STORE_BYTE,
            [IrRegister(2), IrRegister(4), IrRegister(5)],
        )
        lines = asm_lines(prog)
        assert any("SRC P2" in ln for ln in lines)


# ---------------------------------------------------------------------------
# ADD
# ---------------------------------------------------------------------------


class TestAdd:
    """ADD vR, vA, vB -> CLC; LD Ra; ADD Rb; XCH Rr."""

    def test_add_clears_carry_first(self) -> None:
        """ADD adds the carry flag too, so a stale carry must be cleared."""
        prog = single_instr(
            IrOp.ADD, [IrRegister(4), IrRegister(2), IrRegister(3)]
        )
        lines = asm_lines(prog)
        assert lines[1].strip() == "CLC"
        assert lines.index(next(ln for ln in lines if "ADD R3" in ln)) > 1

    def test_add_emits_ld_add_xch(self) -> None:
        """Should emit LD Ra, ADD Rb, XCH Rr."""
        prog = single_instr(
            IrOp.ADD, [IrRegister(4), IrRegister(2), IrRegister(3)]
        )
        lines = asm_lines(prog)
        assert any("LD R2" in ln for ln in lines)
        assert any("ADD R3" in ln for ln in lines)
        assert any("XCH R4" in ln for ln in lines)


# ---------------------------------------------------------------------------
# ADD_IMM
# ---------------------------------------------------------------------------


class TestAddImm:
    """ADD_IMM vN, vN, k — register += immediate."""

    def test_add_imm_small_k(self) -> None:
        """Small k (≤ 15) should use LDM + scratch register approach."""
        prog = single_instr(
            IrOp.ADD_IMM, [IrRegister(2), IrRegister(2), IrImmediate(3)]
        )
        lines = asm_lines(prog)
        assert any("LDM 3" in ln for ln in lines)
        assert any("XCH R2" in ln for ln in lines)

    def test_add_imm_large_k(self) -> None:
        """Large k (> 15) should use FIM P7 scratch pair."""
        prog = single_instr(
            IrOp.ADD_IMM, [IrRegister(2), IrRegister(2), IrImmediate(20)]
        )
        lines = asm_lines(prog)
        assert any("FIM P7, 20" in ln for ln in lines)


# ---------------------------------------------------------------------------
# SUB
# ---------------------------------------------------------------------------


class TestSub:
    """SUB vR, vA, vB -> CLC; LD Ra; SUB Rb; XCH Rr."""

    def test_sub_clears_carry_first(self) -> None:
        prog = single_instr(
            IrOp.SUB, [IrRegister(4), IrRegister(2), IrRegister(3)]
        )
        assert asm_lines(prog)[1].strip() == "CLC"

    def test_sub_emits_ld_sub_xch(self) -> None:
        """Should emit LD Ra, SUB Rb, XCH Rr."""
        prog = single_instr(
            IrOp.SUB, [IrRegister(4), IrRegister(2), IrRegister(3)]
        )
        lines = asm_lines(prog)
        assert any("LD R2" in ln for ln in lines)
        assert any("SUB R3" in ln for ln in lines)
        assert any("XCH R4" in ln for ln in lines)


# ---------------------------------------------------------------------------
# AND_IMM
# ---------------------------------------------------------------------------


class TestAndImm:
    """AND_IMM vN, vN, mask — bitwise AND with immediate."""

    def test_and_imm_255_is_noop(self) -> None:
        """AND_IMM with 255 is a no-op on 4004 — emits a comment."""
        prog = single_instr(
            IrOp.AND_IMM, [IrRegister(2), IrRegister(2), IrImmediate(255)]
        )
        lines = asm_lines(prog)
        assert any("no-op" in ln.lower() or "255" in ln for ln in lines)

    def test_and_imm_15_is_noop(self) -> None:
        """AND_IMM mask=15 is a no-op on 4004 (registers are 4-bit hardware).

        The 4004 has no AND instruction. Masking to 0xF is hardware-enforced
        since registers can never exceed 15. The codegen emits a comment.
        """
        prog = single_instr(
            IrOp.AND_IMM, [IrRegister(2), IrRegister(2), IrImmediate(15)]
        )
        lines = asm_lines(prog)
        # No real instructions emitted — only the ORG header and a comment.
        def is_real_instr(ln: str) -> bool:
            s = ln.strip()
            return bool(s) and not s.startswith(";") and not s.startswith("ORG")
        assert not any(is_real_instr(ln) for ln in lines)

    def test_and_imm_255_is_noop_second(self) -> None:
        """AND_IMM mask=255 is a no-op on 4004 (8-bit pairs naturally cap at 255)."""
        prog = single_instr(
            IrOp.AND_IMM, [IrRegister(2), IrRegister(2), IrImmediate(255)]
        )
        lines = asm_lines(prog)
        def is_real_instr(ln: str) -> bool:
            s = ln.strip()
            return bool(s) and not s.startswith(";") and not s.startswith("ORG")
        assert not any(is_real_instr(ln) for ln in lines)

    def test_and_imm_arbitrary_mask_emits_instructions(self) -> None:
        """AND_IMM with a real mask lowers to the bit-serial AND (never a comment)."""
        prog = single_instr(
            IrOp.AND_IMM, [IrRegister(2), IrRegister(2), IrImmediate(7)]
        )
        lines = [ln.strip() for ln in asm_lines(prog)]
        assert "LDM 7" in lines
        assert "RAL" in lines and "TCC" in lines

    def test_and_imm_wide_mask_uses_low_nibble(self) -> None:
        """Registers are 4-bit, so mask 0x1B selects with 0xB."""
        prog = single_instr(
            IrOp.AND_IMM, [IrRegister(2), IrRegister(2), IrImmediate(0x1B)]
        )
        assert "LDM 11" in [ln.strip() for ln in asm_lines(prog)]

    def test_and_imm_15_copies_when_dst_differs(self) -> None:
        prog = single_instr(
            IrOp.AND_IMM, [IrRegister(3), IrRegister(2), IrImmediate(15)]
        )
        lines = [ln.strip() for ln in asm_lines(prog)]
        assert lines[-2:] == ["LD R2", "XCH R3"]


# ---------------------------------------------------------------------------
# AND
# ---------------------------------------------------------------------------


class TestAnd:
    """AND vR, vA, vB -> bit-serial AND; the 4004 has no AND instruction."""

    def test_and_never_emits_an_and_mnemonic(self) -> None:
        prog = single_instr(
            IrOp.AND, [IrRegister(4), IrRegister(2), IrRegister(3)]
        )
        mnemonics = {ln.split()[0] for ln in asm_lines(prog)[1:]}
        assert "AND" not in mnemonics
        assert {"RAL", "RAR", "TCC", "CLC"} <= mnemonics

    def test_and_reads_operands_and_writes_destination(self) -> None:
        prog = single_instr(
            IrOp.AND, [IrRegister(4), IrRegister(2), IrRegister(3)]
        )
        lines = asm_lines(prog)
        assert lines[1].strip() == "LD R2"
        assert any("LD R3" in ln for ln in lines)
        assert lines[-1].strip() == "XCH R4"

    def test_and_with_operand_in_scratch_r1_copies_before_clobbering(self) -> None:
        # v1 is the expression temporary; the lowering uses R1 itself as the
        # accumulator, so both operands must be copied out before R1 is zeroed.
        prog = single_instr(
            IrOp.AND, [IrRegister(1), IrRegister(1), IrRegister(1)]
        )
        lines = [ln.strip() for ln in asm_lines(prog)]
        assert lines.index("XCH R15") < lines.index("CLB")


# ---------------------------------------------------------------------------
# CMP_LT
# ---------------------------------------------------------------------------


class TestCmpLt:
    """CMP_LT vR, vA, vB -> CLC; LD Ra; SUB Rb; CMC; TCC; XCH Rr."""

    def test_cmp_lt_yields_zero_or_one_not_tcs(self) -> None:
        """TCS yields 9/10 (never 0) and made ``for`` loops endless; use CMC+TCC."""
        prog = single_instr(
            IrOp.CMP_LT, [IrRegister(4), IrRegister(2), IrRegister(3)]
        )
        lines = asm_lines(prog)
        assert not any("TCS" in ln for ln in lines)
        assert any(ln.strip() == "CMC" for ln in lines)
        assert any(ln.strip() == "TCC" for ln in lines)
        assert lines[1].strip() == "CLC"
        assert any("LD R2" in ln for ln in lines)
        assert any("SUB R3" in ln for ln in lines)
        assert any("XCH R4" in ln for ln in lines)


# ---------------------------------------------------------------------------
# CMP_EQ
# ---------------------------------------------------------------------------


class TestCmpEq:
    """CMP_EQ vR, vA, vB -> CLC; LD Ra; SUB Rb; CMA; IAC; TCC; XCH Rr."""

    def test_cmp_eq_emits_cma_iac(self) -> None:
        """Should include CMA and IAC after SUB."""
        prog = single_instr(
            IrOp.CMP_EQ, [IrRegister(4), IrRegister(2), IrRegister(3)]
        )
        lines = asm_lines(prog)
        assert any("CMA" in ln for ln in lines)
        assert any("IAC" in ln for ln in lines)
        assert any(ln.strip() == "TCC" for ln in lines)  # 1 when equal
        assert any("LD R2" in ln for ln in lines)
        assert any("SUB R3" in ln for ln in lines)
        assert any("XCH R4" in ln for ln in lines)


# ---------------------------------------------------------------------------
# CMP_NE / CMP_GT
# ---------------------------------------------------------------------------


class TestCmpNeGt:
    """CMP_NE and CMP_GT lower to real instructions."""

    def test_cmp_ne_is_eq_with_negated_carry(self) -> None:
        prog = single_instr(
            IrOp.CMP_NE, [IrRegister(4), IrRegister(2), IrRegister(3)]
        )
        lines = [ln.strip() for ln in asm_lines(prog)][1:]
        assert lines == [
            "CLC", "LD R2", "SUB R3", "CMA", "IAC", "CMC", "TCC", "XCH R4",
        ]

    def test_cmp_gt_is_lt_with_swapped_operands(self) -> None:
        prog = single_instr(
            IrOp.CMP_GT, [IrRegister(4), IrRegister(2), IrRegister(3)]
        )
        lines = [ln.strip() for ln in asm_lines(prog)][1:]
        assert lines == ["CLC", "LD R3", "SUB R2", "CMC", "TCC", "XCH R4"]


# ---------------------------------------------------------------------------
# Fail closed: no IR op may turn into a comment in place of semantics
# ---------------------------------------------------------------------------

# One representative, well-formed instruction per IR op that the backend
# claims to lower.  Anything in IrOp that is NOT in this table must raise.
_R = IrRegister
_I = IrImmediate
_LOWERED: dict[IrOp, list] = {  # type: ignore[type-arg]
    IrOp.LOAD_IMM: [_R(2), _I(5)],
    IrOp.LOAD_ADDR: [_R(2), IrLabel("tbl")],
    IrOp.LOAD_BYTE: [_R(2), _R(3), _R(4)],
    IrOp.STORE_BYTE: [_R(2), _R(3), _R(4)],
    IrOp.ADD: [_R(4), _R(2), _R(3)],
    IrOp.ADD_IMM: [_R(2), _R(2), _I(1)],
    IrOp.SUB: [_R(4), _R(2), _R(3)],
    IrOp.AND: [_R(4), _R(2), _R(3)],
    IrOp.AND_IMM: [_R(2), _R(2), _I(6)],
    IrOp.CMP_EQ: [_R(4), _R(2), _R(3)],
    IrOp.CMP_NE: [_R(4), _R(2), _R(3)],
    IrOp.CMP_LT: [_R(4), _R(2), _R(3)],
    IrOp.CMP_GT: [_R(4), _R(2), _R(3)],
    IrOp.JUMP: [IrLabel("l")],
    IrOp.BRANCH_Z: [_R(2), IrLabel("l")],
    IrOp.BRANCH_NZ: [_R(2), IrLabel("l")],
    IrOp.CALL: [IrLabel("f")],
    IrOp.RET: [],
    IrOp.HALT: [],
}
# Ops that legitimately produce no semantic instructions.
_STRUCTURAL = {IrOp.LABEL: [IrLabel("l")], IrOp.NOP: [], IrOp.COMMENT: [IrLabel("hi")]}


def _is_instruction(line: str) -> bool:
    s = line.strip()
    if not s or s.startswith(";") or s.startswith("ORG"):
        return False
    return not s.endswith(":")


class TestFailClosed:
    """Every IR op either lowers to instructions or raises -- never a comment."""

    def test_syscall_is_an_error(self) -> None:
        with raises(IrValidationError, match="syscall"):
            CodeGenerator().generate(single_instr(IrOp.SYSCALL, [IrImmediate(1)]))

    def test_no_comment_only_lowering_in_source(self) -> None:
        """Static scan: codegen.py has no ``return [f"...; ..."]`` fallback paths."""
        import inspect
        import re

        import ir_to_intel_4004_compiler.codegen as mod

        src = inspect.getsource(mod)
        hits = re.findall(r'return \[f"\{_INDENT\}; [^"]*"\]', src)
        # Allowed: the COMMENT op, the provably-empty AND_IMM no-op, and nothing else.
        allowed = [h for h in hits if "no-op" in h or "{ops[0]" in h]
        assert hits == allowed, hits


def _check_lowered_ops_emit_real_instructions(op: IrOp) -> None:
    lines = asm_lines(single_instr(op, list(_LOWERED[op])))
    assert any(_is_instruction(ln) for ln in lines), f"{op.name}: only comments"


def _check_every_other_op_raises(op: IrOp) -> None:
    with raises(IrValidationError):
        CodeGenerator().generate(single_instr(op, [_R(2), _R(3), _R(4)]))


def _check_malformed_operands_raise(op: IrOp) -> None:
    if not _LOWERED[op]:
        return  # RET / HALT take no operands
    with raises(IrValidationError):
        CodeGenerator().generate(single_instr(op, []))


def register_parametrized(suite: Suite) -> None:
    """Register parametrized fail-closed test cases into ``suite``."""
    mod = __name__
    for op in sorted(_LOWERED, key=lambda o: o.name):
        suite.add(
            f"{mod}/TestFailClosed.test_lowered_ops_emit_real_instructions.{op.name}",
            wrap_test(partial(_check_lowered_ops_emit_real_instructions, op)),
        )
        suite.add(
            f"{mod}/TestFailClosed.test_malformed_operands_raise.{op.name}",
            wrap_test(partial(_check_malformed_operands_raise, op)),
        )
    for op in IrOp:
        if op not in _LOWERED and op not in _STRUCTURAL:
            suite.add(
                f"{mod}/TestFailClosed.test_every_other_op_raises.{op.name}",
                wrap_test(partial(_check_every_other_op_raises, op)),
            )


# ---------------------------------------------------------------------------
# JUMP
# ---------------------------------------------------------------------------


class TestJump:
    """JUMP lbl → JUN lbl."""

    def test_jump_emits_jun(self) -> None:
        """Should emit JUN label_name."""
        prog = single_instr(IrOp.JUMP, [IrLabel("loop_top")])
        lines = asm_lines(prog)
        assert any("JUN loop_top" in ln for ln in lines)


# ---------------------------------------------------------------------------
# BRANCH_Z
# ---------------------------------------------------------------------------


class TestBranchZ:
    """BRANCH_Z vN, lbl → LD Rn; JCN 0x4, lbl."""

    def test_branch_z_emits_ld_jcn_4(self) -> None:
        """Should emit LD Rn and JCN 0x4, label."""
        prog = single_instr(IrOp.BRANCH_Z, [IrRegister(2), IrLabel("done")])
        lines = asm_lines(prog)
        assert any("LD R2" in ln for ln in lines)
        assert any("JCN 0x4" in ln and "done" in ln for ln in lines)


# ---------------------------------------------------------------------------
# BRANCH_NZ
# ---------------------------------------------------------------------------


class TestBranchNz:
    """BRANCH_NZ vN, lbl → LD Rn; JCN 0xC, lbl."""

    def test_branch_nz_emits_ld_jcn_c(self) -> None:
        """Should emit LD Rn and JCN 0xC, label."""
        prog = single_instr(IrOp.BRANCH_NZ, [IrRegister(2), IrLabel("loop_top")])
        lines = asm_lines(prog)
        assert any("LD R2" in ln for ln in lines)
        assert any("JCN 0xC" in ln and "loop_top" in ln for ln in lines)


# ---------------------------------------------------------------------------
# CALL
# ---------------------------------------------------------------------------


class TestCall:
    """CALL lbl → JMS lbl."""

    def test_call_emits_jms(self) -> None:
        """Should emit JMS label_name."""
        prog = single_instr(IrOp.CALL, [IrLabel("my_func")])
        lines = asm_lines(prog)
        assert any("JMS my_func" in ln for ln in lines)


# ---------------------------------------------------------------------------
# RET
# ---------------------------------------------------------------------------


class TestRet:
    """RET → BBL 0."""

    def test_ret_emits_bbl_0(self) -> None:
        """Should emit BBL 0."""
        prog = single_instr(IrOp.RET, [])
        lines = asm_lines(prog)
        assert any("BBL 0" in ln for ln in lines)


# ---------------------------------------------------------------------------
# HALT
# ---------------------------------------------------------------------------


class TestHalt:
    """HALT → HLT (simulator halt sentinel, opcode 0x01)."""

    def test_halt_emits_hlt(self) -> None:
        """Should emit HLT — the simulator's halt opcode, not JUN $."""
        prog = single_instr(IrOp.HALT, [])
        lines = asm_lines(prog)
        assert any("HLT" in ln for ln in lines)


# ---------------------------------------------------------------------------
# NOP
# ---------------------------------------------------------------------------


class TestNop:
    """NOP → NOP."""

    def test_nop_emits_nop(self) -> None:
        """Should emit NOP."""
        prog = single_instr(IrOp.NOP, [])
        lines = asm_lines(prog)
        assert any(ln.strip() == "NOP" for ln in lines)


# ---------------------------------------------------------------------------
# COMMENT
# ---------------------------------------------------------------------------


class TestComment:
    """COMMENT text → ; text."""

    def test_comment_emits_semicolon_prefix(self) -> None:
        """Comment instruction should produce a line starting with '; '."""
        prog = single_instr(IrOp.COMMENT, [IrLabel("hello world")])
        lines = asm_lines(prog)
        assert any("; hello world" in ln for ln in lines)


# ---------------------------------------------------------------------------
# Indentation consistency
# ---------------------------------------------------------------------------


class TestIndentation:
    """All instructions (except labels) must be indented with exactly 4 spaces."""

    def test_instructions_have_4_space_indent(self) -> None:
        """Every non-label, non-empty line should start with 4 spaces."""
        prog = multi_instr(
            (IrOp.LABEL, [IrLabel("_start")]),
            (IrOp.LOAD_IMM, [IrRegister(2), IrImmediate(5)]),
            (IrOp.HALT, []),
        )
        asm = CodeGenerator().generate(prog)
        for ln in asm.splitlines():
            if not ln.strip():
                continue
            if ":" in ln and not ln.startswith(" "):
                # It's a label — should have no indent
                continue
            # Everything else must start with exactly 4 spaces
            assert ln.startswith("    "), f"Expected 4-space indent, got: {ln!r}"


# ---------------------------------------------------------------------------
# Register pair mapping
# ---------------------------------------------------------------------------


class TestRegisterPairMapping:
    """vReg index → physical pair name mapping."""

    def test_vreg_0_1_map_to_p0(self) -> None:
        """vReg 0 and vReg 1 belong to P0."""
        from intel_4004_backend.codegen import _vreg_to_pair

        assert _vreg_to_pair(0) == "P0"
        assert _vreg_to_pair(1) == "P0"

    def test_vreg_2_3_map_to_p1(self) -> None:
        """vReg 2 and vReg 3 belong to P1."""
        from intel_4004_backend.codegen import _vreg_to_pair

        assert _vreg_to_pair(2) == "P1"
        assert _vreg_to_pair(3) == "P1"

    def test_vreg_4_5_map_to_p2(self) -> None:
        """vReg 4 and vReg 5 belong to P2."""
        from intel_4004_backend.codegen import _vreg_to_pair

        assert _vreg_to_pair(4) == "P2"
        assert _vreg_to_pair(5) == "P2"

    def test_vreg_12_maps_to_p6(self) -> None:
        """vReg 12 belongs to P6 (RAM address pair)."""
        from intel_4004_backend.codegen import _vreg_to_pair

        assert _vreg_to_pair(12) == "P6"
