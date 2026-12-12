using System.Text;
using System.Text.Json;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.StarlarkCompiler.CSharp.Tests;

public static class StarlarkCompilerTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
        }

        Suite suite = new();
        Register(suite, "stp01-cases-json-conformance", STP01_CasesJson_Conformance_Verification);
        Register(suite, "independent-literal-opcodes-and-operators", IndependentLiteralVerification_OpcodesAndOperators);
        Register(suite, "op-category-metadata-and-extensions", OpCategory_MetadataAndExtensions);
        Register(suite, "boundary-and-lookup-failures", BoundaryAndLookupFailures);
        Register(suite, "fresh-map-ownership-guarantee", FreshMapOwnershipGuarantee);
        Register(suite, "standing-rule-20-diagnostic-catalog-and-exceptions", StandingRule20_DiagnosticCatalogAndExceptions);
        Register(suite, "transport-and-schema-corruption-rejections", TransportAndSchemaCorruptionRejections);
        Register(suite, "security-showcase-5-class-resilience", SecurityShowcase_5ClassResilience);
        Register(suite, "deterministic-200-case-prng-property-test", Deterministic_200Case_PRNG_PropertyTest);
        Register(suite, "adversarial-10000-iteration-mutation-fuzz-loop", Adversarial_10000Iteration_MutationFuzzLoop);
        return RunMain.Run(suite, args);
    }

    private static void Register(Suite suite, string id, Action body) =>
        suite.Add(id, _ =>
        {
            try
            {
                body();
                return Verdict.Pass;
            }
            catch (AssertionFailedException ex)
            {
                return Verdict.Fail(ex.FailureId, ex.Message);
            }
        });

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
        catch (Exception ex)
        {
            throw new AssertionFailedException(
                $"expected exception {typeof(TException).Name}, got {ex.GetType().Name}",
                failureId: L0FailureIds.WrongError);
        }

        throw new AssertionFailedException(
            $"expected exception {typeof(TException).Name}, none thrown",
            failureId: L0FailureIds.NoError);
    }

    private static readonly (int Byte, string Symbol, string Category)[] IndependentOpcodes =
    [
        (0x01, "LoadConst", "stack"),
        (0x02, "Pop", "stack"),
        (0x03, "Dup", "stack"),
        (0x04, "LoadNone", "stack"),
        (0x05, "LoadTrue", "stack"),
        (0x06, "LoadFalse", "stack"),

        (0x10, "StoreName", "variable"),
        (0x11, "LoadName", "variable"),
        (0x12, "StoreLocal", "variable"),
        (0x13, "LoadLocal", "variable"),
        (0x14, "StoreClosure", "variable"),
        (0x15, "LoadClosure", "variable"),

        (0x20, "Add", "arithmetic"),
        (0x21, "Sub", "arithmetic"),
        (0x22, "Mul", "arithmetic"),
        (0x23, "Div", "arithmetic"),
        (0x24, "FloorDiv", "arithmetic"),
        (0x25, "Mod", "arithmetic"),
        (0x26, "Power", "arithmetic"),
        (0x27, "Negate", "arithmetic"),
        (0x28, "BitAnd", "arithmetic"),
        (0x29, "BitOr", "arithmetic"),
        (0x2A, "BitXor", "arithmetic"),
        (0x2B, "BitNot", "arithmetic"),
        (0x2C, "LShift", "arithmetic"),
        (0x2D, "RShift", "arithmetic"),

        (0x30, "CmpEq", "comparison"),
        (0x31, "CmpNe", "comparison"),
        (0x32, "CmpLt", "comparison"),
        (0x33, "CmpGt", "comparison"),
        (0x34, "CmpLe", "comparison"),
        (0x35, "CmpGe", "comparison"),
        (0x36, "CmpIn", "comparison"),
        (0x37, "CmpNotIn", "comparison"),
        (0x38, "Not", "comparison"),

        (0x40, "Jump", "control_flow"),
        (0x41, "JumpIfFalse", "control_flow"),
        (0x42, "JumpIfTrue", "control_flow"),
        (0x43, "JumpIfFalseOrPop", "control_flow"),
        (0x44, "JumpIfTrueOrPop", "control_flow"),

        (0x50, "MakeFunction", "function"),
        (0x51, "CallFunction", "function"),
        (0x52, "CallFunctionKw", "function"),
        (0x53, "Return", "function"),

        (0x60, "BuildList", "collection"),
        (0x61, "BuildDict", "collection"),
        (0x62, "BuildTuple", "collection"),
        (0x63, "ListAppend", "collection"),
        (0x64, "DictSet", "collection"),

        (0x70, "LoadSubscript", "subscript_attribute"),
        (0x71, "StoreSubscript", "subscript_attribute"),
        (0x72, "LoadAttr", "subscript_attribute"),
        (0x73, "StoreAttr", "subscript_attribute"),
        (0x74, "LoadSlice", "subscript_attribute"),

        (0x80, "GetIter", "iteration"),
        (0x81, "ForIter", "iteration"),
        (0x82, "UnpackSequence", "iteration"),

        (0x90, "LoadModule", "module"),
        (0x91, "ImportFrom", "module"),

        (0xA0, "Print", "io"),

        (0xFF, "Halt", "vm_control"),
    ];

    private static readonly (string Group, string Op, string ExpectedSymbol)[] IndependentOperators =
    [
        // Binary (12)
        ("binary", "+", "Add"),
        ("binary", "-", "Sub"),
        ("binary", "*", "Mul"),
        ("binary", "/", "Div"),
        ("binary", "//", "FloorDiv"),
        ("binary", "%", "Mod"),
        ("binary", "**", "Power"),
        ("binary", "&", "BitAnd"),
        ("binary", "|", "BitOr"),
        ("binary", "^", "BitXor"),
        ("binary", "<<", "LShift"),
        ("binary", ">>", "RShift"),

        // Comparison (8)
        ("compare", "==", "CmpEq"),
        ("compare", "!=", "CmpNe"),
        ("compare", "<", "CmpLt"),
        ("compare", ">", "CmpGt"),
        ("compare", "<=", "CmpLe"),
        ("compare", ">=", "CmpGe"),
        ("compare", "in", "CmpIn"),
        ("compare", "not in", "CmpNotIn"),

        // Augmented Assignment (12)
        ("augmented_assign", "+=", "Add"),
        ("augmented_assign", "-=", "Sub"),
        ("augmented_assign", "*=", "Mul"),
        ("augmented_assign", "/=", "Div"),
        ("augmented_assign", "//=", "FloorDiv"),
        ("augmented_assign", "%=", "Mod"),
        ("augmented_assign", "**=", "Power"),
        ("augmented_assign", "&=", "BitAnd"),
        ("augmented_assign", "|=", "BitOr"),
        ("augmented_assign", "^=", "BitXor"),
        ("augmented_assign", "<<=", "LShift"),
        ("augmented_assign", ">>=", "RShift"),

        // Unary (2)
        ("unary", "-", "Negate"),
        ("unary", "~", "BitNot"),
    ];

    private static string LocateFixture(string relativePath)
    {
        var current = AppContext.BaseDirectory.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        for (var i = 0; i < 16; i++)
        {
            var candidate = Path.Combine(current, relativePath);
            if (File.Exists(candidate))
            {
                return candidate;
            }
            var parent = Directory.GetParent(current);
            if (parent == null) break;
            current = parent.FullName;
        }
        throw new FileNotFoundException($"Cannot locate fixture: {relativePath}");
    }

    private static void STP01_CasesJson_Conformance_Verification()
    {
        var fixturePath = LocateFixture("code/specs/fixtures/starlark-opcode-provider-v1/cases.json");
        var rawBytes = File.ReadAllBytes(fixturePath);
        Expect(rawBytes.Length <= StarlarkCompilerConstants.MaxCorpusBytes).ToBeTrue();

        // Validate via provider
        StarlarkOpcodes.ValidateCorpusBytes(rawBytes);

        using var doc = JsonDocument.Parse(rawBytes);
        var root = doc.RootElement;

        // Opcodes array verification
        var opcodes = root.GetProperty("opcodes");
        Expect(opcodes.GetArrayLength()).ToBe(61);
        foreach (var item in opcodes.EnumerateArray())
        {
            var symbol = item.GetProperty("symbol").GetString()!;
            var b = item.GetProperty("byte").GetInt32();
            var category = item.GetProperty("category").GetString()!;

            var op = StarlarkOpcodes.OpFromSymbol(symbol);
            Expect(op).ToNotBeNull();
            Expect((int)StarlarkOpcodes.OpByte(op!.Value)).ToBe(b);
            Expect(StarlarkOpcodes.OpSymbol(op.Value)).ToBe(symbol);
            Expect(StarlarkOpcodes.OpCategoryOf(op.Value).Id()).ToBe(category);

            var opFromByte = StarlarkOpcodes.OpFromByte(b);
            Expect(opFromByte).ToBe(op);
        }

        // Decode table verification (256 entries)
        var decode = root.GetProperty("decode");
        Expect(decode.GetArrayLength()).ToBe(256);
        var decodeIdx = 0;
        var nonNullCount = 0;
        foreach (var item in decode.EnumerateArray())
        {
            var opFromByte = StarlarkOpcodes.OpFromByte(decodeIdx);
            var symbolProp = item.GetProperty("symbol");
            if (symbolProp.ValueKind == JsonValueKind.Null)
            {
                Expect(opFromByte).ToBeNull();
            }
            else
            {
                nonNullCount++;
                var symbol = symbolProp.GetString();
                Expect(symbol).ToNotBeNull();
                Expect(opFromByte).ToNotBeNull();
                Expect(StarlarkOpcodes.OpSymbol(opFromByte!.Value)).ToBe(symbol!);
            }
            decodeIdx++;
        }
        Expect(nonNullCount).ToBe(61);
        Expect(256 - nonNullCount).ToBe(195);

        // Operators map verification
        var operators = root.GetProperty("operators");
        var binMap = StarlarkOpcodes.BinaryOpMap();
        var cmpMap = StarlarkOpcodes.CompareOpMap();
        var augMap = StarlarkOpcodes.AugmentedAssignMap();
        var unMap = StarlarkOpcodes.UnaryOpMap();

        foreach (var item in operators.GetProperty("binary").EnumerateArray())
        {
            var opStr = item.GetProperty("operator").GetString()!;
            var sym = item.GetProperty("symbol").GetString()!;
            Expect(binMap.ContainsKey(opStr)).ToBeTrue();
            Expect(StarlarkOpcodes.OpSymbol(binMap[opStr])).ToBe(sym);
            Expect(StarlarkOpcodes.OpSymbol(StarlarkOpcodes.BinaryOpcode(opStr)!.Value)).ToBe(sym);
        }

        foreach (var item in operators.GetProperty("compare").EnumerateArray())
        {
            var opStr = item.GetProperty("operator").GetString()!;
            var sym = item.GetProperty("symbol").GetString()!;
            Expect(cmpMap.ContainsKey(opStr)).ToBeTrue();
            Expect(StarlarkOpcodes.OpSymbol(cmpMap[opStr])).ToBe(sym);
            Expect(StarlarkOpcodes.OpSymbol(StarlarkOpcodes.CompareOpcode(opStr)!.Value)).ToBe(sym);
        }

        foreach (var item in operators.GetProperty("augmented_assign").EnumerateArray())
        {
            var opStr = item.GetProperty("operator").GetString()!;
            var sym = item.GetProperty("symbol").GetString()!;
            Expect(augMap.ContainsKey(opStr)).ToBeTrue();
            Expect(StarlarkOpcodes.OpSymbol(augMap[opStr])).ToBe(sym);
            Expect(StarlarkOpcodes.OpSymbol(StarlarkOpcodes.AugmentedAssignOpcode(opStr)!.Value)).ToBe(sym);
        }

        foreach (var item in operators.GetProperty("unary").EnumerateArray())
        {
            var opStr = item.GetProperty("operator").GetString()!;
            var sym = item.GetProperty("symbol").GetString()!;
            Expect(unMap.ContainsKey(opStr)).ToBeTrue();
            Expect(StarlarkOpcodes.OpSymbol(unMap[opStr])).ToBe(sym);
            Expect(StarlarkOpcodes.OpSymbol(StarlarkOpcodes.UnaryOpcode(opStr)!.Value)).ToBe(sym);
        }

        // Unknown lookups verification
        var unknownLookups = root.GetProperty("unknown_lookups");
        foreach (var item in unknownLookups.EnumerateArray())
        {
            var group = item.GetProperty("group").GetString()!;
            var opStr = item.GetProperty("operator").GetString()!;
            Op? result = group switch
            {
                "binary" => StarlarkOpcodes.BinaryOpcode(opStr),
                "compare" => StarlarkOpcodes.CompareOpcode(opStr),
                "augmented_assign" => StarlarkOpcodes.AugmentedAssignOpcode(opStr),
                "unary" => StarlarkOpcodes.UnaryOpcode(opStr),
                _ => throw new InvalidOperationException("unknown group"),
            };
            Expect(result).ToBeNull();
        }
    }

    private static void IndependentLiteralVerification_OpcodesAndOperators()
    {
        Expect(IndependentOpcodes.Length).ToBe(61);
        foreach (var (b, sym, cat) in IndependentOpcodes)
        {
            var op = StarlarkOpcodes.OpFromByte(b);
            Expect(op).ToNotBeNull();
            Expect(StarlarkOpcodes.OpSymbol(op!.Value)).ToBe(sym);
            Expect(StarlarkOpcodes.OpCategoryOf(op.Value).Id()).ToBe(cat);

            var opFromSym = StarlarkOpcodes.OpFromSymbol(sym);
            Expect(opFromSym).ToBe(op);
        }

        Expect(IndependentOperators.Length).ToBe(34);
        foreach (var (group, opStr, expectedSym) in IndependentOperators)
        {
            Op? op = group switch
            {
                "binary" => StarlarkOpcodes.BinaryOpcode(opStr),
                "compare" => StarlarkOpcodes.CompareOpcode(opStr),
                "augmented_assign" => StarlarkOpcodes.AugmentedAssignOpcode(opStr),
                "unary" => StarlarkOpcodes.UnaryOpcode(opStr),
                _ => null,
            };
            Expect(op).ToNotBeNull();
            Expect(StarlarkOpcodes.OpSymbol(op!.Value)).ToBe(expectedSym);
        }
    }

    private static void OpCategory_MetadataAndExtensions()
    {
        var allCats = Enum.GetValues<OpCategory>();
        Expect(allCats.Length).ToBe(12);
        foreach (var cat in allCats)
        {
            Expect(string.IsNullOrEmpty(cat.Id())).ToBeFalse();
            Expect(string.IsNullOrEmpty(cat.CamelName())).ToBeFalse();
            Expect(cat.Nibble() <= 0xF).ToBeTrue();
        }

        Expect(OpCategory.Stack.Id()).ToBe("stack");
        Expect(OpCategory.ControlFlow.Id()).ToBe("control_flow");
        Expect(OpCategory.ControlFlow.CamelName()).ToBe("controlFlow");
        Expect(OpCategory.SubscriptAttribute.CamelName()).ToBe("subscriptAttribute");
        Expect(OpCategory.VmControl.CamelName()).ToBe("vmControl");
        Expect((int)OpCategory.Stack.Nibble()).ToBe(0x0);
        Expect((int)OpCategory.VmControl.Nibble()).ToBe(0xF);

        var invalidCat = (OpCategory)999;
        Expect(() => invalidCat.Id()).ToThrow<StarlarkCompilerException>();
        Expect(() => invalidCat.CamelName()).ToThrow<StarlarkCompilerException>();
    }

    private static void BoundaryAndLookupFailures()
    {
        Expect(StarlarkOpcodes.OpFromByte(-1)).ToBeNull();
        Expect(StarlarkOpcodes.OpFromByte(256)).ToBeNull();
        Expect(StarlarkOpcodes.OpFromByte(1000)).ToBeNull();
        Expect(StarlarkOpcodes.OpFromByte(0x00)).ToBeNull(); // Unassigned hole 0x00
        Expect(StarlarkOpcodes.OpFromByte(0x07)).ToBeNull(); // Unassigned hole 0x07
        Expect(StarlarkOpcodes.OpFromByte(0xFE)).ToBeNull(); // Unassigned hole 0xFE

        Expect(StarlarkOpcodes.OpCategoryFromByte(-1)).ToBeNull();
        Expect(StarlarkOpcodes.OpCategoryFromByte(256)).ToBeNull();
        Expect(StarlarkOpcodes.OpCategoryFromByte(0x00)).ToBeNull();
        Expect(StarlarkOpcodes.OpCategoryFromByte(0x01)).ToBe(OpCategory.Stack);

        Expect(StarlarkOpcodes.OpFromSymbol(null)).ToBeNull();
        Expect(StarlarkOpcodes.OpFromSymbol("")).ToBeNull();
        Expect(StarlarkOpcodes.OpFromSymbol("UnknownOpcode")).ToBeNull();
        Expect(StarlarkOpcodes.OpFromSymbol("loadconst")).ToBeNull(); // Case-sensitive

        Expect(StarlarkOpcodes.BinaryOpcode(null)).ToBeNull();
        Expect(StarlarkOpcodes.BinaryOpcode("invalid")).ToBeNull();
        Expect(StarlarkOpcodes.CompareOpcode(null)).ToBeNull();
        Expect(StarlarkOpcodes.CompareOpcode("invalid")).ToBeNull();
        Expect(StarlarkOpcodes.AugmentedAssignOpcode(null)).ToBeNull();
        Expect(StarlarkOpcodes.AugmentedAssignOpcode("invalid")).ToBeNull();
        Expect(StarlarkOpcodes.UnaryOpcode(null)).ToBeNull();
        Expect(StarlarkOpcodes.UnaryOpcode("invalid")).ToBeNull();
    }

    private static void FreshMapOwnershipGuarantee()
    {
        var map1 = StarlarkOpcodes.BinaryOpMap();
        var map2 = StarlarkOpcodes.BinaryOpMap();
        Expect(ReferenceEquals(map1, map2)).ToBeFalse();
        map1["+"] = Op.Halt;
        Expect(map2["+"]).ToBe(Op.Add);
        Expect(StarlarkOpcodes.BinaryOpcode("+")).ToBe(Op.Add);

        var cmp1 = StarlarkOpcodes.CompareOpMap();
        var cmp2 = StarlarkOpcodes.CompareOpMap();
        Expect(ReferenceEquals(cmp1, cmp2)).ToBeFalse();
        cmp1["=="] = Op.Halt;
        Expect(cmp2["=="]).ToBe(Op.CmpEq);

        var aug1 = StarlarkOpcodes.AugmentedAssignMap();
        var aug2 = StarlarkOpcodes.AugmentedAssignMap();
        Expect(ReferenceEquals(aug1, aug2)).ToBeFalse();
        aug1["+="] = Op.Halt;
        Expect(aug2["+="]).ToBe(Op.Add);

        var un1 = StarlarkOpcodes.UnaryOpMap();
        var un2 = StarlarkOpcodes.UnaryOpMap();
        Expect(ReferenceEquals(un1, un2)).ToBeFalse();
        un1["-"] = Op.Halt;
        Expect(un2["-"]).ToBe(Op.Negate);

        var ops1 = StarlarkOpcodes.AllOps();
        var ops2 = StarlarkOpcodes.AllOps();
        Expect(ReferenceEquals(ops1, ops2)).ToBeFalse();
        Expect(ops1.Count).ToBe(61);
    }

    private static void StandingRule20_DiagnosticCatalogAndExceptions()
    {
        var exInvalidByte = StarlarkCompilerException.InvalidByte();
        Expect(exInvalidByte.ErrorId).ToBe(StarlarkCompilerConstants.ErrorIdInvalidByte);
        Expect(exInvalidByte.Code).ToBe(StarlarkCompilerErrorCode.InvalidByte);
        Expect(exInvalidByte.Message).Not.ToContain("0x");

        var exUnknownOpcode = StarlarkCompilerException.UnknownOpcode();
        Expect(exUnknownOpcode.ErrorId).ToBe(StarlarkCompilerConstants.ErrorIdUnknownOpcode);
        Expect(exUnknownOpcode.Code).ToBe(StarlarkCompilerErrorCode.UnknownOpcode);

        var exUnknownOperator = StarlarkCompilerException.UnknownOperator();
        Expect(exUnknownOperator.ErrorId).ToBe(StarlarkCompilerConstants.ErrorIdUnknownOperator);
        Expect(exUnknownOperator.Code).ToBe(StarlarkCompilerErrorCode.UnknownOperator);

        var exByteLimit = StarlarkCompilerException.CorpusByteLimitExceeded();
        Expect(exByteLimit.ErrorId).ToBe(StarlarkCompilerConstants.ErrorIdInvalidCorpus);
        Expect(exByteLimit.Code).ToBe(StarlarkCompilerErrorCode.CorpusByteLimitExceeded);

        var exTransport = StarlarkCompilerException.CorpusMalformedTransport();
        Expect(exTransport.ErrorId).ToBe(StarlarkCompilerConstants.ErrorIdInvalidCorpus);
        Expect(exTransport.Code).ToBe(StarlarkCompilerErrorCode.CorpusMalformedTransport);

        var exSchema = StarlarkCompilerException.CorpusSchemaViolation();
        Expect(exSchema.ErrorId).ToBe(StarlarkCompilerConstants.ErrorIdInvalidCorpus);
        Expect(exSchema.Code).ToBe(StarlarkCompilerErrorCode.CorpusSchemaViolation);
    }

    private static void TransportAndSchemaCorruptionRejections()
    {
        // Null payload rejection
        var exNull = ExpectThrows<StarlarkCompilerException>(() => StarlarkOpcodes.ValidateCorpusBytes(null!));
        Expect(exNull.Code).ToBe(StarlarkCompilerErrorCode.CorpusMalformedTransport);

        // Byte limit exceeded
        var oversized = new byte[StarlarkCompilerConstants.MaxCorpusBytes + 1];
        var ex1 = ExpectThrows<StarlarkCompilerException>(() => StarlarkOpcodes.ValidateCorpusBytes(oversized));
        Expect(ex1.Code).ToBe(StarlarkCompilerErrorCode.CorpusByteLimitExceeded);

        // BOM rejection
        var bomBytes = new byte[] { 0xEF, 0xBB, 0xBF, (byte)'{', (byte)'}' };
        var ex2 = ExpectThrows<StarlarkCompilerException>(() => StarlarkOpcodes.ValidateCorpusBytes(bomBytes));
        Expect(ex2.Code).ToBe(StarlarkCompilerErrorCode.CorpusMalformedTransport);

        // Invalid UTF-8
        var invalidUtf8 = new byte[] { (byte)'{', 0xFF, (byte)'}' };
        var ex3 = ExpectThrows<StarlarkCompilerException>(() => StarlarkOpcodes.ValidateCorpusBytes(invalidUtf8));
        Expect(ex3.Code).ToBe(StarlarkCompilerErrorCode.CorpusMalformedTransport);

        // Lone high surrogate byte sequence (CESU-8 / invalid UTF-8)
        var highSurrogateBytes = new byte[] { (byte)'{', 0xED, 0xA0, 0x80, (byte)'}' };
        var exSurrogate = ExpectThrows<StarlarkCompilerException>(() => StarlarkOpcodes.ValidateCorpusBytes(highSurrogateBytes));
        Expect(exSurrogate.Code).ToBe(StarlarkCompilerErrorCode.CorpusMalformedTransport);

        // Malformed JSON syntax
        var malformedJson = Encoding.UTF8.GetBytes("{broken");
        var exMalformed = ExpectThrows<StarlarkCompilerException>(() => StarlarkOpcodes.ValidateCorpusBytes(malformedJson));
        Expect(exMalformed.Code).ToBe(StarlarkCompilerErrorCode.CorpusMalformedTransport);

        // Schema violations
        var notAnObject = Encoding.UTF8.GetBytes("[1, 2, 3]");
        Expect(() => StarlarkOpcodes.ValidateCorpusBytes(notAnObject)).ToThrow<StarlarkCompilerException>();

        var wrongVersion = Encoding.UTF8.GetBytes("{\"schema_version\": 99, \"profile\": \"standalone-provider-v1\", \"opcodes\": [], \"decode\": []}");
        Expect(() => StarlarkOpcodes.ValidateCorpusBytes(wrongVersion)).ToThrow<StarlarkCompilerException>();

        var wrongVersionType = Encoding.UTF8.GetBytes("{\"schema_version\": \"1\", \"profile\": \"standalone-provider-v1\", \"opcodes\": [], \"decode\": []}");
        var exWrongVersionType = ExpectThrows<StarlarkCompilerException>(() => StarlarkOpcodes.ValidateCorpusBytes(wrongVersionType));
        Expect(exWrongVersionType.Code).ToBe(StarlarkCompilerErrorCode.CorpusSchemaViolation);

        var wrongProfile = Encoding.UTF8.GetBytes("{\"schema_version\": 1, \"profile\": \"wrong\", \"opcodes\": [], \"decode\": []}");
        Expect(() => StarlarkOpcodes.ValidateCorpusBytes(wrongProfile)).ToThrow<StarlarkCompilerException>();

        var wrongProfileType = Encoding.UTF8.GetBytes("{\"schema_version\": 1, \"profile\": 123, \"opcodes\": [], \"decode\": []}");
        var exWrongProfileType = ExpectThrows<StarlarkCompilerException>(() => StarlarkOpcodes.ValidateCorpusBytes(wrongProfileType));
        Expect(exWrongProfileType.Code).ToBe(StarlarkCompilerErrorCode.CorpusSchemaViolation);

        var wrongOpCount = Encoding.UTF8.GetBytes("{\"schema_version\": 1, \"profile\": \"standalone-provider-v1\", \"opcodes\": [{}], \"decode\": []}");
        Expect(() => StarlarkOpcodes.ValidateCorpusBytes(wrongOpCount)).ToThrow<StarlarkCompilerException>();

        var dummyOps = new string[61];
        Array.Fill(dummyOps, "{}");
        var opsJson = string.Join(",", dummyOps);
        var wrongDecodeCount = Encoding.UTF8.GetBytes($"{{\"schema_version\": 1, \"profile\": \"standalone-provider-v1\", \"opcodes\": [{opsJson}], \"decode\": []}}");
        Expect(() => StarlarkOpcodes.ValidateCorpusBytes(wrongDecodeCount)).ToThrow<StarlarkCompilerException>();
    }

    private static void SecurityShowcase_5ClassResilience()
    {
        // Class 1: Memory Exhaustion / Payload Size Defense
        var bomb = new byte[StarlarkCompilerConstants.MaxCorpusBytes + 10];
        Expect(() => StarlarkOpcodes.ValidateCorpusBytes(bomb)).ToThrow<StarlarkCompilerException>();

        // Class 2: Stack Exhaustion Defense - Rapid 100k lookups without recursion
        for (var i = 0; i < 100_000; i++)
        {
            var op = StarlarkOpcodes.OpFromByte(i & 0xFF);
            if (op.HasValue)
            {
                Expect(StarlarkOpcodes.OpSymbol(op.Value)).ToNotBeNull();
            }
        }

        // Class 3: Opcode Integrity & Byte Validation
        for (var b = -50; b <= 300; b++)
        {
            var op = StarlarkOpcodes.OpFromByte(b);
            if (b >= 0 && b <= 255)
            {
                if (op.HasValue)
                {
                    Expect((int)StarlarkOpcodes.OpByte(op.Value)).ToBe(b);
                }
            }
            else
            {
                Expect(op).ToBeNull();
            }
        }

        // Class 4: Injection & Parsing Boundary Defense (Rule #20)
        var ex = StarlarkCompilerException.InvalidByte();
        Expect(ex.Message).ToBe("starlark-compiler: invalid opcode byte value");
        Expect(ex.ErrorId).ToBe("invalid-byte");

        // Class 5: State Mutation Defense
        var bin = StarlarkOpcodes.BinaryOpMap();
        bin.Clear();
        Expect(StarlarkOpcodes.BinaryOpMap().Count).ToBe(12);
    }

    private static void Deterministic_200Case_PRNG_PropertyTest()
    {
        var rng = new Random(1337);
        for (var i = 0; i < 200; i++)
        {
            var val = rng.Next(-500, 500);
            var op = StarlarkOpcodes.OpFromByte(val);
            if (val is >= 0 and <= 255)
            {
                if (op.HasValue)
                {
                    Expect((int)StarlarkOpcodes.OpByte(op.Value)).ToBe(val);
                    Expect(StarlarkOpcodes.OpFromSymbol(StarlarkOpcodes.OpSymbol(op.Value))).ToBe(op);
                }
            }
            else
            {
                Expect(op).ToBeNull();
            }
        }
    }

    private static void Adversarial_10000Iteration_MutationFuzzLoop()
    {
        var rng = new Random(42);
        var baseCorpus = Encoding.UTF8.GetBytes("{\"schema_version\": 1, \"profile\": \"standalone-provider-v1\"}");

        for (var iter = 0; iter < 10_000; iter++)
        {
            var mutated = (byte[])baseCorpus.Clone();
            var mutationType = rng.Next(0, 4);
            switch (mutationType)
            {
                case 0:
                    // Random byte flip
                    mutated[rng.Next(0, mutated.Length)] = (byte)rng.Next(0, 256);
                    break;
                case 1:
                    // Insert BOM or prefix
                    mutated = [0xEF, 0xBB, 0xBF, .. mutated];
                    break;
                case 2:
                    // Truncation
                    var newLen = rng.Next(0, mutated.Length);
                    var truncated = new byte[newLen];
                    Array.Copy(mutated, truncated, newLen);
                    mutated = truncated;
                    break;
                case 3:
                    // Append random bytes
                    var extra = new byte[rng.Next(1, 100)];
                    rng.NextBytes(extra);
                    mutated = [.. mutated, .. extra];
                    break;
            }

            // Must either pass or throw typed StarlarkCompilerException (never unhandled crash or external JsonException)
            try
            {
                StarlarkOpcodes.ValidateCorpusBytes(mutated);
            }
            catch (StarlarkCompilerException)
            {
                // Expected resilient rejection
            }
        }
    }
}
