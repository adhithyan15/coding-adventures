using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.LogicGates.Tests;

public static class LogicGatesTests
{
    private static readonly (int A, int B, int NotA, int And, int Or, int Xor, int Nand, int Nor, int Xnor)[] TruthTable =
    [
        (0, 0, 1, 0, 0, 0, 1, 1, 1),
        (0, 1, 1, 0, 1, 1, 1, 0, 0),
        (1, 0, 0, 0, 1, 1, 1, 0, 0),
        (1, 1, 0, 1, 1, 0, 0, 0, 1),
    ];

    public static void Register(Suite suite)
    {
        suite.Add("LogicGatesTests/FundamentalGatesMatchTruthTables", _ => { FundamentalGatesMatchTruthTables(); return Verdict.Pass; });
        suite.Add("LogicGatesTests/NandDerivedGatesMatchDirectGates", _ => { NandDerivedGatesMatchDirectGates(); return Verdict.Pass; });
        suite.Add("LogicGatesTests/MultiInputGatesWork", _ => { MultiInputGatesWork(); return Verdict.Pass; });
        suite.Add("LogicGatesTests/InvalidInputsAreRejected", _ => { InvalidInputsAreRejected(); return Verdict.Pass; });
        suite.Add("LogicGatesTests/DeMorganRelationshipsHold", _ => { DeMorganRelationshipsHold(); return Verdict.Pass; });
    }

    private static void FundamentalGatesMatchTruthTables()
    {
        foreach (var row in TruthTable)
        {
            Expect(LogicGates.Not(row.A)).ToBe(row.NotA);
            Expect(LogicGates.And(row.A, row.B)).ToBe(row.And);
            Expect(LogicGates.Or(row.A, row.B)).ToBe(row.Or);
            Expect(LogicGates.Xor(row.A, row.B)).ToBe(row.Xor);
            Expect(LogicGates.Nand(row.A, row.B)).ToBe(row.Nand);
            Expect(LogicGates.Nor(row.A, row.B)).ToBe(row.Nor);
            Expect(LogicGates.Xnor(row.A, row.B)).ToBe(row.Xnor);
        }
    }

    private static void NandDerivedGatesMatchDirectGates()
    {
        foreach (var row in TruthTable)
        {
            Expect(LogicGates.NandNot(row.A)).ToBe(LogicGates.Not(row.A));
            Expect(LogicGates.NandAnd(row.A, row.B)).ToBe(LogicGates.And(row.A, row.B));
            Expect(LogicGates.NandOr(row.A, row.B)).ToBe(LogicGates.Or(row.A, row.B));
            Expect(LogicGates.NandXor(row.A, row.B)).ToBe(LogicGates.Xor(row.A, row.B));
        }
    }

    private static void MultiInputGatesWork()
    {
        Expect(LogicGates.AndN(1, 1, 1, 1)).ToBe(1);
        Expect(LogicGates.AndN(1, 1, 0, 1)).ToBe(0);
        Expect(LogicGates.OrN(0, 0, 0)).ToBe(0);
        Expect(LogicGates.OrN(0, 0, 1, 0)).ToBe(1);
        Expect(LogicGates.XorN()).ToBe(0);
        Expect(LogicGates.XorN(1)).ToBe(1);
        Expect(LogicGates.XorN(1, 1, 1, 1)).ToBe(0);
        Expect(LogicGates.XorN(1, 1, 1)).ToBe(1);
    }

    private static void InvalidInputsAreRejected()
    {
        Expect(() => LogicGates.Not(-1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => LogicGates.And(2, 1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => LogicGates.Or(0, -1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => LogicGates.Xor(0, 2)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => LogicGates.AndN(1)).ToThrow<ArgumentException>();
        Expect(() => LogicGates.OrN()).ToThrow<ArgumentException>();
        Expect(() => LogicGates.XorN(0, 2)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => LogicGates.AndN(null!)).ToThrow<ArgumentNullException>();
    }

    private static void DeMorganRelationshipsHold()
    {
        foreach (var row in TruthTable)
        {
            Expect(LogicGates.Or(LogicGates.Not(row.A), LogicGates.Not(row.B))).ToBe(LogicGates.Nand(row.A, row.B));
            Expect(LogicGates.And(LogicGates.Not(row.A), LogicGates.Not(row.B))).ToBe(LogicGates.Nor(row.A, row.B));
            Expect(LogicGates.Not(LogicGates.Xor(row.A, row.B))).ToBe(LogicGates.Xnor(row.A, row.B));
        }
    }
}
