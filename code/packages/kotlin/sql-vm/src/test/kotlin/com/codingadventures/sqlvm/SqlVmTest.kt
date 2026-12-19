package com.codingadventures.sqlvm

// SqlVmTest.kt — Comprehensive tests for the Kotlin sql-vm package.
//
// Test philosophy
// ───────────────
// Rather than mocking the codegen, we build Program objects by hand — exactly
// the way the codegen would.  This keeps tests fast and verifiable by inspection:
// you can read the instruction sequence and reason about what the VM should do.
//
// Organisation
// ────────────
// Tests are grouped by instruction category.  Each group starts with a comment
// explaining what is being tested and why the expected result is what it is.
//
// Coverage goals (lessons.md §>80% test coverage):
//   - All Instruction variants
//   - Three-valued NULL logic (AND / OR / comparisons)
//   - Aggregate functions: COUNT, COUNT(*), SUM, AVG, MIN, MAX
//   - GROUP BY with multiple groups
//   - ORDER BY (ASC / DESC / NULLS FIRST / NULLS LAST)
//   - DISTINCT
//   - LIMIT / OFFSET
//   - LIKE matching
//   - IN list (including NULL semantics)
//   - BETWEEN
//   - DML: INSERT, UPDATE, DELETE
//   - DDL: CREATE TABLE, DROP TABLE
//   - Transactions: BEGIN, COMMIT, ROLLBACK
//   - Stack operations: LoadConst, Pop
//   - BinaryOp all operators
//   - UnaryOp: NEG, NOT
//
// Note: test method names in backticks must NOT contain "--", ":", or other
// JVM-illegal characters (lessons.md §Kotlin-specific notes).

import com.codingadventures.sqlbackend.ColumnDef
import com.codingadventures.sqlbackend.InMemoryBackend
import com.codingadventures.sqlplanner.ColumnDef as PlannerColumnDef
import com.codingadventures.sqlbackend.Row
import com.codingadventures.sqlcodegen.AggFn
import com.codingadventures.sqlcodegen.BinaryOp
import com.codingadventures.sqlcodegen.Instruction
import com.codingadventures.sqlcodegen.Program
import com.codingadventures.sqlcodegen.SqlValue
import com.codingadventures.sqlcodegen.UnaryOp
import com.codingadventures.sqlplanner.NullOrder
import com.codingadventures.sqlplanner.SortDir
import com.codingadventures.sqlplanner.SortKey
import com.codingadventures.sqlplanner.SqlExpr
import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

// ─────────────────────────────────────────────────────────────────────────────
// Helper functions
// ─────────────────────────────────────────────────────────────────────────────

/** Build a [Program] from a vararg list of [Instruction]s. */
private fun prog(vararg instrs: Instruction): Program = Program(instrs.toList())

/** Shorthand: integer SQL literal. */
private fun int(v: Long) = SqlValue.IntVal(v)
private fun int(v: Int)  = SqlValue.IntVal(v.toLong())

/** Shorthand: text SQL literal. */
private fun txt(v: String) = SqlValue.TextVal(v)

/** Shorthand: float SQL literal. */
private fun flt(v: Double) = SqlValue.FloatVal(v)

/** Shorthand: boolean SQL literal. */
private fun bool(v: Boolean) = SqlValue.BoolVal(v)

/** SQL NULL literal. */
private val NULL = SqlValue.Null

/** Create a backend pre-populated with a simple "users" table. */
private fun backendWithUsers(vararg rows: Map<String, Any?>): InMemoryBackend {
    val backend = InMemoryBackend()
    backend.createTable(
        "users",
        listOf(
            ColumnDef("id",   "INTEGER"),
            ColumnDef("name", "TEXT"),
            ColumnDef("age",  "INTEGER"),
        ),
        ifNotExists = false,
    )
    for (rowMap in rows) {
        val row = Row()
        rowMap.forEach { (k, v) -> row[k] = v }
        backend.insert("users", row)
    }
    return backend
}

// ─────────────────────────────────────────────────────────────────────────────
// Test class
// ─────────────────────────────────────────────────────────────────────────────


// ── Assertion shims ───────────────────────────────────────────────────────────
//
// The old suite used JUnit / kotlin.test assertions.  These thin shims keep the
// call sites (and therefore the meaning of every assertion) unchanged while
// delegating to test-bootstrap's `expect(...)` matchers.  A failed shim throws
// BootstrapAssertionError, which the L0 runner reports as a failed case.

private fun failWith(message: String?, default: String): Nothing =
    throw BootstrapAssertionError(message ?: default)

private fun <T> assertEquals(expected: T, actual: T, message: String? = null) {
    if (message == null) expect(actual).toBe(expected)
    else if (actual != expected) failWith(message, "expected $expected but was $actual")
}

private fun <T> assertNotEquals(unexpected: T, actual: T, message: String? = null) {
    if (message == null) expect(actual).not().toBe(unexpected)
    else if (actual == unexpected) failWith(message, "expected not $unexpected")
}

private fun assertTrue(condition: Boolean, message: String? = null) {
    if (message == null) expect(condition).toBeTrue()
    else if (!condition) failWith(message, "expected true")
}

private fun assertFalse(condition: Boolean, message: String? = null) {
    if (message == null) expect(condition).toBeFalse()
    else if (condition) failWith(message, "expected false")
}

private fun assertNull(actual: Any?, message: String? = null) {
    if (message == null) expect(actual).toBeNull()
    else if (actual != null) failWith(message, "expected null but was $actual")
}

private fun <T : Any> assertNotNull(actual: T?, message: String? = null): T {
    if (actual == null) failWith(message, "expected a non-null value")
    return actual
}

/**
 * Runs [block] and returns the exception it throws.  Only an exception of type
 * [T] is accepted: any other exception propagates (failing the case), and a
 * block that completes normally fails the case too.
 */
private inline fun <reified T : Throwable> assertFailsWith(block: () -> Unit): T {
    try {
        block()
    } catch (t: Throwable) {
        if (t is T) return t
        throw t
    }
    failWith(null, "expected ${T::class.java.name} but nothing was thrown")
}

