using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.LogicGates.Tests;

public static class LogicGatesExhaustiveTests
{
    private static readonly int[] Bits = [0, 1];

    private static readonly int[] BadValues = BuildBadValues();

    private static int[] BuildBadValues()
    {
        var list = new List<int>();
        for (var v = -1024; v <= 1024; v++)
        {
            if (v != 0 && v != 1)
            {
                list.Add(v);
            }
        }

        list.AddRange([int.MinValue, int.MinValue + 1, int.MaxValue - 1, int.MaxValue]);
        return [.. list];
    }

    // Expected outputs for (0,0),(0,1),(1,0),(1,1); unary gates: input 0, input 1.
    private static readonly (string Name, int Arity, Func<int, int, int> F, int[] Expected)[] Gates =
    [
        ("Not", 1, (a, _) => LogicGates.Not(a), [1, 0]),
        ("And", 2, LogicGates.And, [0, 0, 0, 1]),
        ("Or", 2, LogicGates.Or, [0, 1, 1, 1]),
        ("Xor", 2, LogicGates.Xor, [0, 1, 1, 0]),
        ("Nand", 2, LogicGates.Nand, [1, 1, 1, 0]),
        ("Nor", 2, LogicGates.Nor, [1, 0, 0, 0]),
        ("Xnor", 2, LogicGates.Xnor, [1, 0, 0, 1]),
        ("NandNot", 1, (a, _) => LogicGates.NandNot(a), [1, 0]),
        ("NandAnd", 2, LogicGates.NandAnd, [0, 0, 0, 1]),
        ("NandOr", 2, LogicGates.NandOr, [0, 1, 1, 1]),
        ("NandXor", 2, LogicGates.NandXor, [0, 1, 1, 0]),
    ];

    public static void Register(Suite suite)
    {
        suite.Add("LogicGatesExhaustiveTests/LiteralTruthTablesForAllElevenGates", _ => { LiteralTruthTablesForAllElevenGates(); return Verdict.Pass; });
        suite.Add("LogicGatesExhaustiveTests/NandBuiltEqualsDirect", _ => { NandBuiltEqualsDirect(); return Verdict.Pass; });
        suite.Add("LogicGatesExhaustiveTests/ValidInputsNeverThrowAndResultsAreBits", _ => { ValidInputsNeverThrowAndResultsAreBits(); return Verdict.Pass; });
        suite.Add("LogicGatesExhaustiveTests/EveryBadValueInEveryPositionIsRejectedWithRightNameAndValue", _ => { EveryBadValueInEveryPositionIsRejectedWithRightNameAndValue(); return Verdict.Pass; });
        suite.Add("LogicGatesExhaustiveTests/NandBuiltGatesDoNotLeakInnerParameterNames", _ => { NandBuiltGatesDoNotLeakInnerParameterNames(); return Verdict.Pass; });
        suite.Add("LogicGatesExhaustiveTests/MultiInputGatesValidateAllInputsUpFront", _ => { MultiInputGatesValidateAllInputsUpFront(); return Verdict.Pass; });
        suite.Add("LogicGatesExhaustiveTests/ImplicitlyWidenedNonIntArgumentsAreRejectedByValue", _ => { ImplicitlyWidenedNonIntArgumentsAreRejectedByValue(); return Verdict.Pass; });
    }

    private static void LiteralTruthTablesForAllElevenGates()
    {
        Expect(Gates.Length).ToBe(11);
        foreach (var (name, arity, f, expected) in Gates)
        {
            if (arity == 1)
            {
                Expect(f(0, 0)).ToBe(expected[0]);
                Expect(f(1, 0)).ToBe(expected[1]);
                continue;
            }

            var i = 0;
            foreach (var a in Bits)
            {
                foreach (var b in Bits)
                {
                    Expect(f(a, b)).ToBe(expected[i]);
                    i++;
                }
            }
        }
    }

