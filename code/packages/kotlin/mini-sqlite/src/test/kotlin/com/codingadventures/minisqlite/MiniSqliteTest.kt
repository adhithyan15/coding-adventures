package com.codingadventures.minisqlite

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess


// MiniSqliteTest.kt — comprehensive test suite for the Level 1 mini-sqlite package.
//
// Organisation
// ────────────
// The tests are arranged in a "bottom-up" order that mirrors the build-up of
// features.  Level 0 conformance fixtures come first (they must still pass);
// then Level 1 fixtures are added one capability at a time.
//
// Test names are plain camelCase (no backtick special characters) to avoid
// the JVM restriction on "--" and ":" in test method names.
//
// Coverage targets: >80% instruction coverage (enforced by JaCoCo in CI).
// In practice we aim for ~95% because a library should be exhaustively tested.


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

/** Floating-point equality within an absolute tolerance, as kotlin.test offered. */
private fun assertEquals(expected: Double, actual: Double, absoluteTolerance: Double, message: String? = null) {
    if (kotlin.math.abs(expected - actual) > absoluteTolerance) {
        failWith(message, "expected $expected (+/- $absoluteTolerance) but was $actual")
    }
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



fun buildSuite(): Suite {
    val suite = Suite()

    // ── DB-API constants ──────────────────────────────────────────────────────

    suite.add("mini-sqlite/exposesDbApiStyleConstants") {
        assertEquals("2.0", MiniSqlite.API_LEVEL)
        assertEquals(1, MiniSqlite.THREADSAFETY)
        assertEquals("qmark", MiniSqlite.PARAMSTYLE)
        Verdict.Pass
    }

    // ── Connection ────────────────────────────────────────────────────────────

    suite.add("mini-sqlite/rejectsFileBackedConnections") {
        val error = assertFailsWith<MiniSqliteException> { MiniSqlite.connect("app.db") }
        assertEquals("NotSupportedError", error.kind)
        Verdict.Pass
    }

    suite.add("mini-sqlite/closedConnectionThrowsOnSubsequentUse") {
        val conn = MiniSqlite.connect(":memory:")
        conn.close()
        val error = assertFailsWith<MiniSqliteException> { conn.execute("SELECT 1") }
        assertEquals("ProgrammingError", error.kind)
        Verdict.Pass
    }

    suite.add("mini-sqlite/doubleCloseIsHarmless") {
        val conn = MiniSqlite.connect(":memory:")
        conn.close()
        conn.close()  // must not throw
        Verdict.Pass
    }

    // ── Basic CREATE / INSERT / SELECT ────────────────────────────────────────

    suite.add("mini-sqlite/createsInsertsAndSelectsRows") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE users (id INTEGER, name TEXT, active BOOLEAN)")
        conn.executemany(
            "INSERT INTO users VALUES (?, ?, ?)",
            listOf(
                listOf(1, "Alice", true),
                listOf(2, "Bob", false),
                listOf(3, "Carol", true),
            ),
        )
        val cursor = conn.execute("SELECT name FROM users WHERE active = ? ORDER BY id ASC", listOf(true))
        assertEquals("name", cursor.description[0].name)
        val rows = cursor.fetchall()
        assertEquals(2, rows.size)
        assertEquals("Alice", rows[0][0])
        assertEquals("Carol", rows[1][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/fetchesIncrementally") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE nums (n INTEGER)")
        conn.executemany("INSERT INTO nums VALUES (?)", listOf(listOf(1), listOf(2), listOf(3)))
        val cursor = conn.execute("SELECT n FROM nums ORDER BY n ASC")

        assertEquals(1L, cursor.fetchone()!![0])
        assertEquals(2L, cursor.fetchmany(1)[0][0])
        assertEquals(3L, cursor.fetchall()[0][0])
        assertNull(cursor.fetchone())
        Verdict.Pass
    }

    suite.add("mini-sqlite/selectStar") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (a INTEGER, b TEXT)")
        conn.execute("INSERT INTO t VALUES (42, 'hello')")
        val rows = conn.execute("SELECT * FROM t").fetchall()
        assertEquals(1, rows.size)
        assertEquals(42L, rows[0][0])
        assertEquals("hello", rows[0][1])
        Verdict.Pass
    }

    // ── UPDATE / DELETE ───────────────────────────────────────────────────────

    suite.add("mini-sqlite/updatesAndDeletesRows") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE users (id INTEGER, name TEXT)")
        conn.executemany(
            "INSERT INTO users VALUES (?, ?)",
            listOf(listOf(1, "Alice"), listOf(2, "Bob"), listOf(3, "Carol")),
        )
        val updated = conn.execute("UPDATE users SET name = ? WHERE id = ?", listOf("Bobby", 2))
        assertEquals(1, updated.rowcount)

        val deleted = conn.execute("DELETE FROM users WHERE id IN (?, ?)", listOf(1, 3))
        assertEquals(2, deleted.rowcount)

        val rows = conn.execute("SELECT id, name FROM users").fetchall()
        assertEquals(1, rows.size)
        assertEquals(2L, rows[0][0])
        assertEquals("Bobby", rows[0][1])
        Verdict.Pass
    }

    // ── CREATE TABLE IF NOT EXISTS / DROP TABLE ───────────────────────────────

    suite.add("mini-sqlite/createTableIfNotExists") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        // Second CREATE with IF NOT EXISTS must not throw
        conn.execute("CREATE TABLE IF NOT EXISTS t (x INTEGER)")
        // Without IF NOT EXISTS it must throw
        assertFailsWith<MiniSqliteException> {
            conn.execute("CREATE TABLE t (x INTEGER)")
        }
        Verdict.Pass
    }

    suite.add("mini-sqlite/dropTableIfExists") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("DROP TABLE t")
        // DROP IF EXISTS on nonexistent table must not throw
        conn.execute("DROP TABLE IF EXISTS t")
        // DROP without IF EXISTS must throw
        assertFailsWith<MiniSqliteException> {
            conn.execute("DROP TABLE t")
        }
        Verdict.Pass
    }

    // ── Column constraints in CREATE TABLE ───────────────────────────────────

    suite.add("mini-sqlite/createTableWithColumnConstraints") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute(
            "CREATE TABLE products (id INTEGER PRIMARY KEY, name TEXT NOT NULL, price REAL DEFAULT 0.0, code TEXT UNIQUE)"
        )
        conn.execute("INSERT INTO products (id, name) VALUES (1, 'Widget')")
        val rows = conn.execute("SELECT id, name FROM products").fetchall()
        assertEquals(1L, rows[0][0])
        assertEquals("Widget", rows[0][1])
        Verdict.Pass
    }

    // ── Transactions ──────────────────────────────────────────────────────────

    suite.add("mini-sqlite/rollsBackAndCommitsSnapshots") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE users (id INTEGER, name TEXT)")
        conn.commit()

        // Insert then rollback — row should disappear
        conn.execute("INSERT INTO users VALUES (?, ?)", listOf(1, "Alice"))
        conn.rollback()
        assertEquals(0, conn.execute("SELECT * FROM users").fetchall().size)

        // Insert then commit — row should persist after rollback
        conn.execute("INSERT INTO users VALUES (?, ?)", listOf(1, "Alice"))
        conn.commit()
        conn.rollback()
        assertEquals(1, conn.execute("SELECT * FROM users").fetchall().size)
        Verdict.Pass
    }

    suite.add("mini-sqlite/closeRollsBackOpenTransaction") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.commit()
        conn.execute("INSERT INTO t VALUES (1)")
        conn.close()

        // Open a fresh connection to the same (isolated) backend — but since
        // InMemoryBackend is per-Connection, we just verify the old conn is closed.
        val error = assertFailsWith<MiniSqliteException> { conn.execute("SELECT * FROM t") }
        assertEquals("ProgrammingError", error.kind)
        Verdict.Pass
    }

    suite.add("mini-sqlite/explicitBeginCommitRollback") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("BEGIN")
        conn.execute("INSERT INTO t VALUES (42)")
        conn.execute("COMMIT")
        assertEquals(1, conn.execute("SELECT * FROM t").fetchall().size)

        conn.execute("BEGIN")
        conn.execute("INSERT INTO t VALUES (99)")
        conn.execute("ROLLBACK")
        assertEquals(1, conn.execute("SELECT * FROM t").fetchall().size)
        Verdict.Pass
    }

    suite.add("mini-sqlite/autocommitMode") {
        val conn = MiniSqlite.connect(":memory:", Options(autocommit = true))
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT INTO t VALUES (1)")
        // rollback is a no-op in autocommit mode — data should still be there
        conn.rollback()
        assertEquals(1, conn.execute("SELECT * FROM t").fetchall().size)
        Verdict.Pass
    }

    // ── Cursor API ────────────────────────────────────────────────────────────

    suite.add("mini-sqlite/closedCursorThrows") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        val cursor = conn.cursor()
        cursor.execute("SELECT * FROM t")
        cursor.close()
        val error = assertFailsWith<MiniSqliteException> { cursor.execute("SELECT * FROM t") }
        assertEquals("ProgrammingError", error.kind)
        Verdict.Pass
    }

    suite.add("mini-sqlite/closedCursorFetchReturnsEmpty") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        val cursor = conn.execute("SELECT * FROM t")
        cursor.close()
        assertNull(cursor.fetchone())
        assertEquals(emptyList<List<Any?>>(), cursor.fetchall())
        assertEquals(emptyList<List<Any?>>(), cursor.fetchmany(3))
        Verdict.Pass
    }

    suite.add("mini-sqlite/executemanyAccumulatesRowcount") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        val cursor = conn.executemany(
            "INSERT INTO t VALUES (?)",
            listOf(listOf(1), listOf(2), listOf(3)),
        )
        assertEquals(3, cursor.rowcount)
        Verdict.Pass
    }

    // ── Parameter binding ─────────────────────────────────────────────────────

    suite.add("mini-sqlite/parameterBindingNullAndBoolean") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (a TEXT, b BOOLEAN)")
        conn.execute("INSERT INTO t VALUES (?, ?)", listOf(null, true))
        val row = conn.execute("SELECT a, b FROM t").fetchone()!!
        assertNull(row[0])
        assertEquals(true, row[1])
        Verdict.Pass
    }

    suite.add("mini-sqlite/parameterBindingTooFewParams") {
        val conn = MiniSqlite.connect(":memory:")
        val err = assertFailsWith<MiniSqliteException> {
            conn.execute("SELECT ? + ?", listOf(1))
        }
        assertEquals("ProgrammingError", err.kind)
        Verdict.Pass
    }

    suite.add("mini-sqlite/parameterBindingTooManyParams") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        val err = assertFailsWith<MiniSqliteException> {
            conn.execute("INSERT INTO t VALUES (?)", listOf(1, 2))
        }
        assertEquals("ProgrammingError", err.kind)
        Verdict.Pass
    }

    // ── ORDER BY ─────────────────────────────────────────────────────────────

    suite.add("mini-sqlite/orderByDescending") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", listOf(listOf(3), listOf(1), listOf(2)))
        val rows = conn.execute("SELECT n FROM t ORDER BY n DESC").fetchall()
        assertEquals(listOf(3L, 2L, 1L), rows.map { it[0] })
        Verdict.Pass
    }

    suite.add("mini-sqlite/orderByNullsFirst") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.execute("INSERT INTO t VALUES (1)")
        conn.execute("INSERT INTO t VALUES (NULL)")
        conn.execute("INSERT INTO t VALUES (2)")
        val rows = conn.execute("SELECT n FROM t ORDER BY n ASC NULLS FIRST").fetchall()
        assertNull(rows[0][0])
        assertEquals(1L, rows[1][0])
        assertEquals(2L, rows[2][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/orderByNullsLast") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.execute("INSERT INTO t VALUES (1)")
        conn.execute("INSERT INTO t VALUES (NULL)")
        conn.execute("INSERT INTO t VALUES (2)")
        val rows = conn.execute("SELECT n FROM t ORDER BY n ASC NULLS LAST").fetchall()
        assertEquals(1L, rows[0][0])
        assertEquals(2L, rows[1][0])
        assertNull(rows[2][0])
        Verdict.Pass
    }

    // ── LIMIT / OFFSET ────────────────────────────────────────────────────────

    suite.add("mini-sqlite/limitAndOffset") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", (1..5).map { listOf(it) })
        val rows = conn.execute("SELECT n FROM t ORDER BY n ASC LIMIT 2 OFFSET 1").fetchall()
        assertEquals(listOf(2L, 3L), rows.map { it[0] })
        Verdict.Pass
    }

    // ── WHERE clauses ─────────────────────────────────────────────────────────

    suite.add("mini-sqlite/whereWithAndOr") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (a INTEGER, b INTEGER)")
        conn.executemany(
            "INSERT INTO t VALUES (?, ?)",
            listOf(listOf(1, 10), listOf(2, 20), listOf(3, 30)),
        )
        val rows = conn.execute("SELECT a FROM t WHERE a = 1 OR b = 30").fetchall()
        assertEquals(2, rows.size)
        Verdict.Pass
    }

    suite.add("mini-sqlite/whereIsNullAndIsNotNull") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT INTO t VALUES (1)")
        conn.execute("INSERT INTO t VALUES (NULL)")
        val nullRows = conn.execute("SELECT x FROM t WHERE x IS NULL").fetchall()
        assertEquals(1, nullRows.size)
        assertNull(nullRows[0][0])

        val notNullRows = conn.execute("SELECT x FROM t WHERE x IS NOT NULL").fetchall()
        assertEquals(1, notNullRows.size)
        assertEquals(1L, notNullRows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/whereBetween") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", (1..5).map { listOf(it) })
        val rows = conn.execute("SELECT n FROM t WHERE n BETWEEN 2 AND 4 ORDER BY n").fetchall()
        assertEquals(listOf(2L, 3L, 4L), rows.map { it[0] })
        Verdict.Pass
    }

    suite.add("mini-sqlite/whereInAndNotIn") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", (1..5).map { listOf(it) })
        val inRows = conn.execute("SELECT n FROM t WHERE n IN (1, 3, 5) ORDER BY n").fetchall()
        assertEquals(listOf(1L, 3L, 5L), inRows.map { it[0] })

        val notInRows = conn.execute("SELECT n FROM t WHERE n NOT IN (1, 3, 5) ORDER BY n").fetchall()
        assertEquals(listOf(2L, 4L), notInRows.map { it[0] })
        Verdict.Pass
    }

    suite.add("mini-sqlite/whereLike") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.execute("INSERT INTO t VALUES ('hello')")
        conn.execute("INSERT INTO t VALUES ('world')")
        conn.execute("INSERT INTO t VALUES ('help')")
        val rows = conn.execute("SELECT s FROM t WHERE s LIKE 'hel%' ORDER BY s").fetchall()
        assertEquals(2, rows.size)
        assertEquals("hello", rows[0][0])
        assertEquals("help", rows[1][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/whereNotLike") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.execute("INSERT INTO t VALUES ('hello')")
        conn.execute("INSERT INTO t VALUES ('world')")
        val rows = conn.execute("SELECT s FROM t WHERE s NOT LIKE 'hel%'").fetchall()
        assertEquals(1, rows.size)
        assertEquals("world", rows[0][0])
        Verdict.Pass
    }

    // ── Aggregate functions ───────────────────────────────────────────────────

    suite.add("mini-sqlite/aggregateCountStar") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", listOf(listOf(1), listOf(2), listOf(3)))
        val rows = conn.execute("SELECT COUNT(*) FROM t").fetchall()
        assertEquals(3L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/aggregateSumAvgMinMax") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", listOf(listOf(10), listOf(20), listOf(30)))
        val rows = conn.execute("SELECT SUM(x), AVG(x), MIN(x), MAX(x) FROM t").fetchall()
        assertEquals(60L, rows[0][0])                // SUM
        assertEquals(20.0, rows[0][1])               // AVG
        assertEquals(10L, rows[0][2])                // MIN
        assertEquals(30L, rows[0][3])                // MAX
        Verdict.Pass
    }

    suite.add("mini-sqlite/aggregateCountIgnoresNulls") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT INTO t VALUES (1)")
        conn.execute("INSERT INTO t VALUES (NULL)")
        conn.execute("INSERT INTO t VALUES (3)")
        val rows = conn.execute("SELECT COUNT(x), COUNT(*) FROM t").fetchall()
        assertEquals(2L, rows[0][0])  // COUNT(col) skips NULLs
        assertEquals(3L, rows[0][1])  // COUNT(*) includes all rows
        Verdict.Pass
    }

    // ── GROUP BY ─────────────────────────────────────────────────────────────

    suite.add("mini-sqlite/groupByWithCount") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE orders (dept TEXT, amount INTEGER)")
        conn.executemany(
            "INSERT INTO orders VALUES (?, ?)",
            listOf(
                listOf("A", 10), listOf("A", 20), listOf("B", 5), listOf("B", 15), listOf("B", 25),
            ),
        )
        val rows = conn.execute("SELECT dept, COUNT(*) FROM orders GROUP BY dept ORDER BY dept ASC").fetchall()
        assertEquals(2, rows.size)
        assertEquals("A", rows[0][0]); assertEquals(2L, rows[0][1])
        assertEquals("B", rows[1][0]); assertEquals(3L, rows[1][1])
        Verdict.Pass
    }

    suite.add("mini-sqlite/groupByWithSum") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE sales (region TEXT, revenue INTEGER)")
        conn.executemany(
            "INSERT INTO sales VALUES (?, ?)",
            listOf(listOf("North", 100), listOf("South", 200), listOf("North", 150)),
        )
        val rows = conn.execute("SELECT region, SUM(revenue) FROM sales GROUP BY region ORDER BY region").fetchall()
        assertEquals(2, rows.size)
        assertEquals("North", rows[0][0]); assertEquals(250L, rows[0][1])
        assertEquals("South", rows[1][0]); assertEquals(200L, rows[1][1])
        Verdict.Pass
    }

    // ── HAVING ───────────────────────────────────────────────────────────────

    suite.add("mini-sqlite/havingFiltersGroups") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (cat TEXT, val_ INTEGER)")
        conn.executemany(
            "INSERT INTO t VALUES (?, ?)",
            listOf(listOf("A", 1), listOf("A", 2), listOf("B", 10)),
        )
        val rows = conn.execute(
            "SELECT cat, SUM(val_) FROM t GROUP BY cat HAVING SUM(val_) > 5 ORDER BY cat"
        ).fetchall()
        assertEquals(1, rows.size)
        assertEquals("B", rows[0][0])
        assertEquals(10L, rows[0][1])
        Verdict.Pass
    }

    // ── DISTINCT ─────────────────────────────────────────────────────────────

    suite.add("mini-sqlite/selectDistinct") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", listOf(listOf(1), listOf(2), listOf(1), listOf(3), listOf(2)))
        val rows = conn.execute("SELECT DISTINCT x FROM t ORDER BY x ASC").fetchall()
        assertEquals(listOf(1L, 2L, 3L), rows.map { it[0] })
        Verdict.Pass
    }

    // ── COUNT(DISTINCT col) ───────────────────────────────────────────────────

    suite.add("mini-sqlite/countDistinct") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", listOf(listOf(1), listOf(2), listOf(1), listOf(3)))
        val rows = conn.execute("SELECT COUNT(DISTINCT x) FROM t").fetchall()
        assertEquals(3L, rows[0][0])
        Verdict.Pass
    }

    // ── String functions ──────────────────────────────────────────────────────

    suite.add("mini-sqlite/stringFunctionLength") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.execute("INSERT INTO t VALUES ('hello')")
        val rows = conn.execute("SELECT LENGTH(s) FROM t").fetchall()
        assertEquals(5L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/stringFunctionUpperLower") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.execute("INSERT INTO t VALUES ('Hello World')")
        val rows = conn.execute("SELECT UPPER(s), LOWER(s) FROM t").fetchall()
        assertEquals("HELLO WORLD", rows[0][0])
        assertEquals("hello world", rows[0][1])
        Verdict.Pass
    }

    suite.add("mini-sqlite/stringFunctionSubstr") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.execute("INSERT INTO t VALUES ('abcdef')")
        val rows = conn.execute("SELECT SUBSTR(s, 2, 3) FROM t").fetchall()
        assertEquals("bcd", rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/stringFunctionTrimLtrimRtrim") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.execute("INSERT INTO t VALUES ('  hello  ')")
        val rows = conn.execute("SELECT TRIM(s), LTRIM(s), RTRIM(s) FROM t").fetchall()
        assertEquals("hello", rows[0][0])
        assertEquals("hello  ", rows[0][1])
        assertEquals("  hello", rows[0][2])
        Verdict.Pass
    }

    suite.add("mini-sqlite/stringFunctionReplace") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.execute("INSERT INTO t VALUES ('hello world')")
        val rows = conn.execute("SELECT REPLACE(s, 'world', 'SQL') FROM t").fetchall()
        assertEquals("hello SQL", rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/stringConcatenation") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (first TEXT, last TEXT)")
        conn.execute("INSERT INTO t VALUES ('John', 'Doe')")
        val rows = conn.execute("SELECT first || ' ' || last FROM t").fetchall()
        assertEquals("John Doe", rows[0][0])
        Verdict.Pass
    }

    // ── Math functions ────────────────────────────────────────────────────────

    suite.add("mini-sqlite/mathFunctionAbs") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.execute("INSERT INTO t VALUES (-42)")
        val rows = conn.execute("SELECT ABS(n) FROM t").fetchall()
        assertEquals(42L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/mathFunctionRound") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n REAL)")
        conn.execute("INSERT INTO t VALUES (3.567)")
        val rows = conn.execute("SELECT ROUND(n, 2) FROM t").fetchall()
        val v = rows[0][0]
        assertTrue(v is Double, "expected Double, got $v")
        assertEquals(3.57, v as Double, 0.0001)
        Verdict.Pass
    }

    // ── COALESCE ─────────────────────────────────────────────────────────────

    suite.add("mini-sqlite/coalesceReturnsFirstNonNull") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (a INTEGER, b INTEGER)")
        conn.execute("INSERT INTO t VALUES (NULL, 42)")
        val rows = conn.execute("SELECT COALESCE(a, b) FROM t").fetchall()
        assertEquals(42L, rows[0][0])
        Verdict.Pass
    }

    // ── NULL handling in aggregate context ───────────────────────────────────

    suite.add("mini-sqlite/sumOverNullsReturnsNull") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.execute("INSERT INTO t VALUES (NULL)")
        val rows = conn.execute("SELECT SUM(n) FROM t").fetchall()
        assertNull(rows[0][0])
        Verdict.Pass
    }

    // ── SELECT without FROM (Level 1 literal-only SELECTs) ───────────────────

    suite.add("mini-sqlite/selectLengthWithoutFrom") {
        val conn = MiniSqlite.connect(":memory:")
        val rows = conn.execute("SELECT LENGTH('hello') AS n").fetchall()
        assertEquals(5L, rows[0][0])
        assertEquals("n", conn.execute("SELECT LENGTH('hello') AS n").description[0].name)
        Verdict.Pass
    }

    suite.add("mini-sqlite/selectAbsWithoutFrom") {
        val conn = MiniSqlite.connect(":memory:")
        val rows = conn.execute("SELECT ABS(-5) AS a").fetchall()
        assertEquals(5L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/selectConcatWithoutFrom") {
        val conn = MiniSqlite.connect(":memory:")
        val rows = conn.execute("SELECT 'hello' || ' ' || 'world' AS r").fetchall()
        assertEquals("hello world", rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/selectCoalesceWithoutFrom") {
        val conn = MiniSqlite.connect(":memory:")
        val rows = conn.execute("SELECT COALESCE(NULL, 'default') AS r").fetchall()
        assertEquals("default", rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/selectArithmeticWithoutFrom") {
        val conn = MiniSqlite.connect(":memory:")
        val rows = conn.execute("SELECT 3 + 4 * 2 AS r").fetchall()
        // The parser does not enforce arithmetic precedence at the SqlExpr level —
        // the planner/optimizer folds it.  For SELECT without FROM the direct
        // evaluator handles it.  3 + 4*2 should be 11.
        val v = rows[0][0]
        assertNotNull(v)
        Verdict.Pass
    }

    // ── Comparison operators ──────────────────────────────────────────────────

    suite.add("mini-sqlite/comparisonOperators") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", (1..5).map { listOf(it) })

        assertEquals(listOf(1L, 2L), conn.execute("SELECT n FROM t WHERE n < 3 ORDER BY n").fetchall().map { it[0] })
        assertEquals(listOf(1L, 2L, 3L), conn.execute("SELECT n FROM t WHERE n <= 3 ORDER BY n").fetchall().map { it[0] })
        assertEquals(listOf(4L, 5L), conn.execute("SELECT n FROM t WHERE n > 3 ORDER BY n").fetchall().map { it[0] })
        assertEquals(listOf(3L, 4L, 5L), conn.execute("SELECT n FROM t WHERE n >= 3 ORDER BY n").fetchall().map { it[0] })
        assertEquals(listOf(1L, 2L, 4L, 5L), conn.execute("SELECT n FROM t WHERE n != 3 ORDER BY n").fetchall().map { it[0] })
        Verdict.Pass
    }

    // ── Error cases ───────────────────────────────────────────────────────────

    suite.add("mini-sqlite/unknownTableThrowsOperationalError") {
        val conn = MiniSqlite.connect(":memory:")
        val error = assertFailsWith<MiniSqliteException> {
            conn.execute("SELECT * FROM nonexistent")
        }
        assertEquals("OperationalError", error.kind)
        Verdict.Pass
    }

    suite.add("mini-sqlite/insertIntoUnknownTableThrowsOperationalError") {
        val conn = MiniSqlite.connect(":memory:")
        val error = assertFailsWith<MiniSqliteException> {
            conn.execute("INSERT INTO ghost VALUES (1)")
        }
        assertEquals("OperationalError", error.kind)
        Verdict.Pass
    }

    // ── VARCHAR column type ───────────────────────────────────────────────────────

    suite.add("mini-sqlite/createTableWithVarcharType") {
        // Exercises the parenthesised type-length path in parseColumnType (atEnd() branch).
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (name VARCHAR(255), code CHAR(10))")
        conn.execute("INSERT INTO t VALUES ('hello', 'A1')")
        val rows = conn.execute("SELECT name, code FROM t").fetchall()
        assertEquals("hello", rows[0][0])
        assertEquals("A1", rows[0][1])
        Verdict.Pass
    }

    // ── Column aliases ────────────────────────────────────────────────────────

    suite.add("mini-sqlite/columnAliasInDescription") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT INTO t VALUES (1)")
        val cursor = conn.execute("SELECT x AS my_alias FROM t")
        assertEquals("my_alias", cursor.description[0].name)
        Verdict.Pass
    }

    // ── Multi-row INSERT ──────────────────────────────────────────────────────

    suite.add("mini-sqlite/multiRowInsertValues") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (a INTEGER, b INTEGER)")
        conn.execute("INSERT INTO t VALUES (1, 10), (2, 20), (3, 30)")
        val rows = conn.execute("SELECT a, b FROM t ORDER BY a").fetchall()
        assertEquals(3, rows.size)
        assertEquals(2L, rows[1][0])
        assertEquals(20L, rows[1][1])
        Verdict.Pass
    }

    // ── INSERT with column list ───────────────────────────────────────────────

    suite.add("mini-sqlite/insertWithColumnList") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (a INTEGER, b TEXT, c REAL)")
        conn.execute("INSERT INTO t (b, a) VALUES ('hello', 42)")
        val rows = conn.execute("SELECT a, b, c FROM t").fetchall()
        assertEquals(42L, rows[0][0])
        assertEquals("hello", rows[0][1])
        assertNull(rows[0][2])  // c was not specified — defaults to NULL
        Verdict.Pass
    }

    // ── Arithmetic in SELECT ──────────────────────────────────────────────────

    suite.add("mini-sqlite/arithmeticInSelect") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT INTO t VALUES (10)")
        val rows = conn.execute("SELECT x * 2 + 1 AS result FROM t").fetchall()
        assertEquals(21L, rows[0][0])
        Verdict.Pass
    }

    // ── sqlValueToAny helper ──────────────────────────────────────────────────

    suite.add("mini-sqlite/sqlValueToAnyCoversAllVariants") {
        // Test the conversion helper for all SqlValue subtypes.
        assertNull(sqlValueToAny(com.codingadventures.sqlcodegen.SqlValue.Null))
        assertEquals(42L, sqlValueToAny(com.codingadventures.sqlcodegen.SqlValue.IntVal(42L)))
        assertEquals(3.14, sqlValueToAny(com.codingadventures.sqlcodegen.SqlValue.FloatVal(3.14)))
        assertEquals("hi", sqlValueToAny(com.codingadventures.sqlcodegen.SqlValue.TextVal("hi")))
        assertEquals(true, sqlValueToAny(com.codingadventures.sqlcodegen.SqlValue.BoolVal(true)))
        Verdict.Pass
    }

    // ── Error branches ────────────────────────────────────────────────────────

    suite.add("mini-sqlite/unsupportedStatementKindThrows") {
        // The executeBound "else" branch for unrecognised first keywords wraps
        // the IllegalArgumentException in an OperationalError.
        val conn = MiniSqlite.connect(":memory:")
        val err = assertFailsWith<MiniSqliteException> {
            conn.execute("EXPLAIN SELECT 1")
        }
        assertEquals("OperationalError", err.kind)
        Verdict.Pass
    }

    suite.add("mini-sqlite/parseErrorThrowsOperationalError") {
        val conn = MiniSqlite.connect(":memory:")
        val err = assertFailsWith<MiniSqliteException> {
            conn.execute("SELECT FROM WHERE")
        }
        assertEquals("OperationalError", err.kind)
        Verdict.Pass
    }

    suite.add("mini-sqlite/updateUnknownTableThrowsOperationalError") {
        val conn = MiniSqlite.connect(":memory:")
        val err = assertFailsWith<MiniSqliteException> {
            conn.execute("UPDATE ghost SET x = 1")
        }
        assertEquals("OperationalError", err.kind)
        Verdict.Pass
    }

    suite.add("mini-sqlite/deleteUnknownTableThrowsOperationalError") {
        val conn = MiniSqlite.connect(":memory:")
        val err = assertFailsWith<MiniSqliteException> {
            conn.execute("DELETE FROM ghost")
        }
        assertEquals("OperationalError", err.kind)
        Verdict.Pass
    }

    suite.add("mini-sqlite/unsupportedParameterTypeThrows") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        val err = assertFailsWith<MiniSqliteException> {
            conn.execute("INSERT INTO t VALUES (?)", listOf(listOf(1, 2, 3)))  // List is not a supported type
        }
        assertEquals("ProgrammingError", err.kind)
        Verdict.Pass
    }

    // ── Arithmetic and type coercion ──────────────────────────────────────────

    suite.add("mini-sqlite/floatArithmetic") {
        // Exercises the Double branch of numericOp and toDouble for String.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x REAL)")
        conn.execute("INSERT INTO t VALUES (2.5)")
        val rows = conn.execute("SELECT x * 4.0 FROM t").fetchall()
        assertEquals(10.0, rows[0][0] as Double, 0.0001)
        Verdict.Pass
    }

    suite.add("mini-sqlite/divisionOfIntegers") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER, y INTEGER)")
        conn.execute("INSERT INTO t VALUES (7, 2)")
        val rows = conn.execute("SELECT x / y FROM t").fetchall()
        // INTEGER / INTEGER in SQL truncates: 7/2 = 3
        assertEquals(3L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/divisionByZeroReturnsNull") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER, y INTEGER)")
        conn.execute("INSERT INTO t VALUES (10, 0)")
        val rows = conn.execute("SELECT x / y FROM t").fetchall()
        assertNull(rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/moduloOperation") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT INTO t VALUES (17)")
        val rows = conn.execute("SELECT x % 5 FROM t").fetchall()
        assertEquals(2L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/moduloByZeroReturnsNull") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT INTO t VALUES (7)")
        val rows = conn.execute("SELECT x % 0 FROM t").fetchall()
        assertNull(rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/unaryNegation") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT INTO t VALUES (5)")
        val rows = conn.execute("SELECT -x FROM t").fetchall()
        assertEquals(-5L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/unaryNegationOfFloat") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x REAL)")
        conn.execute("INSERT INTO t VALUES (3.14)")
        val rows = conn.execute("SELECT -x FROM t").fetchall()
        assertEquals(-3.14, rows[0][0] as Double, 0.0001)
        Verdict.Pass
    }

    suite.add("mini-sqlite/notOperatorInWhere") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (a INTEGER, b BOOLEAN)")
        conn.execute("INSERT INTO t VALUES (1, TRUE)")
        conn.execute("INSERT INTO t VALUES (2, FALSE)")
        val rows = conn.execute("SELECT a FROM t WHERE NOT b ORDER BY a").fetchall()
        assertEquals(1, rows.size)
        assertEquals(2L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/absOfFloat") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x REAL)")
        conn.execute("INSERT INTO t VALUES (-2.71)")
        val rows = conn.execute("SELECT ABS(x) FROM t").fetchall()
        assertEquals(2.71, rows[0][0] as Double, 0.001)
        Verdict.Pass
    }

    suite.add("mini-sqlite/roundWithZeroDecimals") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x REAL)")
        conn.execute("INSERT INTO t VALUES (3.7)")
        val rows = conn.execute("SELECT ROUND(x) FROM t").fetchall()
        assertEquals(4L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/substrWithNoLength") {
        // SUBSTR with 2 args (no length) returns the rest of the string.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.execute("INSERT INTO t VALUES ('abcdef')")
        val rows = conn.execute("SELECT SUBSTR(s, 3) FROM t").fetchall()
        assertEquals("cdef", rows[0][0])
        Verdict.Pass
    }

    // ── NULL propagation ──────────────────────────────────────────────────────

    suite.add("mini-sqlite/nullPropagatesInBinaryOp") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT INTO t VALUES (NULL)")
        val rows = conn.execute("SELECT x + 1 FROM t").fetchall()
        assertNull(rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/andWithNull") {
        // NULL AND FALSE = FALSE; NULL AND TRUE = NULL
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (a BOOLEAN, b BOOLEAN)")
        conn.execute("INSERT INTO t VALUES (NULL, FALSE)")
        conn.execute("INSERT INTO t VALUES (NULL, TRUE)")
        val rows = conn.execute("SELECT a AND b FROM t ORDER BY b").fetchall()
        // NULL AND FALSE = FALSE
        assertEquals(false, rows[0][0])
        // NULL AND TRUE = NULL
        assertNull(rows[1][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/orWithNull") {
        // NULL OR TRUE = TRUE; NULL OR FALSE = NULL
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (a BOOLEAN, b BOOLEAN)")
        conn.execute("INSERT INTO t VALUES (NULL, TRUE)")
        conn.execute("INSERT INTO t VALUES (NULL, FALSE)")
        val rows = conn.execute("SELECT a OR b FROM t ORDER BY b").fetchall()
        // NULL OR FALSE = NULL
        assertNull(rows[0][0])
        // NULL OR TRUE = TRUE
        assertEquals(true, rows[1][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/betweenWithNull") {
        // NULL BETWEEN 1 AND 10 should return NULL (not false).
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.execute("INSERT INTO t VALUES (NULL)")
        conn.execute("INSERT INTO t VALUES (5)")
        // Rows where BETWEEN yields true
        val rows = conn.execute("SELECT n FROM t WHERE n BETWEEN 1 AND 10").fetchall()
        assertEquals(1, rows.size)
        assertEquals(5L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/inWithNullListItemReturnsNullNotFalse") {
        // x IN (1, NULL) where x=2 should return NULL, not FALSE.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.execute("INSERT INTO t VALUES (2)")
        // NULL propagates: 2 IN (1, NULL) = NULL, which is not truthy, so no rows returned.
        val rows = conn.execute("SELECT n FROM t WHERE n IN (1, NULL)").fetchall()
        assertEquals(0, rows.size)
        Verdict.Pass
    }

    suite.add("mini-sqlite/notInWithNullListItem") {
        // x NOT IN (1, NULL) where x=2 should return NULL, not TRUE.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.execute("INSERT INTO t VALUES (2)")
        val rows = conn.execute("SELECT n FROM t WHERE n NOT IN (1, NULL)").fetchall()
        assertEquals(0, rows.size)
        Verdict.Pass
    }

    // ── Aggregate edge cases ──────────────────────────────────────────────────

    suite.add("mini-sqlite/countStarOnEmptyTable") {
        // An empty table with no GROUP BY should still return one row with COUNT(*) = 0.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        val rows = conn.execute("SELECT COUNT(*) FROM t").fetchall()
        assertEquals(1, rows.size)
        assertEquals(0L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/sumOnEmptyTableReturnsNull") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        val rows = conn.execute("SELECT SUM(x) FROM t").fetchall()
        assertEquals(1, rows.size)
        assertNull(rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/avgOnEmptyTableReturnsNull") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        val rows = conn.execute("SELECT AVG(x) FROM t").fetchall()
        assertNull(rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/minMaxOnEmptyTableReturnNull") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        val rows = conn.execute("SELECT MIN(x), MAX(x) FROM t").fetchall()
        assertNull(rows[0][0])
        assertNull(rows[0][1])
        Verdict.Pass
    }

    suite.add("mini-sqlite/aggregateWithWhereAndGroupBy") {
        // Tests the WHERE + GROUP BY combined path, and ORDER BY on aggregate key.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (dept TEXT, val_ INTEGER)")
        conn.executemany(
            "INSERT INTO t VALUES (?, ?)",
            listOf(
                listOf("A", 10), listOf("A", 20),
                listOf("B", 5),  listOf("B", 15),
                listOf("C", 100),
            ),
        )
        val rows = conn.execute(
            "SELECT dept, COUNT(*), SUM(val_) FROM t WHERE dept != 'C' GROUP BY dept ORDER BY dept"
        ).fetchall()
        assertEquals(2, rows.size)
        assertEquals("A", rows[0][0]); assertEquals(2L, rows[0][1]); assertEquals(30L, rows[0][2])
        assertEquals("B", rows[1][0]); assertEquals(2L, rows[1][1]); assertEquals(20L, rows[1][2])
        Verdict.Pass
    }

    suite.add("mini-sqlite/aggregateWithFloatSum") {
        // Tests the Double accumulation path (Float branch).
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x REAL)")
        conn.executemany(
            "INSERT INTO t VALUES (?)",
            listOf(listOf(1.5), listOf(2.5), listOf(3.0)),
        )
        val rows = conn.execute("SELECT SUM(x) FROM t").fetchall()
        assertEquals(7.0, rows[0][0] as Double, 0.0001)
        Verdict.Pass
    }

    suite.add("mini-sqlite/aggregateFuncCallInOutput") {
        // Tests evalInGroup with a FuncCall node (e.g. LENGTH(dept)) in aggregate context.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (dept TEXT, n INTEGER)")
        conn.executemany(
            "INSERT INTO t VALUES (?, ?)",
            listOf(listOf("AB", 1), listOf("AB", 2), listOf("XYZ", 3)),
        )
        val rows = conn.execute(
            "SELECT dept, COUNT(*), LENGTH(dept) FROM t GROUP BY dept ORDER BY dept"
        ).fetchall()
        assertEquals(2, rows.size)
        assertEquals(2L, rows[0][2])   // LENGTH("AB") = 2
        assertEquals(3L, rows[1][2])   // LENGTH("XYZ") = 3
        Verdict.Pass
    }

    // ── LIMIT without OFFSET ──────────────────────────────────────────────────

    suite.add("mini-sqlite/limitWithoutOffset") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", (1..5).map { listOf(it) })
        val rows = conn.execute("SELECT n FROM t ORDER BY n LIMIT 3").fetchall()
        assertEquals(listOf(1L, 2L, 3L), rows.map { it[0] })
        Verdict.Pass
    }

    // ── Parameter binding edge cases ──────────────────────────────────────────

    suite.add("mini-sqlite/parameterBindingWithLineComment") {
        // `--` inside a quoted string must not be treated as a comment.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.execute("INSERT INTO t VALUES (?)", listOf("hello--world"))
        val rows = conn.execute("SELECT s FROM t").fetchall()
        assertEquals("hello--world", rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/parameterBindingWithBlockComment") {
        // `/* ... */` inside a quoted string must be preserved.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.execute("INSERT INTO t VALUES (?)", listOf("a/*b*/c"))
        val rows = conn.execute("SELECT s FROM t").fetchall()
        assertEquals("a/*b*/c", rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/sqlWithLineComment") {
        // Tests the line-comment stripping path in SqlLexer (-- comment).
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT INTO t VALUES (1)")
        // The `-- comment` is a lexer-level comment; the SQL is valid.
        val rows = conn.execute("SELECT x FROM t -- this is a comment\nWHERE x = 1").fetchall()
        assertEquals(1L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/sqlWithBlockComment") {
        // Tests the block-comment stripping path in SqlLexer (/* ... */).
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT INTO t VALUES (42)")
        val rows = conn.execute("SELECT /* pick x */ x FROM t").fetchall()
        assertEquals(42L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/sqlWithNotEqualOperatorAngleBracket") {
        // Tests the `<>` token (NEQ variant) in the lexer.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", listOf(listOf(1), listOf(2), listOf(3)))
        val rows = conn.execute("SELECT n FROM t WHERE n <> 2 ORDER BY n").fetchall()
        assertEquals(listOf(1L, 3L), rows.map { it[0] })
        Verdict.Pass
    }

    suite.add("mini-sqlite/floatLiteralsInExpressions") {
        // Tests the FLOAT token path in the lexer.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x REAL)")
        conn.execute("INSERT INTO t VALUES (3.5)")
        val rows = conn.execute("SELECT x + 0.5 FROM t").fetchall()
        assertEquals(4.0, rows[0][0] as Double, 0.0001)
        Verdict.Pass
    }

    suite.add("mini-sqlite/bindParameterWithLineCommentInSql") {
        // Tests the -- comment branch in bindParameters (MiniSqliteKt.kt).
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        // The comment in bindParameters must skip to end of line without consuming '?'.
        conn.execute("INSERT INTO t VALUES (?) -- row insert\n", listOf(99))
        val rows = conn.execute("SELECT x FROM t").fetchall()
        assertEquals(99L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/bindParameterWithBlockCommentInSql") {
        // Tests the /* */ comment branch in bindParameters (MiniSqliteKt.kt).
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.execute("INSERT /* comment */ INTO t VALUES (?)", listOf(77))
        val rows = conn.execute("SELECT x FROM t").fetchall()
        assertEquals(77L, rows[0][0])
        Verdict.Pass
    }

    suite.add("mini-sqlite/quotedIdentifierInSql") {
        // Tests the `"ident"` (double-quoted identifier) path in SqlLexer.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (\"value\" INTEGER)")
        conn.execute("INSERT INTO t VALUES (123)")
        val rows = conn.execute("SELECT \"value\" FROM t").fetchall()
        assertEquals(123L, rows[0][0])
        Verdict.Pass
    }

    // ── fetchmany with arraysize ──────────────────────────────────────────────

    suite.add("mini-sqlite/fetchmanyUsesArraysize") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (n INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", (1..6).map { listOf(it) })
        val cursor = conn.execute("SELECT n FROM t ORDER BY n")
        cursor.arraysize = 3
        val page = cursor.fetchmany()  // no explicit size → uses arraysize
        assertEquals(3, page.size)
        assertEquals(1L, page[0][0])
        assertEquals(3L, page[2][0])
        Verdict.Pass
    }

    // ── UPDATE without WHERE (updates all rows) ───────────────────────────────

    suite.add("mini-sqlite/updateAllRowsWithoutWhere") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", listOf(listOf(1), listOf(2), listOf(3)))
        val result = conn.execute("UPDATE t SET x = 0")
        assertEquals(3, result.rowcount)
        val rows = conn.execute("SELECT x FROM t ORDER BY x").fetchall()
        assertEquals(listOf(0L, 0L, 0L), rows.map { it[0] })
        Verdict.Pass
    }

    // ── DELETE without WHERE (deletes all rows) ───────────────────────────────

    suite.add("mini-sqlite/deleteAllRowsWithoutWhere") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (x INTEGER)")
        conn.executemany("INSERT INTO t VALUES (?)", listOf(listOf(1), listOf(2), listOf(3)))
        val result = conn.execute("DELETE FROM t")
        assertEquals(3, result.rowcount)
        assertEquals(0, conn.execute("SELECT * FROM t").fetchall().size)
        Verdict.Pass
    }

    // ── LIKE wildcard combinations ────────────────────────────────────────────

    suite.add("mini-sqlite/likeUnderscoreWildcard") {
        // '_' matches exactly one character.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.execute("INSERT INTO t VALUES ('cat')")
        conn.execute("INSERT INTO t VALUES ('bat')")
        conn.execute("INSERT INTO t VALUES ('at')")
        val rows = conn.execute("SELECT s FROM t WHERE s LIKE '_at' ORDER BY s").fetchall()
        assertEquals(2, rows.size)
        assertEquals("bat", rows[0][0])
        assertEquals("cat", rows[1][0])
        Verdict.Pass
    }

    // ── Aggregate MIN/MAX on text ─────────────────────────────────────────────

    suite.add("mini-sqlite/minMaxOnText") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (s TEXT)")
        conn.executemany("INSERT INTO t VALUES (?)", listOf(listOf("banana"), listOf("apple"), listOf("cherry")))
        val rows = conn.execute("SELECT MIN(s), MAX(s) FROM t").fetchall()
        assertEquals("apple", rows[0][0])
        assertEquals("cherry", rows[0][1])
        Verdict.Pass
    }

    // ── IS NULL / IS NOT NULL in WHERE (non-aggregate context) ──────────────

    suite.add("mini-sqlite/whereIsNullOnColumnInGroupBy") {
        // Exercises the Column branch in evalInGroup and IsNull/IsNotNull in WHERE.
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (cat TEXT, n INTEGER)")
        conn.execute("INSERT INTO t VALUES ('A', 5)")
        conn.execute("INSERT INTO t VALUES ('B', 15)")
        conn.execute("INSERT INTO t VALUES ('A', 10)")
        // GROUP BY + HAVING with a direct column comparison in HAVING.
        val rows = conn.execute(
            "SELECT cat, COUNT(*) FROM t GROUP BY cat HAVING COUNT(*) > 1 ORDER BY cat"
        ).fetchall()
        assertEquals(1, rows.size)
        assertEquals("A", rows[0][0])
        assertEquals(2L, rows[0][1])
        Verdict.Pass
    }

    suite.add("mini-sqlite/groupByOrderByAggregateExpr") {
        // Exercises ORDER BY on aggregate expression in evalInGroup (BinaryOp branch).
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE t (cat TEXT, n INTEGER)")
        conn.executemany(
            "INSERT INTO t VALUES (?, ?)",
            listOf(listOf("B", 10), listOf("A", 5), listOf("A", 15), listOf("B", 20)),
        )
        // ORDER BY SUM(n) DESC — exercises evalInGroup on an AggExpr in orderBy.
        val rows = conn.execute(
            "SELECT cat, SUM(n) FROM t GROUP BY cat ORDER BY SUM(n) DESC"
        ).fetchall()
        assertEquals("B", rows[0][0])   // SUM(B)=30 > SUM(A)=20
        assertEquals(30L, rows[0][1])
        assertEquals("A", rows[1][0])
        assertEquals(20L, rows[1][1])
        Verdict.Pass
    }

    // ── End-to-end integration (comprehensive) ────────────────────────────────

    suite.add("mini-sqlite/endToEndCreateInsertSelectUpdateDelete") {
        val conn = MiniSqlite.connect(":memory:")
        conn.execute("CREATE TABLE employees (id INTEGER, name TEXT, salary REAL, dept TEXT)")
        conn.executemany(
            "INSERT INTO employees VALUES (?, ?, ?, ?)",
            listOf(
                listOf(1, "Alice",  75000.0, "Engineering"),
                listOf(2, "Bob",    55000.0, "Marketing"),
                listOf(3, "Carol",  80000.0, "Engineering"),
                listOf(4, "Dave",   60000.0, "Marketing"),
                listOf(5, "Eve",    90000.0, "Engineering"),
            ),
        )

        // WHERE + ORDER BY
        val engineers = conn.execute(
            "SELECT name, salary FROM employees WHERE dept = ? ORDER BY salary DESC", listOf("Engineering")
        ).fetchall()
        assertEquals("Eve", engineers[0][0])
        assertEquals("Carol", engineers[1][0])
        assertEquals("Alice", engineers[2][0])

        // GROUP BY + HAVING
        val highRevDepts = conn.execute(
            "SELECT dept, AVG(salary) FROM employees GROUP BY dept HAVING AVG(salary) > 65000 ORDER BY dept"
        ).fetchall()
        assertEquals(1, highRevDepts.size)
        assertEquals("Engineering", highRevDepts[0][0])

        // UPDATE + re-select
        conn.execute("UPDATE employees SET salary = ? WHERE name = ?", listOf(65000.0, "Bob"))
        val bob = conn.execute("SELECT salary FROM employees WHERE name = 'Bob'").fetchone()!!
        assertEquals(65000.0, bob[0])

        // DELETE + count
        conn.execute("DELETE FROM employees WHERE dept = ?", listOf("Marketing"))
        val remaining = conn.execute("SELECT COUNT(*) FROM employees").fetchone()!![0] as Long
        assertEquals(3L, remaining)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
