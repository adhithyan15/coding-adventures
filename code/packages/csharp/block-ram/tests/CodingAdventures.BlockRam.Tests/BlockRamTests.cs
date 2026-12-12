using System.Text;
using CodingAdventures.BlockRam;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.BlockRam.Tests;

public static class Program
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
        SRAMTests.Register(suite);
        SinglePortRAMTests.Register(suite);
        DualPortRAMTests.Register(suite);
        ConfigurableBRAMTests.Register(suite);
        return suite;
    }
}

public static class SRAMTests
{
    public static void Register(Suite suite)
    {
        suite.Add("sram/cell-holds-reads-and-writes-one-bit", _ => { CellHoldsReadsAndWritesOneBit(); return Verdict.Pass; });
        suite.Add("sram/cell-rejects-non-bits", _ => { CellRejectsNonBits(); return Verdict.Pass; });
        suite.Add("sram/array-stores-independent-rows", _ => { ArrayStoresIndependentRows(); return Verdict.Pass; });
        suite.Add("sram/array-validates-shape-address-and-data", _ => { ArrayValidatesShapeAddressAndData(); return Verdict.Pass; });
    }

    private static void CellHoldsReadsAndWritesOneBit()
    {
        var cell = new SRAMCell();
        Expect(cell.Value).ToBe(0);
        Expect(cell.Read(0)).ToBeNull();
        cell.Write(0, 1);
        Expect(cell.Value).ToBe(0);
        cell.Write(1, 1);
        Expect(cell.Read(1)).ToBe(1);
        cell.Write(1, 0);
        Expect(cell.Value).ToBe(0);
    }

    private static void CellRejectsNonBits()
    {
        var cell = new SRAMCell();
        Expect(() => cell.Read(2)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => cell.Write(1, -1)).ToThrow<ArgumentOutOfRangeException>();
    }

    private static void ArrayStoresIndependentRows()
    {
        var memory = new SRAMArray(3, 4);
        Expect(memory.Shape).ToBe((3, 4));
        memory.Write(0, [1, 0, 1, 0]);
        memory.Write(2, [0, 1, 0, 1]);
        Expect(memory.Read(0)).ToEqual(new[] { 1, 0, 1, 0 });
        Expect(memory.Read(1)).ToEqual(new[] { 0, 0, 0, 0 });
        Expect(memory.Read(2)).ToEqual(new[] { 0, 1, 0, 1 });
    }

    private static void ArrayValidatesShapeAddressAndData()
    {
        Expect(() => new SRAMArray(0, 1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new SRAMArray(1, 0)).ToThrow<ArgumentOutOfRangeException>();
        var memory = new SRAMArray(2, 2);
        Expect(() => memory.Read(2)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => memory.Write(0, [1])).ToThrow<ArgumentException>();
        Expect(() => memory.Write(0, null!)).ToThrow<ArgumentNullException>();
        Expect(() => memory.Write(0, [0, 2])).ToThrow<ArgumentOutOfRangeException>();
    }
}

public static class SinglePortRAMTests
{
    public static void Register(Suite suite)
    {
        suite.Add("single-port-ram/read-first-returns-old-value-and-writes-new-value", _ => { ReadFirstReturnsOldValueAndWritesNewValue(); return Verdict.Pass; });
        suite.Add("single-port-ram/write-first-returns-new-value", _ => { WriteFirstReturnsNewValue(); return Verdict.Pass; });
        suite.Add("single-port-ram/no-change-retains-output-during-write", _ => { NoChangeRetainsOutputDuringWrite(); return Verdict.Pass; });
        suite.Add("single-port-ram/only-rising-edge-performs-operation-and-results-are-copies", _ => { OnlyRisingEdgePerformsOperationAndResultsAreCopies(); return Verdict.Pass; });
        suite.Add("single-port-ram/dump-returns-all-rows", _ => { DumpReturnsAllRows(); return Verdict.Pass; });
        suite.Add("single-port-ram/validates-constructor-and-signals", _ => { ValidatesConstructorAndSignals(); return Verdict.Pass; });
    }

    private static void ReadFirstReturnsOldValueAndWritesNewValue()
    {
        var ram = new SinglePortRAM(4, 4);
        Write(ram, 0, [1, 0, 1, 0]);
        Expect(Write(ram, 0, [0, 1, 0, 1])).ToEqual(new[] { 1, 0, 1, 0 });
        Expect(Read(ram, 0)).ToEqual(new[] { 0, 1, 0, 1 });
        Expect(ram.Depth).ToBe(4);
        Expect(ram.Width).ToBe(4);
    }

    private static void WriteFirstReturnsNewValue()
    {
        var ram = new SinglePortRAM(2, 2, ReadMode.WriteFirst);
        Expect(Write(ram, 0, [1, 1])).ToEqual(new[] { 1, 1 });
    }

