"""Compile-time tests for the upgraded twig-clr-compiler.

Verifies the Twig → IR lowering produces sensible IR for the
TW03 Phase 1 surface (define, recursion, if, comparison) and
rejects the still-out-of-scope forms with clear errors.
"""

from __future__ import annotations

from _harness import raises, wrap_test
from coding_adventures_test_bootstrap import Suite
from compiler_ir import IrOp
from twig.errors import TwigCompileError

from twig_clr_compiler import (
    ClrPackageError,
    compile_source,
    compile_to_ir,
)


class TestSupportedSurface:
    def test_int_literal_compiles(self) -> None:
        ir = compile_to_ir("42")
        ops = [ins.opcode for ins in ir.instructions]
        assert IrOp.LABEL in ops
        assert IrOp.LOAD_IMM in ops
        assert IrOp.RET in ops

    def test_addition_emits_add(self) -> None:
        ir = compile_to_ir("(+ 1 2)")
        ops = [ins.opcode for ins in ir.instructions]
        assert IrOp.ADD in ops

    def test_subtraction_emits_sub(self) -> None:
        ir = compile_to_ir("(- 10 3)")
        ops = [ins.opcode for ins in ir.instructions]
        assert IrOp.SUB in ops

    def test_multiplication_emits_mul(self) -> None:
        ir = compile_to_ir("(* 6 7)")
        ops = [ins.opcode for ins in ir.instructions]
        assert IrOp.MUL in ops

    def test_division_emits_div(self) -> None:
        ir = compile_to_ir("(/ 10 2)")
        ops = [ins.opcode for ins in ir.instructions]
        assert IrOp.DIV in ops

    def test_let_compiles(self) -> None:
        ir = compile_to_ir("(let ((x 5)) (* x x))")
        ops = [ins.opcode for ins in ir.instructions]
        assert IrOp.MUL in ops

    def test_if_emits_branch(self) -> None:
        ir = compile_to_ir("(if (= 1 1) 100 200)")
        ops = [ins.opcode for ins in ir.instructions]
        assert IrOp.BRANCH_Z in ops
        assert IrOp.JUMP in ops
        assert IrOp.CMP_EQ in ops

    def check_comparison_emits_cmp(self, src: str, op: IrOp) -> None:
        ir = compile_to_ir(src)
        ops = [ins.opcode for ins in ir.instructions]
        assert op in ops

    def test_define_function_emits_call(self) -> None:
        ir = compile_to_ir("(define (square x) (* x x)) (square 7)")
        ops = [ins.opcode for ins in ir.instructions]
        assert IrOp.CALL in ops
        # Two LABELs: one for square, one for main.
        assert ops.count(IrOp.LABEL) >= 2

    def test_recursive_function_compiles(self) -> None:
        ir = compile_to_ir(
            "(define (fact n) (if (= n 0) 1 (* n (fact (- n 1)))))(fact 5)"
        )
        ops = [ins.opcode for ins in ir.instructions]
        # At least 2 CALLs: the inner ``fact`` recursive call and
        # the outer ``(fact 5)``.
        assert ops.count(IrOp.CALL) >= 2
        assert IrOp.BRANCH_Z in ops

    def test_value_define_inlined(self) -> None:
        ir = compile_to_ir("(define x 42) x")
        ops = [ins.opcode for ins in ir.instructions]
        # Value defines fold to compile-time constants — no extra
        # callable region.  Just one LABEL for main.
        assert ops.count(IrOp.LABEL) == 1

    def test_lambda_lifts_to_top_level_region(self) -> None:
        """An anonymous lambda becomes a fresh ``_lambda_N`` region
        and the use site emits MAKE_CLOSURE referencing it."""
        from compiler_ir import IrLabel

        ir = compile_to_ir(
            "(define (make-adder n) (lambda (x) (+ x n))) (make-adder 7)"
        )
        labels = [
            ins.operands[0].name
            for ins in ir.instructions
            if ins.opcode is IrOp.LABEL and isinstance(ins.operands[0], IrLabel)
        ]
        assert "make-adder" in labels
        assert "main" in labels
        assert "_lambda_0" in labels

        # MAKE_CLOSURE for _lambda_0 with 1 capture should appear
        # inside make-adder's body.
        mk = [i for i in ir.instructions if i.opcode is IrOp.MAKE_CLOSURE]
        assert len(mk) == 1
        assert mk[0].operands[1].name == "_lambda_0"
        # operand 2 is the IrImmediate num_captured
        assert mk[0].operands[2].value == 1

    def test_closure_call_emits_apply_closure(self) -> None:
        """A call whose function position is itself an Apply (so
        the result is a closure value, not a known top-level
        function) lowers to APPLY_CLOSURE."""
        ir = compile_to_ir(
            "(define (make-adder n) (lambda (x) (+ x n)))((make-adder 7) 35)"
        )
        ap = [i for i in ir.instructions if i.opcode is IrOp.APPLY_CLOSURE]
        assert len(ap) == 1
        # APPLY_CLOSURE dst, closure_reg, IrImmediate(num_args), arg0
        assert ap[0].operands[2].value == 1

    def test_mutual_recursion_compiles(self) -> None:
        ir = compile_to_ir(
            """
            (define (even? n) (if (= n 0) 1 (odd? (- n 1))))
            (define (odd? n) (if (= n 0) 0 (even? (- n 1))))
            (even? 4)
            """
        )
        # Confirm three callable regions (even?, odd?, main) by
        # filtering for region-entry labels (no underscore prefix).
        # Every ``if`` adds two synthetic ``_else_*`` / ``_endif_*``
        # labels, so the raw LABEL count is much higher.
        from compiler_ir import IrLabel

        region_labels = [
            ins.operands[0].name
            for ins in ir.instructions
            if ins.opcode is IrOp.LABEL
            and isinstance(ins.operands[0], IrLabel)
            and not ins.operands[0].name.startswith("_")
        ]
        assert region_labels == ["even?", "odd?", "main"]


