package com.codingadventures.dartmouthbasicparser;

import com.codingadventures.dartmouthbasiclexer.DartmouthBasicLexer;
import com.codingadventures.lexer.Token;
import com.codingadventures.lexer.TokenType;
import com.codingadventures.parser.ASTNode;
import com.codingadventures.testbootstrap.corpusjson.StrictJson;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.testbootstrap.prng.SplitMix64;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;

public final class DartmouthBasicParserTest {
    private static final Path CORPUS_PATH = Path.of("../../../specs/fixtures/dartmouth-basic-v1/cases.json");

    private DartmouthBasicParserTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        suite.add("sealed-exceptions/payload-blind", ctx -> testSealedExceptions());
        suite.add("corpus/dartmouth-basic-v1", ctx -> testCorpus());
        suite.add("security/5-class-showcase", ctx -> testSecurityShowcase());
        suite.add("pbt/splitmix64-200", ctx -> testPbt());
        suite.add("fuzz/mutation-10000", ctx -> testFuzz());
        System.exit(L0Runner.runMain(suite, args));
    }

    private static Verdict testSealedExceptions() {
        List<DartmouthBasicParseException> variants = List.of(
                DartmouthBasicParseException.nullInput(),
                DartmouthBasicParseException.sourceTooLarge(),
                DartmouthBasicParseException.invalidSurrogates(),
                DartmouthBasicParseException.lexicalError(),
                DartmouthBasicParseException.tokenCountExceeded(),
                DartmouthBasicParseException.nestingTooDeep(),
                DartmouthBasicParseException.syntaxError(),
                DartmouthBasicParseException.grammarLoadFailed());
        for (DartmouthBasicParseException err : variants) {
            String mapped = switch (err) {
                case DartmouthBasicParseException.NullInputException e -> "NULL_INPUT";
                case DartmouthBasicParseException.SourceTooLargeException e -> "SOURCE_TOO_LARGE";
                case DartmouthBasicParseException.InvalidSurrogatesException e -> "INVALID_SURROGATES";
                case DartmouthBasicParseException.LexicalErrorException e -> "LEXICAL_ERROR";
                case DartmouthBasicParseException.TokenCountExceededException e -> "TOKEN_COUNT_EXCEEDED";
                case DartmouthBasicParseException.NestingTooDeepException e -> "NESTING_TOO_DEEP";
                case DartmouthBasicParseException.SyntaxErrorException e -> "SYNTAX_ERROR";
                case DartmouthBasicParseException.GrammarLoadFailedException e -> "GRAMMAR_LOAD_FAILED";
                default -> "UNEXPECTED";
            };
            if (!mapped.equals(err.getKind().name())) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "mismatch for " + err.getCode());
            }
            if (!err.getMessage().startsWith(Messages.EXCEPTION_PREFIX + "[" + err.getCode() + "]: ")) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "bad message format");
            }
            if (err.getDiagnostic().isEmpty()) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "empty diagnostic");
            }
        }
        if (DartmouthBasicParser.loadParserGrammar().getRules().isEmpty()) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "empty parser grammar");
        }
        return Verdict.pass();
    }

    @SuppressWarnings("unchecked")
    private static Verdict testCorpus() {
        Map<String, Object> doc;
        try {
            doc = (Map<String, Object>) StrictJson.parse(Files.readAllBytes(CORPUS_PATH));
        } catch (IOException error) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "unable to read corpus");
        }
        List<Object> cases = (List<Object>) doc.get("cases");
        if (cases.size() != 36) {
            return Verdict.fail(FailureIds.CORPUS_MISMATCH, "expected 36 vectors, got " + cases.size());
        }
        for (Object item : cases) {
            Map<String, Object> c = (Map<String, Object>) item;
            String id = (String) c.get("id");
            String source = (String) c.get("source");
            String outcome = (String) c.get("outcome");
            if ("error".equals(outcome)) {
                String expectedKind = (String) c.get("error_kind");
                ErrorKind mapped = switch (expectedKind) {
                    case "syntaxError" -> ErrorKind.SYNTAX_ERROR;
                    case "lexicalError" -> ErrorKind.LEXICAL_ERROR;
                    case "nestingTooDeep" -> ErrorKind.NESTING_TOO_DEEP;
                    default -> ErrorKind.SYNTAX_ERROR;
                };
                Verdict v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasic(source), mapped, id);
                if (!v.isPass()) return v;
                continue;
            }
            ASTNode root = DartmouthBasicParser.parseDartmouthBasic(source);
            String expectedRoot = (String) c.get("expected_root");
            if (!expectedRoot.equals(root.getRuleName())) {
                return Verdict.fail(FailureIds.CORPUS_MISMATCH, id + " root mismatch");
            }
            int expectedLines = Integer.parseInt(((StrictJson.JsonNumber) c.get("expected_line_count")).text());
            List<ASTNode> lines = childNodes(root, "line");
            if (lines.size() != expectedLines) {
                return Verdict.fail(FailureIds.CORPUS_MISMATCH, id + " line count mismatch: " + lines.size());
            }
            Object stmtRuleObj = c.get("expected_stmt_rule");
            if (stmtRuleObj instanceof String expectedStmtRule) {
                ASTNode stmtNode = findFirstRule(lines.get(0), "statement");
                if (stmtNode == null || findFirstRule(stmtNode, expectedStmtRule) == null) {
                    return Verdict.fail(FailureIds.CORPUS_MISMATCH, id + " missing stmt rule " + expectedStmtRule);
                }
            }
            if (Boolean.TRUE.equals(c.get("check_right_assoc_power"))) {
                ASTNode outerPower = findFirstRule(lines.get(0), "power");
                if (outerPower == null) {
                    return Verdict.fail(FailureIds.CORPUS_MISMATCH, id + " missing outer power");
                }
                ASTNode innerPower = null;
                for (Object ch : outerPower.getChildren()) {
                    if (ch instanceof ASTNode node && "power".equals(node.getRuleName())) {
                        innerPower = node;
                        break;
                    }
                }
                if (innerPower == null) {
                    return Verdict.fail(FailureIds.CORPUS_MISMATCH, id + " power is not right-associative");
                }
            }
        }
        return Verdict.pass();
    }

    private static Verdict testSecurityShowcase() {
        // 1. Null and source length cap
        Verdict v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasic(null), ErrorKind.NULL_INPUT, "null source");
        if (!v.isPass()) return v;
        v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasicTokens(null), ErrorKind.NULL_INPUT, "null tokens");
        if (!v.isPass()) return v;
        List<Token> withNull = new ArrayList<>();
        withNull.add(null);
        v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasicTokens(withNull), ErrorKind.NULL_INPUT, "null token");
        if (!v.isPass()) return v;
        v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasicTokens(List.of()), ErrorKind.SYNTAX_ERROR, "empty tokens");
        if (!v.isPass()) return v;

        String oversized = " ".repeat(Constants.MAX_SOURCE_LENGTH + 1);
        v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasic(oversized), ErrorKind.SOURCE_TOO_LARGE, "oversized");
        if (!v.isPass()) return v;

        // 2. UTF-16 scalar validation
        if (!"program".equals(DartmouthBasicParser.parseDartmouthBasic("10 PRINT \"\uD83C\uDF89\"\n").getRuleName())) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "valid astral pair failed");
        }
        for (String bad : List.of("10 PRINT \"\uD800\"\n", "10 PRINT \"\uD800", "10 PRINT \"\uDC00\"\n")) {
            v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasic(bad), ErrorKind.INVALID_SURROGATES, "surrogate");
            if (!v.isPass()) return v;
        }

        // 3. Token count cap and paren/caret/minus depth guards
        List<Token> tooMany = new ArrayList<>(Constants.MAX_TOKEN_COUNT + 1);
        for (int i = 0; i <= Constants.MAX_TOKEN_COUNT; i++) {
            tooMany.add(new Token(TokenType.GRAMMAR, "1", 1, i + 1, Constants.TOKEN_TYPE_NUMBER));
        }
        v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasicTokens(tooMany), ErrorKind.TOKEN_COUNT_EXCEEDED, "token cap");
        if (!v.isPass()) return v;

        String deepParens = "10 LET X = " + "(".repeat(Constants.MAX_NESTING_DEPTH + 2)
                + "1" + ")".repeat(Constants.MAX_NESTING_DEPTH + 2) + "\n";
        v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasic(deepParens), ErrorKind.NESTING_TOO_DEEP, "deep parens");
        if (!v.isPass()) return v;

        String deepCarets = "10 LET X = " + String.join("^", Collections.nCopies(Constants.MAX_NESTING_DEPTH + 2, "2")) + "\n";
        v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasic(deepCarets), ErrorKind.NESTING_TOO_DEEP, "deep carets");
        if (!v.isPass()) return v;

        String deepMinus = "10 LET X = " + "-".repeat(Constants.MAX_NESTING_DEPTH + 2) + "1\n";
        v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasic(deepMinus), ErrorKind.NESTING_TOO_DEEP, "deep minus");
        if (!v.isPass()) return v;

        // Wide flat expressions do NOT false-positive
        String widePowers = "10 LET X = " + String.join(" + ", Collections.nCopies(150, "2^3")) + "\n";
        if (!"program".equals(DartmouthBasicParser.parseDartmouthBasic(widePowers).getRuleName())) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "wide powers failed");
        }
        String wideSub = "10 LET X = " + String.join("-", Collections.nCopies(150, "1")) + "\n";
        if (!"program".equals(DartmouthBasicParser.parseDartmouthBasic(wideSub).getRuleName())) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "wide subtractions failed");
        }
        if (!"program".equals(DartmouthBasicParser.parseDartmouthBasic("10 LET X = (2^3)^4\n").getRuleName())) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "nested paren power failed");
        }
        // Stray RPAREN fails syntaxError
        List<Token> strayRparen = List.of(
                new Token(TokenType.GRAMMAR, "10", 1, 1, "LINE_NUM"),
                new Token(TokenType.KEYWORD, "LET", 1, 4, "KEYWORD"),
                new Token(TokenType.GRAMMAR, "X", 1, 8, "NAME"),
                new Token(TokenType.GRAMMAR, "=", 1, 10, "EQ"),
                new Token(TokenType.GRAMMAR, ")", 1, 12, "RPAREN"),
                new Token(TokenType.GRAMMAR, "\n", 1, 13, "NEWLINE"),
                new Token(TokenType.EOF, "", 2, 1, "EOF"));
        v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasicTokens(strayRparen), ErrorKind.SYNTAX_ERROR, "stray rparen");
        if (!v.isPass()) return v;

        // Bare trailing newline fails syntaxError
        v = expectThrows(() -> DartmouthBasicParser.parseDartmouthBasic("10 END\n\n"), ErrorKind.SYNTAX_ERROR, "trailing nl");
        if (!v.isPass()) return v;

        // 4. Zero payload reflection
        String canary = "CANARY_BASIC_SECRET_8822";
        for (String bad : List.of("10 " + canary + " = 1\n", "10 LET X = \"" + canary + "\" @\n")) {
            try {
                DartmouthBasicParser.parseDartmouthBasic(bad);
                return Verdict.fail(FailureIds.NO_ERROR, "expected parse error");
            } catch (DartmouthBasicParseException err) {
                if (err.getMessage().contains(canary) || err.getDiagnostic().contains(canary)) {
                    return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "payload reflected");
                }
            }
        }

        // 5. Cross-call isolation & immutable token view
        List<Token> mutable = new ArrayList<>(DartmouthBasicLexer.tokenizeDartmouthBasic("10 END\n"));
        DartmouthBasicParser parser = DartmouthBasicParser.fromTokens(mutable);
        mutable.clear();
        if (parser.getTokens().isEmpty()
                || !"program".equals(parser.parse().getRuleName())
                || !"program".equals(parser.parse().getRuleName())) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "cross-call isolation failed");
        }
        try {
            parser.getTokens().clear();
            return Verdict.fail(FailureIds.NO_ERROR, "expected unmodifiable tokens");
        } catch (UnsupportedOperationException expected) {
            return Verdict.pass();
        }
    }

    private static Verdict testPbt() {
        SplitMix64 rng = new SplitMix64(20270102L);
        String[] vars = {"A", "B", "X", "Y", "I"};
        String[] nums = {"0", "1", "2", "3.14", "10"};
        String[] relops = {"=", "<", ">", "<=", ">=", "<>"};

        for (int i = 0; i < 200; i++) {
            int lineCount = 1 + (int) rng.bounded(5);
            StringBuilder sb = new StringBuilder();
            for (int l = 0; l < lineCount; l++) {
                int ln = (l + 1) * 10;
                String v = vars[(int) rng.bounded(vars.length)];
                switch ((int) rng.bounded(7)) {
                    case 0 -> sb.append(ln).append(" LET ").append(v).append(" = ").append(genExpr(rng, vars, nums, 2)).append('\n');
                    case 1 -> sb.append(ln).append(" PRINT \"V\", ").append(genExpr(rng, vars, nums, 1)).append('\n');
                    case 2 -> sb.append(ln).append(" IF ").append(v).append(' ')
                            .append(relops[(int) rng.bounded(relops.length)]).append(' ')
                            .append(nums[(int) rng.bounded(nums.length)]).append(" THEN ").append(ln).append('\n');
                    case 3 -> sb.append(ln).append(" REM RANDOM COMMENT ").append(i).append('\n');
                    case 4 -> sb.append(ln).append(" GOTO ").append(ln).append('\n');
                    case 5 -> sb.append(ln).append(" DATA 1, \"OK\", 2.5\n");
                    default -> sb.append(ln).append(" END\n");
                }
            }
            ASTNode ast = DartmouthBasicParser.parseDartmouthBasic(sb.toString());
            if (!"program".equals(ast.getRuleName()) || childNodes(ast, "line").size() != lineCount) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "PBT invariant failed at " + i);
            }
        }
        return Verdict.pass();
    }

    private static String genExpr(SplitMix64 rng, String[] vars, String[] nums, int depth) {
        if (depth <= 0) {
            return rng.bounded(2) == 0
                    ? vars[(int) rng.bounded(vars.length)]
                    : nums[(int) rng.bounded(nums.length)];
        }
        return switch ((int) rng.bounded(5)) {
            case 0 -> genExpr(rng, vars, nums, depth - 1) + " + " + genExpr(rng, vars, nums, depth - 1);
            case 1 -> genExpr(rng, vars, nums, depth - 1) + " * " + genExpr(rng, vars, nums, depth - 1);
            case 2 -> genExpr(rng, vars, nums, depth - 1) + " ^ " + genExpr(rng, vars, nums, depth - 1);
            case 3 -> "(" + genExpr(rng, vars, nums, depth - 1) + ")";
            default -> "SIN(" + genExpr(rng, vars, nums, depth - 1) + ")";
        };
    }

    private static Verdict testFuzz() {
        SplitMix64 rng = new SplitMix64(777777L);
        String[] chunks = {"10 ", "LET ", "X", "=", "2", "^", "-", "(", ")", "PRINT ", "REM ", "END", "\n", "\"A\"", "@", "\uD800", "\uDC00"};
        for (int i = 0; i < 10_000; i++) {
            int count = (int) rng.bounded(12);
            StringBuilder sb = new StringBuilder();
            for (int j = 0; j < count; j++) {
                sb.append(chunks[(int) rng.bounded(chunks.length)]);
            }
            try {
                DartmouthBasicParser.parseDartmouthBasic(sb.toString());
            } catch (DartmouthBasicParseException err) {
                if (err.getCode().isEmpty()) {
                    return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "empty error code");
                }
            }
        }
        return Verdict.pass();
    }

    private static List<ASTNode> childNodes(ASTNode parent, String ruleName) {
        List<ASTNode> out = new ArrayList<>();
        for (Object ch : parent.getChildren()) {
            if (ch instanceof ASTNode node && ruleName.equals(node.getRuleName())) {
                out.add(node);
            }
        }
        return out;
    }

    private static ASTNode findFirstRule(ASTNode node, String ruleName) {
        if (ruleName.equals(node.getRuleName())) {
            return node;
        }
        for (Object ch : node.getChildren()) {
            if (ch instanceof ASTNode child) {
                ASTNode found = findFirstRule(child, ruleName);
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }

    private static Verdict expectThrows(Runnable action, ErrorKind expected, String label) {
        try {
            action.run();
            return Verdict.fail(FailureIds.NO_ERROR, label + ": expected " + expected);
        } catch (DartmouthBasicParseException err) {
            if (err.getKind() != expected) {
                return Verdict.fail(FailureIds.WRONG_ERROR, label + ": got " + err.getKind());
            }
            return Verdict.pass();
        }
    }
}
