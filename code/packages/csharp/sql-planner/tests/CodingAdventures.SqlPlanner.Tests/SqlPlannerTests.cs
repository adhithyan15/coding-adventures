// SqlPlannerTests.cs — conformance tests for the C# sql-planner.
//
// Covers all 13 spec conformance points plus expression-type and error-path coverage.

using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.SqlPlanner.Tests;

public static class SqlPlannerTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
        }

        Suite suite = new();
        Register(suite, "c1-simple-select-produces-project-above-scan", C1_SimpleSelect_ProducesProjectAboveScan);
        Register(suite, "c2-where-inserts-filter-between-scan-and-project", C2_Where_InsertsFilterBetweenScanAndProject);
        Register(suite, "c3-group-by-produces-aggregate-then-having-then-project", C3_GroupBy_ProducesAggregateThenHavingThenProject);
        Register(suite, "c4-join-produces-join-node-above-scans", C4_Join_ProducesJoinNodeAboveScans);
        Register(suite, "c5-order-by-produces-sort-at-top", C5_OrderBy_ProducesSortAtTop);
        Register(suite, "c6-limit-produces-limit-at-top", C6_Limit_ProducesLimitAtTop);
        Register(suite, "c7-distinct-wraps-project-in-distinct", C7_Distinct_WrapsProjectInDistinct);
        Register(suite, "c8-insert-produces-insert-plan", C8_Insert_ProducesInsertPlan);
        Register(suite, "c9-update-produces-update-plan", C9_Update_ProducesUpdatePlan);
        Register(suite, "c10-delete-produces-delete-plan", C10_Delete_ProducesDeletePlan);
        Register(suite, "c11a-create-table-produces-create-table-plan", C11a_CreateTable_ProducesCreateTablePlan);
        Register(suite, "c11b-drop-table-produces-drop-table-plan", C11b_DropTable_ProducesDropTablePlan);
        Register(suite, "c12-ambiguous-column-throws", C12_AmbiguousColumn_ThrowsAmbiguousColumnException);
        Register(suite, "c13-unknown-table-throws", C13_UnknownTable_ThrowsUnknownTableException);

        Register(suite, "plan-all-returns-list-fails-on-first-error", PlanAll_ReturnsList_FailsOnFirstError);

        Register(suite, "where-func-call-resolved", Where_FuncCall_IsResolved);
        Register(suite, "where-is-null-resolved", Where_IsNull_IsResolved);
        Register(suite, "where-is-not-null-resolved", Where_IsNotNull_IsResolved);
        Register(suite, "where-between-resolved", Where_Between_IsResolved);
        Register(suite, "where-in-resolved", Where_In_IsResolved);
        Register(suite, "where-not-in-resolved", Where_NotIn_IsResolved);
        Register(suite, "where-like-resolved", Where_Like_IsResolved);
        Register(suite, "where-not-like-resolved", Where_NotLike_IsResolved);
        Register(suite, "where-unary-op-resolved", Where_UnaryOp_IsResolved);
        Register(suite, "where-qualified-column-resolved", Where_QualifiedColumn_IsResolved);

        Register(suite, "insert-unknown-table-throws", Insert_UnknownTable_Throws);
        Register(suite, "update-unknown-table-throws", Update_UnknownTable_Throws);
        Register(suite, "delete-unknown-table-throws", Delete_UnknownTable_Throws);
        Register(suite, "where-unknown-column-throws", Where_UnknownColumn_Throws);
        Register(suite, "where-qualified-unknown-table-throws", Where_QualifiedUnknownTable_Throws);
        Register(suite, "where-qualified-unknown-column-throws", Where_QualifiedUnknownColumn_Throws);
        Register(suite, "project-unknown-column-throws", Project_UnknownColumn_Throws);
        Register(suite, "join-unknown-table-throws", Join_UnknownTable_Throws);
        Register(suite, "multi-from-second-unknown-table-throws", MultiFrom_SecondUnknownTable_Throws);

        Register(suite, "table-alias-threaded-through-scope", TableAlias_IsThreadedThroughScope);
        Register(suite, "select-star-preserved-in-project", SelectStar_IsPreservedInProject);
        Register(suite, "multi-from-produces-cross-join", MultiFrom_ProducesCrossJoin);
        Register(suite, "distinct-order-by-limit-stack-correctly", DistinctOrderByLimit_Stack_Correctly);
        Register(suite, "aggregate-variants-sum-avg-min-max-collected", AggregateVariants_SumAvgMinMax_Collected);
        Register(suite, "count-distinct-sets-distinct-flag", CountDistinct_SetsDistinctFlag);
        return RunMain.Run(suite, args);
    }

    private static void Register(Suite suite, string id, Action body) =>
        suite.Add(id, _ =>
        {
            try
            {
                body();
                return Verdict.Pass;
            }
            catch (AssertionFailedException ex)
            {
                return Verdict.Fail(ex.FailureId, ex.Message);
            }
        });

    private static T ExpectIsType<T>(object? value)
    {
        if (value is not T typed)
        {
            throw new AssertionFailedException($"expected {typeof(T).Name}, got {value?.GetType().Name ?? "null"}");
        }

        return typed;
    }

    private static TException ExpectThrows<TException>(Action action)
        where TException : Exception
    {
        try
        {
            action();
        }
        catch (TException ex)
        {
            return ex;
        }
        catch (Exception ex)
        {
            throw new AssertionFailedException(
                $"expected exception {typeof(TException).Name}, got {ex.GetType().Name}",
                failureId: L0FailureIds.WrongError);
        }

        throw new AssertionFailedException(
            $"expected exception {typeof(TException).Name}, none thrown",
            failureId: L0FailureIds.NoError);
    }

    // ── Shared schema ─────────────────────────────────────────────────────────

    /// <summary>users(id, name, age)  orders(id, user_id, amount)</summary>
    private static readonly InMemorySchemaProvider Schema = new(new Dictionary<string, IReadOnlyList<string>>
    {
        ["users"]  = new[] { "id", "name", "age" },
        ["orders"] = new[] { "id", "user_id", "amount" },
    });

    private static SqlPlanner Planner() => new(Schema);

    // ── Helpers ───────────────────────────────────────────────────────────────

    private static SelectStatement SimpleSelect(
        IReadOnlyList<OutputColumn> cols,
        string table,
        string? alias = null) => new(
            Distinct: false,
            Columns:  cols,
            From:     new[] { (table, alias) },
            Joins:    Array.Empty<JoinClause>(),
            Where:    null,
            GroupBy:  Array.Empty<SqlExpr>(),
            Having:   null,
            OrderBy:  Array.Empty<SortKey>(),
            Limit:    null);

    private static OutputColumn Col(string? tbl, string name) =>
        new OutputColumn.Expr(new SqlExpr.Column(tbl, name), null);

    // ──────────────────────────────────────────────────────────────────────────
    // Conformance tests (C1–C13)
    // ──────────────────────────────────────────────────────────────────────────

    private static void C1_SimpleSelect_ProducesProjectAboveScan()
    {
        var plan = Planner().Plan(new SelectStatement(
            false,
            new[] { Col(null, "id"), Col(null, "name") },
            new[] { ("users", (string?)null) },
            Array.Empty<JoinClause>(), null,
            Array.Empty<SqlExpr>(), null,
            Array.Empty<SortKey>(), null));

        var proj = ExpectIsType<ProjectPlan>(plan);
        Expect(proj.Columns.Count).ToBe(2);
        var scan = ExpectIsType<ScanPlan>(proj.Input);
        Expect(scan.Table).ToBe("users");
    }

    private static void C2_Where_InsertsFilterBetweenScanAndProject()
    {
        var pred = new SqlExpr.BinaryOp(BinaryOperator.Gt,
                       new SqlExpr.Column(null, "age"),
                       new SqlExpr.Literal(18L));

        var stmt = SimpleSelect(new[] { Col(null, "name") }, "users") with { Where = pred };
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        ExpectIsType<ScanPlan>(filt.Input);
    }

    private static void C3_GroupBy_ProducesAggregateThenHavingThenProject()
    {
        var aggExpr = new SqlExpr.AggExpr(AggFunction.Count, new AggArg.Star(), false);
        var stmt = new SelectStatement(
            false,
            new OutputColumn[]
            {
                Col(null, "name"),
                new OutputColumn.Expr(aggExpr, "cnt"),
            },
            new[] { ("users", (string?)null) },
            Array.Empty<JoinClause>(),
            null,
            new[] { new SqlExpr.Column(null, "name") },
            new SqlExpr.BinaryOp(BinaryOperator.Gt, aggExpr, new SqlExpr.Literal(1L)),
            Array.Empty<SortKey>(),
            null);

        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var hav  = ExpectIsType<HavingPlan>(proj.Input);
        var agg  = ExpectIsType<AggregatePlan>(hav.Input);
        ExpectIsType<ScanPlan>(agg.Input);
        Expect(agg.GroupBy.Count).ToBe(1);
        Expect(agg.Aggregates.Count).ToBeGreaterThan(0);
    }

    private static void C4_Join_ProducesJoinNodeAboveScans()
    {
        var onCond = new SqlExpr.BinaryOp(BinaryOperator.Eq,
                         new SqlExpr.Column("users",  "id"),
                         new SqlExpr.Column("orders", "user_id"));
        var stmt = new SelectStatement(
            false,
            new OutputColumn[] { Col("users", "name"), Col("orders", "amount") },
            new[] { ("users", (string?)null) },
            new[] { new JoinClause(JoinKind.Inner, "orders", null, onCond) },
            null, Array.Empty<SqlExpr>(), null, Array.Empty<SortKey>(), null);

        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var join = ExpectIsType<JoinPlan>(proj.Input);
        ExpectIsType<ScanPlan>(join.Left);
        ExpectIsType<ScanPlan>(join.Right);
        Expect(join.Kind).ToBe(JoinKind.Inner);
        Expect(join.Condition).ToNotBeNull();
    }

    private static void C5_OrderBy_ProducesSortAtTop()
    {
        var stmt = SimpleSelect(new[] { Col(null, "name") }, "users") with
        {
            OrderBy = new[] { new SortKey(new SqlExpr.Column(null, "age"), SortDir.Desc, NullOrder.NullsLast) },
        };

        var plan = Planner().Plan(stmt);

        var sort = ExpectIsType<SortPlan>(plan);
        Expect(sort.Keys.Count).ToBe(1);
    }

    private static void C6_Limit_ProducesLimitAtTop()
    {
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with
        {
            Limit = new LimitClause(10L, 20L),
        };

        var plan = Planner().Plan(stmt);

        var lim = ExpectIsType<LimitPlan>(plan);
        Expect(lim.Count).ToBe(10L);
        Expect(lim.Offset).ToBe(20L);
    }

    private static void C7_Distinct_WrapsProjectInDistinct()
    {
        var stmt = SimpleSelect(new[] { Col(null, "name") }, "users") with { Distinct = true };
        var plan = Planner().Plan(stmt);

        var dist = ExpectIsType<DistinctPlan>(plan);
        ExpectIsType<ProjectPlan>(dist.Input);
    }

    private static void C8_Insert_ProducesInsertPlan()
    {
        var stmt = new InsertStatement(
            "users",
            new[] { "id", "name", "age" },
            new[] { new SqlExpr[] { new SqlExpr.Literal(1L), new SqlExpr.Literal("Alice"), new SqlExpr.Literal(30L) } });

        var plan = Planner().Plan(stmt);

        var ins = ExpectIsType<InsertPlan>(plan);
        Expect(ins.Table).ToBe("users");
        Expect(ins.Columns!.Count).ToBe(3);
        Expect(ins.Values.Count).ToBe(1);
    }

    private static void C9_Update_ProducesUpdatePlan()
    {
        var stmt = new UpdateStatement(
            "users",
            new[] { new Assignment("name", new SqlExpr.Literal("Bob")) },
            new SqlExpr.BinaryOp(BinaryOperator.Eq, new SqlExpr.Column(null, "id"), new SqlExpr.Literal(1L)));

        var plan = Planner().Plan(stmt);

        var upd = ExpectIsType<UpdatePlan>(plan);
        Expect(upd.Table).ToBe("users");
        Expect(upd.Assignments.Count).ToBe(1);
        Expect(upd.Assignments[0].Column).ToBe("name");
        Expect(upd.Predicate).ToNotBeNull();
    }

    private static void C10_Delete_ProducesDeletePlan()
    {
        var stmt = new DeleteStatement("users",
            new SqlExpr.BinaryOp(BinaryOperator.Eq, new SqlExpr.Column(null, "id"), new SqlExpr.Literal(2L)));

        var plan = Planner().Plan(stmt);

        var del = ExpectIsType<DeletePlan>(plan);
        Expect(del.Table).ToBe("users");
        Expect(del.Predicate).ToNotBeNull();
    }

    private static void C11a_CreateTable_ProducesCreateTablePlan()
    {
        var stmt = new CreateTableStatement("products", true, new ColumnDef[]
        {
            new("id",    "INTEGER", NotNull: true,  PrimaryKey: true),
            new("name",  "TEXT",    NotNull: true),
            new("price", "REAL"),
        });

        var plan = Planner().Plan(stmt);

        var ct = ExpectIsType<CreateTablePlan>(plan);
        Expect(ct.Table).ToBe("products");
        Expect(ct.IfNotExists).ToBeTrue();
        Expect(ct.Columns.Count).ToBe(3);
    }

    private static void C11b_DropTable_ProducesDropTablePlan()
    {
        var plan = Planner().Plan(new DropTableStatement("users", false));

        var dt = ExpectIsType<DropTablePlan>(plan);
        Expect(dt.Table).ToBe("users");
        Expect(dt.IfExists).ToBeFalse();
    }

    private static void C12_AmbiguousColumn_ThrowsAmbiguousColumnException()
    {
        // "id" exists in both users and orders.
        var stmt = new SelectStatement(
            false,
            new[] { Col(null, "id") },
            new[] { ("users", (string?)null) },
            new[] { new JoinClause(JoinKind.Inner, "orders", null, null) },
            null, Array.Empty<SqlExpr>(), null, Array.Empty<SortKey>(), null);

        var ex = ExpectThrows<AmbiguousColumnException>(() => Planner().Plan(stmt));
        Expect(ex.Column).ToBe("id");
        Expect(ex.Tables.Count).ToBe(2);
    }

    private static void C13_UnknownTable_ThrowsUnknownTableException()
    {
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "ghost");

        var ex = ExpectThrows<UnknownTableException>(() => Planner().Plan(stmt));
        Expect(ex.Table).ToBe("ghost");
    }

    // ──────────────────────────────────────────────────────────────────────────
    // PlanAll
    // ──────────────────────────────────────────────────────────────────────────

    private static void PlanAll_ReturnsList_FailsOnFirstError()
    {
        var stmts = new Statement[]
        {
            new InsertStatement("users", null, Array.Empty<IReadOnlyList<SqlExpr>>()),
            new DeleteStatement("users", null),
        };

        var plans = Planner().PlanAll(stmts);
        Expect(plans.Count).ToBe(2);

        var badStmt = SimpleSelect(new[] { Col(null, "x") }, "ghost");
        Expect(() => Planner().PlanAll(new Statement[] { badStmt })).ToThrow<UnknownTableException>();
    }

    // ──────────────────────────────────────────────────────────────────────────
    // Expression type coverage
    // ──────────────────────────────────────────────────────────────────────────

    private static void Where_FuncCall_IsResolved()
    {
        var pred = new SqlExpr.FuncCall("upper", new[] { new SqlExpr.Column(null, "name") });
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with { Where = pred };
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        ExpectIsType<SqlExpr.FuncCall>(filt.Predicate);
    }

    private static void Where_IsNull_IsResolved()
    {
        var pred = new SqlExpr.IsNull(new SqlExpr.Column(null, "age"));
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with { Where = pred };
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        ExpectIsType<SqlExpr.IsNull>(filt.Predicate);
    }

    private static void Where_IsNotNull_IsResolved()
    {
        var pred = new SqlExpr.IsNotNull(new SqlExpr.Column(null, "name"));
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with { Where = pred };
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        ExpectIsType<SqlExpr.IsNotNull>(filt.Predicate);
    }

    private static void Where_Between_IsResolved()
    {
        var pred = new SqlExpr.Between(
            new SqlExpr.Column(null, "age"),
            new SqlExpr.Literal(18L),
            new SqlExpr.Literal(65L));
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with { Where = pred };
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        ExpectIsType<SqlExpr.Between>(filt.Predicate);
    }

    private static void Where_In_IsResolved()
    {
        var pred = new SqlExpr.In(new SqlExpr.Column(null, "id"),
            new[] { new SqlExpr.Literal(1L), new SqlExpr.Literal(2L) });
        var stmt = SimpleSelect(new[] { Col(null, "name") }, "users") with { Where = pred };
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        ExpectIsType<SqlExpr.In>(filt.Predicate);
    }

    private static void Where_NotIn_IsResolved()
    {
        var pred = new SqlExpr.NotIn(new SqlExpr.Column(null, "id"),
            new[] { new SqlExpr.Literal(1L) });
        var stmt = SimpleSelect(new[] { Col(null, "name") }, "users") with { Where = pred };
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        ExpectIsType<SqlExpr.NotIn>(filt.Predicate);
    }

    private static void Where_Like_IsResolved()
    {
        var pred = new SqlExpr.Like(new SqlExpr.Column(null, "name"), "A%");
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with { Where = pred };
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        var like = ExpectIsType<SqlExpr.Like>(filt.Predicate);
        Expect(like.Pattern).ToBe("A%");
    }

    private static void Where_NotLike_IsResolved()
    {
        var pred = new SqlExpr.NotLike(new SqlExpr.Column(null, "name"), "B%");
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with { Where = pred };
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        ExpectIsType<SqlExpr.NotLike>(filt.Predicate);
    }

    private static void Where_UnaryOp_IsResolved()
    {
        var pred = new SqlExpr.UnaryOp(UnaryOperator.Not,
            new SqlExpr.BinaryOp(BinaryOperator.Eq,
                new SqlExpr.Column(null, "age"),
                new SqlExpr.Literal(0L)));
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with { Where = pred };
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        ExpectIsType<SqlExpr.UnaryOp>(filt.Predicate);
    }

    private static void Where_QualifiedColumn_IsResolved()
    {
        var pred = new SqlExpr.BinaryOp(BinaryOperator.Gt,
                       new SqlExpr.Column("users", "age"),
                       new SqlExpr.Literal(21L));
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with { Where = pred };
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        var bin  = ExpectIsType<SqlExpr.BinaryOp>(filt.Predicate);
        var col  = ExpectIsType<SqlExpr.Column>(bin.Left);
        Expect(col.Table).ToBe("users");
    }

    // ──────────────────────────────────────────────────────────────────────────
    // Error paths
    // ──────────────────────────────────────────────────────────────────────────

    private static void Insert_UnknownTable_Throws()
    {
        var ex = ExpectThrows<UnknownTableException>(() =>
            Planner().Plan(new InsertStatement("ghost", null, Array.Empty<IReadOnlyList<SqlExpr>>())));
        Expect(ex.Table).ToBe("ghost");
    }

    private static void Update_UnknownTable_Throws()
    {
        var ex = ExpectThrows<UnknownTableException>(() =>
            Planner().Plan(new UpdateStatement("ghost", Array.Empty<Assignment>(), null)));
        Expect(ex.Table).ToBe("ghost");
    }

    private static void Delete_UnknownTable_Throws()
    {
        var ex = ExpectThrows<UnknownTableException>(() =>
            Planner().Plan(new DeleteStatement("ghost", null)));
        Expect(ex.Table).ToBe("ghost");
    }

    private static void Where_UnknownColumn_Throws()
    {
        var pred = new SqlExpr.Column(null, "no_col");
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with { Where = pred };

        var ex = ExpectThrows<UnknownColumnException>(() => Planner().Plan(stmt));
        Expect(ex.Column).ToBe("no_col");
        Expect(ex.QualifyingTable).ToBeNull();
    }

    private static void Where_QualifiedUnknownTable_Throws()
    {
        var pred = new SqlExpr.Column("no_such", "id");
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with { Where = pred };

        Expect(() => Planner().Plan(stmt)).ToThrow<UnknownTableException>();
    }

    private static void Where_QualifiedUnknownColumn_Throws()
    {
        var pred = new SqlExpr.Column("users", "no_col");
        var stmt = SimpleSelect(new[] { Col(null, "id") }, "users") with { Where = pred };

        var ex = ExpectThrows<UnknownColumnException>(() => Planner().Plan(stmt));
        Expect(ex.Column).ToBe("no_col");
        Expect(ex.QualifyingTable).ToBe("users");
    }

    private static void Project_UnknownColumn_Throws()
    {
        var stmt = SimpleSelect(new[] { Col(null, "no_col") }, "users");
        Expect(() => Planner().Plan(stmt)).ToThrow<UnknownColumnException>();
    }

    private static void Join_UnknownTable_Throws()
    {
        var stmt = new SelectStatement(
            false, new[] { Col(null, "id") },
            new[] { ("users", (string?)null) },
            new[] { new JoinClause(JoinKind.Inner, "ghost", null, null) },
            null, Array.Empty<SqlExpr>(), null, Array.Empty<SortKey>(), null);

        Expect(() => Planner().Plan(stmt)).ToThrow<UnknownTableException>();
    }

    private static void MultiFrom_SecondUnknownTable_Throws()
    {
        var stmt = new SelectStatement(
            false, new[] { Col("users", "id") },
            new[] { ("users", (string?)null), ("ghost", (string?)null) },
            Array.Empty<JoinClause>(),
            null, Array.Empty<SqlExpr>(), null, Array.Empty<SortKey>(), null);

        Expect(() => Planner().Plan(stmt)).ToThrow<UnknownTableException>();
    }

    // ──────────────────────────────────────────────────────────────────────────
    // Structural tests
    // ──────────────────────────────────────────────────────────────────────────

    private static void TableAlias_IsThreadedThroughScope()
    {
        var stmt = new SelectStatement(
            false,
            new OutputColumn[] { new OutputColumn.Expr(new SqlExpr.Column("u", "name"), null) },
            new[] { ("users", (string?)"u") },
            Array.Empty<JoinClause>(),
            new SqlExpr.BinaryOp(BinaryOperator.Eq, new SqlExpr.Column("u", "id"), new SqlExpr.Literal(1L)),
            Array.Empty<SqlExpr>(), null, Array.Empty<SortKey>(), null);

        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var filt = ExpectIsType<FilterPlan>(proj.Input);
        var scan = ExpectIsType<ScanPlan>(filt.Input);
        Expect(scan.Alias).ToBe("u");
    }

    private static void SelectStar_IsPreservedInProject()
    {
        var stmt = SimpleSelect(new OutputColumn[] { new OutputColumn.Star() }, "users");
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        ExpectIsType<OutputColumn.Star>(proj.Columns[0]);
    }

    private static void MultiFrom_ProducesCrossJoin()
    {
        var stmt = new SelectStatement(
            false,
            new OutputColumn[] { Col("users", "id"), Col("orders", "amount") },
            new[] { ("users", (string?)null), ("orders", (string?)null) },
            Array.Empty<JoinClause>(),
            null, Array.Empty<SqlExpr>(), null, Array.Empty<SortKey>(), null);

        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var join = ExpectIsType<JoinPlan>(proj.Input);
        Expect(join.Kind).ToBe(JoinKind.Cross);
    }

    private static void DistinctOrderByLimit_Stack_Correctly()
    {
        var stmt = new SelectStatement(
            true,
            new[] { Col(null, "name") },
            new[] { ("users", (string?)null) },
            Array.Empty<JoinClause>(), null,
            Array.Empty<SqlExpr>(), null,
            new[] { new SortKey(new SqlExpr.Column(null, "name"), SortDir.Asc, NullOrder.NullsFirst) },
            new LimitClause(5L, null));

        var plan = Planner().Plan(stmt);

        var lim  = ExpectIsType<LimitPlan>(plan);
        var sort = ExpectIsType<SortPlan>(lim.Input);
        var dist = ExpectIsType<DistinctPlan>(sort.Input);
        ExpectIsType<ProjectPlan>(dist.Input);
    }

    private static void AggregateVariants_SumAvgMinMax_Collected()
    {
        var exprs = new[]
        {
            new SqlExpr.AggExpr(AggFunction.Sum, new AggArg.Expr(new SqlExpr.Column(null, "age")), false),
            new SqlExpr.AggExpr(AggFunction.Avg, new AggArg.Expr(new SqlExpr.Column(null, "age")), false),
            new SqlExpr.AggExpr(AggFunction.Min, new AggArg.Expr(new SqlExpr.Column(null, "age")), false),
            new SqlExpr.AggExpr(AggFunction.Max, new AggArg.Expr(new SqlExpr.Column(null, "age")), false),
        };

        var cols  = exprs.Select((e, i) => (OutputColumn)new OutputColumn.Expr(e, $"a{i}")).ToList();
        var stmt  = SimpleSelect(cols, "users");
        var plan  = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var agg  = ExpectIsType<AggregatePlan>(proj.Input);
        Expect(agg.Aggregates.Count).ToBe(4);
    }

    private static void CountDistinct_SetsDistinctFlag()
    {
        var aggExpr = new SqlExpr.AggExpr(AggFunction.Count,
            new AggArg.Expr(new SqlExpr.Column(null, "name")), true);
        var stmt = SimpleSelect(
            new[] { (OutputColumn)new OutputColumn.Expr(aggExpr, "cnt") }, "users");
        var plan = Planner().Plan(stmt);

        var proj = ExpectIsType<ProjectPlan>(plan);
        var agg  = ExpectIsType<AggregatePlan>(proj.Input);
        Expect(agg.Aggregates.Any(a => a.Distinct)).ToBeTrue();
    }
}
