using System.Linq;
using System.Text;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.WasmTypes;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.WasmTypes.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="WasmModule"/> and WebAssembly types.
/// Exercises spec constants, defensive copies, imports/exports, and module construction
/// without external test framework dependencies.
/// </summary>
public static class WasmTypesTests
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

        suite.Add("wasm-types/has-version", _ =>
        {
            Expect(WasmTypesVersion.VERSION).ToBe("0.1.0");
            return Verdict.Pass;
        });

        suite.Add("wasm-types/exposes-spec-constants", _ =>
        {
            Expect((byte)ValueType.I32).ToBe((byte)0x7F);
            Expect((byte)ValueType.I64).ToBe((byte)0x7E);
            Expect((byte)ValueType.F32).ToBe((byte)0x7D);
            Expect((byte)ValueType.F64).ToBe((byte)0x7C);
            Expect(BlockType.EMPTY).ToBe((byte)0x40);
            Expect(ReferenceType.FUNCREF).ToBe((byte)0x70);
            Expect((byte)ExternalKind.FUNCTION).ToBe((byte)0x00);
            Expect((byte)ExternalKind.GLOBAL).ToBe((byte)0x03);
            return Verdict.Pass;
        });

        suite.Add("wasm-types/make-func-type-copies-params-and-results", _ =>
        {
            var parameters = new[] { ValueType.I32, ValueType.I64 };
            var results = new[] { ValueType.F64 };

            var funcType = WasmTypeFactory.MakeFuncType(parameters, results);

            parameters[0] = ValueType.F32;
            results[0] = ValueType.I32;

            Expect(funcType.Params).ToHaveLength(2);
            Expect(funcType.Params[0]).ToBe(ValueType.I32);
            Expect(funcType.Params[1]).ToBe(ValueType.I64);
            Expect(funcType.Results).ToHaveLength(1);
            Expect(funcType.Results[0]).ToBe(ValueType.F64);
            return Verdict.Pass;
        });

        suite.Add("wasm-types/supports-limits-and-storage-types", _ =>
        {
            var limits = new Limits(1, 8);
            var memory = new MemoryType(limits);
            var table = new TableType(ReferenceType.FUNCREF, new Limits(0, null));
            var globalType = new GlobalType(ValueType.I32, false);

            Expect(memory.Limits.Min).ToBe(1);
            Expect(memory.Limits.Max).ToBe((int?)8);
            Expect(table.ElementType).ToBe(ReferenceType.FUNCREF);
            Expect(table.Limits.Max).ToBeNull();
            Expect(globalType.ValueType).ToBe(ValueType.I32);
            Expect(globalType.Mutable).ToBeFalse();
            return Verdict.Pass;
        });

        suite.Add("wasm-types/supports-typed-imports-and-exports", _ =>
        {
            var functionImport = new Import("env", "add", ExternalKind.FUNCTION, new FunctionImportDescriptor(2));
            var memoryImport = new Import(
                "env",
                "memory",
                ExternalKind.MEMORY,
                new MemoryImportDescriptor(new MemoryType(new Limits(1, null))));
            var export = new Export("main", ExternalKind.FUNCTION, 0);

            Expect(functionImport.ModuleName).ToBe("env");
            Expect(functionImport.Descriptor).ToBeInstanceOf<FunctionImportDescriptor>();
            Expect(memoryImport.Descriptor).ToBeInstanceOf<MemoryImportDescriptor>();
            Expect(export.Name).ToBe("main");
            Expect(export.Index).ToBe(0);
            return Verdict.Pass;
        });

        suite.Add("wasm-types/copies-byte-backed-structures", _ =>
        {
            var initExpr = new byte[] { 0x41, 0x2A, 0x0B };
            var offsetExpr = new byte[] { 0x41, 0x00, 0x0B };
            var data = new byte[] { 0x48, 0x69 };
            var code = new byte[] { 0x20, 0x00, 0x0B };
            var customData = new byte[] { 0x01, 0x02 };

            var global = new Global(new GlobalType(ValueType.I32, false), initExpr);
            var element = new Element(0, offsetExpr, new[] { 0, 1, 2 });
            var segment = new DataSegment(0, offsetExpr, data);
            var body = new FunctionBody(new[] { ValueType.I32, ValueType.I32 }, code);
            var custom = new CustomSection("name", customData);

            initExpr[0] = 0x00;
            offsetExpr[1] = 0x05;
            data[0] = 0x00;
            code[0] = 0x00;
            customData[0] = 0xFF;

            Expect(global.InitExpr).ToEqual(new byte[] { 0x41, 0x2A, 0x0B });
            Expect(element.OffsetExpr).ToEqual(new byte[] { 0x41, 0x00, 0x0B });
            Expect(element.FunctionIndices).ToEqual(new[] { 0, 1, 2 });
            Expect(segment.Data).ToEqual(new byte[] { 0x48, 0x69 });
            Expect(body.Locals).ToHaveLength(2);
            Expect(body.Locals[0]).ToBe(ValueType.I32);
            Expect(body.Locals[1]).ToBe(ValueType.I32);
            Expect(body.Code).ToEqual(new byte[] { 0x20, 0x00, 0x0B });
            Expect(custom.Data).ToEqual(new byte[] { 0x01, 0x02 });
            return Verdict.Pass;
        });

        suite.Add("wasm-types/module-starts-empty-and-can-be-populated", _ =>
        {
            var module = new WasmModule();
            Expect(module.Types).ToHaveLength(0);
            Expect(module.Imports).ToHaveLength(0);
            Expect(module.Functions).ToHaveLength(0);
            Expect(module.Tables).ToHaveLength(0);
            Expect(module.Memories).ToHaveLength(0);
            Expect(module.Globals).ToHaveLength(0);
            Expect(module.Exports).ToHaveLength(0);
            Expect(module.Elements).ToHaveLength(0);
            Expect(module.Code).ToHaveLength(0);
            Expect(module.Data).ToHaveLength(0);
            Expect(module.Customs).ToHaveLength(0);
            Expect(module.Start).ToBeNull();

            var funcType = WasmTypeFactory.MakeFuncType([ValueType.I32], [ValueType.I32]);
            module.Types.Add(funcType);
            module.Functions.Add(0);
            module.Exports.Add(new Export("main", ExternalKind.FUNCTION, 0));
            module.Start = 0;

            Expect(module.Types).ToHaveLength(1);
            Expect(module.Types.Single().Params.Single()).ToBe(ValueType.I32);
            Expect(module.Functions.Single()).ToBe(0);
            Expect(module.Exports.Single().Name).ToBe("main");
            Expect(module.Start).ToBe((int?)0);
            return Verdict.Pass;
        });

        return suite;
    }
}