    private static void NoChangeRetainsOutputDuringWrite()
    {
        var ram = new SinglePortRAM(2, 2, ReadMode.NoChange);
        Expect(Read(ram, 0)).ToEqual(new[] { 0, 0 });
        Expect(Write(ram, 0, [1, 1])).ToEqual(new[] { 0, 0 });
        Expect(Read(ram, 0)).ToEqual(new[] { 1, 1 });
    }

    private static void OnlyRisingEdgePerformsOperationAndResultsAreCopies()
    {
        var ram = new SinglePortRAM(2, 2, ReadMode.WriteFirst);
        var low = ram.Tick(0, 0, new[] { 1, 0 }, 1);
        Expect(low).ToEqual(new[] { 0, 0 });
        var high = ram.Tick(1, 0, new[] { 1, 0 }, 1);
        high[0] = 0;
        Expect(ram.Tick(1, 0, new[] { 0, 0 }, 0)).ToEqual(new[] { 1, 0 });
        Expect(Read(ram, 0)).ToEqual(new[] { 1, 0 });
    }

    private static void DumpReturnsAllRows()
    {
        var ram = new SinglePortRAM(3, 2);
        Write(ram, 1, [1, 0]);
        var dump = ram.Dump();
        Expect(dump.Length).ToBe(3);
        Expect(dump[0]).ToEqual(new[] { 0, 0 });
        Expect(dump[1]).ToEqual(new[] { 1, 0 });
    }