    private static void NandBuiltEqualsDirect()
    {
        foreach (var a in Bits)
        {
            Expect(LogicGates.NandNot(a)).ToBe(LogicGates.Not(a));
            foreach (var b in Bits)
            {
                Expect(LogicGates.NandAnd(a, b)).ToBe(LogicGates.And(a, b));
                Expect(LogicGates.NandOr(a, b)).ToBe(LogicGates.Or(a, b));
                Expect(LogicGates.NandXor(a, b)).ToBe(LogicGates.Xor(a, b));
            }
        }
    }

    private static void ValidInputsNeverThrowAndResultsAreBits()
    {
        foreach (var (_, _, f, _) in Gates)
        {
            foreach (var a in Bits)
            {
                foreach (var b in Bits)
                {
                    var r = f(a, b);
                    Expect(r is 0 or 1).ToBeTrue();
                }
            }
        }
    }

    private static void AssertRejected(Func<int> call, string param, int value)
    {
        var ex = TestHelpers.ExpectThrows<InvalidBitException>(() => { call(); });
        Expect(ex.ParamName).ToBe(param);
        Expect(ex.ParameterName).ToBe(param);
        Expect(ex.Value).ToBe(value);
        Expect(ex is ArgumentOutOfRangeException).ToBeTrue();
    }

    private static void EveryBadValueInEveryPositionIsRejectedWithRightNameAndValue()
    {
        foreach (var (_, arity, f, _) in Gates)
        {
            foreach (var bad in BadValues)
            {
                if (arity == 1)
                {
                    AssertRejected(() => f(bad, 0), "a", bad);
                    continue;
                }

                foreach (var good in Bits)
                {
                    AssertRejected(() => f(bad, good), "a", bad);
                    AssertRejected(() => f(good, bad), "b", bad);
                }

                // Both invalid: the first parameter is reported.
                AssertRejected(() => f(bad, bad), "a", bad);
                AssertRejected(() => f(bad, 7), "a", bad);
            }
        }
    }

    private static void NandBuiltGatesDoNotLeakInnerParameterNames()
    {
        AssertRejected(() => LogicGates.NandOr(1, 2), "b", 2);
        AssertRejected(() => LogicGates.NandOr(0, -1), "b", -1);
        AssertRejected(() => LogicGates.NandXor(1, 2), "b", 2);
        AssertRejected(() => LogicGates.NandAnd(1, 2), "b", 2);
    }

    private static void MultiInputGatesValidateAllInputsUpFront()
    {
        var ex = TestHelpers.ExpectThrows<InvalidBitException>(() => { LogicGates.AndN(1, 1, 5); });
        Expect(ex.ParamName).ToBe("inputs[2]");
        Expect(ex.Value).ToBe(5);
        ex = TestHelpers.ExpectThrows<InvalidBitException>(() => { LogicGates.OrN(0, 0, 0, -3); });
        Expect(ex.ParamName).ToBe("inputs[3]");
        ex = TestHelpers.ExpectThrows<InvalidBitException>(() => { LogicGates.XorN(1, 2); });
        Expect(ex.ParamName).ToBe("inputs[1]");
    }

    // C# implicitly widens these to int, so they compile and are rejected at
    // runtime by value (long/uint/double/bool do not convert at all).
    private static void ImplicitlyWidenedNonIntArgumentsAreRejectedByValue()
    {
        char c = 'a';
        byte by = 7;
        sbyte sb = -1;
        short sh = 300;
        ushort us = 65535;

        AssertRejected(() => LogicGates.And(c, 1), "a", 97);
        AssertRejected(() => LogicGates.Or(0, by), "b", 7);
        AssertRejected(() => LogicGates.Not(sb), "a", -1);
        AssertRejected(() => LogicGates.Xor(sh, 0), "a", 300);
        AssertRejected(() => LogicGates.Nand(1, us), "b", 65535);
        AssertRejected(() => LogicGates.NandOr(1, c), "b", 97);

        // A widened value that happens to be 0 or 1 is a valid bit.
        byte one = 1;
        Expect(LogicGates.And(one, one)).ToBe(1);
    }
}

public static class LogicGatesNaryTests
{
    private static readonly int[] Vals = [-1, 0, 1, 2];

    private delegate int Gate(params int[] inputs);

