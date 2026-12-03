using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using BitsetType = CodingAdventures.Bitset.Bitset;

namespace CodingAdventures.Bitset.Tests;

public static class BitsetTests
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
        suite.Add("bitset/new-tracks-length-capacity-and-empty-queries", _ => { NewTracksLengthCapacityAndEmptyQueries(); return Verdict.Pass; });
        suite.Add("bitset/from-integer-supports-small-and-cross-word-values", _ => { FromIntegerSupportsSmallAndCrossWordValues(); return Verdict.Pass; });
        suite.Add("bitset/from-binary-string-understands-conventional-bit-order", _ => { FromBinaryStringUnderstandsConventionalBitOrder(); return Verdict.Pass; });
        suite.Add("bitset/from-binary-string-rejects-invalid-characters", _ => { FromBinaryStringRejectsInvalidCharacters(); return Verdict.Pass; });
        suite.Add("bitset/set-clear-test-and-toggle-handle-single-bits", _ => { SetClearTestAndToggleHandleSingleBits(); return Verdict.Pass; });
        suite.Add("bitset/clear-and-test-beyond-length-are-safe-no-ops", _ => { ClearAndTestBeyondLengthAreSafeNoOps(); return Verdict.Pass; });
        suite.Add("bitset/set-and-toggle-auto-grow-with-doubling-capacity", _ => { SetAndToggleAutoGrowWithDoublingCapacity(); return Verdict.Pass; });
        suite.Add("bitset/bulk-operations-match-reference-truth-tables", _ => { BulkOperationsMatchReferenceTruthTables(); return Verdict.Pass; });
        suite.Add("bitset/bulk-operations-zero-extend-shorter-inputs", _ => { BulkOperationsZeroExtendShorterInputs(); return Verdict.Pass; });
        suite.Add("bitset/not-only-flips-bits-inside-logical-length", _ => { NotOnlyFlipsBitsInsideLogicalLength(); return Verdict.Pass; });
        suite.Add("bitset/any-all-none-and-is-empty-reflect-current-state", _ => { AnyAllNoneAndIsEmptyReflectCurrentState(); return Verdict.Pass; });
        suite.Add("bitset/iter-set-bits-yields-ascending-indices-across-words", _ => { IterSetBitsYieldsAscendingIndicesAcrossWords(); return Verdict.Pass; });
        suite.Add("bitset/binary-string-round-trip-preserves-leading-zeros", _ => { BinaryStringRoundTripPreservesLeadingZeros(); return Verdict.Pass; });
        suite.Add("bitset/equality-ignores-internal-storage-choices-and-uses-logical-bits", _ => { EqualityIgnoresInternalStorageChoicesAndUsesLogicalBits(); return Verdict.Pass; });
        suite.Add("bitset/negative-indices-throw", _ => { NegativeIndicesThrow(); return Verdict.Pass; });
        suite.Add("bitset/to-string-uses-binary-form", _ => { ToStringUsesBinaryForm(); return Verdict.Pass; });
        return suite;
    }

    private static void NewTracksLengthCapacityAndEmptyQueries()
    {
        var empty = new BitsetType(0);
        Expect(empty.Length).ToBe(0);
        Expect(empty.Capacity).ToBe(0);
        Expect(empty.PopCount()).ToBe(0);
        Expect(empty.None()).ToBeTrue();
        Expect(empty.All()).ToBeTrue();
        Expect(empty.IsEmpty).ToBeTrue();
        Expect(empty.ToBinaryString()).ToBe(string.Empty);
        Expect(empty.ToInteger()).ToBe((ulong?)0);

        var sized = new BitsetType(65);
        Expect(sized.Length).ToBe(65);
        Expect(sized.Capacity).ToBe(128);
        Expect(sized.Any()).ToBeFalse();
        Expect(sized.Test(64)).ToBeFalse();
    }

    private static void FromIntegerSupportsSmallAndCrossWordValues()
    {
        var five = BitsetType.FromInteger((UInt128)5);
        Expect(five.Length).ToBe(3);
        Expect(five.Test(0)).ToBeTrue();
        Expect(five.Test(1)).ToBeFalse();
        Expect(five.Test(2)).ToBeTrue();
        Expect(five.ToBinaryString()).ToBe("101");
        Expect(five.ToInteger()).ToBe((ulong?)5);

        var crossWord = BitsetType.FromInteger((UInt128.One << 64) | UInt128.One);
        Expect(crossWord.Length).ToBe(65);
        Expect(crossWord.Test(0)).ToBeTrue();
        Expect(crossWord.Test(64)).ToBeTrue();
        Expect(crossWord.ToInteger()).ToBeNull();
    }

    private static void FromBinaryStringUnderstandsConventionalBitOrder()
    {
        var bitset = BitsetType.FromBinaryString("00101");
        Expect(bitset.Length).ToBe(5);
        Expect(bitset.Test(0)).ToBeTrue();
        Expect(bitset.Test(1)).ToBeFalse();
        Expect(bitset.Test(2)).ToBeTrue();
        Expect(bitset.Test(3)).ToBeFalse();
        Expect(bitset.Test(4)).ToBeFalse();
        Expect(bitset.ToBinaryString()).ToBe("00101");
    }

    private static void FromBinaryStringRejectsInvalidCharacters()
    {
        Expect(() => BitsetType.FromBinaryString("10x1")).ToThrow<BitsetError>();
    }

    private static void SetClearTestAndToggleHandleSingleBits()
    {
        var bitset = new BitsetType(10);

        bitset.Set(5);
        Expect(bitset.Test(5)).ToBeTrue();
        Expect(bitset.PopCount()).ToBe(1);

        bitset.Set(5);
        Expect(bitset.PopCount()).ToBe(1);

        bitset.Clear(5);
        Expect(bitset.Test(5)).ToBeFalse();
        Expect(bitset.PopCount()).ToBe(0);

        bitset.Toggle(2);
        Expect(bitset.Test(2)).ToBeTrue();
        bitset.Toggle(2);
        Expect(bitset.Test(2)).ToBeFalse();
    }

    private static void ClearAndTestBeyondLengthAreSafeNoOps()
    {
        var bitset = new BitsetType(8);
        bitset.Set(1);

        bitset.Clear(100);

        Expect(bitset.Test(1)).ToBeTrue();
        Expect(bitset.Test(100)).ToBeFalse();
        Expect(bitset.Length).ToBe(8);
    }

    private static void SetAndToggleAutoGrowWithDoublingCapacity()
    {
        var bitset = new BitsetType(100);

        bitset.Set(200);

        Expect(bitset.Length).ToBe(201);
        Expect(bitset.Capacity).ToBe(256);
        Expect(bitset.Test(200)).ToBeTrue();
        Expect(bitset.Test(199)).ToBeFalse();

        bitset.Toggle(500);
        Expect(bitset.Length).ToBe(501);
        Expect(bitset.Capacity).ToBe(512);
        Expect(bitset.Test(500)).ToBeTrue();
    }

    private static void BulkOperationsMatchReferenceTruthTables()
    {
        var left = BitsetType.FromInteger((UInt128)0b1100);
        var right = BitsetType.FromInteger((UInt128)0b1010);

        Expect(left.And(right).ToBinaryString()).ToBe("1000");
        Expect(left.Or(right).ToBinaryString()).ToBe("1110");
        Expect(left.Xor(right).ToBinaryString()).ToBe("0110");
        Expect(left.AndNot(right).ToBinaryString()).ToBe("0100");

        Expect((left & right).ToBinaryString()).ToBe("1000");
        Expect((left | right).ToBinaryString()).ToBe("1110");
        Expect((left ^ right).ToBinaryString()).ToBe("0110");
    }

    private static void BulkOperationsZeroExtendShorterInputs()
    {
        var shortBitset = BitsetType.FromBinaryString("101");
        var longBitset = BitsetType.FromBinaryString("100001");

        Expect(shortBitset.Or(longBitset).ToBinaryString()).ToBe("100101");
        Expect(shortBitset.And(longBitset).ToBinaryString()).ToBe("000001");
        Expect(shortBitset.Xor(longBitset).ToBinaryString()).ToBe("100100");
        Expect(shortBitset.Or(longBitset).Length).ToBe(6);
    }

    private static void NotOnlyFlipsBitsInsideLogicalLength()
    {
        var bitset = new BitsetType(5);
        bitset.Set(0);
        bitset.Set(2);

        var inverted = bitset.Not();

        Expect(inverted.ToBinaryString()).ToBe("11010");
        Expect(inverted.PopCount()).ToBe(3);
        Expect(inverted.Test(5)).ToBeFalse();
        Expect(~inverted).ToBe(bitset);
    }

    private static void AnyAllNoneAndIsEmptyReflectCurrentState()
    {
        var empty = new BitsetType(0);
        Expect(empty.Any()).ToBeFalse();
        Expect(empty.All()).ToBeTrue();
        Expect(empty.None()).ToBeTrue();
        Expect(empty.IsEmpty).ToBeTrue();

        var partial = new BitsetType(5);
        partial.Set(0);
        partial.Set(4);
        Expect(partial.Any()).ToBeTrue();
        Expect(partial.All()).ToBeFalse();
        Expect(partial.None()).ToBeFalse();

        var full = BitsetType.FromBinaryString("11111");
        Expect(full.All()).ToBeTrue();
        Expect(full.None()).ToBeFalse();
    }

    private static void IterSetBitsYieldsAscendingIndicesAcrossWords()
    {
        var bitset = new BitsetType(130);
        bitset.Set(0);
        bitset.Set(2);
        bitset.Set(64);
        bitset.Set(129);

        Expect(bitset.IterSetBits().ToArray()).ToEqual(new[] { 0, 2, 64, 129 });
        Expect(bitset.ToArray()).ToEqual(new[] { 0, 2, 64, 129 });
        Expect(bitset.Contains(64)).ToBeTrue();
    }

    private static void BinaryStringRoundTripPreservesLeadingZeros()
    {
        var bitset = new BitsetType(8);
        bitset.Set(0);
        bitset.Set(7);

        Expect(bitset.ToBinaryString()).ToBe("10000001");
        Expect(BitsetType.FromBinaryString(bitset.ToBinaryString())).ToBe(bitset);
    }

    private static void EqualityIgnoresInternalStorageChoicesAndUsesLogicalBits()
    {
        var left = BitsetType.FromBinaryString("101001");
        var right = new BitsetType(2);
        right.Set(5);
        right.Set(3);
        right.Set(0);

        Expect(left).ToBe(right);
        Expect(left == right).ToBeTrue();
        Expect(left != right).ToBeFalse();
        Expect(left.GetHashCode()).ToBe(right.GetHashCode());
    }

    private static void NegativeIndicesThrow()
    {
        var bitset = new BitsetType(4);
        Expect(() => bitset.Set(-1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => bitset.Clear(-1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => bitset.Test(-1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => bitset.Toggle(-1)).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void ToStringUsesBinaryForm()
    {
        var bitset = BitsetType.FromBinaryString("101");
        Expect(bitset.ToString()).ToBe("Bitset(101)");
    }
}