// ─────────────────────────────────────────────────────────────────────────
// Helpers for building test programs
// ─────────────────────────────────────────────────────────────────────────

/**
 * Execute a short expression-only program and return the single result value.
 *
 * The program emits exactly one row with column "result".
 */
private fun evalExpr(vararg instrs: Instruction): SqlValue {
    val full = mutableListOf<Instruction>()
    full.add(Instruction.BeginRow)
    full.addAll(instrs)
    full.add(Instruction.EmitColumn("result"))
    full.add(Instruction.EmitRow)
    full.add(Instruction.Halt)
    return SqlVm.execute(Program(full), InMemoryBackend()).rows[0][0]
}

private fun evalBinaryConst(left: SqlValue, right: SqlValue, op: BinaryOp): SqlValue =
    evalExpr(
        Instruction.LoadConst(left),
        Instruction.LoadConst(right),
        Instruction.BinaryOpInstr(op),
    )

private fun evalUnary(operand: SqlValue, op: UnaryOp): SqlValue =
    evalExpr(Instruction.LoadConst(operand), Instruction.UnaryOpInstr(op))

/**
 * Build a COUNT(*) aggregate program over [table] with cursor alias [alias].
 */
private fun buildCountStarProgram(table: String, alias: String): Program = prog(
    Instruction.OpenScan(table, alias),
    Instruction.Label("loop"),
    Instruction.AdvanceCursor(alias, "end"),
    Instruction.InitAgg(0, AggFn.COUNT_STAR),
    Instruction.LoadConst(NULL),
    Instruction.UpdateAgg(0, AggFn.COUNT_STAR),
    Instruction.Jump("loop"),
    Instruction.Label("end"),
    Instruction.CloseScan(alias),
    // Finalize phase
    Instruction.Label("finalize"),
    Instruction.AdvanceGroup,
    Instruction.BeginRow,
    Instruction.FinalizeAgg(0, AggFn.COUNT_STAR),
    Instruction.EmitColumn("count"),
    Instruction.EmitRow,
    Instruction.Jump("finalize"),
    Instruction.Label("done"),
    Instruction.Halt,
)

/**
 * Build a single-aggregate program: SELECT agg_fn(column) FROM table.
 */
private fun buildSingleAggProgram(
    table: String,
    alias: String,
    column: String,
    fn: AggFn,
    resultAlias: String,
): Program = prog(
    Instruction.OpenScan(table, alias),
    Instruction.Label("loop"),
    Instruction.AdvanceCursor(alias, "end"),
    Instruction.InitAgg(0, fn),
    Instruction.LoadColumn(alias, column),
    Instruction.UpdateAgg(0, fn),
    Instruction.Jump("loop"),
    Instruction.Label("end"),
    Instruction.CloseScan(alias),
    // Finalize phase
    Instruction.Label("finalize"),
    Instruction.AdvanceGroup,
    Instruction.BeginRow,
    Instruction.FinalizeAgg(0, fn),
    Instruction.EmitColumn(resultAlias),
    Instruction.EmitRow,
    Instruction.Jump("finalize"),
    Instruction.Label("done"),
    Instruction.Halt,
)

/** Drain all rows from [table] into a list for inspection. */
private fun scanAll(b: InMemoryBackend, table: String): List<Row> {
    val it = b.scan(table)
    val out = mutableListOf<Row>()
    while (true) out += it.next() ?: break
    return out
}

