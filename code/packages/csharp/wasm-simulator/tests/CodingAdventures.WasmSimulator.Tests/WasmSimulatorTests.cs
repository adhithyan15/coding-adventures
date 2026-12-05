using System.Text;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.WasmSimulator;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.WasmSimulator.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="WasmSimulator"/>.
/// Exercises instruction encoding, decoding, and stack-machine execution
/// without external test framework dependencies.
/// </summary>
public static class WasmSimulatorTests
{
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

        suite.Add("wasm-simulator/has-version", _ =>
        {
            Expect(WasmSimulatorVersion.VERSION).ToBe("0.1.0");
            return Verdict.Pass;
        });

        suite.Add("wasm-simulator/encoding-helpers-produce-expected-bytes", _ =>
        {
            Expect(WasmSimulator.EncodeI32Add()).ToEqual(new byte[] { 0x6A });
            Expect(WasmSimulator.EncodeLocalSet(2)).ToEqual(new byte[] { 0x21, 0x02 });
            return Verdict.Pass;
        });

        suite.Add("wasm-simulator/decoder-reads-i32-const", _ =>
        {
            var decoder = new WasmDecoder();
            var instruction = decoder.Decode(WasmSimulator.EncodeI32Const(42), 0);
            Expect(instruction.Mnemonic).ToBe("i32.const");
            Expect(instruction.Operand).ToBe(42);
            Expect(instruction.Size).ToBe(5);
            return Verdict.Pass;
        });

        suite.Add("wasm-simulator/simulator-runs-simple-program", _ =>
        {
            var simulator = new WasmSimulator(4);
            var program = WasmSimulator.AssembleWasm(
            [
                WasmSimulator.EncodeI32Const(1),
                WasmSimulator.EncodeI32Const(2),
                WasmSimulator.EncodeI32Add(),
                WasmSimulator.EncodeLocalSet(0),
                WasmSimulator.EncodeEnd(),
            ]);

            var traces = simulator.Run(program);
            Expect(traces).ToHaveLength(5);
            Expect(simulator.Locals[0]).ToBe(3);
            Expect(simulator.Halted).ToBeTrue();
            return Verdict.Pass;
        });

        return suite;
    }
}
