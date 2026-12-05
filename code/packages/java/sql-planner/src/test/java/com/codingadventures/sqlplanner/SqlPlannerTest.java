package com.codingadventures.sqlplanner;

// SqlPlannerTest.java — conformance and unit tests for the Java sql-planner.
//
// Test organisation mirrors the F# and C# test suites:
//   C1–C13  Conformance tests (the canonical 13-statement battery)
//   Struct   Structural tests (JOIN, aliases, DISTINCT/SORT/LIMIT stacking)
//   Error    Error-path tests (unknown table, unknown column, ambiguous column)
//   Expr     Expression-type tests (IS NULL, BETWEEN, IN, LIKE, …)

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.sqlplanner.SqlPlanner.*;
import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;
import java.util.Map;

class SqlPlannerTest {

    // ── Schema fixture ────────────────────────────────────────────────────────

    private static final InMemorySchemaProvider SCHEMA = new InMemorySchemaProvider(Map.of(
        "users",    List.of("id", "name", "age", "email"),
        "orders",   List.of("id", "user_id", "amount", "status"),
        "products", List.of("id", "name", "price", "category")
    ));

    private static SqlPlanner planner() { return new SqlPlanner(SCHEMA); }

    // ── Helpers ───────────────────────────────────────────────────────────────

    private static <T> T assertInstanceOf(Class<T> type, Object value) {
        expect(value).toBeInstanceOf(type);
        return type.cast(value);
    }

    private static <T extends Throwable> T expectThrows(
            Class<T> type, Expect.ThrowingRunnable action) {
        try {
            action.run();
        } catch (Throwable caught) {
            if (type.isInstance(caught)) {
                return type.cast(caught);
            }
            throw new BootstrapAssertionError(
                "expected exception of type " + type.getName()
                    + ", got " + caught.getClass().getName());
        }
        throw new BootstrapAssertionError("expected action to throw, but it returned normally");
    }

    /** Build a bare SELECT * FROM <table>. */
    private static Statement.Select selectStar(String table) {
        return new Statement.Select(
            false,
            List.of(new OutputColumn.Star()),
            List.of(new TableRef(table, null)),
            List.of(), null, List.of(), null, List.of(), null);
    }

    private static Statement.Select selectStarWhere(String table, SqlExpr where) {
        return new Statement.Select(
            false,
            List.of(new OutputColumn.Star()),
            List.of(new TableRef(table, null)),
            List.of(), where, List.of(), null, List.of(), null);
    }

    private static OutputColumn col(String column) {
        return new OutputColumn.Expr(new SqlExpr.Column(null, column), null);
    }

    private static OutputColumn colAs(String column, String alias) {
        return new OutputColumn.Expr(new SqlExpr.Column(null, column), alias);
    }

