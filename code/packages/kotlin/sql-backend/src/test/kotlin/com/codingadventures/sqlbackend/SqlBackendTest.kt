package com.codingadventures.sqlbackend

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerSqlBackendTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private fun users(): InMemoryBackend {
    val backend = InMemoryBackend()
    backend.createTable(
        "users",
        listOf(
            ColumnDef("id", "INTEGER", primaryKey = true),
            ColumnDef("name", "TEXT", notNull = true),
            ColumnDef("email", "TEXT", unique = true),
        ),
        ifNotExists = false,
    )
    backend.insert("users", row("id", 1, "name", "Ada", "email", "ada@example.test"))
    backend.insert("users", row("id", 2, "name", "Grace"))
    return backend
}

private fun row(vararg values: Any?): Row {
    val row = Row()
    var index = 0
    while (index < values.size) {
        row[values[index] as String] = values[index + 1]
        index += 2
    }
    return row
}

private fun RowIterator.toList(): List<Row> {
    val rows = mutableListOf<Row>()
    use {
        while (true) {
            rows += it.next() ?: break
        }
    }
    return rows
}

internal fun registerSqlBackendTests(suite: Suite) {
    suite.add("sql_backend/classifies_and_compares_sql_values") {
        expect(SqlValues.isSqlValue(null)).toBeTrue()
        expect(SqlValues.isSqlValue(true)).toBeTrue()
        expect(SqlValues.isSqlValue(42)).toBeTrue()
        expect(SqlValues.isSqlValue(1.5)).toBeTrue()
        expect(SqlValues.isSqlValue("text")).toBeTrue()
        expect(SqlValues.isSqlValue(Blob("abc"))).toBeTrue()
        expect(SqlValues.isSqlValue(Any())).toBeFalse()

        expect(SqlValues.typeName(null)).toBe("NULL")
        expect(SqlValues.typeName(false)).toBe("BOOLEAN")
        expect(SqlValues.typeName(1)).toBe("INTEGER")
        expect(SqlValues.typeName(1.0)).toBe("REAL")
        expect(SqlValues.typeName("x")).toBe("TEXT")
        expect(SqlValues.typeName(Blob("x"))).toBe("BLOB")

        expect(SqlValues.compare(null, 1)).toBeLessThan(0)
        expect(SqlValues.compare(false, true)).toBeLessThan(0)
        expect(SqlValues.compare(1, 2)).toBeLessThan(0)
        expect(SqlValues.compare("b", "a")).toBeGreaterThan(0)
        expect(SqlValues.compare(Blob("a"), Blob("a"))).toBe(0)
        Verdict.PASS
    }

    suite.add("sql_backend/iterators_and_cursors_return_copies") {
        val rows = listOf(row("id", 1, "name", "Ada"), row("id", 2, "name", "Grace"))
        val iterator = ListRowIterator(rows)
        val first = iterator.next()!!
        first["name"] = "mutated"
        expect(iterator.next()!!["name"]).toBe("Grace")
        expect(iterator.next()).toBeNull()

        val cursor = ListCursor(rows, "users")
        expect(cursor.next()!!["name"]).toBe("Ada")
        val current = cursor.currentRow()!!
        current["name"] = "mutated"
        expect(cursor.currentRow()!!["name"]).toBe("Ada")
        expect(cursor.currentIndex()).toBe(0)
        Verdict.PASS
    }

    suite.add("sql_backend/creates_inserts_scans_and_adapts_schema") {
        val backend = users()
        expect(backend.tables()).toBe(listOf("users"))
        expect(backend.columns("USERS").map { it.name }).toBe(listOf("id", "name", "email"))
        expect(backendAsSchemaProvider(backend).columns("users")).toBe(listOf("id", "name", "email"))

        val rows = backend.scan("users").toList()
        expect(rows.size).toBe(2)
        expect(rows[0]["name"]).toBe("Ada")
        expect(rows[1]["email"]).toBeNull()
        Verdict.PASS
    }

    suite.add("sql_backend/constraints_reject_bad_rows") {
        val backend = users()
        expectThrown { backend.insert("users", row("id", 2)) }.toThrow<ConstraintViolation>()
        expectThrown { backend.insert("users", row("id", 1, "name", "Ada Again")) }
            .toThrow<ConstraintViolation>()
        expectThrown { backend.insert("users", row("id", 3, "name", "Lin", "missing", 1)) }
            .toThrow<ColumnNotFound>()
        backend.insert("users", row("id", 3, "name", "Lin", "email", "lin@example.test"))
        expectThrown {
            backend.insert("users", row("id", 4, "name", "Other Lin", "email", "lin@example.test"))
        }.toThrow<ConstraintViolation>()
        Verdict.PASS
    }

    suite.add("sql_backend/updates_and_deletes_positioned_rows") {
        val backend = users()
        val cursor = backend.openCursor("users")
        cursor.next()
        backend.update("users", cursor, mapOf("name" to "Augusta Ada"))
        expect(backend.scan("users").toList()[0]["name"]).toBe("Augusta Ada")

        cursor.next()
        backend.delete("users", cursor)
        val rows = backend.scan("users").toList()
        expect(rows.size).toBe(1)
        expect(rows[0]["name"]).toBe("Augusta Ada")
        Verdict.PASS
    }

    suite.add("sql_backend/ddl_creates_adds_and_drops_tables") {
        val backend = users()
        expectThrown { backend.createTable("users", emptyList(), ifNotExists = false) }
            .toThrow<TableAlreadyExists>()
        backend.createTable("users", emptyList(), ifNotExists = true)
        backend.addColumn("users", ColumnDef.withDefault("active", "BOOLEAN", true))
        expect(backend.scan("users").toList()[0]["active"]).toBe(true)
        expectThrown { backend.addColumn("users", ColumnDef("ACTIVE", "BOOLEAN")) }
            .toThrow<ColumnAlreadyExists>()

        backend.dropTable("users", ifExists = false)
        expectThrown { backend.columns("users") }.toThrow<TableNotFound>()
        backend.dropTable("users", ifExists = true)
        Verdict.PASS
    }

    suite.add("sql_backend/indexes_scan_rowids_and_enforce_uniqueness") {
        val backend = users()
        backend.insert("users", row("id", 3, "name", "Lin"))
        backend.createIndex(IndexDef("idx_users_name", "users", listOf("name")))

        val rowids = backend.scanIndex("idx_users_name", listOf("G"), listOf("M"), loInclusive = false, hiInclusive = false)
        expect(backend.scanByRowids("users", rowids).toList().map { it["name"] })
            .toBe(listOf("Grace", "Lin"))
        expect(backend.listIndexes("users")[0].name).toBe("idx_users_name")
        expectThrown { backend.createIndex(IndexDef("idx_users_name", "users", listOf("id"))) }
            .toThrow<IndexAlreadyExists>()
        backend.dropIndex("idx_users_name")
        expect(backend.listIndexes()).toBe(emptyList<IndexDef>())
        backend.dropIndex("idx_users_name", ifExists = true)
        expectThrown { backend.scanIndex("missing") }.toThrow<IndexNotFound>()

        backend.createIndex(IndexDef("idx_email", "users", listOf("email"), unique = true))
        expectThrown {
            backend.insert("users", row("id", 4, "name", "Other Ada", "email", "ada@example.test"))
        }.toThrow<ConstraintViolation>()
        Verdict.PASS
    }

    suite.add("sql_backend/transactions_and_savepoints_restore_snapshots") {
        val backend = users()
        val handle = backend.beginTransaction()
        backend.insert("users", row("id", 3, "name", "Lin"))
        expect(backend.currentTransaction()).toBe(handle)
        backend.rollback(handle)
        expect(backend.scan("users").toList().size).toBe(2)

        val committed = backend.beginTransaction()
        backend.insert("users", row("id", 3, "name", "Lin"))
        backend.createSavepoint("after_lin")
        backend.insert("users", row("id", 4, "name", "Katherine"))
        backend.rollbackToSavepoint("after_lin")
        expect(backend.scan("users").toList().size).toBe(3)
        backend.releaseSavepoint("after_lin")
        backend.commit(committed)
        expect(backend.currentTransaction()).toBeNull()
        Verdict.PASS
    }

    suite.add("sql_backend/triggers_and_versions_are_stored") {
        val backend = users()
        val initial = backend.schemaVersion
        val trigger = TriggerDef("users_ai", "users", "after", "insert", "SELECT 1")
        backend.createTrigger(trigger)

        expect(backend.schemaVersion).toBeGreaterThan(initial)
        expect(backend.listTriggers("users")[0].name).toBe("users_ai")
        expect(backend.listTriggers("users")[0].timing).toBe("AFTER")
        expectThrown { backend.createTrigger(trigger) }.toThrow<TriggerAlreadyExists>()
        backend.userVersion = 7
        expect(backend.userVersion).toBe(7)
        backend.dropTrigger("users_ai")
        expect(backend.listTriggers("users")).toBe(emptyList<TriggerDef>())
        backend.dropTrigger("users_ai", ifExists = true)
        expectThrown { backend.dropTrigger("users_ai") }.toThrow<TriggerNotFound>()
        Verdict.PASS
    }
}