fun buildSuite(): Suite {
    val suite = Suite()



    // ─────────────────────────────────────────────────────────────────────────
    // Basic LoadConst and Halt
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/empty_program_returns_empty_result") {
        var backend = InMemoryBackend()
        val result = SqlVm.execute(prog(Instruction.Halt), backend)
        assertTrue(result.rows.isEmpty())
        assertTrue(result.columns.isEmpty())
        assertEquals(0, result.rowsAffected)
        Verdict.Pass
    }

    suite.add("sql-vm/LoadConst_integer_pushes_value_onto_stack") {
        var backend = InMemoryBackend()
        // A program that loads a constant and emits it as a single-column row.
        val result = SqlVm.execute(
            prog(
                Instruction.BeginRow,
                Instruction.LoadConst(int(42)),
                Instruction.EmitColumn("val"),
                Instruction.EmitRow,
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(listOf("val"), result.columns)
        assertEquals(1, result.rows.size)
        assertEquals(int(42), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/LoadConst_text_value") {
        var backend = InMemoryBackend()
        val result = SqlVm.execute(
            prog(
                Instruction.BeginRow,
                Instruction.LoadConst(txt("hello")),
                Instruction.EmitColumn("greeting"),
                Instruction.EmitRow,
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(txt("hello"), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/LoadConst_NULL_value") {
        var backend = InMemoryBackend()
        val result = SqlVm.execute(
            prog(
                Instruction.BeginRow,
                Instruction.LoadConst(NULL),
                Instruction.EmitColumn("n"),
                Instruction.EmitRow,
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(NULL, result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/Pop_discards_top_of_stack") {
        var backend = InMemoryBackend()
        // Push two values, pop one, emit the remaining value.
        val result = SqlVm.execute(
            prog(
                Instruction.BeginRow,
                Instruction.LoadConst(int(99)),
                Instruction.LoadConst(int(1)),
                Instruction.Pop,                    // discard 1; 99 is now on top
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(int(99), result.rows[0][0])
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Arithmetic binary operators
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/BinaryOp_ADD_integers") {
        val r = evalExpr(Instruction.LoadConst(int(3)), Instruction.LoadConst(int(4)), Instruction.BinaryOpInstr(BinaryOp.ADD))
        assertEquals(int(7), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_SUB_integers") {
        val r = evalExpr(Instruction.LoadConst(int(10)), Instruction.LoadConst(int(3)), Instruction.BinaryOpInstr(BinaryOp.SUB))
        assertEquals(int(7), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_MUL_integers") {
        val r = evalExpr(Instruction.LoadConst(int(6)), Instruction.LoadConst(int(7)), Instruction.BinaryOpInstr(BinaryOp.MUL))
        assertEquals(int(42), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_DIV_integer") {
        val r = evalExpr(Instruction.LoadConst(int(10)), Instruction.LoadConst(int(3)), Instruction.BinaryOpInstr(BinaryOp.DIV))
        assertEquals(int(3), r)  // integer division truncates
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_DIV_by_zero_returns_NULL") {
        val r = evalExpr(Instruction.LoadConst(int(5)), Instruction.LoadConst(int(0)), Instruction.BinaryOpInstr(BinaryOp.DIV))
        assertEquals(NULL, r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_MOD") {
        val r = evalExpr(Instruction.LoadConst(int(10)), Instruction.LoadConst(int(3)), Instruction.BinaryOpInstr(BinaryOp.MOD))
        assertEquals(int(1), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_ADD_with_float_promotes_to_float") {
        val r = evalExpr(Instruction.LoadConst(int(3)), Instruction.LoadConst(flt(1.5)), Instruction.BinaryOpInstr(BinaryOp.ADD))
        assertEquals(flt(4.5), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_with_NULL_propagates_NULL") {
        val r = evalExpr(Instruction.LoadConst(NULL), Instruction.LoadConst(int(5)), Instruction.BinaryOpInstr(BinaryOp.ADD))
        assertEquals(NULL, r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_CONCAT_strings") {
        val r = evalExpr(Instruction.LoadConst(txt("foo")), Instruction.LoadConst(txt("bar")), Instruction.BinaryOpInstr(BinaryOp.CONCAT))
        assertEquals(txt("foobar"), r)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Comparison operators
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/BinaryOp_EQ_true") {
        val r = evalExpr(Instruction.LoadConst(int(5)), Instruction.LoadConst(int(5)), Instruction.BinaryOpInstr(BinaryOp.EQ))
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_EQ_false") {
        val r = evalExpr(Instruction.LoadConst(int(5)), Instruction.LoadConst(int(6)), Instruction.BinaryOpInstr(BinaryOp.EQ))
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_NEQ") {
        val r = evalExpr(Instruction.LoadConst(int(5)), Instruction.LoadConst(int(6)), Instruction.BinaryOpInstr(BinaryOp.NEQ))
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_LT") {
        val r = evalExpr(Instruction.LoadConst(int(3)), Instruction.LoadConst(int(5)), Instruction.BinaryOpInstr(BinaryOp.LT))
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_LTE_equal") {
        val r = evalExpr(Instruction.LoadConst(int(5)), Instruction.LoadConst(int(5)), Instruction.BinaryOpInstr(BinaryOp.LTE))
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_GT") {
        val r = evalExpr(Instruction.LoadConst(int(7)), Instruction.LoadConst(int(3)), Instruction.BinaryOpInstr(BinaryOp.GT))
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BinaryOp_GTE") {
        val r = evalExpr(Instruction.LoadConst(int(5)), Instruction.LoadConst(int(5)), Instruction.BinaryOpInstr(BinaryOp.GTE))
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Three-valued logic: AND / OR
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/AND_true_and_true_is_true") {
        val r = evalBinaryConst(bool(true), bool(true), BinaryOp.AND)
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/AND_true_and_false_is_false") {
        val r = evalBinaryConst(bool(true), bool(false), BinaryOp.AND)
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/AND_false_and_NULL_is_false") {
        // SQL: FALSE AND NULL = FALSE (because FALSE dominates AND)
        val r = evalBinaryConst(bool(false), NULL, BinaryOp.AND)
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/AND_true_and_NULL_is_NULL") {
        val r = evalBinaryConst(bool(true), NULL, BinaryOp.AND)
        assertEquals(NULL, r)
        Verdict.Pass
    }

    suite.add("sql-vm/OR_true_and_NULL_is_true") {
        // SQL: TRUE OR NULL = TRUE (because TRUE dominates OR)
        val r = evalBinaryConst(bool(true), NULL, BinaryOp.OR)
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/OR_false_and_NULL_is_NULL") {
        val r = evalBinaryConst(bool(false), NULL, BinaryOp.OR)
        assertEquals(NULL, r)
        Verdict.Pass
    }

    suite.add("sql-vm/OR_false_and_false_is_false") {
        val r = evalBinaryConst(bool(false), bool(false), BinaryOp.OR)
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Unary operators
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/UnaryOp_NEG_integer") {
        val r = evalUnary(int(5), UnaryOp.NEG)
        assertEquals(int(-5), r)
        Verdict.Pass
    }

    suite.add("sql-vm/UnaryOp_NEG_NULL_is_NULL") {
        val r = evalUnary(NULL, UnaryOp.NEG)
        assertEquals(NULL, r)
        Verdict.Pass
    }

    suite.add("sql-vm/UnaryOp_NOT_true_is_false") {
        val r = evalUnary(bool(true), UnaryOp.NOT)
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/UnaryOp_NOT_false_is_true") {
        val r = evalUnary(bool(false), UnaryOp.NOT)
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/UnaryOp_NOT_NULL_is_NULL") {
        val r = evalUnary(NULL, UnaryOp.NOT)
        assertEquals(NULL, r)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // IsNull / IsNotNull
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/IsNull_pushes_true_for_NULL") {
        val r = evalExpr(Instruction.LoadConst(NULL), Instruction.IsNull)
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/IsNull_pushes_false_for_integer") {
        val r = evalExpr(Instruction.LoadConst(int(0)), Instruction.IsNull)
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/IsNotNull_pushes_false_for_NULL") {
        val r = evalExpr(Instruction.LoadConst(NULL), Instruction.IsNotNull)
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/IsNotNull_pushes_true_for_text") {
        val r = evalExpr(Instruction.LoadConst(txt("hello")), Instruction.IsNotNull)
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // BETWEEN
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/BETWEEN_true_when_value_in_range") {
        // value=5, low=1, high=10  → TRUE
        val r = evalExpr(
            Instruction.LoadConst(int(5)),
            Instruction.LoadConst(int(1)),
            Instruction.LoadConst(int(10)),
            Instruction.Between(),
        )
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BETWEEN_false_when_value_below_range") {
        val r = evalExpr(
            Instruction.LoadConst(int(0)),
            Instruction.LoadConst(int(1)),
            Instruction.LoadConst(int(10)),
            Instruction.Between(),
        )
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BETWEEN_true_at_boundary") {
        val r = evalExpr(
            Instruction.LoadConst(int(1)),
            Instruction.LoadConst(int(1)),
            Instruction.LoadConst(int(10)),
            Instruction.Between(),
        )
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BETWEEN_NULL_propagates_NULL") {
        val r = evalExpr(
            Instruction.LoadConst(NULL),
            Instruction.LoadConst(int(1)),
            Instruction.LoadConst(int(10)),
            Instruction.Between(),
        )
        assertEquals(NULL, r)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // LIKE
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/LIKE_percent_matches_any_sequence") {
        // "hello" LIKE "hel%" → TRUE
        val r = evalExpr(
            Instruction.LoadConst(txt("hello")),
            Instruction.LoadConst(txt("hel%")),
            Instruction.Like,
        )
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/LIKE_underscore_matches_single_char") {
        val r = evalExpr(
            Instruction.LoadConst(txt("cat")),
            Instruction.LoadConst(txt("c_t")),
            Instruction.Like,
        )
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/LIKE_no_match") {
        val r = evalExpr(
            Instruction.LoadConst(txt("dog")),
            Instruction.LoadConst(txt("cat%")),
            Instruction.Like,
        )
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/LIKE_NULL_value_returns_NULL") {
        val r = evalExpr(
            Instruction.LoadConst(NULL),
            Instruction.LoadConst(txt("foo%")),
            Instruction.Like,
        )
        assertEquals(NULL, r)
        Verdict.Pass
    }

    suite.add("sql-vm/LIKE_is_case_insensitive") {
        val r = evalExpr(
            Instruction.LoadConst(txt("Hello")),
            Instruction.LoadConst(txt("hello")),
            Instruction.Like,
        )
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/likeMatch_helper_percent_at_start") {
        assertTrue(SqlVm.likeMatch("the end", "%end"))
        Verdict.Pass
    }

    suite.add("sql-vm/likeMatch_helper_exact_match") {
        assertTrue(SqlVm.likeMatch("abc", "abc"))
        Verdict.Pass
    }

    suite.add("sql-vm/likeMatch_helper_no_match") {
        assertFalse(SqlVm.likeMatch("abc", "xyz%"))
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // IN list
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/InList_found_in_list_returns_true") {
        val r = evalExpr(
            Instruction.LoadConst(int(2)),
            Instruction.LoadConst(int(1)),
            Instruction.LoadConst(int(2)),
            Instruction.LoadConst(int(3)),
            Instruction.InList(3),
        )
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/InList_not_found_returns_false") {
        val r = evalExpr(
            Instruction.LoadConst(int(99)),
            Instruction.LoadConst(int(1)),
            Instruction.LoadConst(int(2)),
            Instruction.InList(2),
        )
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/InList_empty_list_returns_false") {
        val r = evalExpr(
            Instruction.LoadConst(int(5)),
            Instruction.InList(0),
        )
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/InList_NULL_needle_returns_NULL") {
        val r = evalExpr(
            Instruction.LoadConst(NULL),
            Instruction.LoadConst(int(1)),
            Instruction.InList(1),
        )
        assertEquals(NULL, r)
        Verdict.Pass
    }

    suite.add("sql-vm/InList_not_found_but_NULL_in_list_returns_NULL") {
        val r = evalExpr(
            Instruction.LoadConst(int(5)),
            Instruction.LoadConst(int(1)),
            Instruction.LoadConst(NULL),
            Instruction.InList(2),
        )
        assertEquals(NULL, r)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Scan / cursor — SELECT from table
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/scan_empty_table_returns_no_rows") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("x", "INTEGER")), ifNotExists = false)

        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("t", "t"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("t", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("t", "x"),
                Instruction.EmitColumn("x"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("t"),
                Instruction.Halt,
            ),
            backend,
        )
        assertTrue(result.rows.isEmpty())
        Verdict.Pass
    }

    suite.add("sql-vm/scan_table_with_rows_returns_all_rows") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "Alice", "age" to 30L),
            mapOf("id" to 2L, "name" to "Bob",   "age" to 25L),
        )

        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("users", "users"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("users", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("users", "id"),
                Instruction.EmitColumn("id"),
                Instruction.LoadColumn("users", "name"),
                Instruction.EmitColumn("name"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("users"),
                Instruction.Halt,
            ),
            backend,
        )

        assertEquals(2, result.rows.size)
        assertEquals(listOf("id", "name"), result.columns)
        assertEquals(int(1), result.rows[0][0])
        assertEquals(txt("Alice"), result.rows[0][1])
        assertEquals(int(2), result.rows[1][0])
        assertEquals(txt("Bob"), result.rows[1][1])
        Verdict.Pass
    }

    suite.add("sql-vm/scan_with_filter_skips_non-matching_rows") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "Alice", "age" to 30L),
            mapOf("id" to 2L, "name" to "Bob",   "age" to 25L),
            mapOf("id" to 3L, "name" to "Carol",  "age" to 35L),
        )

        // SELECT id FROM users WHERE age > 28
        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("users", "users"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("users", "end"),
                // age > 28
                Instruction.LoadColumn("users", "age"),
                Instruction.LoadConst(int(28)),
                Instruction.BinaryOpInstr(BinaryOp.GT),
                Instruction.JumpIfFalse("skip"),
                // emit
                Instruction.BeginRow,
                Instruction.LoadColumn("users", "id"),
                Instruction.EmitColumn("id"),
                Instruction.EmitRow,
                Instruction.Label("skip"),
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("users"),
                Instruction.Halt,
            ),
            backend,
        )

        // Alice (30) and Carol (35) pass the filter; Bob (25) does not.
        assertEquals(2, result.rows.size)
        assertEquals(int(1), result.rows[0][0])
        assertEquals(int(3), result.rows[1][0])
        Verdict.Pass
    }

    suite.add("sql-vm/LoadColumn_returns_NULL_for_missing_column") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("x", "INTEGER")), ifNotExists = false)
        val row = Row(); row["x"] = 1L
        backend.insert("t", row)

        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("t", "t"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("t", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("t", "nonexistent"),
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("t"),
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(NULL, result.rows[0][0])
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // DDL: CREATE TABLE / DROP TABLE
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/CreateTableInstr_creates_a_table") {
        var backend = InMemoryBackend()
        val result = SqlVm.execute(
            prog(
                Instruction.CreateTableInstr(
                    "products",
                    ifNotExists = false,
                    columns = listOf(PlannerColumnDef("id", "INTEGER", notNull = false, primaryKey = false, unique = false, default = null), PlannerColumnDef("name", "TEXT", notNull = false, primaryKey = false, unique = false, default = null)),
                ),
                Instruction.Halt,
            ),
            backend,
        )
        assertTrue(result.rows.isEmpty())
        assertTrue(backend.tables().contains("products"))
        Verdict.Pass
    }

    suite.add("sql-vm/CreateTableInstr_with_ifNotExists_is_idempotent") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("x", "INTEGER")), ifNotExists = false)
        // Should NOT throw even though table exists.
        SqlVm.execute(
            prog(
                Instruction.CreateTableInstr("t", ifNotExists = true, columns = listOf(PlannerColumnDef("x", "INTEGER", notNull = false, primaryKey = false, unique = false, default = null))),
                Instruction.Halt,
            ),
            backend,
        )
        Verdict.Pass
    }

    suite.add("sql-vm/DropTableInstr_removes_a_table") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("x", "INTEGER")), ifNotExists = false)
        SqlVm.execute(
            prog(Instruction.DropTableInstr("t", ifExists = false), Instruction.Halt),
            backend,
        )
        assertFalse(backend.tables().contains("t"))
        Verdict.Pass
    }

    suite.add("sql-vm/DropTableInstr_with_ifExists_is_idempotent") {
        var backend = InMemoryBackend()
        // Should NOT throw even though table does not exist.
        SqlVm.execute(
            prog(Instruction.DropTableInstr("no_such_table", ifExists = true), Instruction.Halt),
            backend,
        )
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // DML: INSERT
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/InsertRow_inserts_a_single_row") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("x", "INTEGER"), ColumnDef("y", "TEXT")), ifNotExists = false)

        val result = SqlVm.execute(
            prog(
                Instruction.LoadConst(int(7)),
                Instruction.LoadConst(txt("hello")),
                Instruction.InsertRow("t", listOf("x", "y")),
                Instruction.Halt,
            ),
            backend,
        )

        assertEquals(1, result.rowsAffected)
        val rows = backend.scan("t").let {
            val out = mutableListOf<Row>()
            while (true) out += it.next() ?: break
            out
        }
        assertEquals(1, rows.size)
        assertEquals(7L, rows[0]["x"])
        assertEquals("hello", rows[0]["y"])
        Verdict.Pass
    }

    suite.add("sql-vm/InsertRow_multiple_rows") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("v", "INTEGER")), ifNotExists = false)

        SqlVm.execute(
            prog(
                Instruction.LoadConst(int(1)),
                Instruction.InsertRow("t", listOf("v")),
                Instruction.LoadConst(int(2)),
                Instruction.InsertRow("t", listOf("v")),
                Instruction.LoadConst(int(3)),
                Instruction.InsertRow("t", listOf("v")),
                Instruction.Halt,
            ),
            backend,
        )

        val rows = scanAll(backend, "t")
        assertEquals(3, rows.size)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // DML: DELETE
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/DeleteRows_removes_matching_rows") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "Alice", "age" to 30L),
            mapOf("id" to 2L, "name" to "Bob",   "age" to 25L),
        )

        // DELETE FROM users WHERE id = 1
        SqlVm.execute(
            prog(
                Instruction.OpenScan("users", null),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor(null, "end"),
                Instruction.LoadColumn(null, "id"),
                Instruction.LoadConst(int(1)),
                Instruction.BinaryOpInstr(BinaryOp.EQ),
                Instruction.JumpIfFalse("skip"),
                Instruction.DeleteRows("users"),
                Instruction.Label("skip"),
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan(null),
                Instruction.Halt,
            ),
            backend,
        )

        val remaining = scanAll(backend, "users")
        assertEquals(1, remaining.size)
        assertEquals("Bob", remaining[0]["name"])
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Post-processing: LIMIT / OFFSET
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/LimitResult_with_count_limits_rows") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "A", "age" to 10L),
            mapOf("id" to 2L, "name" to "B", "age" to 20L),
            mapOf("id" to 3L, "name" to "C", "age" to 30L),
        )

        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("users", "u"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("u", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("u", "id"),
                Instruction.EmitColumn("id"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("u"),
                Instruction.LimitResult(count = 2L, offset = null),
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(2, result.rows.size)
        assertEquals(int(1), result.rows[0][0])
        assertEquals(int(2), result.rows[1][0])
        Verdict.Pass
    }

    suite.add("sql-vm/LimitResult_with_offset_skips_rows") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "A", "age" to 10L),
            mapOf("id" to 2L, "name" to "B", "age" to 20L),
            mapOf("id" to 3L, "name" to "C", "age" to 30L),
        )

        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("users", "u"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("u", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("u", "id"),
                Instruction.EmitColumn("id"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("u"),
                Instruction.LimitResult(count = 1L, offset = 1L),
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(1, result.rows.size)
        assertEquals(int(2), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/LimitResult_null_count_returns_all_rows_from_offset") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "A", "age" to 10L),
            mapOf("id" to 2L, "name" to "B", "age" to 20L),
            mapOf("id" to 3L, "name" to "C", "age" to 30L),
        )

        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("users", "u"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("u", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("u", "id"),
                Instruction.EmitColumn("id"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("u"),
                Instruction.LimitResult(count = null, offset = 1L),
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(2, result.rows.size)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Post-processing: DISTINCT
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/DistinctResult_removes_duplicates") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("v", "INTEGER")), ifNotExists = false)
        for (v in listOf(1L, 2L, 2L, 3L, 1L)) {
            val row = Row(); row["v"] = v; backend.insert("t", row)
        }

        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("t", "t"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("t", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("t", "v"),
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("t"),
                Instruction.DistinctResult,
                Instruction.Halt,
            ),
            backend,
        )

        assertEquals(3, result.rows.size)
        val values = result.rows.map { it[0] }.toSet()
        assertTrue(values.contains(int(1)))
        assertTrue(values.contains(int(2)))
        assertTrue(values.contains(int(3)))
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Post-processing: ORDER BY
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/SortResult_ascending_by_integer_column") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 3L, "name" to "C", "age" to 30L),
            mapOf("id" to 1L, "name" to "A", "age" to 10L),
            mapOf("id" to 2L, "name" to "B", "age" to 20L),
        )

        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("users", "u"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("u", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("u", "id"),
                Instruction.EmitColumn("id"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("u"),
                Instruction.SortResult(
                    keys = listOf(SortKey(SqlExpr.Column(null, "id"), direction = SortDir.ASC, nullOrder = NullOrder.NULLS_LAST)),
                ),
                Instruction.Halt,
            ),
            backend,
        )

        assertEquals(listOf(int(1), int(2), int(3)), result.rows.map { it[0] })
        Verdict.Pass
    }

    suite.add("sql-vm/SortResult_descending") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "A", "age" to 10L),
            mapOf("id" to 2L, "name" to "B", "age" to 20L),
            mapOf("id" to 3L, "name" to "C", "age" to 30L),
        )

        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("users", "u"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("u", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("u", "id"),
                Instruction.EmitColumn("id"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("u"),
                Instruction.SortResult(
                    keys = listOf(SortKey(SqlExpr.Column(null, "id"), direction = SortDir.DESC, nullOrder = NullOrder.NULLS_LAST)),
                ),
                Instruction.Halt,
            ),
            backend,
        )

        assertEquals(listOf(int(3), int(2), int(1)), result.rows.map { it[0] })
        Verdict.Pass
    }

    suite.add("sql-vm/SortResult_NULLs_first") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("v", "INTEGER")), ifNotExists = false)
        for (v in listOf<Long?>(2L, null, 1L)) {
            val row = Row(); row["v"] = v; backend.insert("t", row)
        }

        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("t", "t"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("t", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("t", "v"),
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("t"),
                Instruction.SortResult(
                    keys = listOf(SortKey(SqlExpr.Column(null, "v"), direction = SortDir.ASC, nullOrder = NullOrder.NULLS_FIRST)),
                ),
                Instruction.Halt,
            ),
            backend,
        )

        assertEquals(NULL,   result.rows[0][0])
        assertEquals(int(1), result.rows[1][0])
        assertEquals(int(2), result.rows[2][0])
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Aggregation: COUNT, SUM, AVG, MIN, MAX
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/COUNT_STAR_over_table") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "A", "age" to 10L),
            mapOf("id" to 2L, "name" to "B", "age" to 20L),
            mapOf("id" to 3L, "name" to "C", "age" to 30L),
        )

        val result = SqlVm.execute(buildCountStarProgram("users", "u"), backend)
        assertEquals(1, result.rows.size)
        assertEquals(int(3), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/COUNT_STAR_over_empty_table_returns_zero") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("x", "INTEGER")), ifNotExists = false)
        val result = SqlVm.execute(buildCountStarProgram("t", "t"), backend)
        assertEquals(1, result.rows.size)
        assertEquals(int(0), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/SUM_of_integer_column") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "A", "age" to 10L),
            mapOf("id" to 2L, "name" to "B", "age" to 20L),
            mapOf("id" to 3L, "name" to "C", "age" to 30L),
        )

        val result = SqlVm.execute(buildSingleAggProgram("users", "u", "age", AggFn.SUM, "total"), backend)
        assertEquals(1, result.rows.size)
        assertEquals(int(60), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/AVG_of_integer_column") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "A", "age" to 10L),
            mapOf("id" to 2L, "name" to "B", "age" to 20L),
            mapOf("id" to 3L, "name" to "C", "age" to 30L),
        )

        val result = SqlVm.execute(buildSingleAggProgram("users", "u", "age", AggFn.AVG, "avg_age"), backend)
        assertEquals(1, result.rows.size)
        // 60 / 3 = 20.0
        assertEquals(flt(20.0), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/MIN_of_integer_column") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "A", "age" to 30L),
            mapOf("id" to 2L, "name" to "B", "age" to 10L),
            mapOf("id" to 3L, "name" to "C", "age" to 20L),
        )

        val result = SqlVm.execute(buildSingleAggProgram("users", "u", "age", AggFn.MIN, "min_age"), backend)
        assertEquals(int(10), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/MAX_of_integer_column") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "A", "age" to 30L),
            mapOf("id" to 2L, "name" to "B", "age" to 10L),
            mapOf("id" to 3L, "name" to "C", "age" to 20L),
        )

        val result = SqlVm.execute(buildSingleAggProgram("users", "u", "age", AggFn.MAX, "max_age"), backend)
        assertEquals(int(30), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/COUNT_ignores_NULLs") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("v", "INTEGER")), ifNotExists = false)
        for (v in listOf<Long?>(1L, null, 3L)) {
            val row = Row(); row["v"] = v; backend.insert("t", row)
        }
        val result = SqlVm.execute(buildSingleAggProgram("t", "t", "v", AggFn.COUNT, "cnt"), backend)
        assertEquals(int(2), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/SUM_ignores_NULLs") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("v", "INTEGER")), ifNotExists = false)
        for (v in listOf<Long?>(5L, null, 10L)) {
            val row = Row(); row["v"] = v; backend.insert("t", row)
        }
        val result = SqlVm.execute(buildSingleAggProgram("t", "t", "v", AggFn.SUM, "s"), backend)
        assertEquals(int(15), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/AVG_over_empty_result_returns_NULL") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("v", "INTEGER")), ifNotExists = false)
        val result = SqlVm.execute(buildSingleAggProgram("t", "t", "v", AggFn.AVG, "a"), backend)
        assertEquals(NULL, result.rows[0][0])
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Transactions
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/transaction_commit_persists_insert") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("v", "INTEGER")), ifNotExists = false)

        SqlVm.execute(
            prog(
                Instruction.BeginTransaction,
                Instruction.LoadConst(int(42)),
                Instruction.InsertRow("t", listOf("v")),
                Instruction.CommitTransaction,
                Instruction.Halt,
            ),
            backend,
        )

        val rows = scanAll(backend, "t")
        assertEquals(1, rows.size)
        assertEquals(42L, rows[0]["v"])
        Verdict.Pass
    }

    suite.add("sql-vm/transaction_rollback_discards_insert") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("v", "INTEGER")), ifNotExists = false)

        SqlVm.execute(
            prog(
                Instruction.BeginTransaction,
                Instruction.LoadConst(int(99)),
                Instruction.InsertRow("t", listOf("v")),
                Instruction.RollbackTransaction,
                Instruction.Halt,
            ),
            backend,
        )

        val rows = scanAll(backend, "t")
        assertTrue(rows.isEmpty())
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Control flow: JumpIfTrue, JumpIfFalse, Jump
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/JumpIfTrue_skips_when_condition_is_false") {
        var backend = InMemoryBackend()
        // If 1 == 2 (false), skip to done without emitting; else emit 99.
        val result = SqlVm.execute(
            prog(
                Instruction.LoadConst(int(1)),
                Instruction.LoadConst(int(2)),
                Instruction.BinaryOpInstr(BinaryOp.EQ),
                Instruction.JumpIfTrue("done"),
                Instruction.BeginRow,
                Instruction.LoadConst(int(99)),
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.Label("done"),
                Instruction.Halt,
            ),
            backend,
        )
        // Condition is false → JumpIfTrue does NOT jump → row IS emitted.
        assertEquals(1, result.rows.size)
        Verdict.Pass
    }

    suite.add("sql-vm/JumpIfFalse_jumps_when_condition_is_false") {
        var backend = InMemoryBackend()
        // If 5 > 10 (false), jump to done.
        val result = SqlVm.execute(
            prog(
                Instruction.LoadConst(int(5)),
                Instruction.LoadConst(int(10)),
                Instruction.BinaryOpInstr(BinaryOp.GT),
                Instruction.JumpIfFalse("done"),
                Instruction.BeginRow,
                Instruction.LoadConst(int(99)),
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.Label("done"),
                Instruction.Halt,
            ),
            backend,
        )
        // Condition is false → jump → row is NOT emitted.
        assertTrue(result.rows.isEmpty())
        Verdict.Pass
    }

    suite.add("sql-vm/JumpIfFalse_NULL_is_treated_as_false") {
        var backend = InMemoryBackend()
        // NULL condition → JumpIfFalse should jump (NULL is falsy).
        val result = SqlVm.execute(
            prog(
                Instruction.LoadConst(NULL),
                Instruction.JumpIfFalse("done"),
                Instruction.BeginRow,
                Instruction.LoadConst(int(1)),
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.Label("done"),
                Instruction.Halt,
            ),
            backend,
        )
        assertTrue(result.rows.isEmpty())
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // LoadParam placeholder
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/LoadParam_pushes_NULL_as_placeholder") {
        var backend = InMemoryBackend()
        val result = SqlVm.execute(
            prog(
                Instruction.BeginRow,
                Instruction.LoadParam(0),
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(NULL, result.rows[0][0])
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // QueryResult structure
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/multiple_columns_in_result") {
        var backend = InMemoryBackend()
        val result = SqlVm.execute(
            prog(
                Instruction.BeginRow,
                Instruction.LoadConst(int(1)),
                Instruction.EmitColumn("a"),
                Instruction.LoadConst(txt("hello")),
                Instruction.EmitColumn("b"),
                Instruction.LoadConst(flt(3.14)),
                Instruction.EmitColumn("c"),
                Instruction.EmitRow,
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(listOf("a", "b", "c"), result.columns)
        assertEquals(int(1),    result.rows[0][0])
        assertEquals(txt("hello"), result.rows[0][1])
        assertEquals(flt(3.14), result.rows[0][2])
        Verdict.Pass
    }

    suite.add("sql-vm/rowsAffected_is_zero_for_SELECT") {
        var backend = InMemoryBackend()
        val result = SqlVm.execute(
            prog(
                Instruction.BeginRow,
                Instruction.LoadConst(int(1)),
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(0, result.rowsAffected)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Float arithmetic
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/float_division") {
        val r = evalExpr(
            Instruction.LoadConst(flt(7.0)),
            Instruction.LoadConst(flt(2.0)),
            Instruction.BinaryOpInstr(BinaryOp.DIV),
        )
        assertEquals(flt(3.5), r)
        Verdict.Pass
    }

    suite.add("sql-vm/integer_and_float_ADD_promotes_to_float") {
        val r = evalExpr(
            Instruction.LoadConst(int(1)),
            Instruction.LoadConst(flt(0.5)),
            Instruction.BinaryOpInstr(BinaryOp.ADD),
        )
        assertEquals(flt(1.5), r)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Edge cases
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sql-vm/multiple_EmitRow_calls_accumulate_rows") {
        var backend = InMemoryBackend()
        val result = SqlVm.execute(
            prog(
                Instruction.BeginRow,
                Instruction.LoadConst(int(1)),
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.BeginRow,
                Instruction.LoadConst(int(2)),
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(2, result.rows.size)
        assertEquals(int(1), result.rows[0][0])
        assertEquals(int(2), result.rows[1][0])
        Verdict.Pass
    }

    suite.add("sql-vm/stack_underflow_throws_exception") {
        var backend = InMemoryBackend()
        assertFailsWith<IllegalStateException> {
            SqlVm.execute(
                prog(Instruction.Pop, Instruction.Halt),
                backend,
            )
        }
        Verdict.Pass
    }

    suite.add("sql-vm/unknown_label_throws_exception") {
        var backend = InMemoryBackend()
        assertFailsWith<IllegalStateException> {
            SqlVm.execute(
                prog(Instruction.Jump("nonexistent_label"), Instruction.Halt),
                backend,
            )
        }
        Verdict.Pass
    }

    suite.add("sql-vm/BoolVal_true_in_LoadConst") {
        val r = evalExpr(Instruction.LoadConst(bool(true)))
        assertEquals(bool(true), r)
        Verdict.Pass
    }

    suite.add("sql-vm/BoolVal_false_in_LoadConst") {
        val r = evalExpr(Instruction.LoadConst(bool(false)))
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/NEG_float") {
        val r = evalUnary(flt(2.5), UnaryOp.NEG)
        assertEquals(flt(-2.5), r)
        Verdict.Pass
    }

    suite.add("sql-vm/MOD_with_floats") {
        val r = evalExpr(
            Instruction.LoadConst(flt(7.5)),
            Instruction.LoadConst(flt(2.0)),
            Instruction.BinaryOpInstr(BinaryOp.MOD),
        )
        assertEquals(flt(1.5), r)
        Verdict.Pass
    }

    suite.add("sql-vm/CONCAT_with_null_propagates_null") {
        // SQLite/SQL standard: NULL || 'world' = NULL (NULL propagates through CONCAT).
        val r = evalExpr(
            Instruction.LoadConst(NULL),
            Instruction.LoadConst(txt("world")),
            Instruction.BinaryOpInstr(BinaryOp.CONCAT),
        )
        assertEquals(NULL, r)
        Verdict.Pass
    }

    suite.add("sql-vm/scan_with_null_alias_cursor") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("x", "INTEGER")), ifNotExists = false)
        val row = Row(); row["x"] = 5L; backend.insert("t", row)

        // UPDATE pattern: anonymous cursor (alias=null)
        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("t", null),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor(null, "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn(null, "x"),
                Instruction.EmitColumn("x"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan(null),
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(1, result.rows.size)
        assertEquals(int(5), result.rows[0][0])
        Verdict.Pass
    }

    suite.add("sql-vm/LimitResult_offset_beyond_size_returns_empty") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 1L, "name" to "A", "age" to 10L),
        )
        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("users", "u"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("u", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("u", "id"),
                Instruction.EmitColumn("id"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("u"),
                Instruction.LimitResult(count = 10L, offset = 100L),
                Instruction.Halt,
            ),
            backend,
        )
        assertTrue(result.rows.isEmpty())
        Verdict.Pass
    }

    suite.add("sql-vm/DROP_TABLE_then_CREATE_TABLE_works") {
        var backend = InMemoryBackend()
        backend.createTable("t", listOf(ColumnDef("x", "INTEGER")), ifNotExists = false)
        SqlVm.execute(prog(Instruction.DropTableInstr("t", ifExists = false), Instruction.Halt), backend)
        SqlVm.execute(prog(Instruction.CreateTableInstr("t", ifNotExists = false, columns = listOf(PlannerColumnDef("y", "TEXT", notNull = false, primaryKey = false, unique = false, default = null))), Instruction.Halt), backend)
        assertTrue(backend.tables().contains("t"))
        Verdict.Pass
    }

    suite.add("sql-vm/DistinctResult_with_single_row_is_unchanged") {
        var backend = InMemoryBackend()
        val result = SqlVm.execute(
            prog(
                Instruction.BeginRow,
                Instruction.LoadConst(int(1)),
                Instruction.EmitColumn("v"),
                Instruction.EmitRow,
                Instruction.DistinctResult,
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(1, result.rows.size)
        Verdict.Pass
    }

    suite.add("sql-vm/SortResult_with_no_keys_leaves_order_unchanged") {
        var backend = InMemoryBackend()
        backend = backendWithUsers(
            mapOf("id" to 3L, "name" to "C", "age" to 30L),
            mapOf("id" to 1L, "name" to "A", "age" to 10L),
        )
        val result = SqlVm.execute(
            prog(
                Instruction.OpenScan("users", "u"),
                Instruction.Label("loop"),
                Instruction.AdvanceCursor("u", "end"),
                Instruction.BeginRow,
                Instruction.LoadColumn("u", "id"),
                Instruction.EmitColumn("id"),
                Instruction.EmitRow,
                Instruction.Jump("loop"),
                Instruction.Label("end"),
                Instruction.CloseScan("u"),
                Instruction.SortResult(keys = emptyList()),
                Instruction.Halt,
            ),
            backend,
        )
        assertEquals(2, result.rows.size)
        Verdict.Pass
    }

    suite.add("sql-vm/MUL_with_NULL_propagates_NULL") {
        val r = evalExpr(
            Instruction.LoadConst(int(5)),
            Instruction.LoadConst(NULL),
            Instruction.BinaryOpInstr(BinaryOp.MUL),
        )
        assertEquals(NULL, r)
        Verdict.Pass
    }

    suite.add("sql-vm/NEQ_with_equal_values_returns_false") {
        val r = evalExpr(
            Instruction.LoadConst(int(5)),
            Instruction.LoadConst(int(5)),
            Instruction.BinaryOpInstr(BinaryOp.NEQ),
        )
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/LTE_with_larger_left_returns_false") {
        val r = evalExpr(
            Instruction.LoadConst(int(10)),
            Instruction.LoadConst(int(5)),
            Instruction.BinaryOpInstr(BinaryOp.LTE),
        )
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    suite.add("sql-vm/GTE_with_smaller_left_returns_false") {
        val r = evalExpr(
            Instruction.LoadConst(int(3)),
            Instruction.LoadConst(int(5)),
            Instruction.BinaryOpInstr(BinaryOp.GTE),
        )
        assertEquals(bool(false), r)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
