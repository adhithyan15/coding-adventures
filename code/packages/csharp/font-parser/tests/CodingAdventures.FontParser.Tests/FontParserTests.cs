using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using Parser = CodingAdventures.FontParser.FontParser;

namespace CodingAdventures.FontParser.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="Parser"/>.
/// Exercises OpenType/TrueType table parsing, glyph lookup, metrics, kerning,
/// and error handling without external test framework dependencies.
/// </summary>
public static class FontParserTests
{
    private static byte[] InterBytes() =>
        File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Fixtures", "Inter-Regular.ttf"));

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

        suite.Add("font-parser/load-rejects-null-and-short-buffers", _ =>
        {
            Expect(() => Parser.Load(null!)).ToThrow<ArgumentNullException>();
            var error = ExpectThrows<FontParseException>(() => Parser.Load([]));
            Expect(error.Kind).ToBe(FontErrorKind.BufferTooShort);
            return Verdict.Pass;
        });

        suite.Add("font-parser/load-rejects-invalid-magic-and-missing-tables", _ =>
        {
            var invalid = new byte[12];
            invalid[0] = 0xDE;
            var magicError = ExpectThrows<FontParseException>(() => Parser.Load(invalid));
            Expect(magicError.Kind).ToBe(FontErrorKind.InvalidMagic);

            var emptyDirectory = new byte[12];
            WriteU32(emptyDirectory, 0, 0x00010000);
            var tableError = ExpectThrows<FontParseException>(() => Parser.Load(emptyDirectory));
            Expect(tableError.Kind).ToBe(FontErrorKind.TableNotFound);
            return Verdict.Pass;
        });

        suite.Add("font-parser/load-rejects-truncated-directories-and-bad-head-magic", _ =>
        {
            var truncated = new byte[12];
            WriteU32(truncated, 0, 0x00010000);
            WriteU16(truncated, 4, 1);
            Expect(ExpectThrows<FontParseException>(() => Parser.Load(truncated)).Kind)
                .ToBe(FontErrorKind.BufferTooShort);

            var badHead = BuildSyntheticFont();
            var head = FindTable(badHead, "head");
            WriteU32(badHead, head + 12, 0);
            Expect(ExpectThrows<FontParseException>(() => Parser.Load(badHead)).Kind)
                .ToBe(FontErrorKind.InvalidHeadMagic);
            return Verdict.Pass;
        });

        suite.Add("font-parser/load-owns-an-immutable-copy", _ =>
        {
            var bytes = BuildSyntheticFont();
            var font = Parser.Load(bytes);
            bytes[0] = 0xFF;
            Expect(Parser.GetFontMetrics(font).UnitsPerEm).ToBe((ushort)1000);
            return Verdict.Pass;
        });

        suite.Add("font-parser/inter-exposes-global-metrics-and-names", _ =>
        {
            var metrics = Parser.GetFontMetrics(Parser.Load(InterBytes()));
            Expect(metrics.UnitsPerEm).ToBe((ushort)2048);
            Expect(metrics.FamilyName).ToBe("Inter");
            Expect(metrics.SubfamilyName).ToBe("Regular");
            Expect(metrics.Ascender).ToBeGreaterThan((short)0);
            Expect(metrics.Descender).ToBeLessThanOrEqual((short)0);
            Expect(metrics.NumGlyphs).ToBeGreaterThan((ushort)100);
            Expect(metrics.XHeight).ToNotBeNull();
            Expect(metrics.XHeight!.Value).ToBeGreaterThan((short)0);
            Expect(metrics.CapHeight).ToNotBeNull();
            Expect(metrics.CapHeight!.Value).ToBeGreaterThan((short)0);
            return Verdict.Pass;
        });

        suite.Add("font-parser/synthetic-font-uses-hhea-fallback-and-unknown-names", _ =>
        {
            var metrics = Parser.GetFontMetrics(Parser.Load(BuildSyntheticFont()));
            Expect(metrics.UnitsPerEm).ToBe((ushort)1000);
            Expect(metrics.Ascender).ToBe((short)800);
            Expect(metrics.Descender).ToBe((short)-200);
            Expect(metrics.LineGap).ToBe((short)10);
            Expect(metrics.XHeight).ToBeNull();
            Expect(metrics.CapHeight).ToBeNull();
            Expect(metrics.FamilyName).ToBe("(unknown)");
            Expect(metrics.SubfamilyName).ToBe("(unknown)");
            return Verdict.Pass;
        });

