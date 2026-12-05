using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using BrainfuckEngine = CodingAdventures.Brainfuck.Brainfuck;

namespace CodingAdventures.Brainfuck.Tests;

public static class BrainfuckTests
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
        suite.Add("brainfuck/translate-maps-commands-and-ignores-comments", _ => { TranslateMapsCommandsAndIgnoresComments(); return Verdict.Pass; });
        suite.Add("brainfuck/translate-patches-loop-targets", _ => { TranslatePatchesLoopTargets(); return Verdict.Pass; });
        suite.Add("brainfuck/translate-patches-nested-loops", _ => { TranslatePatchesNestedLoops(); return Verdict.Pass; });
        suite.Add("brainfuck/translate-rejects-mismatched-brackets", _ => { TranslateRejectsMismatchedBrackets(); return Verdict.Pass; });
        suite.Add("brainfuck/execute-handles-empty-program-and-comments", _ => { ExecuteHandlesEmptyProgramAndComments(); return Verdict.Pass; });
        suite.Add("brainfuck/execute-supports-cell-arithmetic-and-wrapping", _ => { ExecuteSupportsCellArithmeticAndWrapping(); return Verdict.Pass; });
        suite.Add("brainfuck/execute-supports-pointer-movement-and-bounds-errors", _ => { ExecuteSupportsPointerMovementAndBoundsErrors(); return Verdict.Pass; });
        suite.Add("brainfuck/execute-supports-loops", _ => { ExecuteSupportsLoops(); return Verdict.Pass; });
        suite.Add("brainfuck/execute-supports-nested-loops", _ => { ExecuteSupportsNestedLoops(); return Verdict.Pass; });
        suite.Add("brainfuck/execute-supports-output-and-input", _ => { ExecuteSupportsOutputAndInput(); return Verdict.Pass; });
        suite.Add("brainfuck/execute-runs-hello-world", _ => { ExecuteRunsHelloWorld(); return Verdict.Pass; });
        suite.Add("brainfuck/execute-accepts-translated-program", _ => { ExecuteAcceptsTranslatedProgram(); return Verdict.Pass; });
        suite.Add("brainfuck/null-inputs-are-rejected", _ => { NullInputsAreRejected(); return Verdict.Pass; });
        return suite;
    }

    private static void TranslateMapsCommandsAndIgnoresComments()
    {
        var program = BrainfuckEngine.Translate("hello + world -><.,");

        Expect(program.Select(instruction => (int)instruction.Opcode).ToArray()).ToEqual(
            new[]
            {
                (int)BrainfuckOpcode.Increment,
                (int)BrainfuckOpcode.Decrement,
                (int)BrainfuckOpcode.Right,
                (int)BrainfuckOpcode.Left,
                (int)BrainfuckOpcode.Output,
                (int)BrainfuckOpcode.Input,
                (int)BrainfuckOpcode.Halt,
            });
    }

    private static void TranslatePatchesLoopTargets()
    {
        var program = BrainfuckEngine.Translate("[>+<-]");

        Expect(program[0].Opcode).ToBe(BrainfuckOpcode.LoopStart);
        Expect(program[0].Operand).ToBe(6);
        Expect(program[5].Opcode).ToBe(BrainfuckOpcode.LoopEnd);
        Expect(program[5].Operand).ToBe(0);
    }

    private static void TranslatePatchesNestedLoops()
    {
        var program = BrainfuckEngine.Translate("[[]]");

        Expect(program[0].Operand).ToBe(4);
        Expect(program[1].Operand).ToBe(3);
        Expect(program[2].Operand).ToBe(1);
        Expect(program[3].Operand).ToBe(0);
    }

    private static void TranslateRejectsMismatchedBrackets()
    {
        Expect(() => BrainfuckEngine.Translate("[")).ToThrow<BrainfuckTranslationException>();
        Expect(() => BrainfuckEngine.Translate("]")).ToThrow<BrainfuckTranslationException>();
        Expect(() => BrainfuckEngine.Translate("[[]")).ToThrow<BrainfuckTranslationException>();
    }

    private static void ExecuteHandlesEmptyProgramAndComments()
    {
        var empty = BrainfuckEngine.Execute("");
        var comments = BrainfuckEngine.Execute("this is all comments");

        Expect(empty.Output).ToBe("");
        Expect(empty.Pointer).ToBe(0);
        Expect(empty.Steps).ToBe(1);
        Expect(comments.Output).ToBe("");
        Expect(comments.Steps).ToBe(1);
    }

    private static void ExecuteSupportsCellArithmeticAndWrapping()
    {
        Expect((int)BrainfuckEngine.Execute("+").Tape[0]).ToBe(1);
        Expect((int)BrainfuckEngine.Execute("-").Tape[0]).ToBe(255);
        Expect((int)BrainfuckEngine.Execute(new string('+', 256)).Tape[0]).ToBe(0);
    }

    private static void ExecuteSupportsPointerMovementAndBoundsErrors()
    {
        Expect(BrainfuckEngine.Execute(">>>").Pointer).ToBe(3);
        Expect(() => BrainfuckEngine.Execute("<")).ToThrow<BrainfuckExecutionException>();
        Expect(() => BrainfuckEngine.Execute(new string('>', BrainfuckEngine.TapeSize))).ToThrow<BrainfuckExecutionException>();
    }

    private static void ExecuteSupportsLoops()
    {
        var addition = BrainfuckEngine.Execute("++>+++++[<+>-]");
        var move = BrainfuckEngine.Execute("+++++[>+<-]");
        var skipped = BrainfuckEngine.Execute("[]+++");

        Expect((int)addition.Tape[0]).ToBe(7);
        Expect((int)addition.Tape[1]).ToBe(0);
        Expect((int)move.Tape[0]).ToBe(0);
        Expect((int)move.Tape[1]).ToBe(5);
        Expect((int)skipped.Tape[0]).ToBe(3);
    }

    private static void ExecuteSupportsNestedLoops()
    {
        var result = BrainfuckEngine.Execute("++>+++<[>[>+>+<<-]>>[<<+>>-]<<<-]");

        Expect((int)result.Tape[2]).ToBe(6);
        Expect((int)result.Tape[0]).ToBe(0);
    }

    private static void ExecuteSupportsOutputAndInput()
    {
        var h = BrainfuckEngine.Execute("+++++++++[>++++++++<-]>.");
        var echo = BrainfuckEngine.Execute(",.,.,.", "ABC");
        var eof = BrainfuckEngine.Execute(",,", "A");

        Expect(h.Output).ToBe("H");
        Expect(echo.Output).ToBe("ABC");
        Expect((int)eof.Tape[0]).ToBe(0);
    }

    private static void ExecuteRunsHelloWorld()
    {
        const string helloWorld =
            "++++++++[>++++[>++>+++>+++>+<<<<-]>+>+>->>+[<]<-]" +
            ">>.>---.+++++++..+++.>>.<-.<.+++.------.--------.>>+.>++.";

        Expect(BrainfuckEngine.Execute(helloWorld).Output).ToBe("Hello World!\n");
    }

    private static void ExecuteAcceptsTranslatedProgram()
    {
        var program = BrainfuckEngine.Translate("+++.");
        var result = BrainfuckEngine.Execute(program);

        Expect((int)result.Output[0]).ToBe(3);
        Expect(result.Steps).ToBe(5);
    }

    private static void NullInputsAreRejected()
    {
        Expect(() => BrainfuckEngine.Translate(null!)).ToThrow<ArgumentNullException>();
        Expect(() => BrainfuckEngine.Execute((string)null!)).ToThrow<ArgumentNullException>();
        Expect(() => BrainfuckEngine.Execute("+", null!)).ToThrow<ArgumentNullException>();
        Expect(() => BrainfuckEngine.Execute((IReadOnlyList<BrainfuckInstruction>)null!)).ToThrow<ArgumentNullException>();
    }
}
