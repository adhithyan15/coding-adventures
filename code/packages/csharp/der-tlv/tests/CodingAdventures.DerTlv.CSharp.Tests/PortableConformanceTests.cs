using System.Text;
using System.Text.Json.Nodes;
using CodingAdventures.DerTlv.CSharp;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="DerTlv"/>.
/// Exercises the shared <c>der-tlv-v1</c> portable corpus, caller-memory views,
/// and bounded host-width edge cases without external test framework dependencies.
/// </summary>
public static class PortableConformanceTests
{
    private static readonly JsonObject Fixture = LoadFixture();

    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain reports unusable standard output cleanly.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();

        suite.Add("der-tlv/matches-portable-fixture", _ =>
        {
            Expect(Fixture["schema_version"]!.GetValue<int>()).ToBe(1);
            Expect(Fixture["profile"]!.GetValue<string>()).ToBe("x690-der-tlv-framing-v1");
            Expect(Fixture["error_ids"]!.AsArray().Count).ToBe(17);
            JsonArray cases = Fixture["cases"]!.AsArray();
            Expect(cases.Count).ToBe(54);
            foreach (JsonNode? node in cases)
            {
                JsonObject testCase = node!.AsObject();
                byte[] input = Materialize(testCase["input"]!.AsArray());
                JsonNode actual = testCase["operation"]!.GetValue<string>() switch
                {
                    "decode-one" => RunDecode(input, Limits(testCase), false),
                    "decode-exact" => RunDecode(input, Limits(testCase), true),
                    "cursor" => RunCursor(testCase, input, Limits(testCase)),
                    string operation => throw new InvalidDataException($"unknown operation {operation}"),
                };
                if (!JsonNode.DeepEquals(testCase["expected"], actual))
                {
                    throw new AssertionFailedException(
                        $"fixture case {testCase["id"]!.GetValue<string>()} mismatch: expected {testCase["expected"]?.ToJsonString()}, got {actual.ToJsonString()}",
                        actual,
                        testCase["expected"]);
                }

                if (testCase["redacted_input_hex"] is JsonValue hostile)
                {
                    Expect(actual.ToJsonString().Contains(hostile.GetValue<string>(), StringComparison.OrdinalIgnoreCase)).ToBeFalse();
                }
            }

            return Verdict.Pass;
        });

        suite.Add("der-tlv/views-share-caller-memory-and-errors-are-payload-blind", _ =>
        {
            byte[] input = [4, 1, 42];
            DerTlv.Element element = DerTlv.DecodeExact(input);
            input[2] = 127;
            Expect(element.Value.ToArray()).ToEqual(new byte[] { 127 });
            Expect(DerTlv.Limits.Default.MaxElements).ToBe(4096);
            DerTlv.Error error = ExpectThrows<DerTlv.Error>(() => DerTlv.DecodeExact(new byte[] { 0xde, 0xad, 0xbe, 0xef }));
            Expect(error.Kind).ToBe("length-too-wide");
            Expect(error.Offset).ToBe(1);
            Expect(error.ToString().Contains("deadbeef", StringComparison.OrdinalIgnoreCase)).ToBeFalse();
            return Verdict.Pass;
        });

        suite.Add("der-tlv/rejects-invalid-limits-and-covers-native-width-boundary", _ =>
        {
            Expect(() => new DerTlv.Limits(-1, 1, 1, 1)).ToThrow<ArgumentOutOfRangeException>();
            DerTlv.Limits wide = new(long.MaxValue, long.MaxValue, 1, uint.MaxValue);
            DerTlv.Error error = ExpectThrows<DerTlv.Error>(() => DerTlv.DecodeOne(new byte[] { 4, 136, 127, 255, 255, 255, 255, 255, 255, 255 }, wide));
            Expect(error.Kind).ToBe("length-host-overflow");
            Expect(() => new DerTlv.Cursor(new byte[] { 5, 0 }, new DerTlv.Limits(1, 1, 1, 1))).ToThrow<DerTlv.Error>();
            return Verdict.Pass;
        });

        return suite;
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
        catch (Exception ex) when (ex is not OutOfMemoryException)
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

    private static JsonNode RunDecode(byte[] input, DerTlv.Limits limits, bool exact)
    {
        try
        {
            DerTlv.Element element;
            ReadOnlyMemory<byte> remainder;
            if (exact)
            {
                element = DerTlv.DecodeExact(input, limits);
                remainder = ReadOnlyMemory<byte>.Empty;
            }
            else
            {
                DerTlv.Decoded decoded = DerTlv.DecodeOne(input, limits);
                element = decoded.Element;
                remainder = decoded.Remainder;
            }
            AssertViews(input, element, remainder);
            return ElementProjection(element, 0);
        }
        catch (DerTlv.Error error)
        {
            return ErrorProjection(error);
        }
    }

