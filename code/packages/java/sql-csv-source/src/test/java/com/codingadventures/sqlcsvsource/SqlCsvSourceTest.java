package com.codingadventures.sqlcsvsource;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

import com.codingadventures.sqlexecutionengine.SqlExecutionEngine;

import java.net.URISyntaxException;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;

import static com.codingadventures.sqlcsvsource.SqlCsvSource.executeCsv;

/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class SqlCsvSourceTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "exposesSchemaInHeaderOrder", SqlCsvSourceTest::exposesSchemaInHeaderOrder);
        add(suite, "scansRowsWithCoercedValues", SqlCsvSourceTest::scansRowsWithCoercedValues);
        add(suite, "executesSelectsAgainstCsvFiles", SqlCsvSourceTest::executesSelectsAgainstCsvFiles);
        add(suite, "supportsNullPredicates", SqlCsvSourceTest::supportsNullPredicates);
        add(suite, "supportsJoinsAcrossCsvFiles", SqlCsvSourceTest::supportsJoinsAcrossCsvFiles);
        add(suite, "supportsGroupingAggregatesLimitAndOffset", SqlCsvSourceTest::supportsGroupingAggregatesLimitAndOffset);
        add(suite, "reportsMissingTablesThroughEngineErrors", SqlCsvSourceTest::reportsMissingTablesThroughEngineErrors);
        add(suite, "coercesScalarValues", SqlCsvSourceTest::coercesScalarValues);
    }

    private static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unexpected " + t);
            }
        });
    }

    /** Asserts the runtime type and returns the value narrowed to it. */
    private static <T> T instanceOf(Class<T> type, Object value) {
        expect(value).toBeInstanceOf(type);
        return type.cast(value);
    }

    /** Asserts the action throws {@code type} (or a subtype) and returns the exception. */
    private static <T extends Throwable> T thrown(Class<T> type, Expect.ThrowingRunnable action) {
        try {
            action.run();
        } catch (Throwable t) {
            expect(t).toBeInstanceOf(type);
            return type.cast(t);
        }
        throw new BootstrapAssertionError("expected " + type.getName() + " but nothing was thrown");
    }

    private static Path fixtures() {
        try {
            return Path.of(SqlCsvSourceTest.class.getResource("/fixtures/employees.csv").toURI()).getParent();
        } catch (URISyntaxException ex) {
            throw new AssertionError(ex);
        }
    }

    static void exposesSchemaInHeaderOrder() {
        var source = new SqlCsvSource.CsvDataSource(fixtures());

        expect(source.schema("employees")).toBe(List.of("id", "name", "dept_id", "salary", "active"));
        expect(source.schema("departments")).toBe(List.of("id", "name", "budget"));
    }

    static void scansRowsWithCoercedValues() {
        var rows = new SqlCsvSource.CsvDataSource(fixtures()).scan("employees");

        expect(rows.size()).toBe(4);
        Map<String, Object> alice = rows.get(0);
        expect(alice.get("id")).toBe(1L);
        expect(alice.get("name")).toBe("Alice");
        expect(alice.get("salary")).toBe(90_000L);
        expect(alice.get("active")).toBe(true);

        Map<String, Object> dave = rows.get(3);
        expect(dave.get("name")).toBe("Dave");
        expect(dave.get("dept_id")).toBeNull();
    }

    static void executesSelectsAgainstCsvFiles() {
        var result = executeCsv(
            "SELECT name, salary FROM employees WHERE active = true AND salary > 70000 ORDER BY salary DESC",
            fixtures()
        );

        expect(result.columns()).toBe(List.of("name", "salary"));
        expect(result.rows().get(0)).toBe(List.of("Alice", 90_000L));
        expect(result.rows().get(1)).toBe(List.of("Bob", 75_000L));
    }

    static void supportsNullPredicates() {
        var result = executeCsv("SELECT name FROM employees WHERE dept_id IS NULL", fixtures());

        expect(result.rows()).toBe(List.of(List.of("Dave")));
    }

    static void supportsJoinsAcrossCsvFiles() {
        var result = executeCsv("""
            SELECT e.name AS emp_name, d.name AS dept_name
            FROM employees AS e
            INNER JOIN departments AS d ON e.dept_id = d.id
            ORDER BY e.id
            """, fixtures());

        expect(result.columns()).toBe(List.of("emp_name", "dept_name"));
        expect(result.rows().get(0)).toBe(List.of("Alice", "Engineering"));
        expect(result.rows().get(1)).toBe(List.of("Bob", "Marketing"));
        expect(result.rows().get(2)).toBe(List.of("Carol", "Engineering"));
    }

    static void supportsGroupingAggregatesLimitAndOffset() {
        var result = executeCsv(
            "SELECT dept_id, COUNT(*) AS cnt FROM employees WHERE dept_id IS NOT NULL GROUP BY dept_id ORDER BY dept_id LIMIT 2",
            fixtures()
        );

        expect(result.columns()).toBe(List.of("dept_id", "cnt"));
        expect(result.rows().get(0)).toBe(List.of(1L, 2));
        expect(result.rows().get(1)).toBe(List.of(2L, 1));
    }

    static void reportsMissingTablesThroughEngineErrors() {
        var ex = thrown(SqlExecutionEngine.SqlExecutionException.class, () -> executeCsv("SELECT * FROM no_such_table", fixtures()));

        expect(ex.getMessage().contains("table not found: no_such_table")).toBeTrue();
        var result = SqlCsvSource.tryExecuteCsv("SELECT * FROM no_such_table", fixtures());
        expect(result.ok()).toBe(false);
        expect(result.error()).toBeNotNull();
    }

    static void coercesScalarValues() {
        expect(SqlCsvSource.coerce("")).toBeNull();
        expect(SqlCsvSource.coerce("TRUE")).toBe(true);
        expect(SqlCsvSource.coerce("false")).toBe(false);
        expect(SqlCsvSource.coerce("42")).toBe(42L);
        expect(SqlCsvSource.coerce("-5")).toBe(-5L);
        expect(SqlCsvSource.coerce("3.14")).toBe(3.14);
        expect(SqlCsvSource.coerce("123abc")).toBe("123abc");
        instanceOf(String.class, SqlCsvSource.coerce("hello"));
    }
}