class TestRejectedSurface:
    def test_unbound_name_rejected(self) -> None:
        with raises(TwigCompileError, match="unbound name"):
            compile_to_ir("foo")

    def test_unknown_function_rejected(self) -> None:
        with raises(TwigCompileError, match="unknown function"):
            compile_to_ir("(weirdop 1 2)")

    def test_arity_mismatch_rejected(self) -> None:
        with raises(TwigCompileError, match="expects 2 arguments"):
            compile_to_ir("(+ 1 2 3)")

    def test_function_arity_mismatch_rejected(self) -> None:
        with raises(TwigCompileError, match="takes 1 arguments"):
            compile_to_ir("(define (id x) x) (id 1 2)")

    def test_print_rejected(self) -> None:
        with raises(TwigCompileError, match="not yet supported"):
            compile_to_ir("(print 42)")

    # ── Heap primitives (TW03 Phase 3e) ──────────────────────────────

    def test_nil_emits_load_nil(self) -> None:
        from compiler_ir import IrOp

        ir = compile_to_ir("nil")
        assert IrOp.LOAD_NIL in [i.opcode for i in ir.instructions]

    def test_quoted_symbol_emits_make_symbol(self) -> None:
        from compiler_ir import IrLabel, IrOp

        ir = compile_to_ir("'foo")
        mks = [i for i in ir.instructions if i.opcode is IrOp.MAKE_SYMBOL]
        assert len(mks) == 1
        assert isinstance(mks[0].operands[1], IrLabel)
        assert mks[0].operands[1].name == "foo"

    def test_cons_emits_make_cons(self) -> None:
        from compiler_ir import IrOp

        ir = compile_to_ir("(cons 1 nil)")
        assert IrOp.MAKE_CONS in [i.opcode for i in ir.instructions]

    def test_car_emits_car(self) -> None:
        from compiler_ir import IrOp

        ir = compile_to_ir("(car (cons 1 nil))")
        assert IrOp.CAR in [i.opcode for i in ir.instructions]

    def test_cdr_emits_cdr(self) -> None:
        from compiler_ir import IrOp

        ir = compile_to_ir("(cdr (cons 1 nil))")
        assert IrOp.CDR in [i.opcode for i in ir.instructions]

    def test_null_predicate_emits_is_null(self) -> None:
        from compiler_ir import IrOp

        ir = compile_to_ir("(null? nil)")
        assert IrOp.IS_NULL in [i.opcode for i in ir.instructions]

    def test_pair_predicate_emits_is_pair(self) -> None:
        from compiler_ir import IrOp

        ir = compile_to_ir("(pair? (cons 1 nil))")
        assert IrOp.IS_PAIR in [i.opcode for i in ir.instructions]

    def test_symbol_predicate_emits_is_symbol(self) -> None:
        from compiler_ir import IrOp

        ir = compile_to_ir("(symbol? 'foo)")
        assert IrOp.IS_SYMBOL in [i.opcode for i in ir.instructions]

    def test_cons_arity_validation(self) -> None:
        with raises(TwigCompileError, match="cons"):
            compile_to_ir("(cons 1)")

    def test_car_arity_validation(self) -> None:
        with raises(TwigCompileError, match="car"):
            compile_to_ir("(car)")

    def test_non_literal_value_define_rejected(self) -> None:
        with raises(TwigCompileError, match="literal RHS"):
            compile_to_ir("(define x (+ 1 2))")