    private static JsonNode RunCursor(JsonObject testCase, byte[] input, DerTlv.Limits limits)
    {
        DerTlv.Cursor cursor = new(input, limits);
        JsonArray events = [];
        foreach (JsonNode? actionNode in testCase["actions"]!.AsArray())
        {
            string action = actionNode!.GetValue<string>();
            if (action == "finish")
            {
                try { cursor.Finish(); events.Add(new JsonObject { ["outcome"] = "finished" }); }
                catch (DerTlv.Error error) { events.Add(ErrorProjection(error)); }
            }
            else if (action == "read")
            {
                int offset = input.Length - cursor.Remaining.Length;
                ReadOnlyMemory<byte> before = cursor.Remaining;
                try
                {
                    DerTlv.Element? element = cursor.Read();
                    if (element is null) events.Add(new JsonObject { ["outcome"] = "end" });
                    else { AssertViews(before, element, cursor.Remaining); events.Add(ElementProjection(element, offset)); }
                }
                catch (DerTlv.Error error) { events.Add(ErrorProjection(error)); }
            }
            else throw new InvalidDataException($"unknown cursor action {action}");
        }
        return new JsonObject
        {
            ["events"] = events,
            ["elements_read"] = cursor.ElementsRead,
            ["remaining_offset"] = input.Length - cursor.Remaining.Length,
        };
    }

    private static void AssertViews(ReadOnlyMemory<byte> input, DerTlv.Element element, ReadOnlyMemory<byte> remainder)
    {
        int encoded = element.Encoded.Length;
        int header = element.Header.Length;
        Expect(input[..encoded].Span.SequenceEqual(element.Encoded.Span)).ToBeTrue();
        Expect(input[..header].Span.SequenceEqual(element.Header.Span)).ToBeTrue();
        Expect(input.Slice(header, encoded - header).Span.SequenceEqual(element.Value.Span)).ToBeTrue();
        Expect(input[encoded..].Span.SequenceEqual(remainder.Span)).ToBeTrue();
    }

    private static JsonObject ElementProjection(DerTlv.Element element, int offset) => new()
    {
        ["outcome"] = "element",
        ["element_offset"] = offset,
        ["tag"] = new JsonObject { ["class"] = element.Tag.Class, ["constructed"] = element.Tag.Constructed, ["number"] = element.Tag.Number },
        ["header_len"] = element.Header.Length,
        ["encoded_len"] = element.Encoded.Length,
        ["remainder_offset"] = offset + element.Encoded.Length,
    };

    private static JsonObject ErrorProjection(DerTlv.Error error) => new()
    {
        ["outcome"] = "error", ["error_id"] = error.Kind, ["offset"] = error.Offset,
    };

    private static DerTlv.Limits Limits(JsonObject testCase)
    {
        JsonObject defaults = Fixture["defaults"]!.AsObject();
        JsonObject? overrides = testCase["limits"] as JsonObject;
        long ReadLong(string name)
        {
            JsonNode value = overrides?[name] ?? defaults[name]!;
            return value is JsonValue json && json.TryGetValue<string>(out _) ? long.MaxValue : value.GetValue<long>();
        }
        return new(ReadLong("max_input_len"), ReadLong("max_value_len"), ReadLong("max_elements"), (uint)ReadLong("max_tag_number"));
    }

    private static byte[] Materialize(JsonArray segments)
    {
        using MemoryStream output = new();
        foreach (JsonNode? node in segments)
        {
            JsonObject segment = node!.AsObject();
            byte[] value = Convert.FromHexString((segment["hex"] ?? segment["repeat_hex"])!.GetValue<string>());
            int count = segment["count"]?.GetValue<int>() ?? 1;
            for (int index = 0; index < count; index++) output.Write(value);
        }
        return output.ToArray();
    }

    private static JsonObject LoadFixture()
    {
        foreach (string start in new[] { Directory.GetCurrentDirectory(), AppContext.BaseDirectory })
        {
            DirectoryInfo? directory = new(start);
            while (directory is not null)
            {
                string path = Path.Combine(directory.FullName, "code", "specs", "fixtures", "der-tlv-v1", "cases.json");
                if (File.Exists(path)) return JsonNode.Parse(File.ReadAllText(path))!.AsObject();
                directory = directory.Parent;
            }
        }
        throw new FileNotFoundException("der-tlv-v1/cases.json");
    }
}
