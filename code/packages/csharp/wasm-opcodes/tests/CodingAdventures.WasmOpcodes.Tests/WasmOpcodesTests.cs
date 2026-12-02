using System.Linq;
using System.Text;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.WasmOpcodes;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.WasmOpcodes.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="WasmOpcodes"/>.
/// Exercises opcode table completeness, lookups, stack effects, and uniqueness
/// without external test framework dependencies.
/// </summary>
public static class WasmOpcodesTests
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

        suite.Add("wasm-opcodes/has-version", _ =>
        {
            Expect(WasmOpcodesVersion.VERSION).ToBe("0.1.0");
            return Verdict.Pass;
        });

        suite.Add("wasm-opcodes/includes-complete-opcode-table", _ =>
        {
            Expect(WasmOpcodes.OPCODES.Count).ToBeGreaterThanOrEqual(172);
            Expect(WasmOpcodes.OPCODES_BY_NAME.Count).ToBe(WasmOpcodes.OPCODES.Count);
            return Verdict.Pass;
        });

        suite.Add("wasm-opcodes/supports-lookup-by-opcode", _ =>
        {
            var info = WasmOpcodes.GetOpcode(0x6A);
            Expect(info).ToNotBeNull();
            Expect(info!.Name).ToBe("i32.add");
            Expect(info.Opcode).ToBe((byte)0x6A);
            Expect(info.Category).ToBe("numeric_i32");
            Expect(WasmOpcodes.GetOpcode(0xFF)).ToBeNull();
            Expect(WasmOpcodes.GetOpcode(0x06)).ToBeNull();
            return Verdict.Pass;
        });

        suite.Add("wasm-opcodes/supports-lookup-by-name", _ =>
        {
            var info = WasmOpcodes.GetOpcodeByName("call_indirect");
            Expect(info).ToNotBeNull();
            Expect(info!.Opcode).ToBe((byte)0x11);
            Expect(info.Immediates).ToEqual(new[] { "typeidx", "tableidx" });
            Expect(WasmOpcodes.GetOpcodeByName("i32.foo")).ToBeNull();
            return Verdict.Pass;
        });

        suite.Add("wasm-opcodes/preserves-stack-effects", _ =>
        {
            var add = WasmOpcodes.GetOpcodeByName("i32.add")!;
            var i32Const = WasmOpcodes.GetOpcodeByName("i32.const")!;
            var select = WasmOpcodes.GetOpcodeByName("select")!;
            var drop = WasmOpcodes.GetOpcodeByName("drop")!;

            Expect((add.StackPop, add.StackPush)).ToBe((2, 1));
            Expect((i32Const.StackPop, i32Const.StackPush)).ToBe((0, 1));
            Expect((select.StackPop, select.StackPush)).ToBe((3, 1));
            Expect((drop.StackPop, drop.StackPush)).ToBe((1, 0));
            return Verdict.Pass;
        });

        suite.Add("wasm-opcodes/preserves-immediates-and-categories", _ =>
        {
            Expect(WasmOpcodes.GetOpcodeByName("i32.load")!.Immediates).ToEqual(new[] { "memarg" });
            Expect(WasmOpcodes.GetOpcodeByName("call")!.Immediates).ToEqual(new[] { "funcidx" });
            Expect(WasmOpcodes.GetOpcodeByName("block")!.Immediates).ToEqual(new[] { "blocktype" });
            Expect(WasmOpcodes.GetOpcodeByName("i64.add")!.Category).ToBe("numeric_i64");
            Expect(WasmOpcodes.GetOpcodeByName("f32.sqrt")!.Category).ToBe("numeric_f32");
            Expect(WasmOpcodes.GetOpcode(0xBF)!.Category).ToBe("conversion");
            return Verdict.Pass;
        });

        suite.Add("wasm-opcodes/keeps-names-and-bytes-unique", _ =>
        {
            Expect(WasmOpcodes.OPCODES.Keys.Distinct().Count()).ToBe(WasmOpcodes.OPCODES.Count);
            Expect(WasmOpcodes.OPCODES_BY_NAME.Keys.Distinct().Count()).ToBe(WasmOpcodes.OPCODES_BY_NAME.Count);
            return Verdict.Pass;
        });

        return suite;
    }
}
