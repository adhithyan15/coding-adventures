using System.Text;
using CodingAdventures.StateMachine;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.StateMachine.Tests;

public static class StateMachineTests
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
        Register(suite, "dfa-processes-turnstile", Dfa_ProcessesTurnstile);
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

    private static void Dfa_ProcessesTurnstile()
    {
        var dfa = new DFA(
            ["locked", "unlocked"],
            ["coin", "push"],
            new Dictionary<(string State, string Event), string>
            {
                [("locked", "coin")] = "unlocked",
                [("locked", "push")] = "locked",
                [("unlocked", "coin")] = "unlocked",
                [("unlocked", "push")] = "locked",
            },
            "locked",
            ["unlocked"]);

        Expect(dfa.Process("coin")).ToBe("unlocked");
        Expect(dfa.IsAccepting()).ToBeTrue();
    }
}
