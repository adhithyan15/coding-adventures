package com.codingadventures.sqlexecutionengine

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerSqlExecutionEngineTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private fun row(vararg pairs: Any?): Map<String, Any?> {
    val row = linkedMapOf<String, Any?>()
    var index = 0
    while (index < pairs.size) {
        row[pairs[index] as String] = pairs[index + 1]
        index += 2
    }
    return row
}

private fun dataSource(): InMemoryDataSource =
    InMemoryDataSource()
        .addTable(
            "employees",
            listOf("id", "name", "dept", "salary", "active"),
            listOf(
                row("id", 1L, "name", "Alice", "dept", "Engineering", "salary", 95000L, "active", true),
                row("id", 2L, "name", "Bob", "dept", "Marketing", "salary", 72000L, "active", true),
                row("id", 3L, "name", "Carol", "dept", "Engineering", "salary", 88000L, "active", false),
                row("id", 4L, "name", "Dave", "dept", null, "salary", 60000L, "active", true),
                row("id", 5L, "name", "Eve", "dept", "HR", "salary", 70000L, "active", false),
            ),
        )
        .addTable(
            "departments",
            listOf("dept", "budget"),
            listOf(
                row("dept", "Engineering", "budget", 500000L),
                row("dept", "Marketing", "budget", 200000L),
                row("dept", "HR", "budget", 150000L),
            ),
        )

internal fun registerSqlExecutionEngineTests(suite: Suite) {
    suite.add("sql_execution_engine/scans_in_memory_tables") {
        val source = dataSource()
        expect(source.schema("employees")).toBe(listOf("id", "name", "dept", "salary", "active"))
        expect(source.scan("employees").size).toBe(5)
        expectThrown { source.schema("missing") }.toThrow<SqlExecutionException>()
        Verdict.PASS
    }

    suite.add("sql_execution_engine/selects_and_filters_rows") {
        val result = SqlExecutionEngine.execute(
            "SELECT name, salary FROM employees WHERE active = true AND salary >= 70000 ORDER BY salary DESC",
            dataSource(),
        )
        expect(result.columns).toBe(listOf("name", "salary"))
        expect(result.rows[0]).toBe(listOf("Alice", 95000L))
        expect(result.rows[1]).toBe(listOf("Bob", 72000L))
        Verdict.PASS
    }

    suite.add("sql_execution_engine/supports_null_predicates_and_like") {
        val nullResult = SqlExecutionEngine.execute("SELECT name FROM employees WHERE dept IS NULL", dataSource())
        expect(nullResult.rows).toBe(listOf(listOf("Dave")))

        val likeResult = SqlExecutionEngine.execute("SELECT name FROM employees WHERE name LIKE 'A%'", dataSource())
        expect(likeResult.rows).toBe(listOf(listOf("Alice")))
        Verdict.PASS
    }

    suite.add("sql_execution_engine/supports_joins") {
        val result = SqlExecutionEngine.execute(
            "SELECT e.name, d.budget FROM employees AS e INNER JOIN departments AS d ON e.dept = d.dept ORDER BY e.id",
            dataSource(),
        )
        expect(result.columns).toBe(listOf("name", "budget"))
        expect(result.rows.size).toBe(4)
        expect(result.rows[0]).toBe(listOf("Alice", 500000L))
        expect(result.rows[3]).toBe(listOf("Eve", 150000L))
        Verdict.PASS
    }

    suite.add("sql_execution_engine/supports_grouping_and_aggregates") {
        val result = SqlExecutionEngine.execute(
            "SELECT dept, COUNT(*) AS cnt, SUM(salary) AS total FROM employees WHERE dept IS NOT NULL GROUP BY dept HAVING COUNT(*) >= 1 ORDER BY dept",
            dataSource(),
        )
        expect(result.columns).toBe(listOf("dept", "cnt", "total"))
        expect(result.rows[0]).toBe(listOf("Engineering", 2, 183000.0))
        expect(result.rows[1]).toBe(listOf("HR", 1, 70000.0))
        expect(result.rows[2]).toBe(listOf("Marketing", 1, 72000.0))
        Verdict.PASS
    }

    suite.add("sql_execution_engine/supports_distinct_limit_and_offset") {
        val result = SqlExecutionEngine.execute(
            "SELECT DISTINCT dept FROM employees WHERE dept IS NOT NULL ORDER BY dept LIMIT 2 OFFSET 1",
            dataSource(),
        )
        expect(result.columns).toBe(listOf("dept"))
        expect(result.rows).toBe(listOf(listOf("HR"), listOf("Marketing")))
        Verdict.PASS
    }

    suite.add("sql_execution_engine/reports_errors_through_try_execute") {
        val result = SqlExecutionEngine.tryExecute("SELECT * FROM ghosts", dataSource())
        expect(result.ok).toBeFalse()
        expect(result.error).toBeNotNull()
        Verdict.PASS
    }

    suite.add("sql_execution_engine/select_star_uses_bare_columns") {
        val result = SqlExecutionEngine.execute("SELECT * FROM employees WHERE id = 1", dataSource())
        expect(result.columns).toBe(listOf("active", "dept", "id", "name", "salary"))
        expect(result.rows[0]).toBe(listOf(true, "Engineering", 1L, "Alice", 95000L))
        Verdict.PASS
    }
}
