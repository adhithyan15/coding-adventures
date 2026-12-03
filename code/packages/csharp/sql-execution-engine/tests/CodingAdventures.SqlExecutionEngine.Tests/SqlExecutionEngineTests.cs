using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.SqlExecutionEngine.Tests;

public static class SqlExecutionEngineTests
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
        Register(suite, "scans-in-memory-tables", ScansInMemoryTables);
        Register(suite, "selects-and-filters-rows", SelectsAndFiltersRows);
        Register(suite, "supports-null-predicates-and-like", SupportsNullPredicatesAndLike);
        Register(suite, "supports-joins", SupportsJoins);
        Register(suite, "supports-grouping-and-aggregates", SupportsGroupingAndAggregates);
        Register(suite, "supports-distinct-limit-and-offset", SupportsDistinctLimitAndOffset);
        Register(suite, "reports-errors-through-try-execute", ReportsErrorsThroughTryExecute);
        Register(suite, "select-star-uses-bare-columns", SelectStarUsesBareColumns);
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

    private static void ScansInMemoryTables()
    {
        var source = DataSource();

        Expect(source.Schema("employees")).ToEqual(new[] { "id", "name", "dept", "salary", "active" });
        Expect(source.Scan("employees").Count).ToBe(5);
        Expect(() => source.Schema("missing")).ToThrow<SqlExecutionException>();
    }

    private static void SelectsAndFiltersRows()
    {
        var result = SqlExecutionEngine.Execute(
            "SELECT name, salary FROM employees WHERE active = true AND salary >= 70000 ORDER BY salary DESC",
            DataSource());

        Expect(result.Columns).ToEqual(new[] { "name", "salary" });
        Expect(result.Rows[0]).ToEqual(new object?[] { "Alice", 95_000 });
        Expect(result.Rows[1]).ToEqual(new object?[] { "Bob", 72_000 });
    }

    private static void SupportsNullPredicatesAndLike()
    {
        var nullResult = SqlExecutionEngine.Execute("SELECT name FROM employees WHERE dept IS NULL", DataSource());
        Expect(nullResult.Rows[0]).ToEqual(new object?[] { "Dave" });

        var likeResult = SqlExecutionEngine.Execute("SELECT name FROM employees WHERE name LIKE 'A%'", DataSource());
        Expect(likeResult.Rows[0]).ToEqual(new object?[] { "Alice" });
    }

    private static void SupportsJoins()
    {
        var result = SqlExecutionEngine.Execute(
            "SELECT e.name, d.budget FROM employees AS e INNER JOIN departments AS d ON e.dept = d.dept ORDER BY e.id",
            DataSource());

        Expect(result.Columns).ToEqual(new[] { "name", "budget" });
        Expect(result.Rows.Count).ToBe(4);
        Expect(result.Rows[0]).ToEqual(new object?[] { "Alice", 500_000 });
        Expect(result.Rows[3]).ToEqual(new object?[] { "Eve", 150_000 });
    }

    private static void SupportsGroupingAndAggregates()
    {
        var result = SqlExecutionEngine.Execute(
            "SELECT dept, COUNT(*) AS cnt, SUM(salary) AS total FROM employees WHERE dept IS NOT NULL GROUP BY dept HAVING COUNT(*) >= 1 ORDER BY dept",
            DataSource());

        Expect(result.Columns).ToEqual(new[] { "dept", "cnt", "total" });
        Expect(result.Rows[0]).ToEqual(new object?[] { "Engineering", 2, 183_000.0 });
        Expect(result.Rows[1]).ToEqual(new object?[] { "HR", 1, 70_000.0 });
        Expect(result.Rows[2]).ToEqual(new object?[] { "Marketing", 1, 72_000.0 });
    }

    private static void SupportsDistinctLimitAndOffset()
    {
        var result = SqlExecutionEngine.Execute(
            "SELECT DISTINCT dept FROM employees WHERE dept IS NOT NULL ORDER BY dept LIMIT 2 OFFSET 1",
            DataSource());

        Expect(result.Columns).ToEqual(new[] { "dept" });
        Expect(result.Rows[0]).ToEqual(new object?[] { "HR" });
        Expect(result.Rows[1]).ToEqual(new object?[] { "Marketing" });
    }

    private static void ReportsErrorsThroughTryExecute()
    {
        var result = SqlExecutionEngine.TryExecute("SELECT * FROM ghosts", DataSource());

        Expect(result.Ok).ToBeFalse();
        Expect(result.Error).ToNotBeNull();
        Expect(result.Error!).ToContain("table not found: ghosts");
    }

    private static void SelectStarUsesBareColumns()
    {
        var result = SqlExecutionEngine.Execute("SELECT * FROM employees WHERE id = 1", DataSource());

        Expect(result.Columns).ToEqual(new[] { "active", "dept", "id", "name", "salary" });
        Expect(result.Rows[0]).ToEqual(new object?[] { true, "Engineering", 1, "Alice", 95_000 });
    }

    private static InMemoryDataSource DataSource()
    {
        return new InMemoryDataSource()
            .AddTable(
                "employees",
                new[] { "id", "name", "dept", "salary", "active" },
                new[]
                {
                    Row("id", 1, "name", "Alice", "dept", "Engineering", "salary", 95_000, "active", true),
                    Row("id", 2, "name", "Bob", "dept", "Marketing", "salary", 72_000, "active", true),
                    Row("id", 3, "name", "Carol", "dept", "Engineering", "salary", 88_000, "active", false),
                    Row("id", 4, "name", "Dave", "dept", null, "salary", 60_000, "active", true),
                    Row("id", 5, "name", "Eve", "dept", "HR", "salary", 70_000, "active", false),
                })
            .AddTable(
                "departments",
                new[] { "dept", "budget" },
                new[]
                {
                    Row("dept", "Engineering", "budget", 500_000),
                    Row("dept", "Marketing", "budget", 200_000),
                    Row("dept", "HR", "budget", 150_000),
                });
    }

    private static IReadOnlyDictionary<string, object?> Row(params object?[] pairs)
    {
        var row = new Dictionary<string, object?>(StringComparer.Ordinal);
        for (var index = 0; index < pairs.Length; index += 2)
        {
            row[(string)pairs[index]!] = pairs[index + 1];
        }
        return row;
    }
}
