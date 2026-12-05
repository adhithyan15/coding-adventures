package com.codingadventures.sqlplanner

// SqlPlannerTest.kt — conformance and unit tests for the Kotlin sql-planner.
//
// Test organisation mirrors the Java and C# suites:
//   C1–C13  Conformance tests
//   Struct   Structural tests (JOIN, aliases, DISTINCT/SORT/LIMIT stacking)
//   Error    Error-path tests (unknown table, unknown column, ambiguous column)
//   Expr     Expression-type tests

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerSqlPlannerTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private inline fun <reified T> assertIsType(value: Any?): T {
    if (value is T) return value
    throw BootstrapAssertionError(
        "expected instance of ${T::class.java.name}, got ${value?.let { it::class.java.name }}",
    )
}

private inline fun <reified T : Throwable> assertThrowsEx(block: () -> Unit): T {
    try {
        block()
    } catch (t: Throwable) {
        if (t is T) return t
        throw BootstrapAssertionError(
            "expected ${T::class.java.name}, got ${t::class.java.name}: ${t.message}",
        )
    }
    throw BootstrapAssertionError("expected ${T::class.java.name} to be thrown, but returned normally")
}

private val schema = InMemorySchemaProvider(
    mapOf(
        "users" to listOf("id", "name", "age", "email"),
        "orders" to listOf("id", "user_id", "amount", "status"),
        "products" to listOf("id", "name", "price", "category"),
    ),
)

private fun planner() = SqlPlanner(schema)

private fun selectStar(table: String) = Statement.Select(
    distinct = false,
    columns = listOf(OutputColumn.Star),
    from = listOf(TableRef(table, null)),
    joins = emptyList(),
    where = null,
    groupBy = emptyList(),
    having = null,
    orderBy = emptyList(),
    limit = null,
)

private fun selectStarWhere(table: String, where: SqlExpr) = Statement.Select(
    distinct = false,
    columns = listOf(OutputColumn.Star),
    from = listOf(TableRef(table, null)),
    joins = emptyList(),
    where = where,
    groupBy = emptyList(),
    having = null,
    orderBy = emptyList(),
    limit = null,
)

private fun col(column: String) = OutputColumn.Expr(SqlExpr.Column(null, column), null)

private fun colAs(column: String, alias: String) = OutputColumn.Expr(SqlExpr.Column(null, column), alias)

