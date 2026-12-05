using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.TypeCheckerProtocol.Tests;

public sealed record SimpleNode(string Kind, string Value = "");

public sealed record TypedNode(string Kind, string Value = "", string ResolvedType = "unknown");

public sealed class GoodTypeChecker : ITypeChecker<SimpleNode, TypedNode>
{
    public TypeCheckResult<TypedNode> Check(SimpleNode ast) =>
        new(new TypedNode(ast.Kind, ast.Value, "int"));
}

public sealed class BadTypeChecker : ITypeChecker<SimpleNode, TypedNode>
{
    public TypeCheckResult<TypedNode> Check(SimpleNode ast) =>
        new(
            new TypedNode(ast.Kind, ast.Value, "error"),
            [new TypeErrorDiagnostic($"Unknown kind: {ast.Kind}", 1, 1)]);
}

public sealed class RuleDrivenTypeChecker : GenericTypeChecker<SimpleNode>
{
    public RuleDrivenTypeChecker()
    {
        RegisterHook("node", "literal", (node, _) => new TypedNode(node.Kind, "checked", "int"));
        RegisterHook("node", "broken", (node, _) =>
        {
            Error($"bad node: {node.Kind}", node);
            return null;
        });
        RegisterHook("node", "*", (_, _) => NotHandled.Value);
    }

    protected override void Run(SimpleNode ast) => Dispatch("node", ast);

    protected override string? NodeKind(SimpleNode node) => node.Kind;

    protected override (int Line, int Column) Locate(object subject) => (7, 9);
}

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="CodingAdventures.TypeCheckerProtocol"/>.
/// Exercises diagnostics, check results, hook dispatch, and kind normalization
/// without external test framework dependencies.
/// </summary>
public static class TypeCheckerProtocolTests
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

        suite.Add("type-checker-protocol/diagnostics-immutable-comparable-hashable", _ =>
        {
            var diagnostic = new TypeErrorDiagnostic("Type mismatch", 3, 7);

            Expect(diagnostic).ToBe(new TypeErrorDiagnostic("Type mismatch", 3, 7));
            Expect(diagnostic).Not.ToBe(new TypeErrorDiagnostic("Type mismatch", 4, 7));
            Expect(new HashSet<TypeErrorDiagnostic> { diagnostic }.Contains(diagnostic)).ToBeTrue();
            Expect(diagnostic.ToString()).ToContain("Type mismatch");
            return Verdict.Pass;
        });

        suite.Add("type-checker-protocol/result-reports-ok-state", _ =>
        {
            var ok = new TypeCheckResult<TypedNode>(new TypedNode("literal"));
            var bad = new TypeCheckResult<TypedNode>(
                new TypedNode("bad", ResolvedType: "error"),
                [new TypeErrorDiagnostic("bad", 1, 1)]);

            Expect(ok.Ok).ToBeTrue();
            Expect(ok.Errors).ToHaveLength(0);
            Expect(bad.Ok).ToBeFalse();
            Expect(bad.TypedAst.ResolvedType).ToBe("error");
            return Verdict.Pass;
        });

        suite.Add("type-checker-protocol/interface-accepts-different-checkers", _ =>
        {
            ITypeChecker<SimpleNode, TypedNode> good = new GoodTypeChecker();
            ITypeChecker<SimpleNode, TypedNode> bad = new BadTypeChecker();

            Expect(good.Check(new SimpleNode("literal")).Ok).ToBeTrue();
            var result = bad.Check(new SimpleNode("??"));
            Expect(result.Ok).ToBeFalse();
            Expect(result.Errors[0].Message).ToContain("??");
            return Verdict.Pass;
        });

        suite.Add("type-checker-protocol/generic-checker-dispatches-hooks", _ =>
        {
            var checker = new RuleDrivenTypeChecker();

            var result = checker.Check(new SimpleNode("literal", "before"));

            Expect(result.Ok).ToBeTrue();
            Expect(result.TypedAst.Kind).ToBe("literal");
            return Verdict.Pass;
        });

        suite.Add("type-checker-protocol/generic-checker-records-errors-with-location", _ =>
        {
            var result = new RuleDrivenTypeChecker().Check(new SimpleNode("broken"));

            Expect(result.Ok).ToBeFalse();
            Expect(result.Errors[0]).ToBe(new TypeErrorDiagnostic("bad node: broken", 7, 9));
            return Verdict.Pass;
        });

        suite.Add("type-checker-protocol/dispatch-falls-through-to-default", _ =>
        {
            var checker = new RuleDrivenTypeChecker();

            var result = checker.Check(new SimpleNode("unknown", "unchanged"));

            Expect(result.Ok).ToBeTrue();
            Expect(result.TypedAst.Value).ToBe("unchanged");
            return Verdict.Pass;
        });

        (string Name, string? Input, string Expected)[] normalizeCases =
        [
            ("expr-add", "expr:add", "expr_add"),
            ("fn-decl", "  fn decl ", "fn_decl"),
            ("null", null, ""),
        ];
        foreach (var (name, input, expected) in normalizeCases)
        {
            suite.Add($"type-checker-protocol/normalize-kind/{name}", _ =>
            {
                Expect(GenericTypeChecker<SimpleNode>.NormalizeKind(input)).ToBe(expected);
                return Verdict.Pass;
            });
        }

        return suite;
    }
}
