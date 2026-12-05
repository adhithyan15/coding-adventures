using CodingAdventures.GrammarTools;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.GrammarTools.Tests;

public static class GrammarToolsTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        Register(suite);
        return RunMain.Run(suite, args);
    }

    private static void Check(Suite suite, string id, Action body)
    {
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
    }

    public static void Register(Suite suite)
    {
        Check(suite, "grammar-tools/token-grammar-parser-parses-sections", () =>
        {
            var grammar = TokenGrammarParser.Parse("""
                NUMBER = /[0-9]+/
                PLUS = "+"
                skip:
                  WS = /[ \t]+/
                keywords:
                  if
                reserved:
                  class
                errors:
                  BAD = /.+/
                """);

            Expect(grammar.Definitions).ToHaveLength(2);
            Expect(grammar.SkipDefinitions!).ToHaveLength(1);
            Expect(grammar.Keywords).ToHaveLength(1);
            Expect(grammar.ReservedKeywords!).ToHaveLength(1);
            Expect(grammar.ErrorDefinitions!).ToHaveLength(1);
        });

        Check(suite, "grammar-tools/token-grammar-parser-allows-arrow-literal", () =>
        {
            var grammar = TokenGrammarParser.Parse("""
                escapes: none
                case_sensitive: false
                skip:
                  WS = /[ \t]+/
                TRIGGER = "->"
                NAME = /[a-z]+/ -> IDENT
                """);

            Expect(grammar.EscapeMode).ToBe("none");
            Expect(grammar.CaseSensitive).ToBeFalse();
            Expect(grammar.CaseInsensitive).ToBeTrue();
            Expect(grammar.SkipDefinitions!).ToHaveLength(1);
            Expect(grammar.Definitions[0].Pattern).ToBe("->");
            Expect(grammar.Definitions[0].Alias).ToBeNull();
            Expect(grammar.Definitions[1].Alias).ToBe("IDENT");
        });

        Check(suite, "grammar-tools/parser-grammar-parser-parses-core-forms", () =>
        {
            var grammar = ParserGrammarParser.Parse("""
                program = { statement } ;
                statement = NAME | NUMBER | [ STRING ] | &NAME NAME | !PLUS NUMBER | { NUMBER // COMMA } ;
                """);

            Expect(grammar.Rules).ToHaveLength(2);
            Expect(grammar.Rules[0].Name).ToBe("program");
            Expect(grammar.Rules[1].Name).ToBe("statement");
        });
    }
}