        suite.Add("font-parser/glyph-lookup-handles-mapped-unmapped-and-out-of-bmp-values", _ =>
        {
            var font = Parser.Load(InterBytes());
            var a = Parser.GetGlyphId(font, 'A');
            var v = Parser.GetGlyphId(font, 'V');
            Expect(a).ToNotBeNull();
            Expect(v).ToNotBeNull();
            Expect(a).Not.ToBe(v);
            Expect(Parser.GetGlyphId(font, ' ')).ToNotBeNull();
            Expect(Parser.GetGlyphId(font, -1)).ToBeNull();
            Expect(Parser.GetGlyphId(font, 0x10000)).ToBeNull();
            Expect(Parser.GetGlyphId(Parser.Load(BuildSyntheticFont()), 0xFFFF)).ToBeNull();
            return Verdict.Pass;
        });

        suite.Add("font-parser/glyph-lookup-ignores-unsupported-cmap-formats", _ =>
        {
            var bytes = BuildSyntheticFont();
            var cmap = FindTable(bytes, "cmap");
            WriteU16(bytes, cmap + 12, 12);
            Expect(Parser.GetGlyphId(Parser.Load(bytes), 'A')).ToBeNull();
            return Verdict.Pass;
        });

        suite.Add("font-parser/glyph-metrics-support-full-and-shared-advance-records", _ =>
        {
            var font = Parser.Load(BuildSyntheticFont());
            Expect(Parser.GetGlyphMetrics(font, 0)).ToBe(new GlyphMetrics(600, 10));
            Expect(Parser.GetGlyphMetrics(font, 1)).ToBe(new GlyphMetrics(700, 20));
            Expect(Parser.GetGlyphMetrics(font, 3)).ToBe(new GlyphMetrics(700, 40));
            Expect(Parser.GetGlyphMetrics(font, -1)).ToBeNull();
            Expect(Parser.GetGlyphMetrics(font, 5)).ToBeNull();

            var inter = Parser.Load(InterBytes());
            var glyph = Parser.GetGlyphId(inter, 'A');
            var glyphMetrics = Parser.GetGlyphMetrics(inter, glyph!.Value);
            Expect(glyphMetrics).ToNotBeNull();
            Expect(glyphMetrics!.AdvanceWidth).ToBeGreaterThan((ushort)0);
            return Verdict.Pass;
        });

        suite.Add("font-parser/kerning-reads-sorted-format-zero-pairs", _ =>
        {
            var font = Parser.Load(BuildSyntheticFont([(1, 2, -140), (3, 4, 80)]));
            Expect(Parser.GetKerning(font, 1, 2)).ToBe((short)-140);
            Expect(Parser.GetKerning(font, 3, 4)).ToBe((short)80);
            Expect(Parser.GetKerning(font, 1, 4)).ToBe((short)0);
            Expect(Parser.GetKerning(font, 2, 1)).ToBe((short)0);
            Expect(Parser.GetKerning(font, -1, 2)).ToBe((short)0);
            return Verdict.Pass;
        });

