package com.codingadventures.sqlcodegen

// SqlCodegenTest.kt — test suite (runs on test-bootstrap's L0 runner) for the Kotlin sql-codegen package.
//
// Test philosophy: each test compiles a minimal OptimizedPlan and asserts that
// the generated instruction list contains the expected instructions (in order,
// or at least contains the key ones).  We favour asserting specific instruction
// values over checking exact list indices, making tests resilient to minor
// ordering differences in generated code.
//
// Coverage targets:
//   • All 15 plan-node types (Scan, Filter, Project, Join, Aggregate, Having,
//     Sort, Limit, Distinct, Union, Insert, Update, Delete, CreateTable,
//     DropTable, EmptyResult)
//   • All BinaryOp variants
//   • Both UnaryOp variants
//   • IsNull, IsNotNull, Between, Like, InList expression instructions
//   • All AggFn variants (COUNT, COUNT_STAR, SUM, AVG, MIN, MAX)
//   • Post-op peeling (Sort+Limit+Distinct wrappers)
//   • Multi-row INSERT
//   • Nested Filter over Scan

import com.codingadventures.sqlplanner.*
import com.codingadventures.sqloptimizer.OptimizedPlan
import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

// ── Helper builders ────────────────────────────────────────────────────────────
//
// Small factory functions to build plan nodes without boilerplate.  Using
// helpers keeps each test focused on what it's actually testing.

private fun scan(table: String, alias: String? = null) =
    OptimizedPlan.Scan(table, alias)

private fun filter(input: OptimizedPlan, pred: SqlExpr) =
    OptimizedPlan.Filter(input, pred)

private fun project(input: OptimizedPlan, vararg cols: OutputColumn) =
    OptimizedPlan.Project(input, cols.toList())

private fun colExpr(col: String, alias: String? = null) =
    OutputColumn.Expr(SqlExpr.Column(null, col), alias)

private fun tableColExpr(table: String, col: String, alias: String? = null) =
    OutputColumn.Expr(SqlExpr.Column(table, col), alias)

private fun lit(v: Any?) = SqlExpr.Literal(v)
private fun col(name: String) = SqlExpr.Column(null, name)
private fun col(table: String, name: String) = SqlExpr.Column(table, name)

private fun binOp(op: BinaryOperator, l: SqlExpr, r: SqlExpr) =
    SqlExpr.BinaryOp(op, l, r)

private fun aggItem(func: AggFunction, arg: AggArg, alias: String) =
    AggregateItem(func, arg, alias, false)

private fun columnDef(name: String, typeName: String = "TEXT") =
    ColumnDef(name, typeName, notNull = false, primaryKey = false, unique = false, default = null)

// ── Convenience: extract instruction types from a program ──────────────────────

private fun Program.types(): List<String> =
    instructions.map { it::class.simpleName ?: it.toString() }

private inline fun <reified T : Instruction> Program.allOf(): List<T> =
    instructions.filterIsInstance<T>()

private inline fun <reified T : Instruction> Program.firstOf(): T =
    instructions.filterIsInstance<T>().first()

private inline fun <reified T : Instruction> Program.countOf(): Int =
    instructions.filterIsInstance<T>().size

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


private fun compileBinOp(op: BinaryOperator): BinaryOp {
    val instrs = SqlCodegen.compileExpression(binOp(op, lit(1L), lit(2L)))
    return instrs.filterIsInstance<Instruction.BinaryOpInstr>().first().op
}

