package com.codingadventures.parser;

// This suite runs on test-bootstrap's L0 runner (TAP output), not JUnit.

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.grammartools.*;
import com.codingadventures.lexer.*;
import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

public final class ParserTest {

    private ParserTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    private static void add(Suite suite, String id, Body body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Exception e) {
                return Verdict.fail(FailureIds.PANIC, e.toString());
            }
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "emptyNode", ParserTest::emptyNode);
        add(suite, "leafNode", ParserTest::leafNode);
        add(suite, "branchNode", ParserTest::branchNode);
        add(suite, "descendantCount", ParserTest::descendantCount);
        add(suite, "positionTracking", ParserTest::positionTracking);
        add(suite, "singleTokenRule", ParserTest::singleTokenRule);
        add(suite, "sequenceRule", ParserTest::sequenceRule);
        add(suite, "alternationRule", ParserTest::alternationRule);
        add(suite, "repetitionRule", ParserTest::repetitionRule);
        add(suite, "optionalRule", ParserTest::optionalRule);
        add(suite, "nestedRules", ParserTest::nestedRules);
        add(suite, "parseFailure", ParserTest::parseFailure);
        add(suite, "emptyGrammarThrows", ParserTest::emptyGrammarThrows);
        add(suite, "positiveLookahead", ParserTest::positiveLookahead);
        add(suite, "negativeLookahead", ParserTest::negativeLookahead);
        add(suite, "negativeLookaheadFails", ParserTest::negativeLookaheadFails);
        add(suite, "separatedRepetition", ParserTest::separatedRepetition);
        add(suite, "literalMatch", ParserTest::literalMatch);
        System.exit(L0Runner.runMain(suite, args));
    }


    // =========================================================================
    // ASTNode Tests
    // =========================================================================

    static void emptyNode() {
        ASTNode node = new ASTNode("test");
        expect(node.getRuleName()).toBe("test");
        expect(node.getChildren().isEmpty()).toBeTrue();
        expect(node.isLeaf()).toBeFalse();
        expect(node.getToken()).toBeNull();
    }

    static void leafNode() {
        Token t = new Token(TokenType.NUMBER, "42", 1, 1);
        ASTNode node = new ASTNode("number", List.of(t));
        expect(node.isLeaf()).toBeTrue();
        expect(node.getToken()).toBe(t);
    }

    static void branchNode() {
        Token t1 = new Token(TokenType.NUMBER, "1", 1, 1);
        Token t2 = new Token(TokenType.NUMBER, "2", 1, 5);
        ASTNode child1 = new ASTNode("num", List.of(t1));
        ASTNode child2 = new ASTNode("num", List.of(t2));
        ASTNode parent = new ASTNode("add", List.of(child1, child2));
        expect(parent.isLeaf()).toBeFalse();
        expect(parent.getChildren().size()).toBe(2);
    }

    static void descendantCount() {
        Token t = new Token(TokenType.NUMBER, "1", 1, 1);
        ASTNode leaf = new ASTNode("num", List.of(t));
        ASTNode parent = new ASTNode("expr", List.of(leaf));
        expect(parent.descendantCount()).toBe(2); // leaf + token
    }

    static void positionTracking() {
        ASTNode node = new ASTNode("test", List.of(), 1, 5, 3, 10);
        expect(node.getStartLine()).toBe(1);
        expect(node.getStartColumn()).toBe(5);
        expect(node.getEndLine()).toBe(3);
        expect(node.getEndColumn()).toBe(10);
    }

    // =========================================================================
    // Grammar Parser Tests
    // =========================================================================

    private static List<Token> makeTokens(String... typesAndValues) {
        List<Token> tokens = new java.util.ArrayList<>();
        for (int i = 0; i < typesAndValues.length; i += 2) {
            tokens.add(new Token(TokenType.GRAMMAR, typesAndValues[i + 1],
                    1, tokens.size() + 1, typesAndValues[i]));
        }
        tokens.add(new Token(TokenType.EOF, "", 1, tokens.size() + 1, "EOF"));
        return tokens;
    }

    static void singleTokenRule() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse("program = NUMBER ;");
        GrammarParser parser = new GrammarParser(g);
        List<Token> tokens = makeTokens("NUMBER", "42");
        ASTNode ast = parser.parse(tokens);
        expect(ast.getRuleName()).toBe("program");
    }

    static void sequenceRule() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse("assign = NAME EQUALS NUMBER ;");
        GrammarParser parser = new GrammarParser(g);
        List<Token> tokens = makeTokens("NAME", "x", "EQUALS", "=", "NUMBER", "42");
        ASTNode ast = parser.parse(tokens);
        expect(ast.getRuleName()).toBe("assign");
    }

    static void alternationRule() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse("value = NUMBER | NAME ;");
        GrammarParser parser = new GrammarParser(g);

        // First alternative
        ASTNode ast1 = parser.parse(makeTokens("NUMBER", "42"));
        expect(ast1.getRuleName()).toBe("value");

        // Second alternative
        ASTNode ast2 = parser.parse(makeTokens("NAME", "x"));
        expect(ast2.getRuleName()).toBe("value");
    }

    static void repetitionRule() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse("list = { NUMBER } ;");
        GrammarParser parser = new GrammarParser(g);

        // Zero items
        ASTNode empty = parser.parse(makeTokens());
        expect(empty.getRuleName()).toBe("list");

        // Multiple items
        ASTNode multi = parser.parse(makeTokens("NUMBER", "1", "NUMBER", "2", "NUMBER", "3"));
        expect(multi.getRuleName()).toBe("list");
    }

    static void optionalRule() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse("maybe = [ NUMBER ] ;");
        GrammarParser parser = new GrammarParser(g);

        // Present
        ASTNode present = parser.parse(makeTokens("NUMBER", "42"));
        expect(present.getRuleName()).toBe("maybe");

        // Absent
        ASTNode absent = parser.parse(makeTokens());
        expect(absent.getRuleName()).toBe("maybe");
    }

    static void nestedRules() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse(
                "program = { statement } ;\nstatement = NUMBER ;");
        GrammarParser parser = new GrammarParser(g);
        ASTNode ast = parser.parse(makeTokens("NUMBER", "1", "NUMBER", "2"));
        expect(ast.getRuleName()).toBe("program");
    }

    static void parseFailure() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse("program = NUMBER ;");
        GrammarParser parser = new GrammarParser(g);
        expectThrown(() -> parser.parse(makeTokens("NAME", "x"))).toThrow(GrammarParseError.class);
    }

    static void emptyGrammarThrows() {
        ParserGrammar g = new ParserGrammar();
        GrammarParser parser = new GrammarParser(g);
        expectThrown(() -> parser.parse(makeTokens())).toThrow(GrammarParseError.class);
    }

    static void positiveLookahead() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse("check = &NUMBER NUMBER ;");
        GrammarParser parser = new GrammarParser(g);
        ASTNode ast = parser.parse(makeTokens("NUMBER", "42"));
        expect(ast.getRuleName()).toBe("check");
    }

    static void negativeLookahead() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse("check = !NAME NUMBER ;");
        GrammarParser parser = new GrammarParser(g);
        ASTNode ast = parser.parse(makeTokens("NUMBER", "42"));
        expect(ast.getRuleName()).toBe("check");
    }

    static void negativeLookaheadFails() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse("check = !NUMBER NUMBER ;");
        GrammarParser parser = new GrammarParser(g);
        // Negative lookahead sees NUMBER, so it fails, and the whole parse fails
        expectThrown(() -> parser.parse(makeTokens("NUMBER", "42"))).toThrow(GrammarParseError.class);
    }

    static void separatedRepetition() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse("args = { NUMBER // COMMA } ;");
        GrammarParser parser = new GrammarParser(g);
        ASTNode ast = parser.parse(makeTokens("NUMBER", "1", "COMMA", ",", "NUMBER", "2"));
        expect(ast.getRuleName()).toBe("args");
    }

    static void literalMatch() throws Exception {
        ParserGrammar g = ParserGrammarParser.parse("op = \"+\" ;");
        GrammarParser parser = new GrammarParser(g);
        ASTNode ast = parser.parse(makeTokens("PLUS", "+"));
        expect(ast.getRuleName()).toBe("op");
    }
}