    private static void ValidatesConstructorAndSignals()
    {
        Expect(() => new SinglePortRAM(0, 1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new SinglePortRAM(1, 0)).ToThrow<ArgumentOutOfRangeException>();
        var ram = new SinglePortRAM(2, 2);
        Expect(() => ram.Tick(2, 0, [0, 0], 0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => ram.Tick(1, 0, [0, 0], 2)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => ram.Tick(1, 2, [0, 0], 0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => ram.Tick(1, 0, [0], 0)).ToThrow<ArgumentException>();
    }

    private static int[] Write(SinglePortRAM ram, int address, int[] data)
    {
        ram.Tick(0, address, data, 1);
        return ram.Tick(1, address, data, 1);
    }

    private static int[] Read(SinglePortRAM ram, int address)
    {
        var zeros = new int[ram.Width];
        ram.Tick(0, address, zeros, 0);
        return ram.Tick(1, address, zeros, 0);
    }
}

public static class DualPortRAMTests
{
    public static void Register(Suite suite)
    {
        suite.Add("dual-port-ram/ports-read-and-write-different-addresses-together", _ => { PortsReadAndWriteDifferentAddressesTogether(); return Verdict.Pass; });
        suite.Add("dual-port-ram/collision-reports-address-without-writing", _ => { CollisionReportsAddressWithoutWriting(); return Verdict.Pass; });
        suite.Add("dual-port-ram/per-port-read-modes-are-independent", _ => { PerPortReadModesAreIndependent(); return Verdict.Pass; });
        suite.Add("dual-port-ram/read-first-port-returns-old-data", _ => { ReadFirstPortReturnsOldData(); return Verdict.Pass; });
        suite.Add("dual-port-ram/validates-constructor-and-port-inputs", _ => { ValidatesConstructorAndPortInputs(); return Verdict.Pass; });
    }

    private static void PortsReadAndWriteDifferentAddressesTogether()
    {
        var ram = new DualPortRAM(4, 4);
        ram.Tick(0, 0, new[] { 1, 0, 0, 0 }, 1, 1, new[] { 0, 1, 0, 0 }, 1);
        ram.Tick(1, 0, new[] { 1, 0, 0, 0 }, 1, 1, new[] { 0, 1, 0, 0 }, 1);
        ram.Tick(0, 0, new int[4], 0, 1, new int[4], 0);
        var result = ram.Tick(1, 0, new int[4], 0, 1, new int[4], 0);
        Expect(result.DataOutA).ToEqual(new[] { 1, 0, 0, 0 });
        Expect(result.DataOutB).ToEqual(new[] { 0, 1, 0, 0 });
        Expect(ram.Depth).ToBe(4);
        Expect(ram.Width).ToBe(4);
    }

    private static void CollisionReportsAddressWithoutWriting()
    {
        var ram = new DualPortRAM(2, 2);
        ram.Tick(0, 0, new[] { 1, 0 }, 1, 0, new[] { 0, 1 }, 1);
        var error = ExpectThrows<WriteCollisionException>(() =>
            ram.Tick(1, 0, new[] { 1, 0 }, 1, 0, new[] { 0, 1 }, 1));
        Expect(error.Address).ToBe(0);
        Expect(error.Message).ToContain("address 0");
    }

    private static void PerPortReadModesAreIndependent()
    {
        var ram = new DualPortRAM(4, 2, ReadMode.NoChange, ReadMode.WriteFirst);
        ram.Tick(0, 0, new[] { 1, 1 }, 1, 1, new[] { 1, 0 }, 1);
        var result = ram.Tick(1, 0, new[] { 1, 1 }, 1, 1, new[] { 1, 0 }, 1);
        Expect(result.DataOutA).ToEqual(new[] { 0, 0 });
        Expect(result.DataOutB).ToEqual(new[] { 1, 0 });

        ram.Tick(0, 0, new[] { 0, 0 }, 0, 1, new[] { 0, 1 }, 1);
        result = ram.Tick(1, 0, new[] { 0, 0 }, 0, 1, new[] { 0, 1 }, 1);
        Expect(result.DataOutA).ToEqual(new[] { 1, 1 });
        Expect(result.DataOutB).ToEqual(new[] { 0, 1 });
    }

    private static void ReadFirstPortReturnsOldData()
    {
        var ram = new DualPortRAM(2, 2);
        ram.Tick(0, 0, new[] { 1, 1 }, 1, 1, new int[2], 0);
        ram.Tick(1, 0, new[] { 1, 1 }, 1, 1, new int[2], 0);
        ram.Tick(0, 0, new[] { 0, 0 }, 1, 1, new int[2], 0);
        var result = ram.Tick(1, 0, new[] { 0, 0 }, 1, 1, new int[2], 0);
        Expect(result.DataOutA).ToEqual(new[] { 1, 1 });
    }

    private static void ValidatesConstructorAndPortInputs()
    {
        Expect(() => new DualPortRAM(0, 1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new DualPortRAM(1, 0)).ToThrow<ArgumentOutOfRangeException>();
        var ram = new DualPortRAM(2, 2);
        Expect(() => ram.Tick(2, 0, [0, 0], 0, 0, [0, 0], 0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => ram.Tick(1, 0, [0, 0], 2, 0, [0, 0], 0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => ram.Tick(1, 0, [0, 0], 0, 0, [0, 0], -1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => ram.Tick(1, -1, [0, 0], 0, 0, [0, 0], 0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => ram.Tick(1, 0, [0, 0], 0, 2, [0, 0], 0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => ram.Tick(1, 0, [0], 0, 0, [0, 0], 0)).ToThrow<ArgumentException>();
        Expect(() => ram.Tick(1, 0, [0, 0], 0, 0, [0], 0)).ToThrow<ArgumentException>();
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
}

public static class ConfigurableBRAMTests
{
    public static void Register(Suite suite)
    {
        suite.Add("configurable-bram/defaults-to-an-eighteen-kilobit-eight-wide-block", _ => { DefaultsToAnEighteenKilobitEightWideBlock(); return Verdict.Pass; });
        suite.Add("configurable-bram/ports-share-storage", _ => { PortsShareStorage(); return Verdict.Pass; });
        suite.Add("configurable-bram/reconfigure-changes-shape-and-clears-storage", _ => { ReconfigureChangesShapeAndClearsStorage(); return Verdict.Pass; });
        suite.Add("configurable-bram/validates-configurations", _ => { ValidatesConfigurations(); return Verdict.Pass; });
    }

    private static void DefaultsToAnEighteenKilobitEightWideBlock()
    {
        var bram = new ConfigurableBRAM();
        Expect(bram.TotalBits).ToBe(18_432);
        Expect(bram.Width).ToBe(8);
        Expect(bram.Depth).ToBe(2_304);
    }

    private static void PortsShareStorage()
    {
        var bram = new ConfigurableBRAM(64, 4);
        bram.TickA(0, 3, new[] { 1, 0, 1, 1 }, 1);
        bram.TickA(1, 3, new[] { 1, 0, 1, 1 }, 1);
        bram.TickB(0, 3, new int[4], 0);
        Expect(bram.TickB(1, 3, new int[4], 0)).ToEqual(new[] { 1, 0, 1, 1 });
    }

    private static void ReconfigureChangesShapeAndClearsStorage()
    {
        var bram = new ConfigurableBRAM(64, 4);
        bram.TickB(0, 0, new[] { 1, 1, 1, 1 }, 1);
        bram.TickB(1, 0, new[] { 1, 1, 1, 1 }, 1);
        bram.Reconfigure(8);
        Expect(bram.Width).ToBe(8);
        Expect(bram.Depth).ToBe(8);
        bram.TickA(0, 0, new int[8], 0);
        Expect(bram.TickA(1, 0, new int[8], 0)).ToEqual(new int[8]);
    }

    private static void ValidatesConfigurations()
    {
        Expect(() => new ConfigurableBRAM(0, 1)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new ConfigurableBRAM(8, 0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => new ConfigurableBRAM(8, 3)).ToThrow<ArgumentException>();
        var bram = new ConfigurableBRAM(8, 2);
        Expect(() => bram.Reconfigure(0)).ToThrow<ArgumentOutOfRangeException>();
        Expect(() => bram.Reconfigure(3)).ToThrow<ArgumentException>();
    }
}