    private static IEnumerable<(string Name, Gate G, int Min, Func<int[], int> Ref)> Gates()
    {
        yield return ("AndN", LogicGates.AndN, 2, a => a.All(x => x == 1) ? 1 : 0);
        yield return ("OrN", LogicGates.OrN, 2, a => a.Any(x => x == 1) ? 1 : 0);
        yield return ("XorN", LogicGates.XorN, 0, a => a.Sum() % 2);
    }

    public static void Register(Suite suite)
    {
        suite.Add("LogicGatesNaryTests/NullIsArgumentNull", _ => { NullIsArgumentNull(); return Verdict.Pass; });
        suite.Add("LogicGatesNaryTests/LengthCap", _ => { LengthCap(); return Verdict.Pass; });
        suite.Add("LogicGatesNaryTests/ShapeWinsOverBitErrors", _ => { ShapeWinsOverBitErrors(); return Verdict.Pass; });
        suite.Add("LogicGatesNaryTests/FirstBadElementIsNamed", _ => { FirstBadElementIsNamed(); return Verdict.Pass; });
        suite.Add("LogicGatesNaryTests/ExhaustiveSmallLengths", _ => { ExhaustiveSmallLengths(); return Verdict.Pass; });
    }

    private static void NullIsArgumentNull()
    {
        Expect(() => LogicGates.AndN(null!)).ToThrow<ArgumentNullException>();
        Expect(() => LogicGates.OrN(null!)).ToThrow<ArgumentNullException>();
        Expect(() => LogicGates.XorN(null!)).ToThrow<ArgumentNullException>();
        // `AndN(null)` without the bang binds to the params array as null too.
        Expect(() => LogicGates.XorN((int[])null!)).ToThrow<ArgumentNullException>();
    }

    private static void LengthCap()
    {
        foreach (var (_, g, _, _) in Gates())
        {
            Expect(g(new int[LogicGates.MaxInputs])).ToBe(0);
            var ex = TestHelpers.ExpectThrows<ArgumentException>(() => g(new int[LogicGates.MaxInputs + 1]));
            Expect(ex is InvalidBitException).ToBeFalse();
            Expect(ex.ParamName).ToBe("inputs");
        }
    }

    private static void ShapeWinsOverBitErrors()
    {
        var big = new int[LogicGates.MaxInputs + 1];
        big[0] = 7;
        foreach (var (_, g, _, _) in Gates())
        {
            Expect(() => g(big)).ToThrow<ArgumentException>();
        }

        Expect(() => LogicGates.AndN(9)).ToThrow<ArgumentException>();
        Expect(() => LogicGates.OrN(9)).ToThrow<ArgumentException>();
    }

    private static void FirstBadElementIsNamed()
    {
        var a = new int[100];
        a[41] = 3;
        a[77] = -1;
        foreach (var (_, g, _, _) in Gates())
        {
            var ex = TestHelpers.ExpectThrows<InvalidBitException>(() => g(a));
            Expect(ex.ParamName).ToBe("inputs[41]");
            Expect(ex.Value).ToBe(3);
        }
    }

    private static void ExhaustiveSmallLengths()
    {
        foreach (var (_, g, min, reference) in Gates())
        {
            for (var len = 0; len <= 8; len++)
            {
                var total = 1;
                for (var k = 0; k < len; k++) total *= Vals.Length;
                for (var code = 0; code < total; code++)
                {
                    var arr = new int[len];
                    var c = code;
                    for (var k = 0; k < len; k++) { arr[k] = Vals[c % 4]; c /= 4; }
                    var before = (int[])arr.Clone();

                    if (len < min)
                    {
                        Expect(() => g(arr)).ToThrow<ArgumentException>();
                    }
                    else
                    {
                        var bad = Array.FindIndex(arr, x => x is not (0 or 1));
                        if (bad >= 0)
                        {
                            var ex = TestHelpers.ExpectThrows<InvalidBitException>(() => g(arr));
                            Expect(ex.ParamName).ToBe($"inputs[{bad}]");
                            Expect(ex.Value).ToBe(arr[bad]);
                        }
                        else
                        {
                            Expect(g(arr)).ToBe(reference(arr));
                        }
                    }

                    Expect(before.SequenceEqual(arr)).ToBeTrue();
                }
            }
        }
    }
}
