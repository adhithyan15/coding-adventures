using System.Text;
using System.Text.Json;
using CodingAdventures.CanonicalCbor.CSharp;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.CanonicalCbor.CSharp.Tests;

/// <summary>
/// Executes the complete language-neutral CBR01 corpus. The test deliberately
/// rebuilds generated values instead of copying another implementation's
/// output, so the shared JSON remains the only byte oracle.
/// </summary>
public static class PortableConformanceTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain handles stdout usability checks.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();
        suite.Add("canonical-cbor/exact-portable-bytes-match-shared-oracle", _ => { ExactPortableBytesMatchSharedOracle(); return Verdict.Pass; });
        suite.Add("canonical-cbor/unsigned-maximum-uses-all-eight-argument-bytes", _ => { UnsignedMaximumUsesAllEightArgumentBytes(); return Verdict.Pass; });
        suite.Add("canonical-cbor/public-values-defend-mutable-bytes-and-checked-append-is-atomic", _ => { PublicValuesDefendMutableBytesAndCheckedAppendIsAtomic(); return Verdict.Pass; });
        suite.Add("canonical-cbor/text-rejects-unpaired-surrogates-before-utf8-replacement-can-occur", _ => { TextRejectsUnpairedSurrogatesBeforeUtf8ReplacementCanOccur(); return Verdict.Pass; });
        suite.Add("canonical-cbor/oversized-utf8-fails-before-publishing-and-errors-stay-payload-blind", _ => { OversizedUtf8FailsBeforePublishingAndErrorsStayPayloadBlind(); return Verdict.Pass; });
        suite.Add("canonical-cbor/full-unsigned-domains-and-hostile-container-lengths-are-handled", _ => { FullUnsignedDomainsAndHostileContainerLengthsAreHandled(); return Verdict.Pass; });
        suite.Add("canonical-cbor/strict-utf8-and-canonical-map-ordering-cover-adversarial-edges", _ => { StrictUtf8AndCanonicalMapOrderingCoverAdversarialEdges(); return Verdict.Pass; });
        suite.Add("canonical-cbor/collections-are-values-and-the-exact-encoding-cap-is-enforced", _ => { CollectionsAreValuesAndTheExactEncodingCapIsEnforced(); return Verdict.Pass; });
        return suite;
    }

    private static void ExactPortableBytesMatchSharedOracle()
    {
        using JsonDocument document = JsonDocument.Parse(File.ReadAllText(FindFixture()));
        JsonElement root = document.RootElement;
        Expect(root.GetProperty("schema_version").GetInt32()).ToBe(1);
        Expect(root.GetProperty("profile").GetString()).ToBe("rfc8949-section-4.2.3-length-first");
        Expect(root.GetProperty("limits").GetProperty("max_nesting_depth").GetInt32()).ToBe(CanonicalCbor.MaxNestingDepth);
        Expect(root.GetProperty("limits").GetProperty("max_encoded_bytes").GetInt32()).ToBe(CanonicalCbor.MaxEncodedBytes);
        Expect(root.GetProperty("cases").GetArrayLength()).ToBe(55);
        string[] expectedErrors =
        [
            "unexpected-eof", "trailing-bytes", "reserved", "indefinite",
            "non-minimal-integer", "invalid-utf8", "non-canonical-map-order",
            "unsupported-simple", "float-not-supported", "too-deep",
            "length-too-large", "duplicate-map-key", "encode-too-deep", "encode-too-large",
        ];
        Expect(root.GetProperty("error_ids").EnumerateArray().Select(item => item.GetString()).ToArray())
            .ToEqual(expectedErrors);

        foreach (JsonElement testCase in root.GetProperty("cases").EnumerateArray())
        {
            string id = RequiredString(testCase, "id");
            string operation = RequiredString(testCase, "operation");
            string input = RequiredString(testCase, "input");
            string expected = RequiredString(testCase, "expected");

            switch (operation)
            {
                case "round-trip":
                    Expect(CanonicalCbor.EncodeChecked(CanonicalCbor.Decode(FromHex(input)))).ToEqual(FromHex(expected));
                    break;
                case "decode-error":
                    byte[] wire = input.StartsWith("nested-array-wire:", StringComparison.Ordinal)
                        ? NestedArrayWire(int.Parse(input[(input.LastIndexOf(':') + 1)..],
                            System.Globalization.CultureInfo.InvariantCulture))
                        : FromHex(input);
                    AssertError(expected, () => CanonicalCbor.Decode(wire), id);
                    break;
                case "encode-map":
                    Expect(CanonicalCbor.EncodeChecked(MapValue(input))).ToEqual(FromHex(expected));
                    break;
                case "generated-round-trip":
                    Expect(CanonicalCbor.EncodeChecked(GeneratedValue(input))).ToEqual(GeneratedWire(expected));
                    break;
                case "encode-error":
                    CborValue value = input == "duplicate-map-key"
                        ? MapValue("6161=00;6161=01")
                        : GeneratedValue(input);
                    AssertError(expected, () => CanonicalCbor.EncodeChecked(value), id);
                    using (MemoryStream destination = new())
                    {
                        destination.WriteByte(0xaa);
                        AssertError(expected, () => CanonicalCbor.EncodeIntoChecked(value, destination), id);
                        Expect(destination.ToArray()).ToEqual(FromHex("aa"));
                    }
                    break;
                default:
                    throw new InvalidOperationException($"unknown fixture operation: {operation}");
            }
        }
    }

    private static void UnsignedMaximumUsesAllEightArgumentBytes()
    {
        CborValue value = new CborUnsigned(ulong.MaxValue);
        Expect(CanonicalCbor.EncodeChecked(value)).ToEqual(FromHex("1bffffffffffffffff"));
        Expect(CanonicalCbor.Decode(FromHex("1bffffffffffffffff"))).ToBe(value);
    }

    private static void PublicValuesDefendMutableBytesAndCheckedAppendIsAtomic()
    {
        byte[] source = [1, 2, 3];
        CborByteString value = new(source);
        source[0] = 9;
        Expect(value.Value).ToEqual(new byte[] { 1, 2, 3 });
        byte[] exposed = value.Value;
        exposed[1] = 9;
        Expect(value.Value).ToEqual(new byte[] { 1, 2, 3 });
        Expect(value).ToBe(new CborByteString([1, 2, 3]));
        Expect(value.GetHashCode()).ToBe(new CborByteString([1, 2, 3]).GetHashCode());
        Expect(value.ToString()).ToBe("CborByteString(Length=3)");

        using MemoryStream destination = new();
        destination.WriteByte(0xaa);
        destination.Position = 0;
        CanonicalCbor.EncodeIntoChecked(new CborUnsigned(24), destination);
        Expect(destination.ToArray()).ToEqual(FromHex("aa1818"));
    }

    private static void TextRejectsUnpairedSurrogatesBeforeUtf8ReplacementCanOccur()
    {
        Expect(() => new CborText("\ud800")).ToThrow<ArgumentException>();
        Expect(() => new CborText("\udc00")).ToThrow<ArgumentException>();
        Expect(CanonicalCbor.EncodeChecked(new CborText("\ud83d\ude00"))).ToEqual(FromHex("64f09f9880"));
    }

    private static void OversizedUtf8FailsBeforePublishingAndErrorsStayPayloadBlind()
    {
        CborText value = new(new string('\u0800', 400_000));
        AssertError("encode-too-large", () => CanonicalCbor.EncodeChecked(value), "large-text");
        using MemoryStream destination = new();
        destination.WriteByte(0xaa);
        AssertError("encode-too-large", () => CanonicalCbor.EncodeIntoChecked(value, destination), "append");
        Expect(destination.ToArray()).ToEqual(FromHex("aa"));

        CborException error = ExpectThrows<CborException>(() => CanonicalCbor.Decode(FromHex("63e298")));
        Expect(error.Id).ToBe("length-too-large");
        Expect(error.Message.StartsWith("canonical-cbor:", StringComparison.Ordinal)).ToBeTrue();
        Expect(error.Message.Contains("e298", StringComparison.OrdinalIgnoreCase)).ToBeFalse();
    }

    private static void FullUnsignedDomainsAndHostileContainerLengthsAreHandled()
    {
        Expect(CanonicalCbor.EncodeChecked(new CborNegative(ulong.MaxValue)))
            .ToEqual(FromHex("3bffffffffffffffff"));
        Expect(CanonicalCbor.EncodeChecked(new CborTag(ulong.MaxValue, new CborUnsigned(0))))
            .ToEqual(FromHex("dbffffffffffffffff00"));

        foreach (string wire in new[]
        {
            "5bffffffffffffffff", "7bffffffffffffffff",
            "9bffffffffffffffff", "bbffffffffffffffff",
        })
        {
            AssertError("length-too-large", () => CanonicalCbor.Decode(FromHex(wire)), "hostile");
        }
    }

    private static void StrictUtf8AndCanonicalMapOrderingCoverAdversarialEdges()
    {
        Expect(() => new CborText("\ud800x")).ToThrow<ArgumentException>();
        foreach (string wire in new[] { "6180", "62e298", "64f4908080" })
        {
            AssertError("invalid-utf8", () => CanonicalCbor.Decode(FromHex(wire)), "utf8");
        }

        CborMap map = new(
        [
            new(new CborByteString([0x80]), new CborUnsigned(1)),
            new(new CborByteString([0x7f]), new CborUnsigned(0)),
        ]);
        Expect(CanonicalCbor.EncodeChecked(map)).ToEqual(FromHex("a2417f00418001"));
        AssertError("duplicate-map-key", () => CanonicalCbor.EncodeChecked(new CborMap(
        [
            new(new CborByteString([1]), CborNull.Instance),
            new(new CborByteString([1]), CborNull.Instance),
        ])), "secret-key-payload");
    }

    private static void CollectionsAreValuesAndTheExactEncodingCapIsEnforced()
    {
        List<CborValue> source = [new CborUnsigned(1)];
        CborArray array = new(source);
        source.Add(new CborUnsigned(2));
        Expect(array.Values.Count).ToBe(1);
        Expect(array).ToBe(new CborArray([new CborUnsigned(1)]));
        Expect(array.GetHashCode()).ToBe(new CborArray([new CborUnsigned(1)]).GetHashCode());
        Expect(() => new CborArray([null!])).ToThrow<ArgumentException>();
        Expect(() => new CborMap([null!])).ToThrow<ArgumentException>();

        CborMap mapValue = new([new(new CborText("a"), new CborUnsigned(1))]);
        CborMap equalMap = new([new(new CborText("a"), new CborUnsigned(1))]);
        Expect(mapValue).ToBe(equalMap);
        Expect(mapValue.GetHashCode()).ToBe(equalMap.GetHashCode());

        Expect(CanonicalCbor.EncodeChecked(new CborText("a"))).ToEqual(FromHex("6161"));
        Expect(CanonicalCbor.EncodeChecked(new CborText("é"))).ToEqual(FromHex("62c3a9"));
        CborValue nestedTag = CborNull.Instance;
        for (int depth = 0; depth < CanonicalCbor.MaxNestingDepth; depth++)
        {
            nestedTag = new CborTag(0, nestedTag);
        }
        byte[] nestedTagWire = Enumerable.Repeat((byte)0xc0, CanonicalCbor.MaxNestingDepth)
            .Append((byte)0xf6).ToArray();
        Expect(CanonicalCbor.EncodeChecked(nestedTag)).ToEqual(nestedTagWire);
        Expect(CanonicalCbor.EncodeChecked(CanonicalCbor.Decode(nestedTagWire))).ToEqual(nestedTagWire);
        CborValue tooDeepTag = new CborTag(0, nestedTag);
        AssertError("encode-too-deep", () => CanonicalCbor.EncodeChecked(tooDeepTag), "tag-depth");
        AssertError("too-deep", () => CanonicalCbor.Decode(
            Enumerable.Repeat((byte)0xc0, CanonicalCbor.MaxNestingDepth + 1)
                .Append((byte)0xf6).ToArray()), "tag-depth");
        foreach (int count in new[] { 24, 256, 65_536 })
        {
            Expect(((CborArray)CanonicalCbor.Decode(CanonicalCbor.EncodeChecked(
                new CborArray(Enumerable.Repeat<CborValue>(CborNull.Instance, count))))).Values.Count).ToBe(count);
        }
        AssertError("encode-too-large", () => CanonicalCbor.EncodeChecked(new CborArray(
            Enumerable.Repeat<CborValue>(CborNull.Instance, CanonicalCbor.MaxEncodedBytes))), "array-bound");

        string exactText = new string('\u0800', 349_523) + "aa";
        byte[] exact = CanonicalCbor.EncodeChecked(new CborText(exactText));
        Expect(exact.Length).ToBe(CanonicalCbor.MaxEncodedBytes);
        AssertError("encode-too-large",
            () => CanonicalCbor.EncodeChecked(new CborText(exactText + "a")), "cap");

        byte[] oversizedWire = ByteStringWire(CanonicalCbor.MaxEncodedBytes, 0x5a);
        CborValue decoded = CanonicalCbor.Decode(oversizedWire);
        AssertError("encode-too-large", () => CanonicalCbor.EncodeChecked(decoded), "decode-cap");

        byte[] firstKey = new byte[524_284];
        byte[] secondKey = new byte[524_284];
        secondKey[^1] = 1;
        CborMap retainedKeys = new(
        [
            new(new CborByteString(firstKey), CborNull.Instance),
            new(new CborByteString(secondKey), CborNull.Instance),
        ]);
        AssertError("encode-too-large", () => CanonicalCbor.EncodeChecked(retainedKeys), "retained-keys");
    }

    private static string RequiredString(JsonElement element, string property) =>
        element.GetProperty(property).GetString()
        ?? throw new InvalidDataException($"fixture property {property} is null");

    private static void AssertError(string id, Action action, string caseId)
    {
        CborException error = ExpectThrows<CborException>(action);
        Expect(error.Id).ToBe(id);
        Expect(error.Message.StartsWith("canonical-cbor:", StringComparison.Ordinal)).ToBeTrue();
        Expect(error.Message.Contains(caseId, StringComparison.Ordinal)).ToBeFalse();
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

    private static CborMap MapValue(string specification)
    {
        List<CborMapEntry> entries = [];
        foreach (string fragment in specification.Split(';'))
        {
            string[] pair = fragment.Split('=', 2);
            entries.Add(new CborMapEntry(
                CanonicalCbor.Decode(FromHex(pair[0])),
                CanonicalCbor.Decode(FromHex(pair[1]))));
        }
        return new CborMap(entries);
    }

    private static CborValue GeneratedValue(string specification)
    {
        if (specification.StartsWith("nested-array:", StringComparison.Ordinal))
        {
            string[] nestedParts = specification.Split(':');
            if (nestedParts.Length != 2)
            {
                throw new InvalidDataException("invalid generated nested-array grammar");
            }
            int depth = ParseNatural(nestedParts[1]);
            CborValue value = CborNull.Instance;
            for (int index = 0; index < depth; index++)
            {
                value = new CborArray([value]);
            }
            return value;
        }

        if (!specification.StartsWith("bytes-repeat:", StringComparison.Ordinal))
        {
            throw new InvalidDataException("unknown generated value grammar");
        }
        string[] parts = specification.Split(':');
        if (parts.Length != 3)
        {
            throw new InvalidDataException("invalid generated byte-string grammar");
        }
        int length = ParseNatural(parts[1]);
        byte repeated = ParseSingleByte(parts[2]);
        return new CborByteString(Enumerable.Repeat(repeated, length).ToArray());
    }

    private static byte[] GeneratedWire(string specification)
    {
        if (specification.StartsWith("wire:nested-array:", StringComparison.Ordinal))
        {
            string[] nestedParts = specification.Split(':');
            if (nestedParts.Length != 3)
            {
                throw new InvalidDataException("invalid generated nested-array wire grammar");
            }
            return NestedArrayWire(ParseNatural(nestedParts[2]));
        }

        if (!specification.StartsWith("wire:bytes-repeat:", StringComparison.Ordinal))
        {
            throw new InvalidDataException("unknown generated wire grammar");
        }
        string[] parts = specification.Split(':');
        if (parts.Length != 4)
        {
            throw new InvalidDataException("invalid generated wire grammar");
        }
        int length = ParseNatural(parts[2]);
        using MemoryStream output = new(length + 9);
        if (length <= 23)
        {
            output.WriteByte((byte)(0x40 | length));
        }
        else if (length <= byte.MaxValue)
        {
            output.WriteByte(0x58);
            output.WriteByte((byte)length);
        }
        else if (length <= ushort.MaxValue)
        {
            output.WriteByte(0x59);
            output.WriteByte((byte)(length >> 8));
            output.WriteByte((byte)length);
        }
        else
        {
            output.WriteByte(0x5a);
            output.WriteByte((byte)(length >> 24));
            output.WriteByte((byte)(length >> 16));
            output.WriteByte((byte)(length >> 8));
            output.WriteByte((byte)length);
        }
        byte repeated = ParseSingleByte(parts[3]);
        for (int index = 0; index < length; index++)
        {
            output.WriteByte(repeated);
        }
        return output.ToArray();
    }

    private static byte[] NestedArrayWire(int depth)
    {
        byte[] wire = new byte[depth + 1];
        Array.Fill(wire, (byte)0x81, 0, depth);
        wire[depth] = 0xf6;
        return wire;
    }

    private static byte[] ByteStringWire(int length, byte repeated)
    {
        byte[] wire = new byte[length + 5];
        wire[0] = 0x5a;
        wire[1] = (byte)(length >> 24);
        wire[2] = (byte)(length >> 16);
        wire[3] = (byte)(length >> 8);
        wire[4] = (byte)length;
        Array.Fill(wire, repeated, 5, length);
        return wire;
    }

    private static byte[] FromHex(string value) => Convert.FromHexString(value);

    private static int ParseNatural(string value)
    {
        if (!int.TryParse(value, System.Globalization.NumberStyles.None,
            System.Globalization.CultureInfo.InvariantCulture, out int result))
        {
            throw new InvalidDataException("generated length is not a bounded decimal natural");
        }
        return result;
    }

    private static byte ParseSingleByte(string value)
    {
        byte[] decoded = FromHex(value);
        if (decoded.Length != 1)
        {
            throw new InvalidDataException("generated byte token must decode to exactly one byte");
        }
        return decoded[0];
    }

    private static string FindFixture()
    {
        foreach (string start in new[] { Directory.GetCurrentDirectory(), AppContext.BaseDirectory })
        {
            DirectoryInfo? directory = new(start);
            while (directory is not null)
            {
                string candidate = Path.Combine(directory.FullName,
                    "code", "specs", "fixtures", "canonical-cbor-v1", "cases.json");
                if (File.Exists(candidate))
                {
                    return candidate;
                }
                directory = directory.Parent;
            }
        }

        throw new FileNotFoundException("canonical-cbor-v1 fixture not found");
    }
}
