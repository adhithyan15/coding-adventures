using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.SqlBackend.Tests;

internal static class TestBackends
{
    public static InMemoryBackend MakeUsers()
    {
        var backend = new InMemoryBackend();
        backend.CreateTable(
            "users",
            new[]
            {
                new ColumnDef("id", "INTEGER", PrimaryKey: true),
                new ColumnDef("name", "TEXT", NotNull: true),
                new ColumnDef("age", "INTEGER"),
                new ColumnDef("email", "TEXT", Unique: true),
            },
            ifNotExists: false);
        backend.Insert("users", new Row { ["id"] = 1, ["name"] = "Alice", ["age"] = 30, ["email"] = "alice@example.com" });
        backend.Insert("users", new Row { ["id"] = 2, ["name"] = "Bob", ["age"] = 25, ["email"] = "bob@example.com" });
        backend.Insert("users", new Row { ["id"] = 3, ["name"] = "Carol", ["age"] = null, ["email"] = null });
        return backend;
    }
}

public static class SqlBackendTestRunner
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
        SqlValueTests.Register(suite);
        RowIteratorTests.Register(suite);
        SchemaTests.Register(suite);
        InMemoryBackendTests.Register(suite);
        SqlValueDiscriminatedUnionTests.Register(suite);
        return RunMain.Run(suite, args);
    }

    internal static void RegisterTest(Suite suite, string id, Action body) =>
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
}

public static class SqlValueTests
{
    internal static void Register(Suite suite)
    {
        SqlBackendTestRunner.RegisterTest(suite, "sql-values/type-names-match-portable-value-set", TypeNamesMatchPortableValueSet);
        SqlBackendTestRunner.RegisterTest(suite, "sql-values/rejects-non-sql-values", RejectsNonSqlValues);
    }

    private static void TypeNamesMatchPortableValueSet()
    {
        Expect(SqlValues.TypeName(null)).ToBe("NULL");
        Expect(SqlValues.TypeName(true)).ToBe("BOOLEAN");
        Expect(SqlValues.TypeName(42)).ToBe("INTEGER");
        Expect(SqlValues.TypeName(1.5)).ToBe("REAL");
        Expect(SqlValues.TypeName("hello")).ToBe("TEXT");
        Expect(SqlValues.TypeName(new byte[] { 1, 2 })).ToBe("BLOB");
    }

    private static void RejectsNonSqlValues()
    {
        Expect(SqlValues.IsSqlValue(new object())).ToBeFalse();
        Expect(() => SqlValues.TypeName(new object())).ToThrow<ArgumentException>();
    }
}

public static class RowIteratorTests
{
    internal static void Register(Suite suite)
    {
        SqlBackendTestRunner.RegisterTest(suite, "row-iterator/list-row-iterator-returns-copies", ListRowIteratorReturnsCopies);
        SqlBackendTestRunner.RegisterTest(suite, "row-iterator/list-cursor-tracks-current-row", ListCursorTracksCurrentRow);
    }

    private static void ListRowIteratorReturnsCopies()
    {
        var rows = new[] { new Row { ["id"] = 1, ["name"] = "alice" } };
        var iterator = new ListRowIterator(rows);
        var first = iterator.Next();

        Expect(first).ToNotBeNull();
        first!["name"] = "mutated";
        Expect(rows[0]["name"]).ToBe("alice");
        Expect(iterator.Next()).ToBeNull();
    }

    private static void ListCursorTracksCurrentRow()
    {
        var rows = new List<Row> { new() { ["id"] = 1 }, new() { ["id"] = 2 } };
        var cursor = new ListCursor(rows);

        Expect(cursor.CurrentRow).ToBeNull();
        Expect(cursor.Next()?["id"]).ToBe(1);
        Expect(cursor.CurrentRow?["id"]).ToBe(1);
        Expect(cursor.Next()?["id"]).ToBe(2);
        cursor.Close();
        Expect(cursor.Next()).ToBeNull();
    }
}

