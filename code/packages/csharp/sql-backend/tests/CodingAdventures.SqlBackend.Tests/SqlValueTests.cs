// SqlValueTests.cs — unit tests for the SqlValue discriminated union.
//
// SqlValue is a closed, typed representation of a SQL primitive. This is distinct
// from the portable object?-based row values; SqlValue provides richer type safety
// for callers that want explicit variant handling rather than runtime type checks.

using CodingAdventures.SqlBackend;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.SqlBackend.Tests;

public static class SqlValueDiscriminatedUnionTests
{
    internal static void Register(Suite suite)
    {
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/null-is-singleton", Null_IsSingleton);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/null-has-correct-kind", Null_HasCorrectKind);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/null-to-string-returns-null", Null_ToString_ReturnsNULL);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/null-equals-null", Null_EqualsNull);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/null-does-not-equal-integer", Null_DoesNotEqualInteger);

        SqlBackendTestRunner.RegisterTest(suite, "sql-value/integer-has-correct-kind", Integer_HasCorrectKind);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/integer-round-trips-0", () => Integer_RoundTrips(0L));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/integer-round-trips-1", () => Integer_RoundTrips(1L));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/integer-round-trips-neg-1", () => Integer_RoundTrips(-1L));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/integer-round-trips-max", () => Integer_RoundTrips(long.MaxValue));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/integer-round-trips-min", () => Integer_RoundTrips(long.MinValue));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/integer-as-real-throws", Integer_AsReal_Throws);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/integer-equality", Integer_Equality);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/integer-to-string", Integer_ToString);

        SqlBackendTestRunner.RegisterTest(suite, "sql-value/real-has-correct-kind", Real_HasCorrectKind);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/real-round-trips-0", () => Real_RoundTrips(0.0));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/real-round-trips-pi", () => Real_RoundTrips(3.14));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/real-round-trips-neg-1.5", () => Real_RoundTrips(-1.5));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/real-as-integer-throws", Real_AsInteger_Throws);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/real-equality", Real_Equality);

        SqlBackendTestRunner.RegisterTest(suite, "sql-value/text-has-correct-kind", Text_HasCorrectKind);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/text-round-trips", Text_RoundTrips);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/text-null-argument-throws", Text_NullArgument_Throws);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/text-equality", Text_Equality);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/text-to-string-returns-raw", Text_ToString_ReturnsRawString);

        SqlBackendTestRunner.RegisterTest(suite, "sql-value/boolean-has-correct-kind", Boolean_HasCorrectKind);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/boolean-round-trips-true", () => Boolean_RoundTrips(true));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/boolean-round-trips-false", () => Boolean_RoundTrips(false));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/boolean-equality", Boolean_Equality);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/boolean-to-string", Boolean_ToString);

        SqlBackendTestRunner.RegisterTest(suite, "sql-value/blob-has-correct-kind", Blob_HasCorrectKind);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/blob-round-trips", Blob_RoundTrips);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/blob-null-argument-throws", Blob_NullArgument_Throws);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/blob-content-equality", Blob_ContentEquality);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/blob-to-string-contains-length", Blob_ToString_ContainsLength);

        SqlBackendTestRunner.RegisterTest(suite, "sql-value/type-name-null", () => SqlTypeName_ReturnsCorrectName(SqlValueKind.Null, "NULL"));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/type-name-integer", () => SqlTypeName_ReturnsCorrectName(SqlValueKind.Integer, "INTEGER"));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/type-name-real", () => SqlTypeName_ReturnsCorrectName(SqlValueKind.Real, "REAL"));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/type-name-text", () => SqlTypeName_ReturnsCorrectName(SqlValueKind.Text, "TEXT"));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/type-name-boolean", () => SqlTypeName_ReturnsCorrectName(SqlValueKind.Boolean, "BOOLEAN"));
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/type-name-blob", () => SqlTypeName_ReturnsCorrectName(SqlValueKind.Blob, "BLOB"));

        SqlBackendTestRunner.RegisterTest(suite, "sql-value/different-kinds-are-not-equal", DifferentKinds_AreNotEqual);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/operator-equals-works", OperatorEquals_Works);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/as-text-throws-when-not-text", AsText_Throws_WhenKindIsNotText);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/as-boolean-throws-when-not-boolean", AsBoolean_Throws_WhenKindIsNotBoolean);
        SqlBackendTestRunner.RegisterTest(suite, "sql-value/as-blob-throws-when-not-blob", AsBlob_Throws_WhenKindIsNotBlob);
    }

    // ── Null ─────────────────────────────────────────────────────────────────

    private static void Null_IsSingleton()
    {
        Expect(ReferenceEquals(SqlValue.Null, SqlValue.Null)).ToBeTrue();
    }

    private static void Null_HasCorrectKind()
    {
        Expect(SqlValue.Null.Kind).ToBe(SqlValueKind.Null);
        Expect(SqlValue.Null.IsNull).ToBeTrue();
    }

    private static void Null_ToString_ReturnsNULL()
    {
        Expect(SqlValue.Null.ToString()).ToBe("NULL");
    }

    private static void Null_EqualsNull()
    {
        Expect(SqlValue.Null).ToBe(SqlValue.Null);
    }

    private static void Null_DoesNotEqualInteger()
    {
        Expect(SqlValue.Null).Not.ToBe(SqlValue.Integer(0));
    }

    // ── Integer ──────────────────────────────────────────────────────────────

    private static void Integer_HasCorrectKind()
    {
        var v = SqlValue.Integer(42L);
        Expect(v.Kind).ToBe(SqlValueKind.Integer);
        Expect(v.IsNull).ToBeFalse();
    }

    private static void Integer_RoundTrips(long n)
    {
        Expect(SqlValue.Integer(n).AsInteger()).ToBe(n);
    }

    private static void Integer_AsReal_Throws()
    {
        Expect(() => SqlValue.Integer(1).AsReal()).ToThrow<InvalidCastException>();
    }

    private static void Integer_Equality()
    {
        Expect(SqlValue.Integer(7)).ToBe(SqlValue.Integer(7));
        Expect(SqlValue.Integer(7)).Not.ToBe(SqlValue.Integer(8));
    }

    private static void Integer_ToString()
    {
        Expect(SqlValue.Integer(42).ToString()).ToBe("42");
        Expect(SqlValue.Integer(-1).ToString()).ToBe("-1");
    }

    // ── Real ─────────────────────────────────────────────────────────────────

    private static void Real_HasCorrectKind()
    {
        Expect(SqlValue.Real(3.14).Kind).ToBe(SqlValueKind.Real);
    }

    private static void Real_RoundTrips(double d)
    {
        Expect(SqlValue.Real(d).AsReal()).ToBe(d);
    }

    private static void Real_AsInteger_Throws()
    {
        Expect(() => SqlValue.Real(1.0).AsInteger()).ToThrow<InvalidCastException>();
    }

    private static void Real_Equality()
    {
        Expect(SqlValue.Real(1.5)).ToBe(SqlValue.Real(1.5));
        Expect(SqlValue.Real(1.5)).Not.ToBe(SqlValue.Real(2.5));
    }

    // ── Text ─────────────────────────────────────────────────────────────────

    private static void Text_HasCorrectKind()
    {
        Expect(SqlValue.Text("hello").Kind).ToBe(SqlValueKind.Text);
    }

    private static void Text_RoundTrips()
    {
        Expect(SqlValue.Text("hello").AsText()).ToBe("hello");
    }

    private static void Text_NullArgument_Throws()
    {
        Expect(() => SqlValue.Text(null!)).ToThrow<ArgumentNullException>();
    }

    private static void Text_Equality()
    {
        Expect(SqlValue.Text("a")).ToBe(SqlValue.Text("a"));
        Expect(SqlValue.Text("a")).Not.ToBe(SqlValue.Text("b"));
    }

    private static void Text_ToString_ReturnsRawString()
    {
        Expect(SqlValue.Text("hello").ToString()).ToBe("hello");
    }

    // ── Boolean ──────────────────────────────────────────────────────────────

    private static void Boolean_HasCorrectKind()
    {
        Expect(SqlValue.Boolean(true).Kind).ToBe(SqlValueKind.Boolean);
    }

    private static void Boolean_RoundTrips(bool b)
    {
        Expect(SqlValue.Boolean(b).AsBoolean()).ToBe(b);
    }

    private static void Boolean_Equality()
    {
        Expect(SqlValue.Boolean(true)).ToBe(SqlValue.Boolean(true));
        Expect(SqlValue.Boolean(true)).Not.ToBe(SqlValue.Boolean(false));
    }

    private static void Boolean_ToString()
    {
        Expect(SqlValue.Boolean(true).ToString()).ToBe("TRUE");
        Expect(SqlValue.Boolean(false).ToString()).ToBe("FALSE");
    }

    // ── Blob ─────────────────────────────────────────────────────────────────

    private static void Blob_HasCorrectKind()
    {
        Expect(SqlValue.Blob(new byte[] { 1, 2, 3 }).Kind).ToBe(SqlValueKind.Blob);
    }

    private static void Blob_RoundTrips()
    {
        var bytes = new byte[] { 0xFF, 0x00, 0xAB };
        Expect(SqlValue.Blob(bytes).AsBlob()).ToEqual(bytes);
    }

    private static void Blob_NullArgument_Throws()
    {
        Expect(() => SqlValue.Blob(null!)).ToThrow<ArgumentNullException>();
    }

    private static void Blob_ContentEquality()
    {
        var a = SqlValue.Blob(new byte[] { 1, 2, 3 });
        var b = SqlValue.Blob(new byte[] { 1, 2, 3 });
        Expect(a).ToBe(b);
    }

    private static void Blob_ToString_ContainsLength()
    {
        Expect(SqlValue.Blob(new byte[] { 1, 2, 3 }).ToString()).ToContain("3B");
    }

    // ── SqlTypeName ───────────────────────────────────────────────────────────

    private static void SqlTypeName_ReturnsCorrectName(SqlValueKind kind, string expected)
    {
        SqlValue v = kind switch
        {
            SqlValueKind.Null    => SqlValue.Null,
            SqlValueKind.Integer => SqlValue.Integer(0),
            SqlValueKind.Real    => SqlValue.Real(0),
            SqlValueKind.Text    => SqlValue.Text(""),
            SqlValueKind.Boolean => SqlValue.Boolean(false),
            SqlValueKind.Blob    => SqlValue.Blob(Array.Empty<byte>()),
            _ => throw new ArgumentOutOfRangeException(nameof(kind))
        };
        Expect(v.SqlTypeName()).ToBe(expected);
    }

    // ── Cross-type inequality ─────────────────────────────────────────────────

    private static void DifferentKinds_AreNotEqual()
    {
        var vals = new[]
        {
            SqlValue.Null,
            SqlValue.Integer(0),
            SqlValue.Real(0.0),
            SqlValue.Text(""),
            SqlValue.Boolean(false),
            SqlValue.Blob(Array.Empty<byte>()),
        };
        for (var i = 0; i < vals.Length; i++)
        for (var j = 0; j < vals.Length; j++)
        {
            if (i != j)
            {
                Expect(vals[i]).Not.ToBe(vals[j]);
            }
        }
    }

    // ── Operator == / != ─────────────────────────────────────────────────────

    private static void OperatorEquals_Works()
    {
        Expect(SqlValue.Integer(1) == SqlValue.Integer(1)).ToBeTrue();
        Expect(SqlValue.Integer(1) == SqlValue.Integer(2)).ToBeFalse();
        Expect(SqlValue.Integer(1) != SqlValue.Integer(2)).ToBeTrue();
    }

    // ── Wrong-variant accessor throws ─────────────────────────────────────────

    private static void AsText_Throws_WhenKindIsNotText()
    {
        Expect(() => SqlValue.Integer(1).AsText()).ToThrow<InvalidCastException>();
    }

    private static void AsBoolean_Throws_WhenKindIsNotBoolean()
    {
        Expect(() => SqlValue.Null.AsBoolean()).ToThrow<InvalidCastException>();
    }

    private static void AsBlob_Throws_WhenKindIsNotBlob()
    {
        Expect(() => SqlValue.Text("x").AsBlob()).ToThrow<InvalidCastException>();
    }
}