    static void register(Suite suite) {
        // ═════════════════════════════════════════════════════════════════════
        // C1 — SELECT * FROM users
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c1_selectStarFromUsers", ctx -> {
            var plan = planner().plan(selectStar("users"));
            var proj = assertInstanceOf(LogicalPlan.Project.class, plan);
            expect(proj.columns().size()).toBe(1);
            assertInstanceOf(OutputColumn.Star.class, proj.columns().get(0));
            assertInstanceOf(LogicalPlan.Scan.class, proj.input());
            expect(((LogicalPlan.Scan) proj.input()).table()).toBe("users");
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C2 — SELECT * FROM users WHERE age > 18
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c2_selectStarWhereAge", ctx -> {
            var where = new SqlExpr.BinaryOp(
                BinaryOperator.GT,
                new SqlExpr.Column(null, "age"),
                new SqlExpr.Literal(18L));
            var plan  = planner().plan(selectStarWhere("users", where));
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var filt  = assertInstanceOf(LogicalPlan.Filter.class, proj.input());
            var pred  = assertInstanceOf(SqlExpr.BinaryOp.class, filt.predicate());
            expect(pred.op()).toBe(BinaryOperator.GT);
            var col   = assertInstanceOf(SqlExpr.Column.class, pred.left());
            expect(col.column()).toBe("age");
            assertInstanceOf(LogicalPlan.Scan.class, filt.input());
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C3 — SELECT id, name FROM users
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c3_selectColumns", ctx -> {
            var stmt = new Statement.Select(
                false,
                List.of(col("id"), col("name")),
                List.of(new TableRef("users", null)),
                List.of(), null, List.of(), null, List.of(), null);
            var plan = planner().plan(stmt);
            var proj = assertInstanceOf(LogicalPlan.Project.class, plan);
            expect(proj.columns().size()).toBe(2);
            var c0   = assertInstanceOf(OutputColumn.Expr.class, proj.columns().get(0));
            var c1   = assertInstanceOf(OutputColumn.Expr.class, proj.columns().get(1));
            expect(((SqlExpr.Column) c0.expression()).column()).toBe("id");
            expect(((SqlExpr.Column) c1.expression()).column()).toBe("name");
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C4 — SELECT name AS n FROM users
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c4_selectAlias", ctx -> {
            var stmt = new Statement.Select(
                false,
                List.of(colAs("name", "n")),
                List.of(new TableRef("users", null)),
                List.of(), null, List.of(), null, List.of(), null);
            var plan = planner().plan(stmt);
            var proj = assertInstanceOf(LogicalPlan.Project.class, plan);
            var c0   = assertInstanceOf(OutputColumn.Expr.class, proj.columns().get(0));
            expect(c0.alias()).toBe("n");
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C5 — SELECT * FROM users ORDER BY name ASC
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c5_orderBy", ctx -> {
            var stmt = new Statement.Select(
                false,
                List.of(new OutputColumn.Star()),
                List.of(new TableRef("users", null)),
                List.of(), null, List.of(), null,
                List.of(new SortKey(new SqlExpr.Column(null, "name"), SortDir.ASC, NullOrder.NULLS_LAST)),
                null);
            var plan = planner().plan(stmt);
            var proj = assertInstanceOf(LogicalPlan.Project.class, plan);
            var sort = assertInstanceOf(LogicalPlan.Sort.class, proj.input());
            expect(sort.keys().size()).toBe(1);
            expect(sort.keys().get(0).direction()).toBe(SortDir.ASC);
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C6 — SELECT * FROM users LIMIT 10
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c6_limit", ctx -> {
            var stmt = new Statement.Select(
                false,
                List.of(new OutputColumn.Star()),
                List.of(new TableRef("users", null)),
                List.of(), null, List.of(), null, List.of(),
                new LimitClause(10L, null));
            var plan  = planner().plan(stmt);
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var limit = assertInstanceOf(LogicalPlan.Limit.class, proj.input());
            expect(limit.count()).toBe(10L);
            expect(limit.offset()).toBeNull();
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C7 — SELECT DISTINCT name FROM users
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c7_distinct", ctx -> {
            var stmt = new Statement.Select(
                true,
                List.of(col("name")),
                List.of(new TableRef("users", null)),
                List.of(), null, List.of(), null, List.of(), null);
            var plan  = planner().plan(stmt);
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var dist  = assertInstanceOf(LogicalPlan.Distinct.class, proj.input());
            assertInstanceOf(LogicalPlan.Scan.class, dist.input());
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C8 — SELECT COUNT(*) FROM users GROUP BY age
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c8_aggregate", ctx -> {
            var countStar = new SqlExpr.AggExpr(AggFunction.COUNT, new AggArg.Star(), false);
            var stmt = new Statement.Select(
                false,
                List.of(new OutputColumn.Expr(countStar, null)),
                List.of(new TableRef("users", null)),
                List.of(), null,
                List.of(new SqlExpr.Column(null, "age")),
                null, List.of(), null);
            var plan = planner().plan(stmt);
            var proj = assertInstanceOf(LogicalPlan.Project.class, plan);
            var agg  = assertInstanceOf(LogicalPlan.Aggregate.class, proj.input());
            expect(agg.groupBy().size()).toBe(1);
            expect(agg.aggregates().isEmpty()).toBeFalse();
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C9 — SELECT … GROUP BY age HAVING COUNT(*) > 5
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c9_having", ctx -> {
            var countStar = new SqlExpr.AggExpr(AggFunction.COUNT, new AggArg.Star(), false);
            var having    = new SqlExpr.BinaryOp(
                BinaryOperator.GT, countStar, new SqlExpr.Literal(5L));
            var stmt = new Statement.Select(
                false,
                List.of(col("age")),
                List.of(new TableRef("users", null)),
                List.of(), null,
                List.of(new SqlExpr.Column(null, "age")),
                having, List.of(), null);
            var plan = planner().plan(stmt);
            var proj = assertInstanceOf(LogicalPlan.Project.class, plan);
            var hav  = assertInstanceOf(LogicalPlan.Having.class, proj.input());
            assertInstanceOf(LogicalPlan.Aggregate.class, hav.input());
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C10 — INSERT INTO users VALUES (…)
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c10_insert", ctx -> {
            var stmt = new Statement.Insert(
                "users",
                List.of("id", "name", "age", "email"),
                List.of(List.of(
                    new SqlExpr.Literal(1L),
                    new SqlExpr.Literal("Alice"),
                    new SqlExpr.Literal(30L),
                    new SqlExpr.Literal("alice@example.com"))));
            var plan = planner().plan(stmt);
            var ins  = assertInstanceOf(LogicalPlan.Insert.class, plan);
            expect(ins.table()).toBe("users");
            expect(ins.columns().size()).toBe(4);
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C11 — UPDATE users SET age = 31 WHERE id = 1
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c11_update", ctx -> {
            var stmt = new Statement.Update(
                "users",
                List.of(new Assignment("age", new SqlExpr.Literal(31L))),
                new SqlExpr.BinaryOp(BinaryOperator.EQ, new SqlExpr.Column(null, "id"), new SqlExpr.Literal(1L)));
            var plan = planner().plan(stmt);
            var upd  = assertInstanceOf(LogicalPlan.Update.class, plan);
            expect(upd.table()).toBe("users");
            expect(upd.assignments().size()).toBe(1);
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C12 — DELETE FROM users WHERE id = 1
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c12_delete", ctx -> {
            var stmt = new Statement.Delete(
                "users",
                new SqlExpr.BinaryOp(BinaryOperator.EQ, new SqlExpr.Column(null, "id"), new SqlExpr.Literal(1L)));
            var plan = planner().plan(stmt);
            var del  = assertInstanceOf(LogicalPlan.Delete.class, plan);
            expect(del.table()).toBe("users");
            expect(del.predicate()).toBeNotNull();
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // C13 — CREATE TABLE + DROP TABLE
        // ═════════════════════════════════════════════════════════════════════
        suite.add("c13a_createTable", ctx -> {
            var stmt = new Statement.CreateTable(
                "logs", false,
                List.of(new ColumnDef("id", "INTEGER", true, true, false, null)));
            var plan = planner().plan(stmt);
            var ct   = assertInstanceOf(LogicalPlan.CreateTable.class, plan);
            expect(ct.table()).toBe("logs");
            expect(ct.ifNotExists()).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("c13b_dropTable", ctx -> {
            var stmt = new Statement.DropTable("logs", true);
            var plan = planner().plan(stmt);
            var dt   = assertInstanceOf(LogicalPlan.DropTable.class, plan);
            expect(dt.table()).toBe("logs");
            expect(dt.ifExists()).toBeTrue();
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // Structural tests
        // ═════════════════════════════════════════════════════════════════════

        suite.add("struct_multiFromCrossJoin", ctx -> {
            var stmt = new Statement.Select(
                false,
                List.of(new OutputColumn.Star()),
                List.of(new TableRef("users", null), new TableRef("orders", null)),
                List.of(), null, List.of(), null, List.of(), null);
            var plan = planner().plan(stmt);
            var proj = assertInstanceOf(LogicalPlan.Project.class, plan);
            var join = assertInstanceOf(LogicalPlan.Join.class, proj.input());
            expect(join.kind()).toBe(JoinKind.CROSS);
            return Verdict.PASS;
        });

        suite.add("struct_innerJoin", ctx -> {
            var on   = new SqlExpr.BinaryOp(
                BinaryOperator.EQ,
                new SqlExpr.Column("users", "id"),
                new SqlExpr.Column("orders", "user_id"));
            var jc   = new JoinClause(JoinKind.INNER, "orders", null, on);
            var stmt = new Statement.Select(
                false,
                List.of(new OutputColumn.Star()),
                List.of(new TableRef("users", null)),
                List.of(jc), null, List.of(), null, List.of(), null);
            var plan = planner().plan(stmt);
            var proj = assertInstanceOf(LogicalPlan.Project.class, plan);
            var join = assertInstanceOf(LogicalPlan.Join.class, proj.input());
            expect(join.kind()).toBe(JoinKind.INNER);
            return Verdict.PASS;
        });

        suite.add("struct_tableAlias", ctx -> {
            var stmt = new Statement.Select(
                false,
                List.of(new OutputColumn.Expr(new SqlExpr.Column("u", "name"), null)),
                List.of(new TableRef("users", "u")),
                List.of(), null, List.of(), null, List.of(), null);
            var plan = planner().plan(stmt);
            var proj = assertInstanceOf(LogicalPlan.Project.class, plan);
            var c0   = assertInstanceOf(OutputColumn.Expr.class, proj.columns().get(0));
            var col  = assertInstanceOf(SqlExpr.Column.class, c0.expression());
            expect(col.table()).toBe("u");
            expect(col.column()).toBe("name");
            return Verdict.PASS;
        });

        suite.add("struct_distinctSortLimit", ctx -> {
            var stmt = new Statement.Select(
                true,
                List.of(col("name")),
                List.of(new TableRef("users", null)),
                List.of(), null, List.of(), null,
                List.of(new SortKey(new SqlExpr.Column(null, "name"), SortDir.DESC, NullOrder.NULLS_LAST)),
                new LimitClause(5L, 2L));
            var plan  = planner().plan(stmt);
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var limit = assertInstanceOf(LogicalPlan.Limit.class, proj.input());
            var sort  = assertInstanceOf(LogicalPlan.Sort.class, limit.input());
            var dist  = assertInstanceOf(LogicalPlan.Distinct.class, sort.input());
            assertInstanceOf(LogicalPlan.Scan.class, dist.input());
            expect(limit.count()).toBe(5L);
            expect(limit.offset()).toBe(2L);
            return Verdict.PASS;
        });

        suite.add("struct_planAll", ctx -> {
            var stmts = List.of(
                (Statement) selectStar("users"),
                new Statement.DropTable("nonexistent_but_ifExists", true));
            var plans = planner().planAll(stmts);
            expect(plans.size()).toBe(2);
            assertInstanceOf(LogicalPlan.Project.class, plans.get(0));
            assertInstanceOf(LogicalPlan.DropTable.class, plans.get(1));
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // Error tests
        // ═════════════════════════════════════════════════════════════════════

        suite.add("error_unknownTable", ctx -> {
            var ex = expectThrows(UnknownTableException.class,
                () -> planner().plan(selectStar("ghost")));
            expect(ex.table()).toBe("ghost");
            return Verdict.PASS;
        });

        suite.add("error_unknownColumn", ctx -> {
            var where = new SqlExpr.BinaryOp(
                BinaryOperator.EQ,
                new SqlExpr.Column(null, "no_such_col"),
                new SqlExpr.Literal(1L));
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .toThrow(UnknownColumnException.class);
            return Verdict.PASS;
        });

        suite.add("error_ambiguousColumn", ctx -> {
            var stmt = new Statement.Select(
                false,
                List.of(new OutputColumn.Expr(new SqlExpr.Column(null, "id"), null)),
                List.of(new TableRef("users", null), new TableRef("orders", null)),
                List.of(), null, List.of(), null, List.of(), null);
            var ex = expectThrows(AmbiguousColumnException.class,
                () -> planner().plan(stmt));
            expect(ex.column()).toBe("id");
            expect(ex.tables().size()).toBeGreaterThanOrEqual(2);
            return Verdict.PASS;
        });

        suite.add("error_unknownAlias", ctx -> {
            var stmt = new Statement.Select(
                false,
                List.of(new OutputColumn.Expr(new SqlExpr.Column("x", "id"), null)),
                List.of(new TableRef("users", null)),
                List.of(), null, List.of(), null, List.of(), null);
            expectThrown(() -> planner().plan(stmt)).toThrow(UnknownTableException.class);
            return Verdict.PASS;
        });

        suite.add("error_insertUnknownTable", ctx -> {
            var stmt = new Statement.Insert("nope", List.of("id"), List.of(List.of(new SqlExpr.Literal(1L))));
            expectThrown(() -> planner().plan(stmt)).toThrow(UnknownTableException.class);
            return Verdict.PASS;
        });

        suite.add("error_updateUnknownTable", ctx -> {
            var stmt = new Statement.Update(
                "nope",
                List.of(new Assignment("id", new SqlExpr.Literal(1L))),
                null);
            expectThrown(() -> planner().plan(stmt)).toThrow(UnknownTableException.class);
            return Verdict.PASS;
        });

        suite.add("error_deleteUnknownTable", ctx -> {
            var stmt = new Statement.Delete("nope", null);
            expectThrown(() -> planner().plan(stmt)).toThrow(UnknownTableException.class);
            return Verdict.PASS;
        });

        // ═════════════════════════════════════════════════════════════════════
        // Expression-type tests
        // ═════════════════════════════════════════════════════════════════════

        suite.add("expr_isNull", ctx -> {
            var where = new SqlExpr.IsNull(new SqlExpr.Column(null, "email"));
            var plan  = planner().plan(selectStarWhere("users", where));
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var filt  = assertInstanceOf(LogicalPlan.Filter.class, proj.input());
            var isNull = assertInstanceOf(SqlExpr.IsNull.class, filt.predicate());
            var col    = assertInstanceOf(SqlExpr.Column.class, isNull.operand());
            expect(col.column()).toBe("email");
            return Verdict.PASS;
        });

        suite.add("expr_isNotNull", ctx -> {
            var where  = new SqlExpr.IsNotNull(new SqlExpr.Column(null, "email"));
            var plan   = planner().plan(selectStarWhere("users", where));
            var proj   = assertInstanceOf(LogicalPlan.Project.class, plan);
            var filt   = assertInstanceOf(LogicalPlan.Filter.class, proj.input());
            assertInstanceOf(SqlExpr.IsNotNull.class, filt.predicate());
            return Verdict.PASS;
        });

        suite.add("expr_between", ctx -> {
            var where = new SqlExpr.Between(
                new SqlExpr.Column(null, "age"),
                new SqlExpr.Literal(18L),
                new SqlExpr.Literal(65L));
            var plan  = planner().plan(selectStarWhere("users", where));
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var filt  = assertInstanceOf(LogicalPlan.Filter.class, proj.input());
            var bet   = assertInstanceOf(SqlExpr.Between.class, filt.predicate());
            expect(((SqlExpr.Column) bet.value()).column()).toBe("age");
            return Verdict.PASS;
        });

        suite.add("expr_in", ctx -> {
            var where = new SqlExpr.In(
                new SqlExpr.Column(null, "age"),
                List.of(new SqlExpr.Literal(20L), new SqlExpr.Literal(30L)));
            var plan  = planner().plan(selectStarWhere("users", where));
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var filt  = assertInstanceOf(LogicalPlan.Filter.class, proj.input());
            var in    = assertInstanceOf(SqlExpr.In.class, filt.predicate());
            expect(in.items().size()).toBe(2);
            return Verdict.PASS;
        });

        suite.add("expr_notIn", ctx -> {
            var where = new SqlExpr.NotIn(
                new SqlExpr.Column(null, "age"),
                List.of(new SqlExpr.Literal(0L)));
            var plan  = planner().plan(selectStarWhere("users", where));
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var filt  = assertInstanceOf(LogicalPlan.Filter.class, proj.input());
            assertInstanceOf(SqlExpr.NotIn.class, filt.predicate());
            return Verdict.PASS;
        });

        suite.add("expr_like", ctx -> {
            var where = new SqlExpr.Like(new SqlExpr.Column(null, "name"), "%Alice%");
            var plan  = planner().plan(selectStarWhere("users", where));
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var filt  = assertInstanceOf(LogicalPlan.Filter.class, proj.input());
            var like  = assertInstanceOf(SqlExpr.Like.class, filt.predicate());
            expect(like.pattern()).toBe("%Alice%");
            return Verdict.PASS;
        });

        suite.add("expr_notLike", ctx -> {
            var where = new SqlExpr.NotLike(new SqlExpr.Column(null, "name"), "%Bob%");
            var plan  = planner().plan(selectStarWhere("users", where));
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var filt  = assertInstanceOf(LogicalPlan.Filter.class, proj.input());
            assertInstanceOf(SqlExpr.NotLike.class, filt.predicate());
            return Verdict.PASS;
        });

        suite.add("expr_unaryNot", ctx -> {
            var where = new SqlExpr.UnaryOp(
                UnaryOperator.NOT,
                new SqlExpr.BinaryOp(
                    BinaryOperator.EQ,
                    new SqlExpr.Column(null, "age"),
                    new SqlExpr.Literal(0L)));
            var plan  = planner().plan(selectStarWhere("users", where));
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var filt  = assertInstanceOf(LogicalPlan.Filter.class, proj.input());
            assertInstanceOf(SqlExpr.UnaryOp.class, filt.predicate());
            return Verdict.PASS;
        });

        suite.add("expr_funcCall", ctx -> {
            var where = new SqlExpr.BinaryOp(
                BinaryOperator.GT,
                new SqlExpr.FuncCall("LENGTH", List.of(new SqlExpr.Column(null, "name"))),
                new SqlExpr.Literal(3L));
            var plan  = planner().plan(selectStarWhere("users", where));
            var proj  = assertInstanceOf(LogicalPlan.Project.class, plan);
            var filt  = assertInstanceOf(LogicalPlan.Filter.class, proj.input());
            var bop   = assertInstanceOf(SqlExpr.BinaryOp.class, filt.predicate());
            var fn    = assertInstanceOf(SqlExpr.FuncCall.class, bop.left());
            expect(fn.name()).toBe("LENGTH");
            return Verdict.PASS;
        });

        // ─── Error propagation inside expressions ─────────────────────────────

        suite.add("exprErr_betweenValue", ctx -> {
            var where = new SqlExpr.Between(
                new SqlExpr.Column(null, "ghost_col"),
                new SqlExpr.Literal(1L),
                new SqlExpr.Literal(10L));
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .toThrow(UnknownColumnException.class);
            return Verdict.PASS;
        });

        suite.add("exprErr_betweenLo", ctx -> {
            var where = new SqlExpr.Between(
                new SqlExpr.Column(null, "age"),
                new SqlExpr.Column(null, "ghost_lo"),
                new SqlExpr.Literal(10L));
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .toThrow(UnknownColumnException.class);
            return Verdict.PASS;
        });

        suite.add("exprErr_betweenHi", ctx -> {
            var where = new SqlExpr.Between(
                new SqlExpr.Column(null, "age"),
                new SqlExpr.Literal(1L),
                new SqlExpr.Column(null, "ghost_hi"));
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .toThrow(UnknownColumnException.class);
            return Verdict.PASS;
        });

        suite.add("exprErr_inItem", ctx -> {
            var where = new SqlExpr.In(
                new SqlExpr.Column(null, "age"),
                List.of(new SqlExpr.Column(null, "ghost_col")));
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .toThrow(UnknownColumnException.class);
            return Verdict.PASS;
        });

        suite.add("exprErr_notInItem", ctx -> {
            var where = new SqlExpr.NotIn(
                new SqlExpr.Column(null, "age"),
                List.of(new SqlExpr.Column(null, "ghost_col")));
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .toThrow(UnknownColumnException.class);
            return Verdict.PASS;
        });

        suite.add("exprErr_funcCallArg", ctx -> {
            var where = new SqlExpr.BinaryOp(
                BinaryOperator.GT,
                new SqlExpr.FuncCall("LENGTH", List.of(new SqlExpr.Column(null, "ghost_col"))),
                new SqlExpr.Literal(3L));
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .toThrow(UnknownColumnException.class);
            return Verdict.PASS;
        });

        suite.add("exprErr_isNullBadCol", ctx -> {
            var where = new SqlExpr.IsNull(new SqlExpr.Column(null, "ghost_col"));
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .toThrow(UnknownColumnException.class);
            return Verdict.PASS;
        });

        suite.add("exprErr_isNotNullBadCol", ctx -> {
            var where = new SqlExpr.IsNotNull(new SqlExpr.Column(null, "ghost_col"));
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .toThrow(UnknownColumnException.class);
            return Verdict.PASS;
        });

        suite.add("exprErr_likeBadCol", ctx -> {
            var where = new SqlExpr.Like(new SqlExpr.Column(null, "ghost_col"), "%x%");
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .toThrow(UnknownColumnException.class);
            return Verdict.PASS;
        });

        suite.add("exprErr_notLikeBadCol", ctx -> {
            var where = new SqlExpr.NotLike(new SqlExpr.Column(null, "ghost_col"), "%x%");
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .toThrow(UnknownColumnException.class);
            return Verdict.PASS;
        });

        // ─── Literal / passthrough ────────────────────────────────────────────

        suite.add("expr_literalNull", ctx -> {
            var where = new SqlExpr.IsNull(new SqlExpr.Literal(null));
            expectThrown(() -> planner().plan(selectStarWhere("users", where)))
                .not().toThrow();
            return Verdict.PASS;
        });

        suite.add("agg_sumNoGroupBy", ctx -> {
            var sum  = new SqlExpr.AggExpr(AggFunction.SUM, new AggArg.Expr(new SqlExpr.Column(null, "amount")), false);
            var stmt = new Statement.Select(
                false,
                List.of(new OutputColumn.Expr(sum, null)),
                List.of(new TableRef("orders", null)),
                List.of(), null, List.of(), null, List.of(), null);
            var plan = planner().plan(stmt);
            var proj = assertInstanceOf(LogicalPlan.Project.class, plan);
            assertInstanceOf(LogicalPlan.Aggregate.class, proj.input());
            return Verdict.PASS;
        });

        suite.add("agg_countDistinct", ctx -> {
            var cd   = new SqlExpr.AggExpr(AggFunction.COUNT, new AggArg.Expr(new SqlExpr.Column(null, "name")), true);
            var stmt = new Statement.Select(
                false,
                List.of(new OutputColumn.Expr(cd, null)),
                List.of(new TableRef("users", null)),
                List.of(), null, List.of(), null, List.of(), null);
            var plan = planner().plan(stmt);
            var proj = assertInstanceOf(LogicalPlan.Project.class, plan);
            var agg  = assertInstanceOf(LogicalPlan.Aggregate.class, proj.input());
            expect(agg.aggregates().get(0).distinct()).toBeTrue();
            return Verdict.PASS;
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