public static class SchemaTests
{
    internal static void Register(Suite suite)
    {
        SqlBackendTestRunner.RegisterTest(suite, "schema/column-flags-expose-effective-constraints", ColumnFlagsExposeEffectiveConstraints);
        SqlBackendTestRunner.RegisterTest(suite, "schema/schema-provider-adapter-returns-column-names", SchemaProviderAdapterReturnsColumnNames);
    }

    private static void ColumnFlagsExposeEffectiveConstraints()
    {
        var pk = new ColumnDef("id", "INTEGER", PrimaryKey: true);
        var unique = new ColumnDef("email", "TEXT", Unique: true);
        var withNullDefault = ColumnDef.WithDefault("middle", "TEXT", null);

        Expect(pk.EffectiveNotNull).ToBeTrue();
        Expect(pk.EffectiveUnique).ToBeTrue();
        Expect(unique.EffectiveNotNull).ToBeFalse();
        Expect(unique.EffectiveUnique).ToBeTrue();
        Expect(withNullDefault.HasDefault).ToBeTrue();
        Expect(withNullDefault.DefaultValue).ToBeNull();
    }

    private static void SchemaProviderAdapterReturnsColumnNames()
    {
        var backend = TestBackends.MakeUsers();
        var schema = BackendAdapters.AsSchemaProvider(backend);

        Expect(schema.Columns("users")).ToEqual(new[] { "id", "name", "age", "email" });
        Expect(() => schema.Columns("missing")).ToThrow<TableNotFound>();
    }
}

