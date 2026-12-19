// Test suite for sql-csv-source.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.sqlcsvsource

import com.codingadventures.sqlexecutionengine.SqlExecutionException
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import java.nio.file.Path
import kotlin.system.exitProcess

private fun fixtures(): Path {
    val resource = checkNotNull(CsvDataSource::class.java.getResource("/fixtures/employees.csv"))
    return Path.of(resource.toURI()).parent
}

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("sql-csv-source/exposesSchemaInHeaderOrder") {
        val source = CsvDataSource(fixtures())

        expect(source.schema("employees")).toBe(listOf("id", "name", "dept_id", "salary", "active"))
        expect(source.schema("departments")).toBe(listOf("id", "name", "budget"))
        Verdict.Pass
    }

    suite.add("sql-csv-source/scansRowsWithCoercedValues") {
        val rows = CsvDataSource(fixtures()).scan("employees")

        expect(rows.size).toBe(4)
        val alice = rows[0]
        expect(alice["id"]).toBe(1L)
        expect(alice["name"]).toBe("Alice")
        expect(alice["salary"]).toBe(90000L)
        expect(alice["active"]).toBe(true)
        expect(rows[3]["dept_id"]).toBeNull()
        Verdict.Pass
    }

    suite.add("sql-csv-source/executesSelectsAgainstCsvFiles") {
        val result = SqlCsvSource.executeCsv(
            "SELECT name, salary FROM employees WHERE active = true AND salary > 70000 ORDER BY salary DESC",
            fixtures()
        )

        expect(result.columns).toBe(listOf("name", "salary"))
        expect(result.rows[0]).toBe(listOf("Alice", 90000L))
        expect(result.rows[1]).toBe(listOf("Bob", 75000L))
        Verdict.Pass
    }

    suite.add("sql-csv-source/supportsNullPredicates") {
        val result = SqlCsvSource.executeCsv("SELECT name FROM employees WHERE dept_id IS NULL", fixtures())

        expect(result.rows).toBe(listOf(listOf("Dave")))
        Verdict.Pass
    }

    suite.add("sql-csv-source/supportsJoinsAcrossCsvFiles") {
        val result = SqlCsvSource.executeCsv(
            """
            SELECT e.name AS emp_name, d.name AS dept_name
            FROM employees AS e
            INNER JOIN departments AS d ON e.dept_id = d.id
            ORDER BY e.id
            """.trimIndent(),
            fixtures()
        )

        expect(result.columns).toBe(listOf("emp_name", "dept_name"))
        expect(result.rows[0]).toBe(listOf("Alice", "Engineering"))
        expect(result.rows[1]).toBe(listOf("Bob", "Marketing"))
        expect(result.rows[2]).toBe(listOf("Carol", "Engineering"))
        Verdict.Pass
    }

    suite.add("sql-csv-source/supportsGroupingAggregatesLimitAndOffset") {
        val result = SqlCsvSource.executeCsv(
            "SELECT dept_id, COUNT(*) AS cnt FROM employees WHERE dept_id IS NOT NULL GROUP BY dept_id ORDER BY dept_id LIMIT 2",
            fixtures()
        )

        // dept_id is coerced to Long by CsvDataSource; COUNT(*) returns Int from List.size.
        // listOf(1L, 2) would widen 2 to Long via Kotlin literal coercion, so we use
        // explicit List<Any?> to keep the Int intact and match what the engine returns.
        expect(result.columns).toBe(listOf("dept_id", "cnt"))
        expect(result.rows[0]).toBe(listOf<Any?>(1L, 2))
        expect(result.rows[1]).toBe(listOf<Any?>(2L, 1))
        Verdict.Pass
    }

    suite.add("sql-csv-source/reportsMissingTablesThroughEngineErrors") {
        var ex: SqlExecutionException? = null
        try {
            SqlCsvSource.executeCsv("SELECT * FROM no_such_table", fixtures())
            throw AssertionError("expected SqlExecutionException to be thrown")
        } catch (e: SqlExecutionException) {
            ex = e
        }

        expect(ex!!.message!!.contains("table not found: no_such_table")).toBeTrue()
        val result = SqlCsvSource.tryExecuteCsv("SELECT * FROM no_such_table", fixtures())
        expect(result.ok).toBe(false)
        expect(result.error).toBeNotNull()
        Verdict.Pass
    }

    suite.add("sql-csv-source/coercesScalarValues") {
        expect(CsvDataSource.coerce("")).toBeNull()
        expect(CsvDataSource.coerce("TRUE")).toBe(true)
        expect(CsvDataSource.coerce("false")).toBe(false)
        expect(CsvDataSource.coerce("42")).toBe(42L)
        expect(CsvDataSource.coerce("-5")).toBe(-5L)
        expect(CsvDataSource.coerce("3.14")).toBe(3.14)
        expect(CsvDataSource.coerce("123abc")).toBe("123abc")
        expect(CsvDataSource.coerce("hello") is String).toBeTrue()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