        suite.Add("font-parser/kerning-defaults-to-zero-when-table-is-absent", _ =>
        {
            var font = Parser.Load(InterBytes());
            var a = Parser.GetGlyphId(font, 'A')!.Value;
            var v = Parser.GetGlyphId(font, 'V')!.Value;
            Expect(Parser.GetKerning(font, a, v)).ToBe((short)0);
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

    private static byte[] BuildSyntheticFont((ushort Left, ushort Right, short Value)[]? pairs = null)
    {
        pairs ??= [];
        pairs = pairs.OrderBy(pair => ((uint)pair.Left << 16) | pair.Right).ToArray();
        const int tableCount = 6;
        const int headLength = 54;
        const int hheaLength = 36;
        const int maxpLength = 6;
        const int cmapLength = 36;
        const int hmtxLength = 14;
        var kernLength = 18 + pairs.Length * 6;
        var directoryLength = 12 + tableCount * 16;
        var head = directoryLength;
        var hhea = head + headLength;
        var maxp = hhea + hheaLength;
        var cmap = maxp + maxpLength;
        var hmtx = cmap + cmapLength;
        var kern = hmtx + hmtxLength;
        var bytes = new byte[kern + kernLength];

        WriteU32(bytes, 0, 0x00010000);
        WriteU16(bytes, 4, tableCount);
        WriteTable(bytes, 0, "cmap", cmap, cmapLength);
        WriteTable(bytes, 1, "head", head, headLength);
        WriteTable(bytes, 2, "hhea", hhea, hheaLength);
        WriteTable(bytes, 3, "hmtx", hmtx, hmtxLength);
        WriteTable(bytes, 4, "kern", kern, kernLength);
        WriteTable(bytes, 5, "maxp", maxp, maxpLength);

        WriteU32(bytes, head, 0x00010000);
        WriteU32(bytes, head + 12, 0x5F0F3CF5);
        WriteU16(bytes, head + 18, 1000);

        WriteU32(bytes, hhea, 0x00010000);
        WriteI16(bytes, hhea + 4, 800);
        WriteI16(bytes, hhea + 6, -200);
        WriteI16(bytes, hhea + 8, 10);
        WriteU16(bytes, hhea + 34, 2);

        WriteU32(bytes, maxp, 0x00005000);
        WriteU16(bytes, maxp + 4, 5);

        WriteU16(bytes, cmap + 2, 1);
        WriteU16(bytes, cmap + 4, 3);
        WriteU16(bytes, cmap + 6, 1);
        WriteU32(bytes, cmap + 8, 12);
        WriteU16(bytes, cmap + 12, 4);
        WriteU16(bytes, cmap + 14, 24);
        WriteU16(bytes, cmap + 18, 2);
        WriteU16(bytes, cmap + 20, 2);
        WriteU16(bytes, cmap + 26, 0xFFFF);
        WriteU16(bytes, cmap + 28, 0);
        WriteU16(bytes, cmap + 30, 0xFFFF);
        WriteI16(bytes, cmap + 32, 1);
        WriteU16(bytes, cmap + 34, 0);

        WriteU16(bytes, hmtx, 600);
        WriteI16(bytes, hmtx + 2, 10);
        WriteU16(bytes, hmtx + 4, 700);
        WriteI16(bytes, hmtx + 6, 20);
        WriteI16(bytes, hmtx + 8, 30);
        WriteI16(bytes, hmtx + 10, 40);
        WriteI16(bytes, hmtx + 12, 50);

        WriteU16(bytes, kern, 0);
        WriteU16(bytes, kern + 2, 1);
        WriteU16(bytes, kern + 4, 0);
        WriteU16(bytes, kern + 6, kernLength - 4);
        WriteU16(bytes, kern + 8, 1);
        WriteU16(bytes, kern + 10, pairs.Length);
        for (var index = 0; index < pairs.Length; index++)
        {
            var offset = kern + 18 + index * 6;
            WriteU16(bytes, offset, pairs[index].Left);
            WriteU16(bytes, offset + 2, pairs[index].Right);
            WriteI16(bytes, offset + 4, pairs[index].Value);
        }

        return bytes;
    }

    private static int FindTable(byte[] bytes, string tag)
    {
        var count = ReadU16(bytes, 4);
        for (var index = 0; index < count; index++)
        {
            var record = 12 + index * 16;
            if (System.Text.Encoding.ASCII.GetString(bytes, record, 4) == tag)
            {
                return (int)ReadU32(bytes, record + 8);
            }
        }

        throw new InvalidOperationException($"Missing table {tag}");
    }

    private static void WriteTable(byte[] bytes, int index, string tag, int offset, int length)
    {
        var record = 12 + index * 16;
        System.Text.Encoding.ASCII.GetBytes(tag).CopyTo(bytes, record);
        WriteU32(bytes, record + 8, (uint)offset);
        WriteU32(bytes, record + 12, (uint)length);
    }

    private static ushort ReadU16(byte[] bytes, int offset) =>
        (ushort)((bytes[offset] << 8) | bytes[offset + 1]);

    private static uint ReadU32(byte[] bytes, int offset) =>
        ((uint)bytes[offset] << 24) |
        ((uint)bytes[offset + 1] << 16) |
        ((uint)bytes[offset + 2] << 8) |
        bytes[offset + 3];

    private static void WriteU16(byte[] bytes, int offset, int value)
    {
        bytes[offset] = (byte)(value >> 8);
        bytes[offset + 1] = (byte)value;
    }

    private static void WriteI16(byte[] bytes, int offset, short value) =>
        WriteU16(bytes, offset, unchecked((ushort)value));

    private static void WriteU32(byte[] bytes, int offset, uint value)
    {
        bytes[offset] = (byte)(value >> 24);
        bytes[offset + 1] = (byte)(value >> 16);
        bytes[offset + 2] = (byte)(value >> 8);
        bytes[offset + 3] = (byte)value;
    }
}
