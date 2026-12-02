package com.codingadventures.sqlbackend;

import com.codingadventures.sqlbackend.SqlBackend.ColumnDef;
import com.codingadventures.sqlbackend.SqlBackend.InMemoryBackend;
import com.codingadventures.sqlbackend.SqlBackend.IndexDef;
import com.codingadventures.sqlbackend.SqlBackend.Row;
import com.codingadventures.sqlbackend.SqlBackend.TriggerDef;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

public final class SqlBackendTest {

    private SqlBackendTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        suite.add("sql_backend/classifies_sql_values", ctx -> {
            expect(SqlBackend.SqlValues.typeName(null)).toBe("NULL");
            expect(SqlBackend.SqlValues.typeName(true)).toBe("BOOLEAN");
            expect(SqlBackend.SqlValues.typeName(42)).toBe("INTEGER");
            expect(SqlBackend.SqlValues.typeName(1.5)).toBe("REAL");
            expect(SqlBackend.SqlValues.typeName("hello")).toBe("TEXT");
            expect(SqlBackend.SqlValues.typeName(new byte[] {1, 2})).toBe("BLOB");
            expect(SqlBackend.SqlValues.isSqlValue(new Object())).toBeFalse();
            expectThrown(() -> SqlBackend.SqlValues.typeName(new Object()))
                .toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("sql_backend/iterators_return_copies_and_cursors_track_rows", ctx -> {
            var source = new Row(Map.of("id", 1, "name", "Alice"));
            var iterator = new SqlBackend.ListRowIterator(List.of(source));
            var row = iterator.next();
            row.put("name", "mutated");
            expect(source.get("name")).toBe("Alice");
            expect(iterator.next()).toBeNull();

            var backend = users();
            var cursor = backend.openCursor("users");
            expect(cursor.currentRow()).toBeNull();
            expect(cursor.next().get("id")).toBe(1);
            expect(cursor.currentRow().get("id")).toBe(1);
            cursor.close();
            expect(cursor.next()).toBeNull();
            return Verdict.PASS;
        });

        suite.add("sql_backend/exposes_schema_and_schema_provider", ctx -> {
            var backend = users();
            expect(backend.tables()).toContain("users");
            expect(backend.columns("users").get(1).name()).toBe("name");

            var schema = SqlBackend.asSchemaProvider(backend);
            expect(schema.columns("users")).toEqual(List.of("id", "name", "age", "email"));
            expectThrown(() -> schema.columns("missing")).toThrow(SqlBackend.TableNotFound.class);
            return Verdict.PASS;
        });

        suite.add("sql_backend/scans_rows_in_insertion_order", ctx -> {
            var rows = collect(users().scan("users"));
            expect(rows.stream().map(row -> row.get("id")).toList()).toEqual(List.of(1, 2, 3));
            return Verdict.PASS;
        });

        suite.add("sql_backend/insert_applies_defaults_and_validates_rows", ctx -> {
            var backend = new InMemoryBackend();
            backend.createTable("items", List.of(
                new ColumnDef("id", "INTEGER", false, true, false),
                ColumnDef.withDefault("status", "TEXT", "active")
            ), false);

            backend.insert("items", row("id", 1));
            expectThrown(() -> backend.insert("items", row("id", 2, "ghost", "x")))
                .toThrow(SqlBackend.ColumnNotFound.class);
            expect(collect(backend.scan("items")).get(0).get("status")).toBe("active");
            return Verdict.PASS;
        });

        suite.add("sql_backend/constraints_reject_primary_key_not_null_and_unique_violations", ctx -> {
            var backend = users();
            expectThrown(() ->
                backend.insert("users", row("id", 1, "name", "Dup", "age", 9, "email", "dup@example.com")))
                .toThrow(SqlBackend.ConstraintViolation.class);
            expectThrown(() ->
                backend.insert("users", row("id", 4, "name", null, "age", 9, "email", "dup@example.com")))
                .toThrow(SqlBackend.ConstraintViolation.class);
            expectThrown(() ->
                backend.insert("users", row("id", 4, "name", "Dup", "age", 9, "email", "alice@example.com")))
                .toThrow(SqlBackend.ConstraintViolation.class);
            return Verdict.PASS;
        });

        suite.add("sql_backend/unique_allows_multiple_null_values", ctx -> {
            var backend = new InMemoryBackend();
            backend.createTable("users", List.of(
                new ColumnDef("id", "INTEGER", false, true, false),
                new ColumnDef("email", "TEXT", false, false, true)
            ), false);

            backend.insert("users", row("id", 1, "email", null));
            backend.insert("users", row("id", 2, "email", null));
            expect(collect(backend.scan("users")).size()).toBe(2);
            return Verdict.PASS;
        });

        suite.add("sql_backend/positioned_update_and_delete_use_cursor", ctx -> {
            var backend = users();
            var cursor = backend.openCursor("users");
            expect(cursor.next().get("id")).toBe(1);

            backend.update("users", cursor, Map.<String, Object>of("name", "ALICE"));
            expect(backend.openCursor("users").next().get("name")).toBe("ALICE");

            backend.delete("users", cursor);
            expect(backend.openCursor("users").next().get("id")).toBe(2);
            expectThrown(() -> backend.update("users", cursor, Map.<String, Object>of("name", "x")))
                .toThrow(SqlBackend.Unsupported.class);
            return Verdict.PASS;
        });

        suite.add("sql_backend/ddl_creates_drops_and_adds_columns", ctx -> {
            var backend = new InMemoryBackend();
            backend.createTable("t", List.of(new ColumnDef("id", "INTEGER")), false);
            backend.createTable("t", List.of(), true);
            expectThrown(() -> backend.createTable("t", List.of(), false))
                .toThrow(SqlBackend.TableAlreadyExists.class);

            backend.addColumn("t", ColumnDef.withDefault("status", "TEXT", "new"));
            backend.insert("t", row("id", 1));
            expect(collect(backend.scan("t")).get(0).get("status")).toBe("new");
            expectThrown(() -> backend.addColumn("t", new ColumnDef("status", "TEXT")))
                .toThrow(SqlBackend.ColumnAlreadyExists.class);
            expectThrown(() -> backend.addColumn("t", new ColumnDef("required", "TEXT", true, false, false)))
                .toThrow(SqlBackend.ConstraintViolation.class);

            backend.dropTable("t", false);
            backend.dropTable("t", true);
            expectThrown(() -> backend.dropTable("t", false))
                .toThrow(SqlBackend.TableNotFound.class);
            return Verdict.PASS;
        });

        suite.add("sql_backend/transactions_commit_rollback_and_reject_stale_handles", ctx -> {
            var backend = users();
            var handle = backend.beginTransaction();
            backend.insert("users", row("id", 4, "name", "Dave", "age", 41, "email", "dave@example.com"));
            backend.rollback(handle);
            expect(collect(backend.scan("users")).stream().anyMatch(row -> row.get("id").equals(4))).toBeFalse();

            var committed = backend.beginTransaction();
            backend.insert("users", row("id", 4, "name", "Dave", "age", 41, "email", "dave@example.com"));
            backend.commit(committed);
            expect(collect(backend.scan("users")).stream().anyMatch(row -> row.get("id").equals(4))).toBeTrue();

            var active = backend.beginTransaction();
            expect(backend.currentTransaction().orElseThrow()).toBe(active);
            expectThrown(backend::beginTransaction).toThrow(SqlBackend.Unsupported.class);
            backend.commit(active);
            expectThrown(() -> backend.commit(active)).toThrow(SqlBackend.Unsupported.class);
            return Verdict.PASS;
        });

        suite.add("sql_backend/indexes_list_scan_and_drop", ctx -> {
            var backend = users();
            backend.createIndex(new IndexDef("idx_age", "users", List.of("age")));

            expect(backend.listIndexes("users").get(0).name()).toBe("idx_age");
            var rowids = new ArrayList<Integer>();
            backend.scanIndex("idx_age", List.<Object>of(25), List.<Object>of(30), true, true).forEach(rowids::add);
            expect(rowids).toEqual(List.of(1, 0));
            expect(collect(backend.scanByRowids("users", rowids)).stream().map(row -> row.get("id")).toList())
                .toEqual(List.of(2, 1));

            backend.dropIndex("idx_age", false);
            expect(backend.listIndexes(null).size()).toBe(0);
            expectThrown(() -> backend.dropIndex("idx_age", false)).toThrow(SqlBackend.IndexNotFound.class);
            backend.dropIndex("idx_age", true);
            return Verdict.PASS;
        });

        suite.add("sql_backend/index_creation_validates_inputs", ctx -> {
            var backend = users();
            backend.createIndex(new IndexDef("idx_email", "users", List.of("email"), true, false));

            expectThrown(() -> backend.createIndex(new IndexDef("idx_email", "users", List.of("email"))))
                .toThrow(SqlBackend.IndexAlreadyExists.class);
            expectThrown(() -> backend.createIndex(new IndexDef("idx_missing", "missing", List.of("id"))))
                .toThrow(SqlBackend.TableNotFound.class);
            expectThrown(() -> backend.createIndex(new IndexDef("idx_bad", "users", List.of("missing"))))
                .toThrow(SqlBackend.ColumnNotFound.class);
            expectThrown(() -> backend.scanIndex("missing", null, null, true, true).iterator().hasNext())
                .toThrow(SqlBackend.IndexNotFound.class);
            return Verdict.PASS;
        });

        suite.add("sql_backend/optional_savepoints_and_triggers_default_cleanly", ctx -> {
            var backend = users();
            expectThrown(() -> backend.createSavepoint("s1")).toThrow(SqlBackend.Unsupported.class);
            expectThrown(() -> backend.createTrigger(new TriggerDef("tr", "users", "AFTER", "INSERT", "SELECT 1")))
                .toThrow(SqlBackend.Unsupported.class);
            expect(backend.listTriggers("users").size()).toBe(0);
            return Verdict.PASS;
        });
    }

    private static InMemoryBackend users() {
        var backend = new InMemoryBackend();
        backend.createTable("users", List.of(
            new ColumnDef("id", "INTEGER", false, true, false),
            new ColumnDef("name", "TEXT", true, false, false),
            new ColumnDef("age", "INTEGER"),
            new ColumnDef("email", "TEXT", false, false, true)
        ), false);
        backend.insert("users", row("id", 1, "name", "Alice", "age", 30, "email", "alice@example.com"));
        backend.insert("users", row("id", 2, "name", "Bob", "age", 25, "email", "bob@example.com"));
        backend.insert("users", row("id", 3, "name", "Carol", "age", null, "email", null));
        return backend;
    }

    private static Row row(Object... keyValues) {
        var row = new Row();
        for (int i = 0; i < keyValues.length; i += 2) {
            row.put((String) keyValues[i], keyValues[i + 1]);
        }
        return row;
    }

    private static List<Row> collect(SqlBackend.RowIterator iterator) {
        var rows = new ArrayList<Row>();
        try {
            Row row;
            while ((row = iterator.next()) != null) {
                rows.add(row);
            }
        } finally {
            iterator.close();
        }
        return rows;
    }
}
