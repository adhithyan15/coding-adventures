using System.Numerics;
using CodingAdventures.TestBootstrap.Tfv;

namespace CodingAdventures.TestBootstrap.Tests;

public sealed class L0TfvCodecTests
{
    private static TfvValue OneValue(string token)
    {
        IReadOnlyList<TfvRecord> records = TfvCodec.ParseFile($"tfv 1\nr R1 Kv {token}\n");
        return records[0].Field("v")!;
    }

    [Fact]
    public void ConstructorsAccessorsAndRoundTripCoverAllEightKinds()
    {
        byte[] rawBytes = { 0x00, 0xff, 0x10 };
        TfvValue bytesVal = TfvValue.FromBytes(rawBytes);
        rawBytes[0] = 0x99; // defensive copy on creation
        Assert.Equal(new byte[] { 0x00, 0xff, 0x10 }, bytesVal.AsBytes());
        byte[]? fetched = bytesVal.AsBytes();
        fetched![0] = 0x77; // defensive copy on read
        Assert.Equal(new byte[] { 0x00, 0xff, 0x10 }, bytesVal.AsBytes());

        TfvValue[] values =
        {
            TfvValue.Null,
            TfvValue.FromBool(true),
            TfvValue.FromBool(false),
            TfvValue.FromInt64(-42),
            TfvValue.FromUInt64(ulong.MaxValue),
            TfvValue.FromInt(BigInteger.Parse("123456789012345678901234567890")),
            TfvValue.FromDouble(-0.0),
            TfvValue.FromF64Bits(0x7ff0_0000_0000_0001UL),
            bytesVal,
            TfvValue.FromText("héllo 🌍"),
            TfvValue.FromList(new[] { TfvValue.FromInt64(1), TfvValue.Null }),
            TfvValue.FromMap(new[]
            {
                new KeyValuePair<TfvValue, TfvValue>(TfvValue.FromText("a"), TfvValue.True),
                new KeyValuePair<TfvValue, TfvValue>(TfvValue.FromInt64(2), TfvValue.FromBytes(Array.Empty<byte>())),
            }),
        };

        foreach (TfvValue v in values)
        {
            string encoded = v.Encode();
            Assert.Equal(encoded, v.ToString());
            TfvValue reparsed = OneValue(encoded);
            Assert.True(v.DeepEquals(reparsed), encoded);
            Assert.Equal(encoded, reparsed.Encode());
        }

        Assert.Null(TfvValue.Null.AsBool());
        Assert.Null(TfvValue.Null.AsBigInteger());
        Assert.Null(TfvValue.Null.AsIntText());
        Assert.Null(TfvValue.Null.AsUInt64());
        Assert.Null(TfvValue.Null.AsF64Bits());
        Assert.Null(TfvValue.Null.AsDouble());
        Assert.Null(TfvValue.Null.AsBytes());
        Assert.Null(TfvValue.Null.AsText());
        Assert.Null(TfvValue.Null.AsList());
        Assert.Null(TfvValue.Null.AsMap());
        Assert.False(TfvValue.Null.DeepEquals(null));

        Assert.Equal(-0.0, TfvValue.FromDouble(-0.0).AsDouble());
        Assert.Equal(ulong.MaxValue, TfvValue.FromUInt64(ulong.MaxValue).AsUInt64());
        Assert.Null(TfvValue.FromInt64(-1).AsUInt64());
        Assert.Null(TfvValue.FromInt(BigInteger.Parse("18446744073709551616")).AsUInt64());
    }

    [Fact]
    public void ConstructorsRejectInvalidInputs()
    {
        BigInteger tooBig = BigInteger.Pow(10, TfvValidator.MaxIntDigits); // 1001 digits
        Assert.Throws<ArgumentOutOfRangeException>(() => TfvValue.FromInt(tooBig));
        Assert.Throws<ArgumentOutOfRangeException>(() => TfvValue.FromInt(-tooBig));

        // 1000 digits is accepted in both signs.
        BigInteger atLimit = BigInteger.Pow(10, TfvValidator.MaxIntDigits - 1);
        Assert.Equal(TfvKind.Int, TfvValue.FromInt(atLimit).Kind);
        Assert.Equal(TfvKind.Int, TfvValue.FromInt(-atLimit).Kind);

        Assert.Throws<ArgumentException>(() => TfvValue.FromText("\ud800"));
        Assert.Throws<ArgumentException>(() => TfvValue.FromList(new TfvValue[] { null! }));
        Assert.Throws<ArgumentException>(() => TfvValue.FromMap(new[]
        {
            new KeyValuePair<TfvValue, TfvValue>(null!, TfvValue.Null),
        }));
        Assert.Throws<ArgumentException>(() => TfvValue.FromMap(new[]
        {
            new KeyValuePair<TfvValue, TfvValue>(TfvValue.Null, null!),
        }));
        Assert.Throws<ArgumentException>(() => TfvValue.FromMap(new[]
        {
            new KeyValuePair<TfvValue, TfvValue>(TfvValue.FromF64Bits(0x7ff8_0000_0000_0000UL), TfvValue.True),
            new KeyValuePair<TfvValue, TfvValue>(TfvValue.FromF64Bits(0x7ff0_0000_0000_0001UL), TfvValue.False),
        }));
    }