fun buildSuite(): Suite {
    val suite = Suite()

    // ═══════════════════════════════════════════════════════════════════════════
    // § 1  EmptyResult
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/EmptyResult_emits_only_Halt") {
        val program = SqlCodegen.compile(OptimizedPlan.EmptyResult)
        // A provably-empty plan should produce just [Halt].
        assertEquals(listOf(Instruction.Halt), program.instructions)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 2  Scan
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/bare_Scan_emits_OpenScan_loop_label_AdvanceCursor_BeginRow_EmitRow_Jump_end_label_CloseScan_Halt") {
        val program = SqlCodegen.compile(scan("employees"))
        val instrs = program.instructions

        assertTrue(instrs.any { it is Instruction.OpenScan })
        assertTrue(instrs.any { it is Instruction.AdvanceCursor })
        assertTrue(instrs.any { it is Instruction.BeginRow })
        assertTrue(instrs.any { it is Instruction.EmitRow })
        assertTrue(instrs.any { it is Instruction.Jump })
        assertTrue(instrs.any { it is Instruction.CloseScan })
        assertTrue(instrs.last() is Instruction.Halt)
        Verdict.Pass
    }

    suite.add("sql-codegen/Scan_with_alias_propagates_alias_to_OpenScan_and_AdvanceCursor") {
        val program = SqlCodegen.compile(scan("employees", "e"))
        val open = program.firstOf<Instruction.OpenScan>()
        assertEquals("employees", open.table)
        assertEquals("e", open.alias)
        val adv = program.firstOf<Instruction.AdvanceCursor>()
        assertEquals("e", adv.alias)
        Verdict.Pass
    }

    suite.add("sql-codegen/Scan_without_alias_uses_null_alias_in_AdvanceCursor") {
        val program = SqlCodegen.compile(scan("users"))
        val open = program.firstOf<Instruction.OpenScan>()
        assertEquals("users", open.table)
        assertNull(open.alias)
        Verdict.Pass
    }

    suite.add("sql-codegen/Scan_loop_structure_OpenScan_before_Label_before_AdvanceCursor_before_Jump_before_CloseScan") {
        val program = SqlCodegen.compile(scan("t"))
        val instrs = program.instructions
        val openIdx  = instrs.indexOfFirst { it is Instruction.OpenScan }
        val labelIdx = instrs.indexOfFirst { it is Instruction.Label }
        val advIdx   = instrs.indexOfFirst { it is Instruction.AdvanceCursor }
        val jumpIdx  = instrs.indexOfFirst { it is Instruction.Jump }
        val closeIdx = instrs.indexOfFirst { it is Instruction.CloseScan }

        assertTrue(openIdx < labelIdx)
        assertTrue(labelIdx < advIdx)
        assertTrue(advIdx < jumpIdx)
        assertTrue(jumpIdx < closeIdx)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 3  Filter
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Filter_over_Scan_emits_predicate_instructions_and_JumpIfFalse") {
        val predicate = binOp(BinaryOperator.GT, col("salary"), lit(50000L))
        val plan = filter(scan("employees"), predicate)
        val program = SqlCodegen.compile(plan)
        val instrs = program.instructions

        // Must have a cursor loop.
        assertTrue(instrs.any { it is Instruction.OpenScan })
        assertTrue(instrs.any { it is Instruction.AdvanceCursor })
        // Must have the predicate instructions.
        assertTrue(instrs.any { it is Instruction.LoadColumn })
        assertTrue(instrs.any { it is Instruction.LoadConst })
        assertTrue(instrs.any { it is Instruction.BinaryOpInstr })
        // Must conditionally skip non-matching rows.
        assertTrue(instrs.any { it is Instruction.JumpIfFalse })
        assertTrue(instrs.last() is Instruction.Halt)
        Verdict.Pass
    }

    suite.add("sql-codegen/Filter_over_Scan_BinaryOpInstr_has_correct_operator") {
        val predicate = binOp(BinaryOperator.EQ, col("status"), lit("active"))
        val plan = filter(scan("users"), predicate)
        val program = SqlCodegen.compile(plan)
        val binOps = program.allOf<Instruction.BinaryOpInstr>()
        assertTrue(binOps.any { it.op == BinaryOp.EQ })
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 4  Project
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Project_over_Scan_emits_OpenScan_BeginRow_EmitColumn_EmitRow_CloseScan_Halt") {
        val plan = project(scan("employees"), colExpr("name"), colExpr("salary"))
        val program = SqlCodegen.compile(plan)
        val instrs = program.instructions

        assertTrue(instrs.any { it is Instruction.OpenScan })
        assertTrue(instrs.any { it is Instruction.BeginRow })
        val emitCols = program.allOf<Instruction.EmitColumn>()
        assertEquals(2, emitCols.size)
        assertTrue(emitCols.any { it.name == "name" })
        assertTrue(emitCols.any { it.name == "salary" })
        assertTrue(instrs.any { it is Instruction.EmitRow })
        assertTrue(instrs.any { it is Instruction.CloseScan })
        assertTrue(instrs.last() is Instruction.Halt)
        Verdict.Pass
    }

    suite.add("sql-codegen/Project_SELECT_star_emits_star_EmitColumn") {
        val plan = project(scan("employees"), OutputColumn.Star)
        val program = SqlCodegen.compile(plan)
        val emitCols = program.allOf<Instruction.EmitColumn>()
        assertTrue(emitCols.any { it.name == "*" })
        Verdict.Pass
    }

    suite.add("sql-codegen/Project_with_alias_emits_EmitColumn_with_alias_name") {
        val plan = project(scan("t"), colExpr("name", "n"))
        val program = SqlCodegen.compile(plan)
        val emitCols = program.allOf<Instruction.EmitColumn>()
        assertTrue(emitCols.any { it.name == "n" })
        Verdict.Pass
    }

    suite.add("sql-codegen/Project_with_Filter_underneath_emits_predicate_check") {
        val pred = binOp(BinaryOperator.LT, col("age"), lit(30L))
        val plan = project(filter(scan("users"), pred), colExpr("name"))
        val program = SqlCodegen.compile(plan)
        assertTrue(program.instructions.any { it is Instruction.JumpIfFalse })
        assertTrue(program.instructions.any { it is Instruction.EmitColumn })
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 5  Aggregate
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Aggregate_COUNT_STAR_emits_InitAgg_UpdateAgg_AdvanceGroup_FinalizeAgg") {
        val plan = OptimizedPlan.Aggregate(
            scan("orders"),
            groupBy = emptyList(),
            aggregates = listOf(aggItem(AggFunction.COUNT, AggArg.Star, "cnt"))
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.instructions.any { it is Instruction.InitAgg })
        assertTrue(program.instructions.any { it is Instruction.UpdateAgg })
        assertTrue(program.instructions.any { it is Instruction.AdvanceGroup })
        assertTrue(program.instructions.any { it is Instruction.FinalizeAgg })
        Verdict.Pass
    }

    suite.add("sql-codegen/Aggregate_SUM_emits_AggFn_SUM") {
        val plan = OptimizedPlan.Aggregate(
            scan("sales"),
            groupBy = emptyList(),
            aggregates = listOf(aggItem(AggFunction.SUM, AggArg.Expr(col("amount")), "total"))
        )
        val program = SqlCodegen.compile(plan)
        val initAggs = program.allOf<Instruction.InitAgg>()
        assertTrue(initAggs.any { it.fn == AggFn.SUM })
        Verdict.Pass
    }

    suite.add("sql-codegen/Aggregate_AVG_emits_AggFn_AVG") {
        val plan = OptimizedPlan.Aggregate(
            scan("grades"),
            groupBy = emptyList(),
            aggregates = listOf(aggItem(AggFunction.AVG, AggArg.Expr(col("score")), "avg_score"))
        )
        val program = SqlCodegen.compile(plan)
        val initAggs = program.allOf<Instruction.InitAgg>()
        assertTrue(initAggs.any { it.fn == AggFn.AVG })
        Verdict.Pass
    }

    suite.add("sql-codegen/Aggregate_MIN_emits_AggFn_MIN") {
        val plan = OptimizedPlan.Aggregate(
            scan("temps"),
            groupBy = emptyList(),
            aggregates = listOf(aggItem(AggFunction.MIN, AggArg.Expr(col("value")), "min_val"))
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.allOf<Instruction.InitAgg>().any { it.fn == AggFn.MIN })
        Verdict.Pass
    }

    suite.add("sql-codegen/Aggregate_MAX_emits_AggFn_MAX") {
        val plan = OptimizedPlan.Aggregate(
            scan("temps"),
            groupBy = emptyList(),
            aggregates = listOf(aggItem(AggFunction.MAX, AggArg.Expr(col("value")), "max_val"))
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.allOf<Instruction.InitAgg>().any { it.fn == AggFn.MAX })
        Verdict.Pass
    }

    suite.add("sql-codegen/Aggregate_COUNT_column_not_star_emits_AggFn_COUNT") {
        val plan = OptimizedPlan.Aggregate(
            scan("t"),
            groupBy = emptyList(),
            aggregates = listOf(aggItem(AggFunction.COUNT, AggArg.Expr(col("id")), "cnt"))
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.allOf<Instruction.InitAgg>().any { it.fn == AggFn.COUNT })
        Verdict.Pass
    }

    suite.add("sql-codegen/Aggregate_with_GROUP_BY_emits_SaveGroupKey") {
        val plan = OptimizedPlan.Aggregate(
            scan("employees"),
            groupBy = listOf(col("dept")),
            aggregates = listOf(aggItem(AggFunction.COUNT, AggArg.Star, "cnt"))
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.instructions.any { it is Instruction.SaveGroupKey })
        Verdict.Pass
    }

    suite.add("sql-codegen/Aggregate_with_GROUP_BY_emits_LoadGroupKey_during_finalize") {
        val plan = OptimizedPlan.Aggregate(
            scan("employees"),
            groupBy = listOf(col("dept")),
            aggregates = listOf(aggItem(AggFunction.COUNT, AggArg.Star, "cnt"))
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.instructions.any { it is Instruction.LoadGroupKey })
        Verdict.Pass
    }

    suite.add("sql-codegen/Aggregate_emits_FinalizeAgg_with_alias_as_EmitColumn") {
        val plan = OptimizedPlan.Aggregate(
            scan("orders"),
            groupBy = emptyList(),
            aggregates = listOf(aggItem(AggFunction.COUNT, AggArg.Star, "order_count"))
        )
        val program = SqlCodegen.compile(plan)
        val emitCols = program.allOf<Instruction.EmitColumn>()
        assertTrue(emitCols.any { it.name == "order_count" })
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 6  Having
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Having_over_Aggregate_emits_predicate_and_JumpIfFalse") {
        val agg = OptimizedPlan.Aggregate(
            scan("orders"),
            groupBy = listOf(col("status")),
            aggregates = listOf(aggItem(AggFunction.COUNT, AggArg.Star, "cnt"))
        )
        val having = OptimizedPlan.Having(agg, binOp(BinaryOperator.GT, col("cnt"), lit(2L)))
        val program = SqlCodegen.compile(having)
        assertTrue(program.instructions.any { it is Instruction.JumpIfFalse })
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 7  Sort (post-op)
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Sort_wrapper_emits_SortResult_before_Halt") {
        val sortKey = SortKey(col("salary"), SortDir.DESC, NullOrder.NULLS_LAST)
        val plan = OptimizedPlan.Sort(scan("employees"), listOf(sortKey))
        val program = SqlCodegen.compile(plan)
        val instrs = program.instructions
        val sortIdx = instrs.indexOfFirst { it is Instruction.SortResult }
        val haltIdx = instrs.indexOfLast { it is Instruction.Halt }
        assertTrue(sortIdx != -1, "SortResult must be present")
        assertTrue(sortIdx < haltIdx, "SortResult must precede Halt")
        Verdict.Pass
    }

    suite.add("sql-codegen/Sort_SortResult_carries_the_sort_keys") {
        val sortKey = SortKey(col("name"), SortDir.ASC, NullOrder.NULLS_FIRST)
        val plan = OptimizedPlan.Sort(scan("t"), listOf(sortKey))
        val program = SqlCodegen.compile(plan)
        val sortResult = program.firstOf<Instruction.SortResult>()
        assertEquals(1, sortResult.keys.size)
        assertEquals(SortDir.ASC, sortResult.keys[0].direction)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 8  Limit (post-op)
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Limit_wrapper_emits_LimitResult_before_Halt") {
        val plan = OptimizedPlan.Limit(scan("t"), 10L, null)
        val program = SqlCodegen.compile(plan)
        val instrs = program.instructions
        val limitIdx = instrs.indexOfFirst { it is Instruction.LimitResult }
        val haltIdx  = instrs.indexOfLast  { it is Instruction.Halt }
        assertTrue(limitIdx != -1, "LimitResult must be present")
        assertTrue(limitIdx < haltIdx)
        Verdict.Pass
    }

    suite.add("sql-codegen/Limit_LimitResult_carries_count_and_offset") {
        val plan = OptimizedPlan.Limit(scan("t"), 5L, 10L)
        val program = SqlCodegen.compile(plan)
        val limitResult = program.firstOf<Instruction.LimitResult>()
        assertEquals(5L, limitResult.count)
        assertEquals(10L, limitResult.offset)
        Verdict.Pass
    }

    suite.add("sql-codegen/Limit_with_no_count_emits_LimitResult_with_null_count") {
        val plan = OptimizedPlan.Limit(scan("t"), null, 20L)
        val program = SqlCodegen.compile(plan)
        val limitResult = program.firstOf<Instruction.LimitResult>()
        assertNull(limitResult.count)
        assertEquals(20L, limitResult.offset)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 9  Distinct (post-op)
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Distinct_wrapper_emits_DistinctResult_before_Halt") {
        val plan = OptimizedPlan.Distinct(scan("t"))
        val program = SqlCodegen.compile(plan)
        val instrs = program.instructions
        val distIdx = instrs.indexOfFirst { it is Instruction.DistinctResult }
        val haltIdx = instrs.indexOfLast  { it is Instruction.Halt }
        assertTrue(distIdx != -1, "DistinctResult must be present")
        assertTrue(distIdx < haltIdx)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 10  Sort + Limit (combined, stacked wrappers)
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Sort_wrapped_by_Limit_emits_SortResult_then_LimitResult_then_Halt") {
        val sortKey = SortKey(col("salary"), SortDir.DESC, NullOrder.NULLS_LAST)
        val sorted  = OptimizedPlan.Sort(scan("employees"), listOf(sortKey))
        val limited = OptimizedPlan.Limit(sorted, 3L, 0L)
        val program = SqlCodegen.compile(limited)
        val instrs = program.instructions
        val limitIdx = instrs.indexOfFirst { it is Instruction.LimitResult }
        val sortIdx  = instrs.indexOfFirst { it is Instruction.SortResult }
        val haltIdx  = instrs.indexOfLast  { it is Instruction.Halt }
        assertTrue(sortIdx != -1)
        assertTrue(limitIdx != -1)
        assertTrue(sortIdx < haltIdx)
        assertTrue(limitIdx < haltIdx)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 11  Join
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/inner_Join_emits_two_OpenScan_calls_and_two_CloseScan_calls") {
        val condition = binOp(BinaryOperator.EQ, col("e", "dept_id"), col("d", "id"))
        val plan = OptimizedPlan.Join(
            scan("employees", "e"),
            scan("departments", "d"),
            JoinKind.INNER,
            condition
        )
        val program = SqlCodegen.compile(plan)
        assertEquals(2, program.countOf<Instruction.OpenScan>())
        assertEquals(2, program.countOf<Instruction.CloseScan>())
        Verdict.Pass
    }

    suite.add("sql-codegen/inner_Join_with_condition_emits_JumpIfFalse_inside_inner_loop") {
        val condition = binOp(BinaryOperator.EQ, col("e", "dept_id"), col("d", "id"))
        val plan = OptimizedPlan.Join(
            scan("employees", "e"),
            scan("departments", "d"),
            JoinKind.INNER,
            condition
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.instructions.any { it is Instruction.JumpIfFalse })
        Verdict.Pass
    }

    suite.add("sql-codegen/cross_Join_with_no_condition_emits_no_JumpIfFalse") {
        val plan = OptimizedPlan.Join(
            scan("a"),
            scan("b"),
            JoinKind.CROSS,
            null
        )
        val program = SqlCodegen.compile(plan)
        assertFalse(program.instructions.any { it is Instruction.JumpIfFalse })
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 12  Union
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Union_ALL_emits_two_scan_loops_and_no_DistinctResult") {
        val plan = OptimizedPlan.Union(scan("t1"), scan("t2"), all = true)
        val program = SqlCodegen.compile(plan)
        assertEquals(2, program.countOf<Instruction.OpenScan>())
        assertFalse(program.instructions.any { it is Instruction.DistinctResult })
        Verdict.Pass
    }

    suite.add("sql-codegen/Union_not_ALL_emits_DistinctResult") {
        val plan = OptimizedPlan.Union(scan("t1"), scan("t2"), all = false)
        val program = SqlCodegen.compile(plan)
        assertTrue(program.instructions.any { it is Instruction.DistinctResult })
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 13  Insert
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Insert_VALUES_emits_LoadConst_for_each_value_and_InsertRow") {
        val plan = OptimizedPlan.Insert(
            "users",
            listOf("name", "age"),
            listOf(listOf(lit("Alice"), lit(30L)))
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.instructions.any { it is Instruction.InsertRow })
        val consts = program.allOf<Instruction.LoadConst>()
        assertTrue(consts.any { it.value == SqlValue.TextVal("Alice") })
        assertTrue(consts.any { it.value == SqlValue.IntVal(30L) })
        Verdict.Pass
    }

    suite.add("sql-codegen/multi-row_Insert_emits_one_InsertRow_per_value_tuple") {
        val plan = OptimizedPlan.Insert(
            "t",
            listOf("x"),
            listOf(listOf(lit(1L)), listOf(lit(2L)), listOf(lit(3L)))
        )
        val program = SqlCodegen.compile(plan)
        assertEquals(3, program.countOf<Instruction.InsertRow>())
        Verdict.Pass
    }

    suite.add("sql-codegen/Insert_InsertRow_carries_table_name") {
        val plan = OptimizedPlan.Insert("orders", listOf("id"), listOf(listOf(lit(42L))))
        val program = SqlCodegen.compile(plan)
        val insertRow = program.firstOf<Instruction.InsertRow>()
        assertEquals("orders", insertRow.table)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 14  Update
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Update_emits_cursor_loop_and_UpdateRows") {
        val plan = OptimizedPlan.Update(
            "employees",
            listOf(Assignment("salary", binOp(BinaryOperator.MUL, col("salary"), lit(1.1)))),
            predicate = binOp(BinaryOperator.EQ, col("dept"), lit("Eng"))
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.instructions.any { it is Instruction.OpenScan })
        assertTrue(program.instructions.any { it is Instruction.AdvanceCursor })
        assertTrue(program.instructions.any { it is Instruction.UpdateRows })
        assertTrue(program.instructions.any { it is Instruction.CloseScan })
        Verdict.Pass
    }

    suite.add("sql-codegen/Update_with_WHERE_emits_JumpIfFalse_predicate_guard") {
        val plan = OptimizedPlan.Update(
            "t",
            listOf(Assignment("v", lit(0L))),
            predicate = binOp(BinaryOperator.GT, col("x"), lit(10L))
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.instructions.any { it is Instruction.JumpIfFalse })
        Verdict.Pass
    }

    suite.add("sql-codegen/Update_without_WHERE_has_no_JumpIfFalse") {
        val plan = OptimizedPlan.Update(
            "t",
            listOf(Assignment("v", lit(0L))),
            predicate = null
        )
        val program = SqlCodegen.compile(plan)
        assertFalse(program.instructions.any { it is Instruction.JumpIfFalse })
        Verdict.Pass
    }

    suite.add("sql-codegen/UpdateRows_carries_table_name") {
        val plan = OptimizedPlan.Update("inventory", listOf(Assignment("qty", lit(0L))), null)
        val program = SqlCodegen.compile(plan)
        val updateRows = program.firstOf<Instruction.UpdateRows>()
        assertEquals("inventory", updateRows.table)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 15  Delete
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Delete_emits_cursor_loop_and_DeleteRows") {
        val plan = OptimizedPlan.Delete(
            "temp_logs",
            predicate = binOp(BinaryOperator.LT, col("created_at"), lit("2020-01-01"))
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.instructions.any { it is Instruction.OpenScan })
        assertTrue(program.instructions.any { it is Instruction.DeleteRows })
        assertTrue(program.instructions.any { it is Instruction.CloseScan })
        Verdict.Pass
    }

    suite.add("sql-codegen/Delete_with_WHERE_emits_JumpIfFalse") {
        val plan = OptimizedPlan.Delete(
            "t",
            predicate = binOp(BinaryOperator.EQ, col("active"), lit(false))
        )
        val program = SqlCodegen.compile(plan)
        assertTrue(program.instructions.any { it is Instruction.JumpIfFalse })
        Verdict.Pass
    }

    suite.add("sql-codegen/Delete_without_WHERE_has_no_JumpIfFalse") {
        val plan = OptimizedPlan.Delete("t", predicate = null)
        val program = SqlCodegen.compile(plan)
        assertFalse(program.instructions.any { it is Instruction.JumpIfFalse })
        Verdict.Pass
    }

    suite.add("sql-codegen/DeleteRows_carries_table_name") {
        val plan = OptimizedPlan.Delete("old_sessions", null)
        val program = SqlCodegen.compile(plan)
        val deleteRows = program.firstOf<Instruction.DeleteRows>()
        assertEquals("old_sessions", deleteRows.table)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 16  CreateTable / DropTable
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/CreateTable_emits_CreateTableInstr_and_Halt") {
        val plan = OptimizedPlan.CreateTable(
            "products",
            ifNotExists = true,
            columns = listOf(columnDef("id", "INTEGER"), columnDef("name", "TEXT"))
        )
        val program = SqlCodegen.compile(plan)
        val ct = program.firstOf<Instruction.CreateTableInstr>()
        assertEquals("products", ct.name)
        assertTrue(ct.ifNotExists)
        assertEquals(2, ct.columns.size)
        assertTrue(program.instructions.last() is Instruction.Halt)
        Verdict.Pass
    }

    suite.add("sql-codegen/DropTable_emits_DropTableInstr_and_Halt") {
        val plan = OptimizedPlan.DropTable("old_table", ifExists = true)
        val program = SqlCodegen.compile(plan)
        val dt = program.firstOf<Instruction.DropTableInstr>()
        assertEquals("old_table", dt.name)
        assertTrue(dt.ifExists)
        assertTrue(program.instructions.last() is Instruction.Halt)
        Verdict.Pass
    }

    suite.add("sql-codegen/DropTable_ifExists_false_is_preserved") {
        val plan = OptimizedPlan.DropTable("t", ifExists = false)
        val program = SqlCodegen.compile(plan)
        assertFalse(program.firstOf<Instruction.DropTableInstr>().ifExists)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 17  Expression compilation — BinaryOp variants
    // ═══════════════════════════════════════════════════════════════════════════


    suite.add("sql-codegen/BinaryOperator_ADD_maps_to_BinaryOp_ADD") { assertEquals(BinaryOp.ADD, compileBinOp(BinaryOperator.ADD)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_SUB_maps_to_BinaryOp_SUB") { assertEquals(BinaryOp.SUB, compileBinOp(BinaryOperator.SUB)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_MUL_maps_to_BinaryOp_MUL") { assertEquals(BinaryOp.MUL, compileBinOp(BinaryOperator.MUL)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_DIV_maps_to_BinaryOp_DIV") { assertEquals(BinaryOp.DIV, compileBinOp(BinaryOperator.DIV)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_MOD_maps_to_BinaryOp_MOD") { assertEquals(BinaryOp.MOD, compileBinOp(BinaryOperator.MOD)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_EQ_maps_to_BinaryOp_EQ") { assertEquals(BinaryOp.EQ,  compileBinOp(BinaryOperator.EQ)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_NOT_EQ_maps_to_BinaryOp_NEQ") { assertEquals(BinaryOp.NEQ, compileBinOp(BinaryOperator.NOT_EQ)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_LT_maps_to_BinaryOp_LT") { assertEquals(BinaryOp.LT,  compileBinOp(BinaryOperator.LT)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_LTE_maps_to_BinaryOp_LTE") { assertEquals(BinaryOp.LTE, compileBinOp(BinaryOperator.LTE)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_GT_maps_to_BinaryOp_GT") { assertEquals(BinaryOp.GT,  compileBinOp(BinaryOperator.GT)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_GTE_maps_to_BinaryOp_GTE") { assertEquals(BinaryOp.GTE, compileBinOp(BinaryOperator.GTE)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_AND_maps_to_BinaryOp_AND") { assertEquals(BinaryOp.AND, compileBinOp(BinaryOperator.AND)) ; Verdict.Pass }
    suite.add("sql-codegen/BinaryOperator_OR_maps_to_BinaryOp_OR") { assertEquals(BinaryOp.OR,  compileBinOp(BinaryOperator.OR)) ; Verdict.Pass }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 18  Expression compilation — UnaryOp
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/UnaryOperator_NEG_maps_to_UnaryOp_NEG") {
        val instrs = SqlCodegen.compileExpression(SqlExpr.UnaryOp(UnaryOperator.NEG, lit(5L)))
        val unary = instrs.filterIsInstance<Instruction.UnaryOpInstr>().first()
        assertEquals(UnaryOp.NEG, unary.op)
        Verdict.Pass
    }

    suite.add("sql-codegen/UnaryOperator_NOT_maps_to_UnaryOp_NOT") {
        val instrs = SqlCodegen.compileExpression(SqlExpr.UnaryOp(UnaryOperator.NOT, lit(true)))
        val unary = instrs.filterIsInstance<Instruction.UnaryOpInstr>().first()
        assertEquals(UnaryOp.NOT, unary.op)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 19  Expression compilation — predicate tests
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/IsNull_expression_emits_LoadColumn_then_IsNull") {
        val instrs = SqlCodegen.compileExpression(SqlExpr.IsNull(col("age")))
        assertTrue(instrs.any { it is Instruction.LoadColumn })
        assertTrue(instrs.any { it is Instruction.IsNull })
        Verdict.Pass
    }

    suite.add("sql-codegen/IsNotNull_expression_emits_LoadColumn_then_IsNotNull") {
        val instrs = SqlCodegen.compileExpression(SqlExpr.IsNotNull(col("age")))
        assertTrue(instrs.any { it is Instruction.LoadColumn })
        assertTrue(instrs.any { it is Instruction.IsNotNull })
        Verdict.Pass
    }

    suite.add("sql-codegen/Between_expression_emits_three_pushes_then_Between_instruction") {
        val expr = SqlExpr.Between(col("score"), lit(60L), lit(100L))
        val instrs = SqlCodegen.compileExpression(expr)
        assertTrue(instrs.any { it is Instruction.Between })
        // Three pushes: value, low, high
        val pushCount = instrs.count { it is Instruction.LoadColumn || it is Instruction.LoadConst }
        assertEquals(3, pushCount)
        Verdict.Pass
    }

    suite.add("sql-codegen/Like_expression_emits_LoadColumn_LoadConst_pattern_Like") {
        val expr = SqlExpr.Like(col("email"), "%@example.com")
        val instrs = SqlCodegen.compileExpression(expr)
        assertTrue(instrs.any { it is Instruction.Like })
        val consts = instrs.filterIsInstance<Instruction.LoadConst>()
        assertTrue(consts.any { it.value == SqlValue.TextVal("%@example.com") })
        Verdict.Pass
    }

    suite.add("sql-codegen/NotLike_expression_emits_Like_then_NOT") {
        val expr = SqlExpr.NotLike(col("name"), "Alice%")
        val instrs = SqlCodegen.compileExpression(expr)
        assertTrue(instrs.any { it is Instruction.Like })
        val unary = instrs.filterIsInstance<Instruction.UnaryOpInstr>()
        assertTrue(unary.any { it.op == UnaryOp.NOT })
        Verdict.Pass
    }

    suite.add("sql-codegen/In_expression_emits_LoadColumn_item_LoadConsts_InList") {
        val expr = SqlExpr.In(col("status"), listOf(lit("active"), lit("pending")))
        val instrs = SqlCodegen.compileExpression(expr)
        val inList = instrs.filterIsInstance<Instruction.InList>()
        assertEquals(1, inList.size)
        assertEquals(2, inList[0].count)
        Verdict.Pass
    }

    suite.add("sql-codegen/NotIn_expression_emits_InList_then_NOT") {
        val expr = SqlExpr.NotIn(col("x"), listOf(lit(1L), lit(2L), lit(3L)))
        val instrs = SqlCodegen.compileExpression(expr)
        val inList = instrs.filterIsInstance<Instruction.InList>()
        assertEquals(1, inList.size)
        assertEquals(3, inList[0].count)
        assertTrue(instrs.filterIsInstance<Instruction.UnaryOpInstr>().any { it.op == UnaryOp.NOT })
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 20  Expression compilation — Literal values
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/null_literal_compiles_to_LoadConst_Null_") {
        val instrs = SqlCodegen.compileExpression(lit(null))
        val c = instrs.filterIsInstance<Instruction.LoadConst>().first()
        assertEquals(SqlValue.Null, c.value)
        Verdict.Pass
    }

    suite.add("sql-codegen/Long_literal_compiles_to_LoadConst_IntVal_") {
        val instrs = SqlCodegen.compileExpression(lit(42L))
        val c = instrs.filterIsInstance<Instruction.LoadConst>().first()
        assertEquals(SqlValue.IntVal(42L), c.value)
        Verdict.Pass
    }

    suite.add("sql-codegen/Int_literal_compiles_to_LoadConst_IntVal_via_widening") {
        val instrs = SqlCodegen.compileExpression(lit(7))
        val c = instrs.filterIsInstance<Instruction.LoadConst>().first()
        assertEquals(SqlValue.IntVal(7L), c.value)
        Verdict.Pass
    }

    suite.add("sql-codegen/Double_literal_compiles_to_LoadConst_FloatVal_") {
        val instrs = SqlCodegen.compileExpression(lit(3.14))
        val c = instrs.filterIsInstance<Instruction.LoadConst>().first()
        assertEquals(SqlValue.FloatVal(3.14), c.value)
        Verdict.Pass
    }

    suite.add("sql-codegen/Boolean_literal_compiles_to_LoadConst_BoolVal_") {
        val instrs = SqlCodegen.compileExpression(lit(true))
        val c = instrs.filterIsInstance<Instruction.LoadConst>().first()
        assertEquals(SqlValue.BoolVal(true), c.value)
        Verdict.Pass
    }

    suite.add("sql-codegen/String_literal_compiles_to_LoadConst_TextVal_") {
        val instrs = SqlCodegen.compileExpression(lit("hello"))
        val c = instrs.filterIsInstance<Instruction.LoadConst>().first()
        assertEquals(SqlValue.TextVal("hello"), c.value)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 21  Program structural invariants
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/every_compiled_program_ends_with_Halt") {
        val plans = listOf(
            scan("t"),
            OptimizedPlan.EmptyResult,
            OptimizedPlan.Insert("t", listOf("x"), listOf(listOf(lit(1L)))),
            OptimizedPlan.Delete("t", null),
            OptimizedPlan.CreateTable("t", false, listOf(columnDef("id"))),
            OptimizedPlan.DropTable("t", false)
        )
        for (plan in plans) {
            val program = SqlCodegen.compile(plan)
            assertTrue(program.instructions.last() is Instruction.Halt,
                "Plan ${plan::class.simpleName} did not end with Halt")
        }
        Verdict.Pass
    }

    suite.add("sql-codegen/Program_is_a_data_class_with_non-empty_instructions_list_for_non-trivial_plans") {
        val program = SqlCodegen.compile(scan("t"))
        assertTrue(program.instructions.isNotEmpty())
        Verdict.Pass
    }

    suite.add("sql-codegen/two_compilations_of_same_plan_produce_identical_programs") {
        val plan = project(filter(scan("users"), binOp(BinaryOperator.GT, col("age"), lit(18L))), colExpr("name"))
        val prog1 = SqlCodegen.compile(plan)
        val prog2 = SqlCodegen.compile(plan)
        assertEquals(prog1, prog2)
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 22  Label naming conventions
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Scan_emits_labels_matching_scan_N_loop_and_scan_N_end_pattern") {
        val program = SqlCodegen.compile(scan("t"))
        val labels = program.allOf<Instruction.Label>().map { it.name }
        assertTrue(labels.any { it.matches(Regex("scan_\\d+_loop")) })
        assertTrue(labels.any { it.matches(Regex("scan_\\d+_end")) })
        Verdict.Pass
    }

    suite.add("sql-codegen/Update_emits_labels_matching_update_N_loop_and_update_N_end_pattern") {
        val program = SqlCodegen.compile(OptimizedPlan.Update("t", listOf(Assignment("x", lit(0L))), null))
        val labels = program.allOf<Instruction.Label>().map { it.name }
        assertTrue(labels.any { it.matches(Regex("update_\\d+_loop")) })
        assertTrue(labels.any { it.matches(Regex("update_\\d+_end")) })
        Verdict.Pass
    }

    suite.add("sql-codegen/Delete_emits_labels_matching_delete_N_loop_and_delete_N_end_pattern") {
        val program = SqlCodegen.compile(OptimizedPlan.Delete("t", null))
        val labels = program.allOf<Instruction.Label>().map { it.name }
        assertTrue(labels.any { it.matches(Regex("delete_\\d+_loop")) })
        assertTrue(labels.any { it.matches(Regex("delete_\\d+_end")) })
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 23  Jump target consistency
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/every_Jump_label_target_exists_in_program_labels") {
        val plan = project(filter(scan("users"),
            binOp(BinaryOperator.GT, col("age"), lit(21L))), colExpr("name"))
        val program = SqlCodegen.compile(plan)
        val definedLabels = program.allOf<Instruction.Label>().map { it.name }.toSet()
        val jumpTargets = program.allOf<Instruction.Jump>().map { it.label }
        for (target in jumpTargets) {
            assertTrue(target in definedLabels, "Jump to undefined label: $target")
        }
        Verdict.Pass
    }

    suite.add("sql-codegen/every_JumpIfFalse_label_target_exists_in_program_labels") {
        val plan = filter(scan("t"), binOp(BinaryOperator.EQ, col("x"), lit(1L)))
        val program = SqlCodegen.compile(plan)
        val definedLabels = program.allOf<Instruction.Label>().map { it.name }.toSet()
        val jumpTargets = program.allOf<Instruction.JumpIfFalse>().map { it.label }
        for (target in jumpTargets) {
            assertTrue(target in definedLabels, "JumpIfFalse to undefined label: $target")
        }
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 24  SqlValue sealed class coverage
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/SqlValue_Null_toString_returns_NULL") {
        assertEquals("NULL", SqlValue.Null.toString())
        Verdict.Pass
    }

    suite.add("sql-codegen/SqlValue_IntVal_data_class_equals") {
        assertEquals(SqlValue.IntVal(1L), SqlValue.IntVal(1L))
        assertNotEquals(SqlValue.IntVal(1L), SqlValue.IntVal(2L))
        Verdict.Pass
    }

    suite.add("sql-codegen/SqlValue_FloatVal_data_class_equals") {
        assertEquals(SqlValue.FloatVal(1.5), SqlValue.FloatVal(1.5))
        Verdict.Pass
    }

    suite.add("sql-codegen/SqlValue_TextVal_data_class_equals") {
        assertEquals(SqlValue.TextVal("a"), SqlValue.TextVal("a"))
        Verdict.Pass
    }

    suite.add("sql-codegen/SqlValue_BoolVal_data_class_equals") {
        assertEquals(SqlValue.BoolVal(true), SqlValue.BoolVal(true))
        assertNotEquals(SqlValue.BoolVal(true), SqlValue.BoolVal(false))
        Verdict.Pass
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // § 25  Instruction sealed class structural tests
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql-codegen/Instruction_object_singletons_are_reference-equal") {
        assertTrue(Instruction.Halt === Instruction.Halt)
        assertTrue(Instruction.Pop === Instruction.Pop)
        assertTrue(Instruction.EmitRow === Instruction.EmitRow)
        assertTrue(Instruction.BeginRow === Instruction.BeginRow)
        assertTrue(Instruction.IsNull === Instruction.IsNull)
        assertTrue(Instruction.IsNotNull === Instruction.IsNotNull)
        assertTrue(Instruction.DistinctResult === Instruction.DistinctResult)
        assertTrue(Instruction.AdvanceGroup === Instruction.AdvanceGroup)
        Verdict.Pass
    }

    suite.add("sql-codegen/Between_instruction_default_inclusive_is_true") {
        val b = Instruction.Between()
        assertTrue(b.inclusive)
        Verdict.Pass
    }

    suite.add("sql-codegen/LoadParam_carries_index") {
        val lp = Instruction.LoadParam(3)
        assertEquals(3, lp.index)
        Verdict.Pass
    }

    suite.add("sql-codegen/LoadGroupKey_carries_index") {
        val lgk = Instruction.LoadGroupKey(2)
        assertEquals(2, lgk.index)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