internal fun registerSqlPlannerTests(suite: Suite) {
    // ═══════════════════════════════════════════════════════════════════════════
    // Conformance tests (C1–C13)
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql_planner/c1_select_star_from_users") {
        val plan = planner().plan(selectStar("users"))
        val proj = assertIsType<LogicalPlan.Project>(plan)
        expect(proj.columns.size).toBe(1)
        assertIsType<OutputColumn.Star>(proj.columns[0])
        val scan = assertIsType<LogicalPlan.Scan>(proj.input)
        expect(scan.table).toBe("users")
        Verdict.PASS
    }

    suite.add("sql_planner/c2_select_star_where_age") {
        val where = SqlExpr.BinaryOp(BinaryOperator.GT, SqlExpr.Column(null, "age"), SqlExpr.Literal(18L))
        val plan = planner().plan(selectStarWhere("users", where))
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val filt = assertIsType<LogicalPlan.Filter>(proj.input)
        val pred = assertIsType<SqlExpr.BinaryOp>(filt.predicate)
        expect(pred.op).toBe(BinaryOperator.GT)
        val col = assertIsType<SqlExpr.Column>(pred.left)
        expect(col.column).toBe("age")
        Verdict.PASS
    }

    suite.add("sql_planner/c3_select_columns") {
        val stmt = Statement.Select(
            false,
            listOf(col("id"), col("name")),
            listOf(TableRef("users", null)),
            emptyList(),
            null,
            emptyList(),
            null,
            emptyList(),
            null,
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        expect(proj.columns.size).toBe(2)
        val c0 = assertIsType<OutputColumn.Expr>(proj.columns[0])
        val c1 = assertIsType<OutputColumn.Expr>(proj.columns[1])
        expect((c0.expression as SqlExpr.Column).column).toBe("id")
        expect((c1.expression as SqlExpr.Column).column).toBe("name")
        Verdict.PASS
    }

    suite.add("sql_planner/c4_select_alias") {
        val stmt = Statement.Select(
            false,
            listOf(colAs("name", "n")),
            listOf(TableRef("users", null)),
            emptyList(),
            null,
            emptyList(),
            null,
            emptyList(),
            null,
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val c0 = assertIsType<OutputColumn.Expr>(proj.columns[0])
        expect(c0.alias).toBe("n")
        Verdict.PASS
    }

    suite.add("sql_planner/c5_order_by") {
        val stmt = Statement.Select(
            false,
            listOf(OutputColumn.Star),
            listOf(TableRef("users", null)),
            emptyList(),
            null,
            emptyList(),
            null,
            listOf(SortKey(SqlExpr.Column(null, "name"), SortDir.ASC, NullOrder.NULLS_LAST)),
            null,
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val sort = assertIsType<LogicalPlan.Sort>(proj.input)
        expect(sort.keys.size).toBe(1)
        expect(sort.keys[0].direction).toBe(SortDir.ASC)
        Verdict.PASS
    }

    suite.add("sql_planner/c6_limit") {
        val stmt = Statement.Select(
            false,
            listOf(OutputColumn.Star),
            listOf(TableRef("users", null)),
            emptyList(),
            null,
            emptyList(),
            null,
            emptyList(),
            LimitClause(10L, null),
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val limit = assertIsType<LogicalPlan.Limit>(proj.input)
        expect(limit.count).toBe(10L)
        expect(limit.offset).toBeNull()
        Verdict.PASS
    }

    suite.add("sql_planner/c7_distinct") {
        val stmt = Statement.Select(
            true,
            listOf(col("name")),
            listOf(TableRef("users", null)),
            emptyList(),
            null,
            emptyList(),
            null,
            emptyList(),
            null,
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val dist = assertIsType<LogicalPlan.Distinct>(proj.input)
        assertIsType<LogicalPlan.Scan>(dist.input)
        Verdict.PASS
    }

    suite.add("sql_planner/c8_aggregate") {
        val countStar = SqlExpr.AggExpr(AggFunction.COUNT, AggArg.Star, false)
        val stmt = Statement.Select(
            false,
            listOf(OutputColumn.Expr(countStar, null)),
            listOf(TableRef("users", null)),
            emptyList(),
            null,
            listOf(SqlExpr.Column(null, "age")),
            null,
            emptyList(),
            null,
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val agg = assertIsType<LogicalPlan.Aggregate>(proj.input)
        expect(agg.groupBy.size).toBe(1)
        expect(agg.aggregates.isNotEmpty()).toBeTrue()
        Verdict.PASS
    }

    suite.add("sql_planner/c9_having") {
        val countStar = SqlExpr.AggExpr(AggFunction.COUNT, AggArg.Star, false)
        val having = SqlExpr.BinaryOp(BinaryOperator.GT, countStar, SqlExpr.Literal(5L))
        val stmt = Statement.Select(
            false,
            listOf(col("age")),
            listOf(TableRef("users", null)),
            emptyList(),
            null,
            listOf(SqlExpr.Column(null, "age")),
            having,
            emptyList(),
            null,
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val hav = assertIsType<LogicalPlan.Having>(proj.input)
        assertIsType<LogicalPlan.Aggregate>(hav.input)
        Verdict.PASS
    }

    suite.add("sql_planner/c10_insert") {
        val stmt = Statement.Insert(
            "users",
            listOf("id", "name", "age", "email"),
            listOf(
                listOf(
                    SqlExpr.Literal(1L),
                    SqlExpr.Literal("Alice"),
                    SqlExpr.Literal(30L),
                    SqlExpr.Literal("alice@example.com"),
                ),
            ),
        )
        val plan = planner().plan(stmt)
        val ins = assertIsType<LogicalPlan.Insert>(plan)
        expect(ins.table).toBe("users")
        expect(ins.columns.size).toBe(4)
        Verdict.PASS
    }

    suite.add("sql_planner/c11_update") {
        val stmt = Statement.Update(
            "users",
            listOf(Assignment("age", SqlExpr.Literal(31L))),
            SqlExpr.BinaryOp(BinaryOperator.EQ, SqlExpr.Column(null, "id"), SqlExpr.Literal(1L)),
        )
        val plan = planner().plan(stmt)
        val upd = assertIsType<LogicalPlan.Update>(plan)
        expect(upd.table).toBe("users")
        expect(upd.assignments.size).toBe(1)
        Verdict.PASS
    }

    suite.add("sql_planner/c12_delete") {
        val stmt = Statement.Delete(
            "users",
            SqlExpr.BinaryOp(BinaryOperator.EQ, SqlExpr.Column(null, "id"), SqlExpr.Literal(1L)),
        )
        val plan = planner().plan(stmt)
        val del = assertIsType<LogicalPlan.Delete>(plan)
        expect(del.table).toBe("users")
        expect(del.predicate).toBeNotNull()
        Verdict.PASS
    }

    suite.add("sql_planner/c13a_create_table") {
        val stmt = Statement.CreateTable(
            "logs",
            false,
            listOf(ColumnDef("id", "INTEGER", notNull = true, primaryKey = true, unique = false, default = null)),
        )
        val plan = planner().plan(stmt)
        val ct = assertIsType<LogicalPlan.CreateTable>(plan)
        expect(ct.table).toBe("logs")
        expect(ct.ifNotExists).toBeFalse()
        Verdict.PASS
    }

    suite.add("sql_planner/c13b_drop_table") {
        val stmt = Statement.DropTable("logs", true)
        val plan = planner().plan(stmt)
        val dt = assertIsType<LogicalPlan.DropTable>(plan)
        expect(dt.table).toBe("logs")
        expect(dt.ifExists).toBeTrue()
        Verdict.PASS
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // Structural tests
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql_planner/struct_multi_from_cross_join") {
        val stmt = Statement.Select(
            false,
            listOf(OutputColumn.Star),
            listOf(TableRef("users", null), TableRef("orders", null)),
            emptyList(),
            null,
            emptyList(),
            null,
            emptyList(),
            null,
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val join = assertIsType<LogicalPlan.Join>(proj.input)
        expect(join.kind).toBe(JoinKind.CROSS)
        Verdict.PASS
    }

    suite.add("sql_planner/struct_inner_join") {
        val on = SqlExpr.BinaryOp(
            BinaryOperator.EQ,
            SqlExpr.Column("users", "id"),
            SqlExpr.Column("orders", "user_id"),
        )
        val jc = JoinClause(JoinKind.INNER, "orders", null, on)
        val stmt = Statement.Select(
            false,
            listOf(OutputColumn.Star),
            listOf(TableRef("users", null)),
            listOf(jc),
            null,
            emptyList(),
            null,
            emptyList(),
            null,
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val join = assertIsType<LogicalPlan.Join>(proj.input)
        expect(join.kind).toBe(JoinKind.INNER)
        Verdict.PASS
    }

    suite.add("sql_planner/struct_table_alias") {
        val stmt = Statement.Select(
            false,
            listOf(OutputColumn.Expr(SqlExpr.Column("u", "name"), null)),
            listOf(TableRef("users", "u")),
            emptyList(),
            null,
            emptyList(),
            null,
            emptyList(),
            null,
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val c0 = assertIsType<OutputColumn.Expr>(proj.columns[0])
        val col = assertIsType<SqlExpr.Column>(c0.expression)
        expect(col.table).toBe("u")
        expect(col.column).toBe("name")
        Verdict.PASS
    }

    suite.add("sql_planner/struct_distinct_sort_limit") {
        val stmt = Statement.Select(
            true,
            listOf(col("name")),
            listOf(TableRef("users", null)),
            emptyList(),
            null,
            emptyList(),
            null,
            listOf(SortKey(SqlExpr.Column(null, "name"), SortDir.DESC, NullOrder.NULLS_LAST)),
            LimitClause(5L, 2L),
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val limit = assertIsType<LogicalPlan.Limit>(proj.input)
        val sort = assertIsType<LogicalPlan.Sort>(limit.input)
        val dist = assertIsType<LogicalPlan.Distinct>(sort.input)
        assertIsType<LogicalPlan.Scan>(dist.input)
        expect(limit.count).toBe(5L)
        expect(limit.offset).toBe(2L)
        Verdict.PASS
    }

    suite.add("sql_planner/struct_plan_all") {
        val stmts = listOf<Statement>(selectStar("users"), Statement.DropTable("nope", true))
        val plans = planner().planAll(stmts)
        expect(plans.size).toBe(2)
        assertIsType<LogicalPlan.Project>(plans[0])
        assertIsType<LogicalPlan.DropTable>(plans[1])
        Verdict.PASS
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // Error tests
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql_planner/error_unknown_table") {
        val ex = assertThrowsEx<UnknownTableException> { planner().plan(selectStar("ghost")) }
        expect(ex.table).toBe("ghost")
        Verdict.PASS
    }

    suite.add("sql_planner/error_unknown_column") {
        val where = SqlExpr.BinaryOp(BinaryOperator.EQ, SqlExpr.Column(null, "no_such_col"), SqlExpr.Literal(1L))
        expectThrown { planner().plan(selectStarWhere("users", where)) }.toThrow<UnknownColumnException>()
        Verdict.PASS
    }

    suite.add("sql_planner/error_ambiguous_column") {
        val stmt = Statement.Select(
            false,
            listOf(OutputColumn.Expr(SqlExpr.Column(null, "id"), null)),
            listOf(TableRef("users", null), TableRef("orders", null)),
            emptyList(),
            null,
            emptyList(),
            null,
            emptyList(),
            null,
        )
        val ex = assertThrowsEx<AmbiguousColumnException> { planner().plan(stmt) }
        expect(ex.column).toBe("id")
        expect(ex.tables.size).toBeGreaterThanOrEqual(2)
        Verdict.PASS
    }

    suite.add("sql_planner/error_unknown_alias") {
        val stmt = Statement.Select(
            false,
            listOf(OutputColumn.Expr(SqlExpr.Column("x", "id"), null)),
            listOf(TableRef("users", null)),
            emptyList(),
            null,
            emptyList(),
            null,
            emptyList(),
            null,
        )
        expectThrown { planner().plan(stmt) }.toThrow<UnknownTableException>()
        Verdict.PASS
    }

    suite.add("sql_planner/error_insert_unknown_table") {
        expectThrown {
            planner().plan(Statement.Insert("nope", listOf("id"), listOf(listOf(SqlExpr.Literal(1L)))))
        }.toThrow<UnknownTableException>()
        Verdict.PASS
    }

    suite.add("sql_planner/error_update_unknown_table") {
        expectThrown {
            planner().plan(Statement.Update("nope", listOf(Assignment("id", SqlExpr.Literal(1L))), null))
        }.toThrow<UnknownTableException>()
        Verdict.PASS
    }

    suite.add("sql_planner/error_delete_unknown_table") {
        expectThrown {
            planner().plan(Statement.Delete("nope", null))
        }.toThrow<UnknownTableException>()
        Verdict.PASS
    }

    // ═══════════════════════════════════════════════════════════════════════════
    // Expression-type tests
    // ═══════════════════════════════════════════════════════════════════════════

    suite.add("sql_planner/expr_is_null") {
        val plan = planner().plan(selectStarWhere("users", SqlExpr.IsNull(SqlExpr.Column(null, "email"))))
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val filt = assertIsType<LogicalPlan.Filter>(proj.input)
        val isNull = assertIsType<SqlExpr.IsNull>(filt.predicate)
        expect((isNull.operand as SqlExpr.Column).column).toBe("email")
        Verdict.PASS
    }

    suite.add("sql_planner/expr_is_not_null") {
        val plan = planner().plan(selectStarWhere("users", SqlExpr.IsNotNull(SqlExpr.Column(null, "email"))))
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val filt = assertIsType<LogicalPlan.Filter>(proj.input)
        assertIsType<SqlExpr.IsNotNull>(filt.predicate)
        Verdict.PASS
    }

    suite.add("sql_planner/expr_between") {
        val plan = planner().plan(
            selectStarWhere(
                "users",
                SqlExpr.Between(SqlExpr.Column(null, "age"), SqlExpr.Literal(18L), SqlExpr.Literal(65L)),
            ),
        )
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val filt = assertIsType<LogicalPlan.Filter>(proj.input)
        val bet = assertIsType<SqlExpr.Between>(filt.predicate)
        expect((bet.value as SqlExpr.Column).column).toBe("age")
        Verdict.PASS
    }

    suite.add("sql_planner/expr_in") {
        val plan = planner().plan(
            selectStarWhere(
                "users",
                SqlExpr.In(SqlExpr.Column(null, "age"), listOf(SqlExpr.Literal(20L), SqlExpr.Literal(30L))),
            ),
        )
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val filt = assertIsType<LogicalPlan.Filter>(proj.input)
        val inExpr = assertIsType<SqlExpr.In>(filt.predicate)
        expect(inExpr.items.size).toBe(2)
        Verdict.PASS
    }

    suite.add("sql_planner/expr_not_in") {
        val plan = planner().plan(
            selectStarWhere(
                "users",
                SqlExpr.NotIn(SqlExpr.Column(null, "age"), listOf(SqlExpr.Literal(0L))),
            ),
        )
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val filt = assertIsType<LogicalPlan.Filter>(proj.input)
        assertIsType<SqlExpr.NotIn>(filt.predicate)
        Verdict.PASS
    }

    suite.add("sql_planner/expr_like") {
        val plan = planner().plan(selectStarWhere("users", SqlExpr.Like(SqlExpr.Column(null, "name"), "%Alice%")))
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val filt = assertIsType<LogicalPlan.Filter>(proj.input)
        val like = assertIsType<SqlExpr.Like>(filt.predicate)
        expect(like.pattern).toBe("%Alice%")
        Verdict.PASS
    }

    suite.add("sql_planner/expr_not_like") {
        val plan = planner().plan(selectStarWhere("users", SqlExpr.NotLike(SqlExpr.Column(null, "name"), "%Bob%")))
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val filt = assertIsType<LogicalPlan.Filter>(proj.input)
        assertIsType<SqlExpr.NotLike>(filt.predicate)
        Verdict.PASS
    }

    suite.add("sql_planner/expr_unary_not") {
        val where = SqlExpr.UnaryOp(
            UnaryOperator.NOT,
            SqlExpr.BinaryOp(BinaryOperator.EQ, SqlExpr.Column(null, "age"), SqlExpr.Literal(0L)),
        )
        val plan = planner().plan(selectStarWhere("users", where))
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val filt = assertIsType<LogicalPlan.Filter>(proj.input)
        assertIsType<SqlExpr.UnaryOp>(filt.predicate)
        Verdict.PASS
    }

    suite.add("sql_planner/expr_func_call") {
        val where = SqlExpr.BinaryOp(
            BinaryOperator.GT,
            SqlExpr.FuncCall("LENGTH", listOf(SqlExpr.Column(null, "name"))),
            SqlExpr.Literal(3L),
        )
        val plan = planner().plan(selectStarWhere("users", where))
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val filt = assertIsType<LogicalPlan.Filter>(proj.input)
        val bop = assertIsType<SqlExpr.BinaryOp>(filt.predicate)
        val fn = assertIsType<SqlExpr.FuncCall>(bop.left)
        expect(fn.name).toBe("LENGTH")
        Verdict.PASS
    }

    // ─── Error propagation inside expressions ─────────────────────────────────

    suite.add("sql_planner/expr_err_between_value") {
        expectThrown {
            planner().plan(
                selectStarWhere(
                    "users",
                    SqlExpr.Between(SqlExpr.Column(null, "ghost"), SqlExpr.Literal(1L), SqlExpr.Literal(10L)),
                ),
            )
        }.toThrow<UnknownColumnException>()
        Verdict.PASS
    }

    suite.add("sql_planner/expr_err_between_lo") {
        expectThrown {
            planner().plan(
                selectStarWhere(
                    "users",
                    SqlExpr.Between(SqlExpr.Column(null, "age"), SqlExpr.Column(null, "ghost_lo"), SqlExpr.Literal(10L)),
                ),
            )
        }.toThrow<UnknownColumnException>()
        Verdict.PASS
    }

    suite.add("sql_planner/expr_err_between_hi") {
        expectThrown {
            planner().plan(
                selectStarWhere(
                    "users",
                    SqlExpr.Between(SqlExpr.Column(null, "age"), SqlExpr.Literal(1L), SqlExpr.Column(null, "ghost_hi")),
                ),
            )
        }.toThrow<UnknownColumnException>()
        Verdict.PASS
    }

    suite.add("sql_planner/expr_err_in_item") {
        expectThrown {
            planner().plan(
                selectStarWhere(
                    "users",
                    SqlExpr.In(SqlExpr.Column(null, "age"), listOf(SqlExpr.Column(null, "ghost_col"))),
                ),
            )
        }.toThrow<UnknownColumnException>()
        Verdict.PASS
    }

    suite.add("sql_planner/expr_err_not_in_item") {
        expectThrown {
            planner().plan(
                selectStarWhere(
                    "users",
                    SqlExpr.NotIn(SqlExpr.Column(null, "age"), listOf(SqlExpr.Column(null, "ghost_col"))),
                ),
            )
        }.toThrow<UnknownColumnException>()
        Verdict.PASS
    }

    suite.add("sql_planner/expr_err_func_call_arg") {
        expectThrown {
            planner().plan(
                selectStarWhere(
                    "users",
                    SqlExpr.BinaryOp(
                        BinaryOperator.GT,
                        SqlExpr.FuncCall("LENGTH", listOf(SqlExpr.Column(null, "ghost_col"))),
                        SqlExpr.Literal(3L),
                    ),
                ),
            )
        }.toThrow<UnknownColumnException>()
        Verdict.PASS
    }

    suite.add("sql_planner/expr_err_is_null_bad_col") {
        expectThrown {
            planner().plan(selectStarWhere("users", SqlExpr.IsNull(SqlExpr.Column(null, "ghost_col"))))
        }.toThrow<UnknownColumnException>()
        Verdict.PASS
    }

    suite.add("sql_planner/expr_err_is_not_null_bad_col") {
        expectThrown {
            planner().plan(selectStarWhere("users", SqlExpr.IsNotNull(SqlExpr.Column(null, "ghost_col"))))
        }.toThrow<UnknownColumnException>()
        Verdict.PASS
    }

    suite.add("sql_planner/expr_err_like_bad_col") {
        expectThrown {
            planner().plan(selectStarWhere("users", SqlExpr.Like(SqlExpr.Column(null, "ghost_col"), "%x%")))
        }.toThrow<UnknownColumnException>()
        Verdict.PASS
    }

    suite.add("sql_planner/expr_err_not_like_bad_col") {
        expectThrown {
            planner().plan(selectStarWhere("users", SqlExpr.NotLike(SqlExpr.Column(null, "ghost_col"), "%x%")))
        }.toThrow<UnknownColumnException>()
        Verdict.PASS
    }

    suite.add("sql_planner/expr_literal_null") {
        planner().plan(selectStarWhere("users", SqlExpr.IsNull(SqlExpr.Literal(null))))
        Verdict.PASS
    }

    suite.add("sql_planner/agg_sum_no_group_by") {
        val sum = SqlExpr.AggExpr(AggFunction.SUM, AggArg.Expr(SqlExpr.Column(null, "amount")), false)
        val stmt = Statement.Select(
            false,
            listOf(OutputColumn.Expr(sum, null)),
            listOf(TableRef("orders", null)),
            emptyList(),
            null,
            emptyList(),
            null,
            emptyList(),
            null,
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        assertIsType<LogicalPlan.Aggregate>(proj.input)
        Verdict.PASS
    }

    suite.add("sql_planner/agg_count_distinct") {
        val cd = SqlExpr.AggExpr(AggFunction.COUNT, AggArg.Expr(SqlExpr.Column(null, "name")), true)
        val stmt = Statement.Select(
            false,
            listOf(OutputColumn.Expr(cd, null)),
            listOf(TableRef("users", null)),
            emptyList(),
            null,
            emptyList(),
            null,
            emptyList(),
            null,
        )
        val plan = planner().plan(stmt)
        val proj = assertIsType<LogicalPlan.Project>(plan)
        val agg = assertIsType<LogicalPlan.Aggregate>(proj.input)
        expect(agg.aggregates[0].distinct).toBeTrue()
        Verdict.PASS
    }
}