    [Fact]
    public void RecordAndFileRoundTripAndEquivalenceHold()
    {
        List<TfvRecord> records = new()
        {
            new TfvRecord("first/row-1", new[]
            {
                new KeyValuePair<string, TfvValue>("op", TfvValue.FromText("check")),
                new KeyValuePair<string, TfvValue>("n", TfvValue.FromInt64(0)),
            }),
            new TfvRecord("second", Array.Empty<KeyValuePair<string, TfvValue>>()),
        };

        string doc = TfvCodec.EncodeFile(records);
        IReadOnlyList<TfvRecord> parsed = TfvCodec.ParseFile(doc);
        Assert.Equal(2, parsed.Count);
        Assert.Equal(doc, TfvCodec.EncodeFile(parsed));
        Assert.Equal("check", parsed[0].Field("op")!.AsText());
        Assert.Null(parsed[0].Field("missing"));

        // Large maps (> 8 entries) exercise the hashed equality path in reverse/different order.
        List<KeyValuePair<TfvValue, TfvValue>> aEntries = new();
        List<KeyValuePair<TfvValue, TfvValue>> bEntries = new();
        for (int i = 0; i < 12; i++)
        {
            aEntries.Add(new KeyValuePair<TfvValue, TfvValue>(TfvValue.FromInt64(i), TfvValue.FromDouble(i)));
            bEntries.Insert(0, new KeyValuePair<TfvValue, TfvValue>(TfvValue.FromInt64(i), TfvValue.FromDouble(i)));
        }

        TfvValue mapA = TfvValue.FromMap(aEntries);
        TfvValue mapB = TfvValue.FromMap(bEntries);
        Assert.True(TfvCodec.ValuesEqual(mapA, mapB));
        Assert.Equal(TfvValueComparer.Instance.GetHashCode(mapA), TfvValueComparer.Instance.GetHashCode(mapB));

        // Different value in large map.
        bEntries[0] = new KeyValuePair<TfvValue, TfvValue>(TfvValue.FromInt64(11), TfvValue.FromDouble(999));
        TfvValue mapC = TfvValue.FromMap(bEntries);
        Assert.False(TfvCodec.ValuesEqual(mapA, mapC));

        // Different key in large map.
        bEntries[0] = new KeyValuePair<TfvValue, TfvValue>(TfvValue.FromInt64(999), TfvValue.FromDouble(11));
        TfvValue mapD = TfvValue.FromMap(bEntries);
        Assert.False(TfvCodec.ValuesEqual(mapA, mapD));

        // +Infinity is not NaN; -0.0 != +0.0.
        Assert.False(TfvCodec.ValuesEqual(
            TfvValue.FromF64Bits(0x7ff0_0000_0000_0000UL),
            TfvValue.FromF64Bits(TfvCodec.CanonicalNanBits)));
        Assert.False(TfvCodec.ValuesEqual(
            TfvValue.FromF64Bits(0x8000_0000_0000_0000UL),
            TfvValue.FromF64Bits(0)));
    }

    [Fact]
    public void StrictTfvRulesCoverBomCommentsAndHundredThousandRows()
    {
        // Leading BOM rejected; BOM inside S token is valid data.
        Assert.Throws<InvalidTfvException>(() => TfvCodec.ParseFile("\ufefftfv 1\n"));
        IReadOnlyList<TfvRecord> withBomText = TfvCodec.ParseFile("tfv 1\nr R1 Kv Sefbbbf\n");
        Assert.Equal("\ufeff", withBomText[0].Field("v")!.AsText());

        // CR inside comment line is ignored; CR in header or record is rejected.
        Assert.Single(TfvCodec.ParseFile("tfv 1\n# comment with cr\r\nr R0\n"));
        Assert.Throws<InvalidTfvException>(() => TfvCodec.ParseFile("tfv 1\r\nr R0\n"));
        Assert.Throws<InvalidTfvException>(() => TfvCodec.ParseFile("tfv 1\nr R0\r\n"));

        // Empty file and single newline rejected; header-only accepted.
        Assert.Throws<InvalidTfvException>(() => TfvCodec.ParseFile(string.Empty));
        Assert.Throws<InvalidTfvException>(() => TfvCodec.ParseFile("\n"));
        Assert.Empty(TfvCodec.ParseFile("tfv 1"));
        Assert.Empty(TfvCodec.ParseFile("tfv 1\n"));

        // Non-ASCII space / tab rejected.
        Assert.Throws<InvalidTfvException>(() => TfvCodec.ParseFile("tfv 1\nr\tR0\n"));
        Assert.Throws<InvalidTfvException>(() => TfvCodec.ParseFile("tfv 1\nr\u00a0R0\n"));

        // Boolean with body rejected.
        Assert.Throws<InvalidTfvException>(() => TfvCodec.ParseFile("tfv 1\nr R1 Kv T1\n"));
        Assert.Throws<InvalidTfvException>(() => TfvCodec.ParseFile("tfv 1\nr R1 Kv F1\n"));

        // 100,000 rows parse cleanly and a duplicate on line 100,002 names its line.
        System.Text.StringBuilder sb = new("tfv 1\n");
        for (int i = 0; i < 100_000; i++)
        {
            sb.Append("row/").Append(i).Append(" R1 Kx I").Append(i).Append('\n');
        }

        IReadOnlyList<TfvRecord> rows = TfvCodec.ParseFile(sb.ToString());
        Assert.Equal(100_000, rows.Count);

        sb.Append("row/77 R0\n");
        InvalidTfvException dup = Assert.Throws<InvalidTfvException>(() => TfvCodec.ParseFile(sb.ToString()));
        Assert.Contains("line 100002", dup.Message);
        Assert.Contains("duplicate record id", dup.Message);
    }
}