public static class InMemoryBackendTests
{
    internal static void Register(Suite suite)
    {
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/tables-and-columns-expose-schema", TablesAndColumnsExposeSchema);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/scan-yields-rows-in-insertion-order", ScanYieldsRowsInInsertionOrder);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/insert-applies-defaults-and-rejects-unknown-columns", InsertAppliesDefaultsAndRejectsUnknownColumns);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/insert-enforces-primary-key-and-unique-constraints", InsertEnforcesPrimaryKeyAndUniqueConstraints);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/unique-columns-allow-multiple-nulls", UniqueColumnsAllowMultipleNulls);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/positioned-update-and-delete-use-cursor", PositionedUpdateAndDeleteUseCursor);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/update-rejects-invalid-cursor-and-unknown-columns", UpdateRejectsInvalidCursorAndUnknownColumns);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/create-drop-and-add-column-implement-ddl", CreateDropAndAddColumnImplementDdl);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/transactions-commit-and-rollback", TransactionsCommitAndRollback);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/transactions-reject-nested-and-stale-handles", TransactionsRejectNestedAndStaleHandles);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/indexes-can-be-listed-scanned-and-dropped", IndexesCanBeListedScannedAndDropped);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/index-creation-validates-inputs", IndexCreationValidatesInputs);
        SqlBackendTestRunner.RegisterTest(suite, "in-memory-backend/default-savepoints-and-triggers-expose-optional-ops", DefaultSavepointsAndTriggersExposeOptionalOperations);
    }

    private static void TablesAndColumnsExposeSchema()
    {
        var backend = TestBackends.MakeUsers();

        Expect(backend.Tables()).ToContain("users");
        Expect(backend.Columns("users")[1].Name).ToBe("name");
        Expect(() => backend.Columns("missing")).ToThrow<TableNotFound>();
    }

    private static void ScanYieldsRowsInInsertionOrder()
    {
        var backend = TestBackends.MakeUsers();
        usingIterator(backend.Scan("users"), rows =>
        {
            Expect(rows.Select(row => row["id"]).ToArray()).ToEqual(new object?[] { 1, 2, 3 });
        });
    }

    private static void InsertAppliesDefaultsAndRejectsUnknownColumns()
    {
        var backend = new InMemoryBackend();
        backend.CreateTable(
            "items",
            new[]
            {
                new ColumnDef("id", "INTEGER", PrimaryKey: true),
                ColumnDef.WithDefault("status", "TEXT", "active"),
            },
            ifNotExists: false);

        backend.Insert("items", new Row { ["id"] = 1 });
        Expect(() => backend.Insert("items", new Row { ["id"] = 2, ["ghost"] = "x" })).ToThrow<ColumnNotFound>();

        usingIterator(backend.Scan("items"), rows =>
        {
            Expect(rows).ToHaveLength(1);
            Expect(rows[0]["status"]).ToBe("active");
        });
    }

    private static void InsertEnforcesPrimaryKeyAndUniqueConstraints()
    {
        var backend = TestBackends.MakeUsers();

        Expect(() => backend.Insert("users", new Row
        {
            ["id"] = 1,
            ["name"] = "duplicate",
            ["age"] = 99,
            ["email"] = "dup@example.com",
        })).ToThrow<ConstraintViolation>();

        Expect(() => backend.Insert("users", new Row
        {
            ["id"] = 4,
            ["name"] = "duplicate",
            ["age"] = 99,
            ["email"] = "alice@example.com",
        })).ToThrow<ConstraintViolation>();
    }

    private static void UniqueColumnsAllowMultipleNulls()
    {
        var backend = new InMemoryBackend();
        backend.CreateTable(
            "users",
            new[] { new ColumnDef("id", "INTEGER", PrimaryKey: true), new ColumnDef("email", "TEXT", Unique: true) },
            ifNotExists: false);

        backend.Insert("users", new Row { ["id"] = 1, ["email"] = null });
        backend.Insert("users", new Row { ["id"] = 2, ["email"] = null });

        usingIterator(backend.Scan("users"), rows => Expect(rows.Count).ToBe(2));
    }

    private static void PositionedUpdateAndDeleteUseCursor()
    {
        var backend = TestBackends.MakeUsers();
        var cursor = backend.OpenCursor("users");
        Expect(cursor.Next()?["id"]).ToBe(1);

        backend.Update("users", cursor, new Dictionary<string, object?> { ["name"] = "ALICE" });
        Expect(backend.OpenCursor("users").Next()?["name"]).ToBe("ALICE");

        backend.Delete("users", cursor);
        Expect(backend.OpenCursor("users").Next()?["id"]).ToBe(2);
    }

    private static void UpdateRejectsInvalidCursorAndUnknownColumns()
    {
        var backend = TestBackends.MakeUsers();
        var cursor = backend.OpenCursor("users");

        Expect(() => backend.Update("users", cursor, new Dictionary<string, object?> { ["name"] = "x" })).ToThrow<Unsupported>();

        cursor.Next();
        Expect(() => backend.Update("users", cursor, new Dictionary<string, object?> { ["ghost"] = "x" })).ToThrow<ColumnNotFound>();
        Expect(() => backend.Update("users", new FakeCursor(), new Dictionary<string, object?>())).ToThrow<Unsupported>();
    }

    private static void CreateDropAndAddColumnImplementDdl()
    {
        var backend = new InMemoryBackend();
        backend.CreateTable("t", new[] { new ColumnDef("id", "INTEGER") }, ifNotExists: false);
        backend.CreateTable("t", Array.Empty<ColumnDef>(), ifNotExists: true);
        Expect(() => backend.CreateTable("t", Array.Empty<ColumnDef>(), ifNotExists: false)).ToThrow<TableAlreadyExists>();

        backend.AddColumn("t", ColumnDef.WithDefault("status", "TEXT", "new"));
        backend.Insert("t", new Row { ["id"] = 1 });
        usingIterator(backend.Scan("t"), rows =>
        {
            Expect(rows).ToHaveLength(1);
            Expect(rows[0]["status"]).ToBe("new");
        });

        Expect(() => backend.AddColumn("t", new ColumnDef("status", "TEXT"))).ToThrow<ColumnAlreadyExists>();
        Expect(() => backend.AddColumn("t", new ColumnDef("must_have", "TEXT", NotNull: true))).ToThrow<ConstraintViolation>();

        backend.DropTable("t", ifExists: false);
        backend.DropTable("t", ifExists: true);
        Expect(() => backend.DropTable("t", ifExists: false)).ToThrow<TableNotFound>();
    }

    private static void TransactionsCommitAndRollback()
    {
        var backend = TestBackends.MakeUsers();
        var handle = backend.BeginTransaction();
        backend.Insert("users", new Row { ["id"] = 4, ["name"] = "Dave", ["age"] = 41, ["email"] = "dave@example.com" });
        backend.Rollback(handle);
        usingIterator(backend.Scan("users"), rows => Expect(rows.Any(row => Equals(row["id"], 4))).ToBeFalse());

        var committed = backend.BeginTransaction();
        backend.Insert("users", new Row { ["id"] = 4, ["name"] = "Dave", ["age"] = 41, ["email"] = "dave@example.com" });
        backend.Commit(committed);
        usingIterator(backend.Scan("users"), rows => Expect(rows.Any(row => Equals(row["id"], 4))).ToBeTrue());
    }

    private static void TransactionsRejectNestedAndStaleHandles()
    {
        var backend = TestBackends.MakeUsers();
        var first = backend.BeginTransaction();

        Expect(backend.CurrentTransaction()).ToBe(first);
        Expect(() => backend.BeginTransaction()).ToThrow<Unsupported>();
        backend.Commit(first);
        Expect(() => backend.Commit(first)).ToThrow<Unsupported>();
    }

    private static void IndexesCanBeListedScannedAndDropped()
    {
        var backend = TestBackends.MakeUsers();
        backend.CreateIndex(new IndexDef("idx_age", "users", new[] { "age" }));

        var indexes = backend.ListIndexes("users");
        Expect(indexes).ToHaveLength(1);
        Expect(indexes[0].Name).ToBe("idx_age");
        var rowids = backend.ScanIndex("idx_age", new object?[] { 25 }, new object?[] { 30 }).ToArray();
        Expect(rowids).ToEqual(new[] { 1, 0 });

        usingIterator(backend.ScanByRowIds("users", rowids), rows =>
        {
            Expect(rows.Select(row => row["id"]).ToArray()).ToEqual(new object?[] { 2, 1 });
        });

        backend.DropIndex("idx_age");
        Expect(backend.ListIndexes()).ToHaveLength(0);
        Expect(() => backend.DropIndex("idx_age")).ToThrow<IndexNotFound>();
        backend.DropIndex("idx_age", ifExists: true);
    }

    private static void IndexCreationValidatesInputs()
    {
        var backend = TestBackends.MakeUsers();
        backend.CreateIndex(new IndexDef("idx_email", "users", new[] { "email" }, unique: true));

        Expect(() => backend.CreateIndex(new IndexDef("idx_email", "users", new[] { "email" }))).ToThrow<IndexAlreadyExists>();
        Expect(() => backend.CreateIndex(new IndexDef("bad_table", "missing", new[] { "id" }))).ToThrow<TableNotFound>();
        Expect(() => backend.CreateIndex(new IndexDef("bad_column", "users", new[] { "missing" }))).ToThrow<ColumnNotFound>();
        Expect(() => backend.ScanIndex("missing", null, null).ToArray()).ToThrow<IndexNotFound>();
    }

    private static void DefaultSavepointsAndTriggersExposeOptionalOperations()
    {
        var backend = TestBackends.MakeUsers();

        Expect(() => backend.CreateSavepoint("s1")).ToThrow<Unsupported>();
        Expect(() => backend.CreateTrigger(new TriggerDef("tr", "users", "AFTER", "INSERT", "SELECT 1"))).ToThrow<Unsupported>();
        Expect(backend.ListTriggers("users")).ToHaveLength(0);
    }

    private static void usingIterator(IRowIterator iterator, Action<IReadOnlyList<Row>> assertions)
    {
        var rows = new List<Row>();
        try
        {
            while (iterator.Next() is { } row)
            {
                rows.Add(row);
            }

            assertions(rows);
        }
        finally
        {
            iterator.Close();
        }
    }

    private sealed class FakeCursor : ICursor
    {
        public Row? CurrentRow => null;
        public Row? Next() => null;
        public void Close()
        {
        }
    }
}
