using System.Collections;
using CodingAdventures.JsonValue;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.JsonValue.Tests;

public static class JsonValueTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        suite.Add("ParseBuildsTypedTreeForObjectsAndArrays", _ => { ParseBuildsTypedTreeForObjectsAndArrays(); return Verdict.Pass; });
        suite.Add("ParseNativeReturnsPlainDotNetValues", _ => { ParseNativeReturnsPlainDotNetValues(); return Verdict.Pass; });
        suite.Add("FromNativeAcceptsAnonymousObjectsAndLists", _ => { FromNativeAcceptsAnonymousObjectsAndLists(); return Verdict.Pass; });
        suite.Add("ParsePreservesIntegerAndFloatDistinction", _ => { ParsePreservesIntegerAndFloatDistinction(); return Verdict.Pass; });
        suite.Add("FromNativeRejectsUnsupportedSystemObjects", _ => { FromNativeRejectsUnsupportedSystemObjects(); return Verdict.Pass; });
        suite.Add("ToNativeRebuildsNestedCollections", _ => { ToNativeRebuildsNestedCollections(); return Verdict.Pass; });
        suite.Add("FromNativeAcceptsUntypedDictionary", _ => { FromNativeAcceptsUntypedDictionary(); return Verdict.Pass; });
        suite.Add("FromNativeRejectsDictionaryWithNonStringKeys", _ => { FromNativeRejectsDictionaryWithNonStringKeys(); return Verdict.Pass; });
        suite.Add("FromNativeRejectsDelegates", _ => { FromNativeRejectsDelegates(); return Verdict.Pass; });
        suite.Add("ParseRejectsInvalidJson", _ => { ParseRejectsInvalidJson(); return Verdict.Pass; });
        suite.Add("JsonNumberRejectsNonFiniteValues", _ => { JsonNumberRejectsNonFiniteValues(); return Verdict.Pass; });
        suite.Add("FromNativeConvertsCharAndDecimalValues", _ => { FromNativeConvertsCharAndDecimalValues(); return Verdict.Pass; });
        return RunMain.Run(suite, args);
    }

    private static void ParseBuildsTypedTreeForObjectsAndArrays()
    {
        var value = JsonValue.Parse("{\"name\":\"Alice\",\"scores\":[95,87],\"active\":true}");

        var root = ExpectType<JsonObjectValue>(value);
        ExpectType<JsonStringValue>(root.Pairs["name"]);
        var scores = ExpectType<JsonArrayValue>(root.Pairs["scores"]);
        Expect(scores.Elements.Count).ToBe(2);
        Expect(ExpectType<JsonBooleanValue>(root.Pairs["active"]).Value).ToBeTrue();
    }

    private static void ParseNativeReturnsPlainDotNetValues()
    {
        var native = ExpectType<Dictionary<string, object?>>(JsonValue.ParseNative("{\"count\":2,\"name\":\"demo\"}"));

        Expect(native["count"]).ToBe((object?)2L);
        Expect(native["name"]).ToBe((object?)"demo");
    }

    private static void FromNativeAcceptsAnonymousObjectsAndLists()
    {
        var value = JsonValue.FromNative(new { Name = "Alice", Scores = new[] { 1, 2, 3 } });

        var root = ExpectType<JsonObjectValue>(value);
        Expect(ExpectType<JsonStringValue>(root.Pairs["Name"]).Value).ToBe("Alice");
        var scores = ExpectType<JsonArrayValue>(root.Pairs["Scores"]);
        Expect(scores.Elements.Count).ToBe(3);
    }

    private static void ParsePreservesIntegerAndFloatDistinction()
    {
        var value = ExpectType<JsonArrayValue>(JsonValue.Parse("[1,1.5,2e4]"));

        Expect(ExpectType<JsonNumberValue>(value.Elements[0]).IsInteger).ToBeTrue();
        Expect(ExpectType<JsonNumberValue>(value.Elements[1]).IsInteger).ToBeFalse();
        Expect(ExpectType<JsonNumberValue>(value.Elements[2]).IsInteger).ToBeFalse();
    }

    private static void FromNativeRejectsUnsupportedSystemObjects()
    {
        var exception = ExpectThrows<JsonValueError>(() => JsonValue.FromNative(DateTime.UnixEpoch));

        Expect(exception.Message).ToContain("Convert them to strings first");
    }

    private static void ToNativeRebuildsNestedCollections()
    {
        var value = JsonValue.JsonObject(
        [
            KeyValuePair.Create<string, JsonValue>("title", JsonValue.JsonString("demo")),
            KeyValuePair.Create<string, JsonValue>("items", JsonValue.JsonArray([JsonValue.JsonBool(true), JsonValue.JsonNull()])),
        ]);

        var native = ExpectType<Dictionary<string, object?>>(value.ToNative());
        var items = ExpectType<List<object?>>(native["items"]);

        Expect(native["title"]).ToBe((object?)"demo");
        Expect(items).ToEqual(new object?[] { true, null });
    }

    private static void FromNativeAcceptsUntypedDictionary()
    {
        IDictionary native = new Dictionary<string, object?> { ["enabled"] = true, ["count"] = 3 };

        var value = ExpectType<JsonObjectValue>(JsonValue.FromNative(native));

        Expect(ExpectType<JsonBooleanValue>(value.Pairs["enabled"]).Value).ToBeTrue();
        Expect(ExpectType<JsonNumberValue>(value.Pairs["count"]).IsInteger).ToBeTrue();
    }

    private static void FromNativeRejectsDictionaryWithNonStringKeys()
    {
        IDictionary native = new Hashtable { [1] = "value" };

        var exception = ExpectThrows<JsonValueError>(() => JsonValue.FromNative(native));

        Expect(exception.Message).ToContain("keys must be strings");
    }

    private static void FromNativeRejectsDelegates()
    {
        var exception = ExpectThrows<JsonValueError>(() => JsonValue.FromNative(() => "demo"));

        Expect(exception.Message).ToContain("Delegates");
    }

    private static void ParseRejectsInvalidJson()
    {
        var exception = ExpectThrows<JsonValueError>(() => JsonValue.Parse("{oops"));

        Expect(exception.Message).ToContain("Failed to parse JSON");
    }

    private static void JsonNumberRejectsNonFiniteValues()
    {
        var exception = ExpectThrows<JsonValueError>(() => JsonValue.JsonNumber(double.PositiveInfinity));

        Expect(exception.Message).ToContain("cannot be NaN or infinity");
    }

    private static void FromNativeConvertsCharAndDecimalValues()
    {
        var value = ExpectType<JsonArrayValue>(JsonValue.FromNative(new object[] { 'x', 1.25m }));

        Expect(ExpectType<JsonStringValue>(value.Elements[0]).Value).ToBe("x");
        Expect(ExpectType<JsonNumberValue>(value.Elements[1]).IsInteger).ToBeFalse();
    }

    private static T ExpectType<T>(object? value)
    {
        Expect(value).ToBeInstanceOf<T>();
        return (T)value!;
    }

    private static TException ExpectThrows<TException>(Action action)
        where TException : Exception
    {
        try
        {
            action();
        }
        catch (TException ex)
        {
            return ex;
        }
        catch (Exception ex)
        {
            throw new AssertionFailedException(
                $"expected exception {typeof(TException).Name}, got {ex.GetType().Name}",
                ex.GetType(),
                typeof(TException),
                L0FailureIds.WrongError);
        }

        throw new AssertionFailedException(
            $"expected exception {typeof(TException).Name}, none thrown",
            null,
            typeof(TException),
            L0FailureIds.NoError);
    }
}