class TestCompileSourceShape:
    def test_returns_pe_bytes(self) -> None:
        result = compile_source("(+ 1 2)")
        assert result.assembly_bytes[:2] == b"MZ"
        assert result.assembly_name == "TwigProgram"

    def test_custom_assembly_name(self) -> None:
        result = compile_source("(+ 1 2)", assembly_name="Adder")
        assert result.assembly_name == "Adder"

    def test_compile_without_optimizer(self) -> None:
        result = compile_source("(+ 1 2)", optimize=False)
        assert result.assembly_bytes[:2] == b"MZ"

    def test_empty_program_returns_zero(self) -> None:
        result = compile_source("")
        assert result.assembly_bytes[:2] == b"MZ"


class TestAssemblyNameSecurity:
    """Defends against path-traversal and CLR-name violations."""

    def test_legal_name_accepted(self) -> None:
        result = compile_source("(+ 1 2)", assembly_name="Answer42")
        assert result.assembly_name == "Answer42"

    def check_unsafe_names_rejected(self, bad: str) -> None:
        with raises(ClrPackageError, match="assembly_name must match"):
            compile_source("(+ 1 2)", assembly_name=bad)


_COMPARISON_CASES = [
    ("(= 1 1)", IrOp.CMP_EQ),
    ("(< 1 2)", IrOp.CMP_LT),
    ("(> 2 1)", IrOp.CMP_GT),
]

_UNSAFE_NAMES = [
    "../etc_passwd",
    "1Bad",
    "Has Space",
    "with;semicolon",
    "",
    "a" * 65,
]


def register_parametrized(suite: Suite) -> None:
    """Register parametrized compile tests into ``suite``."""
    surface = TestSupportedSurface()
    for idx, (src, op) in enumerate(_COMPARISON_CASES):
        suite.add(
            f"test_compile/TestSupportedSurface.test_comparison_emits_cmp/case-{idx}",
            wrap_test(lambda s=src, o=op: surface.check_comparison_emits_cmp(s, o)),
        )
    sec = TestAssemblyNameSecurity()
    for idx, bad in enumerate(_UNSAFE_NAMES):
        suite.add(
            f"test_compile/TestAssemblyNameSecurity.test_unsafe_names_rejected/case-{idx}",
            wrap_test(lambda b=bad: sec.check_unsafe_names_rejected(b)),
        )
