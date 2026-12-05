package com.codingadventures.sqlexecutionengine;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;
import java.util.Map;

import static com.codingadventures.sqlexecutionengine.SqlExecutionEngine.execute;
import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

public final class SqlExecutionEngineTest {

    private SqlExecutionEngineTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static SqlExecutionEngine.InMemoryDataSource dataSource() {
        return new SqlExecutionEngine.InMemoryDataSource()
            .addTable(
                "employees",
                List.of("id", "name", "dept", "salary", "active"),
                List.of(
                    row("id", 1, "name", "Alice", "dept", "Engineering", "salary", 95_000, "active", true),
                    row("id", 2, "name", "Bob", "dept", "Marketing", "salary", 72_000, "active", true),
                    row("id", 3, "name", "Carol", "dept", "Engineering", "salary", 88_000, "active", false),
                    row("id", 4, "name", "Dave", "dept", null, "salary", 60_000, "active", true),
                    row("id", 5, "name", "Eve", "dept", "HR", "salary", 70_000, "active", false)
                )
            )
            .addTable(
                "departments",
                List.of("dept", "budget"),
                List.of(
                    row("dept", "Engineering", "budget", 500_000),
                    row("dept", "Marketing", "budget", 200_000),
                    row("dept", "HR", "budget", 150_000)
                )
            );
    }

    static void register(Suite suite) {
        suite.add("sql_execution_engine/scans_in_memory_tables", ctx -> {
            var source = dataSource();

            expect(source.schema("employees")).toEqual(List.of("id", "name", "dept", "salary", "active"));
            expect(source.scan("employees").size()).toBe(5);
            expectThrown(() -> source.schema("missing"))
                .toThrow(SqlExecutionEngine.SqlExecutionException.class);
            return Verdict.PASS;
        });

        suite.add("sql_execution_engine/selects_and_filters_rows", ctx -> {
            var result = execute(
                "SELECT name, salary FROM employees WHERE active = true AND salary >= 70000 ORDER BY salary DESC",
                dataSource()
            );

            expect(result.columns()).toEqual(List.of("name", "salary"));
            expect(result.rows().get(0)).toEqual(List.of("Alice", 95_000));
            expect(result.rows().get(1)).toEqual(List.of("Bob", 72_000));
            return Verdict.PASS;
        });

        suite.add("sql_execution_engine/supports_null_predicates_and_like", ctx -> {
            var nullResult = execute("SELECT name FROM employees WHERE dept IS NULL", dataSource());
            expect(nullResult.rows()).toEqual(List.of(List.of("Dave")));

            var likeResult = execute("SELECT name FROM employees WHERE name LIKE 'A%'", dataSource());
            expect(likeResult.rows()).toEqual(List.of(List.of("Alice")));
            return Verdict.PASS;
        });

        suite.add("sql_execution_engine/supports_joins", ctx -> {
            var result = execute(
                "SELECT e.name, d.budget FROM employees AS e INNER JOIN departments AS d ON e.dept = d.dept ORDER BY e.id",
                dataSource()
            );

            expect(result.columns()).toEqual(List.of("name", "budget"));
            expect(result.rows().size()).toBe(4);
            expect(result.rows().get(0)).toEqual(List.of("Alice", 500_000));
            expect(result.rows().get(3)).toEqual(List.of("Eve", 150_000));
            return Verdict.PASS;
        });

        suite.add("sql_execution_engine/supports_grouping_and_aggregates", ctx -> {
            var result = execute(
                "SELECT dept, COUNT(*) AS cnt, SUM(salary) AS total FROM employees WHERE dept IS NOT NULL GROUP BY dept HAVING COUNT(*) >= 1 ORDER BY dept",
                dataSource()
            );

            expect(result.columns()).toEqual(List.of("dept", "cnt", "total"));
            expect(result.rows().get(0)).toEqual(List.of("Engineering", 2, 183_000.0));
            expect(result.rows().get(1)).toEqual(List.of("HR", 1, 70_000.0));
            expect(result.rows().get(2)).toEqual(List.of("Marketing", 1, 72_000.0));
            return Verdict.PASS;
        });

        suite.add("sql_execution_engine/supports_distinct_limit_and_offset", ctx -> {
            var result = execute(
                "SELECT DISTINCT dept FROM employees WHERE dept IS NOT NULL ORDER BY dept LIMIT 2 OFFSET 1",
                dataSource());

            expect(result.columns()).toEqual(List.of("dept"));
            expect(result.rows()).toEqual(List.of(List.of("HR"), List.of("Marketing")));
            return Verdict.PASS;
        });

        suite.add("sql_execution_engine/reports_errors_through_try_execute", ctx -> {
            var result = SqlExecutionEngine.tryExecute("SELECT * FROM ghosts", dataSource());

            expect(result.ok()).toBeFalse();
            expect(result.error()).toBeNotNull();
            expect(result.error()).toContain("table not found: ghosts");
            return Verdict.PASS;
        });

        suite.add("sql_execution_engine/select_star_uses_bare_columns", ctx -> {
            var result = execute("SELECT * FROM employees WHERE id = 1", dataSource());

            expect(result.columns()).toEqual(List.of("active", "dept", "id", "name", "salary"));
            expect(result.rows().get(0)).toEqual(List.of(true, "Engineering", 1, "Alice", 95_000));
            return Verdict.PASS;
        });
    }

    private static Map<String, Object> row(Object... pairs) {
        var row = new java.util.LinkedHashMap<String, Object>();
        for (int index = 0; index < pairs.length; index += 2) {
            row.put((String) pairs[index], pairs[index + 1]);
        }
        return row;
    }
}
