package com.codingadventures.jsonparser;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.jsonlexer.JsonLexer;
import com.codingadventures.lexer.LexerError;
import com.codingadventures.lexer.Token;
import com.codingadventures.parser.ASTNode;
import com.codingadventures.parser.GrammarParseError;
import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

/** Tests for {@link JsonParser}, run through the zero-dependency test-bootstrap harness. */
public final class JsonParserTest {

    private JsonParserTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "pingReturnsPackageName", JsonParserTest::pingReturnsPackageName);
        add(suite, "scalarsParseToValueNodes", JsonParserTest::scalarsParseToValueNodes);
        add(suite, "objectAstShape", JsonParserTest::objectAstShape);
        add(suite, "arrayAstShape", JsonParserTest::arrayAstShape);
        add(suite, "emptyContainers", JsonParserTest::emptyContainers);
        add(suite, "nestedDocument", JsonParserTest::nestedDocument);
        add(suite, "syntaxErrorsAreReported", JsonParserTest::syntaxErrorsAreReported);
        add(suite, "trailingTokensAreRejected", JsonParserTest::trailingTokensAreRejected);
        add(suite, "lexerErrorsPropagate", JsonParserTest::lexerErrorsPropagate);
        add(suite, "parseTokensAndGrammarAccessor", JsonParserTest::parseTokensAndGrammarAccessor);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Runnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            }
        });
    }

    private static ASTNode parse(String text) {
        try {
            return JsonParser.parse(text);
        } catch (LexerError | GrammarParseError e) {
            throw new AssertionError("unexpected failure for " + text + ": " + e, e);
        }
    }

    /**
     * The generic parser wraps the start rule twice, so the root is
     * {@code value(value(...))}. Peel the redundant outer layer so tests can
     * look at the same shape that every nested {@code value} has.
     */
    private static ASTNode inner(ASTNode root) {
        expect(root.getRuleName()).toBe("value");
        if (root.getChildren().size() == 1
                && root.getChildren().get(0) instanceof ASTNode n
                && n.getRuleName().equals("value")) {
            return n;
        }
        return root;
    }

    static void pingReturnsPackageName() {
        expect(new JsonParser().ping()).toBe("json-parser");
    }

    static void scalarsParseToValueNodes() {
        for (String text : List.of("1", "\"s\"", "true", "false", "null")) {
            ASTNode node = inner(parse(text));
            expect(node.getChildren().size()).toBe(1);
            expect(node.getChildren().get(0)).toBeInstanceOf(Token.class);
        }
    }

    static void objectAstShape() {
        ASTNode value = inner(parse("{\"a\": 1, \"b\": 2}"));
        ASTNode object = (ASTNode) value.getChildren().get(0);
        expect(object.getRuleName()).toBe("object");
        long pairs = object.getChildren().stream()
                .filter(c -> c instanceof ASTNode n && n.getRuleName().equals("pair"))
                .count();
        expect(pairs).toBe(2L);
    }

    static void arrayAstShape() {
        ASTNode value = inner(parse("[1, 2, 3]"));
        ASTNode array = (ASTNode) value.getChildren().get(0);
        expect(array.getRuleName()).toBe("array");
        long values = array.getChildren().stream()
                .filter(c -> c instanceof ASTNode n && n.getRuleName().equals("value"))
                .count();
        expect(values).toBe(3L);
    }

    static void emptyContainers() {
        expect(((ASTNode) inner(parse("{}")).getChildren().get(0)).getRuleName()).toBe("object");
        expect(((ASTNode) inner(parse("[]")).getChildren().get(0)).getRuleName()).toBe("array");
    }

    static void nestedDocument() {
        ASTNode root = parse("{\"u\": [{\"n\": [null, [true]]}], \"x\": {}}");
        expect(root.descendantCount()).toBeGreaterThan(20);
    }

    static void syntaxErrorsAreReported() {
        for (String bad : List.of("{", "[1,", "{\"a\"}", "{\"a\":}", "[,]", "{1: 2}", "", ",")) {
            expect(throwsParseError(bad)).toBeTrue();
        }
    }

    static void trailingTokensAreRejected() {
        expect(throwsParseError("1 2")).toBeTrue();
        expect(throwsParseError("[] []")).toBeTrue();
        expect(throwsParseError("{} }")).toBeTrue();
    }

    private static boolean throwsParseError(String text) {
        try {
            JsonParser.parse(text);
            return false;
        } catch (GrammarParseError e) {
            return true;
        } catch (LexerError e) {
            throw new AssertionError("lexer error for " + text, e);
        }
    }

    static void lexerErrorsPropagate() {
        boolean threw = false;
        try {
            JsonParser.parse("[?]");
        } catch (LexerError e) {
            threw = true;
        } catch (GrammarParseError e) {
            throw new AssertionError(e);
        }
        expect(threw).toBeTrue();
    }

    static void parseTokensAndGrammarAccessor() {
        try {
            ASTNode node = JsonParser.parseTokens(JsonLexer.tokenize("[1]"));
            expect(node.getRuleName()).toBe("value");
        } catch (LexerError | GrammarParseError e) {
            throw new AssertionError(e);
        }
        expect(JsonParser.parserGrammar().getRules().size()).toBe(4);
    }
}
