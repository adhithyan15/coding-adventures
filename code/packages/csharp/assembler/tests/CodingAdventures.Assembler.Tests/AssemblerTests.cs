using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Assembler.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="Assembler"/>.
/// Covers register/immediate parsing, AST construction, 32-bit ARM encoding,
/// labels/comments, flag-setting suffixes, and syntax/null rejection.
/// </summary>
public static class AssemblerTests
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

        suite.Add("assembler/parses-registers-and-immediates", _ =>
        {
            Expect(Assembler.TryParseRegister("R0", out uint r0)).ToBeTrue();
            Expect(Assembler.TryParseRegister("sp", out uint sp)).ToBeTrue();
            Expect(Assembler.TryParseImmediate("#0xFF", out uint hex)).ToBeTrue();
            Expect(Assembler.TryParseImmediate("42", out uint bare)).ToBeTrue();

            Expect(r0).ToBe(0u);
            Expect(sp).ToBe(13u);
            Expect(hex).ToBe(255u);
            Expect(bare).ToBe(42u);
            Expect(Assembler.TryParseRegister("R16", out uint _)).ToBeFalse();
            Expect(Assembler.TryParseRegister("X0", out uint _)).ToBeFalse();
            return Verdict.Pass;
        });

        suite.Add("assembler/parses-data-processing-instructions", _ =>
        {
            Assembler asm = new();
            var instructions = asm.Parse("MOV R0, #42\nADD R2, R0, R1\nCMP R0, R1");

            ArmInstruction.DataProcessing mov = RequireType<ArmInstruction.DataProcessing>(instructions[0]);
            ArmInstruction.DataProcessing add = RequireType<ArmInstruction.DataProcessing>(instructions[1]);
            ArmInstruction.DataProcessing cmp = RequireType<ArmInstruction.DataProcessing>(instructions[2]);

            Expect(mov.Opcode).ToBe(ArmOpcode.Mov);
            Expect(mov.Rd).ToBe(0u);
            RequireType<Operand2.Immediate>(mov.Operand2);
            Expect(add.Opcode).ToBe(ArmOpcode.Add);
            Expect(add.Rd).ToBe(2u);
            Expect(add.Rn).ToBe(0u);
            RequireType<Operand2.Register>(add.Operand2);
            Expect(cmp.Opcode).ToBe(ArmOpcode.Cmp);
            Expect(cmp.Rd).ToBeNull();
            Expect(cmp.SetFlags).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("assembler/parses-memory-nop-labels-and-comments", _ =>
        {
            Assembler asm = new();
            var instructions = asm.Parse("; full line comment\nstart:\nLDR R0, [R1] ; load\nSTR R2, [SP] // store\nNOP");

            RequireType<ArmInstruction.Label>(instructions[0]);
            ArmInstruction.Load load = RequireType<ArmInstruction.Load>(instructions[1]);
            ArmInstruction.Store store = RequireType<ArmInstruction.Store>(instructions[2]);
            RequireType<ArmInstruction.Nop>(instructions[3]);
            Expect(asm.Labels["start"]).ToBe(0);
            Expect(load.Rd).ToBe(0u);
            Expect(load.Rn).ToBe(1u);
            Expect(store.Rd).ToBe(2u);
            Expect(store.Rn).ToBe(13u);
            return Verdict.Pass;
        });

        suite.Add("assembler/encodes-data-processing-instructions", _ =>
        {
            Assembler asm = new();
            uint[] words = asm.Assemble("MOV R0, 42\nADD R2, R0, R1\nCMP R0, #1");

            Expect(words).ToHaveLength(3);
            Expect(words[0] >> 28).ToBe(0xEu);
            Expect((words[0] >> 25) & 1u).ToBe(1u);
            Expect((words[0] >> 21) & 0xFu).ToBe(0xDu);
            Expect(words[0] & 0xFFFu).ToBe(42u);
            Expect((words[1] >> 21) & 0xFu).ToBe(0x4u);
            Expect((words[1] >> 12) & 0xFu).ToBe(2u);
            Expect(words[1] & 0xFu).ToBe(1u);
            Expect((words[2] >> 20) & 1u).ToBe(1u);
            return Verdict.Pass;
        });

        suite.Add("assembler/encodes-nop-load-store-and-skips-labels", _ =>
        {
            Assembler asm = new();
            uint[] words = asm.Assemble("start:\nNOP\nLDR R0, [R1]\nSTR R0, [R1]");

            Expect(words).ToEqual(new[] { 0xE1A00000u, 0xE5900000u | (1u << 16), 0xE5800000u | (1u << 16) });
            Expect((words[1] >> 20) & 1u).ToBe(1u);
            Expect((words[2] >> 20) & 1u).ToBe(0u);
            return Verdict.Pass;
        });

        suite.Add("assembler/supports-flag-setting-and-logical-ops", _ =>
        {
            Assembler asm = new();
            var instructions = asm.Parse("ADDS R1, R2, #3\nANDS R0, R0, R1\nORR R3, R1, R2\nEOR R4, R4, R5\nRSB R6, R7, R8");

            ArmInstruction.DataProcessing adds = RequireType<ArmInstruction.DataProcessing>(instructions[0]);
            ArmInstruction.DataProcessing ands = RequireType<ArmInstruction.DataProcessing>(instructions[1]);
            ArmInstruction.DataProcessing orr = RequireType<ArmInstruction.DataProcessing>(instructions[2]);
            ArmInstruction.DataProcessing eor = RequireType<ArmInstruction.DataProcessing>(instructions[3]);
            ArmInstruction.DataProcessing rsb = RequireType<ArmInstruction.DataProcessing>(instructions[4]);

            Expect(adds.SetFlags).ToBeTrue();
            Expect(ands.SetFlags).ToBeTrue();
            Expect(orr.Opcode).ToBe(ArmOpcode.Orr);
            Expect(eor.Opcode).ToBe(ArmOpcode.Eor);
            Expect(rsb.Opcode).ToBe(ArmOpcode.Rsb);
            return Verdict.Pass;
        });

        suite.Add("assembler/rejects-invalid-source", _ =>
        {
            Assembler asm = new();

            Expect(() => asm.Parse("BLAH R0, R1")).ToThrow<AssemblerException>();
            Expect(() => asm.Parse("MOV X0, #1")).ToThrow<AssemblerException>();
            Expect(() => asm.Parse("ADD R0, R1")).ToThrow<AssemblerException>();
            Expect(() => asm.Parse("MOV R0, #nope")).ToThrow<AssemblerException>();
            Expect(() => asm.Parse(null!)).ToThrow<ArgumentNullException>();
            Expect(() => asm.Encode(null!)).ToThrow<ArgumentNullException>();
            return Verdict.Pass;
        });

        return suite;
    }

    private static T RequireType<T>(object? value)
    {
        Expect(value?.GetType()).ToBe(typeof(T));
        return (T)value!;
    }
}
