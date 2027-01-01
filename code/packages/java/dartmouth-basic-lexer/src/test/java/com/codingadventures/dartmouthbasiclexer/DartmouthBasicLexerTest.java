package com.codingadventures.dartmouthbasiclexer;

import com.codingadventures.lexer.Token;
import com.codingadventures.lexer.TokenType;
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
import java.util.List;
import java.util.Map;

public final class DartmouthBasicLexerTest {
    private static final Path CORPUS_PATH = Path.of("../../../specs/fixtures/dartmouth-basic-v1/cases.json");

    private DartmouthBasicLexerTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        suite.add("sealed-exceptions/payload-blind", ctx -> testSealedExceptions());
        suite.add("hooks/relabel-and-suppress-rem", ctx -> testHooks());
        suite.add("corpus/dartmouth-basic-v1", ctx -> testCorpus());
        suite.add("security/5-class-showcase", ctx -> testSecurityShowcase());
        suite.add("pbt/splitmix64-200", ctx -> testPbt());
        suite.add("fuzz/mutation-10000", ctx -> testFuzz());
        System.exit(L0Runner.runMain(suite, args));
    }

    private static Verdict testSealedExceptions() {
        List<DartmouthBasicLexerException> variants = List.of(
                DartmouthBasicLexerException.nullInput(),
                DartmouthBasicLexerException.sourceTooLarge(),
                DartmouthBasicLexerException.invalidSurrogates(),
                DartmouthBasicLexerException.lexicalError(),
                DartmouthBasicLexerException.grammarLoadFailed());
        for (DartmouthBasicLexerException err : variants) {
            String mapped = switch (err) {
                case DartmouthBasicLexerException.NullInputException e -> "NULL_INPUT";
                case DartmouthBasicLexerException.SourceTooLargeException e -> "SOURCE_TOO_LARGE";
                case DartmouthBasicLexerException.InvalidSurrogatesException e -> "INVALID_SURROGATES";
                case DartmouthBasicLexerException.LexicalErrorException e -> "LEXICAL_ERROR";
                case DartmouthBasicLexerException.GrammarLoadFailedException e -> "GRAMMAR_LOAD_FAILED";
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
        if (DartmouthBasicLexer.loadTokenGrammar().getDefinitions().isEmpty()) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "empty grammar");
        }
        return Verdict.pass();
    }

    private static Verdict testHooks() {
        // Null checks
        Verdict nullCheck = expectThrows(
                () -> DartmouthBasicLexer.relabelLineNumbers(null),
                ErrorKind.NULL_INPUT,
                "relabel null");
        if (!nullCheck.isPass()) return nullCheck;
        nullCheck = expectThrows(
                () -> DartmouthBasicLexer.suppressRemContent(null),
                ErrorKind.NULL_INPUT,
                "suppress null");
        if (!nullCheck.isPass()) return nullCheck;
        List<Token> listWithNull = new ArrayList<>();
        listWithNull.add(null);
        nullCheck = expectThrows(
                () -> DartmouthBasicLexer.relabelLineNumbers(listWithNull),
                ErrorKind.NULL_INPUT,
                "relabel null element");
        if (!nullCheck.isPass()) return nullCheck;
        nullCheck = expectThrows(
                () -> DartmouthBasicLexer.suppressRemContent(listWithNull),
                ErrorKind.NULL_INPUT,
                "suppress null element");
        if (!nullCheck.isPass()) return nullCheck;

        // Blank line + line-leading NUMBER vs inline NUMBER
        List<Token> sample = List.of(
                new Token(TokenType.GRAMMAR, "\n", 1, 1, "NEWLINE"),
                new Token(TokenType.GRAMMAR, "10", 2, 1, "NUMBER"),
                new Token(TokenType.GRAMMAR, "20", 2, 4, "NUMBER"),
                new Token(TokenType.GRAMMAR, "\n", 2, 7, "NEWLINE"),
                new Token(TokenType.EOF, "", 3, 1, "EOF"));
        List<Token> relabeled = DartmouthBasicLexer.relabelLineNumbers(sample);
        if (!"LINE_NUM".equals(relabeled.get(1).effectiveTypeName())
                || !"NUMBER".equals(relabeled.get(2).effectiveTypeName())) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "relabelLineNumbers wrong promotion");
        }

        // Unterminated REM drops comment tokens and trailing EOF
        List<Token> remNoNl = DartmouthBasicLexer.tokenizeDartmouthBasic("10 rem @#$ COMMENT");
        if (remNoNl.size() != 2
                || !"LINE_NUM".equals(remNoNl.get(0).effectiveTypeName())
                || !"KEYWORD".equals(remNoNl.get(1).effectiveTypeName())
                || !"REM".equals(remNoNl.get(1).getValue())) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unterminated REM mismatch: " + remNoNl);
        }
        // Lowercase keyword normalization and string case preservation
        List<Token> mixed = DartmouthBasicLexer.tokenizeDartmouthBasic("10 print \"Hello World\"\n");
        if (!"PRINT".equals(mixed.get(1).getValue()) || !"\"Hello World\"".equals(mixed.get(2).getValue())) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "case handling mismatch: " + mixed);
        }
        return Verdict.pass();
    }

    @SuppressWarnings("unchecked")
    private static Verdict testCorpus() {
        Map<String, Object> doc;
        try {
            byte[] raw = Files.readAllBytes(CORPUS_PATH);
            doc = (Map<String, Object>) StrictJson.parse(raw);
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
            Boolean skipLexer = (Boolean) c.get("skip_lexer_check");
            String outcome = (String) c.get("outcome");
            if (Boolean.TRUE.equals(skipLexer)) {
                if ("error".equals(outcome) && "lexicalError".equals(c.get("error_kind"))) {
                    Verdict v = expectThrows(
                            () -> DartmouthBasicLexer.tokenizeDartmouthBasic(source),
                            ErrorKind.LEXICAL_ERROR,
                            id);
                    if (!v.isPass()) return v;
                }
                continue;
            }
            List<Token> actual = DartmouthBasicLexer.tokenizeDartmouthBasic(source);
            Object expectedTokensObj = c.get("expected_tokens");
            if (expectedTokensObj instanceof List<?> expectedList) {
                if (actual.size() != expectedList.size()) {
                    return Verdict.fail(FailureIds.CORPUS_MISMATCH, id + " token count mismatch");
                }
                for (int i = 0; i < actual.size(); i++) {
                    Map<String, Object> exp = (Map<String, Object>) expectedList.get(i);
                    String expType = (String) exp.get("type");
                    String expVal = (String) exp.get("value");
                    String normExpVal = "\\n".equals(expVal) ? "\n" : expVal;
                    Token tok = actual.get(i);
                    if (!expType.equals(tok.effectiveTypeName()) || !normExpVal.equals(tok.getValue())) {
                        return Verdict.fail(
                                FailureIds.CORPUS_MISMATCH,
                                id + " token[" + i + "] mismatch: " + tok);
                    }
                }
            } else if (actual.isEmpty()) {
                return Verdict.fail(FailureIds.CORPUS_MISMATCH, id + " produced empty tokens");
            }
        }
        return Verdict.pass();
    }

    private static Verdict testSecurityShowcase() {
        // 1. Source length cap
        Verdict v = expectThrows(
                () -> DartmouthBasicLexer.tokenizeDartmouthBasic(null),
                ErrorKind.NULL_INPUT,
                "null source");
        if (!v.isPass()) return v;
        String oversized = " ".repeat(Constants.MAX_SOURCE_LENGTH + 1);
        v = expectThrows(
                () -> DartmouthBasicLexer.tokenizeDartmouthBasic(oversized),
                ErrorKind.SOURCE_TOO_LARGE,
                "oversized source");
        if (!v.isPass()) return v;

        // 2. UTF-16 scalar validation
        List<Token> astral = DartmouthBasicLexer.tokenizeDartmouthBasic("10 PRINT \"\uD83C\uDF89\"\n");
        if (astral.size() != 5) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "valid surrogate pair failed");
        }
        for (String bad : List.of("10 PRINT \"\uD800\"\n", "10 PRINT \"\uD800", "10 PRINT \"\uDC00\"\n")) {
            v = expectThrows(
                    () -> DartmouthBasicLexer.tokenizeDartmouthBasic(bad),
                    ErrorKind.INVALID_SURROGATES,
                    "lone surrogate");
            if (!v.isPass()) return v;
        }

        // 3. Zero payload reflection
        String canary = "CANARY_LEXER_SECRET_9911";
        try {
            DartmouthBasicLexer.tokenizeDartmouthBasic("10 LET X = \"" + canary + "\" @\n");
            return Verdict.fail(FailureIds.NO_ERROR, "expected lexical error");
        } catch (DartmouthBasicLexerException err) {
            if (err.getKind() != ErrorKind.LEXICAL_ERROR) {
                return Verdict.fail(FailureIds.WRONG_ERROR, "expected LEXICAL_ERROR");
            }
            if (err.getMessage().contains(canary) || err.getDiagnostic().contains(canary)) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "payload reflected in error");
            }
        }

        // 4. Residual UNKNOWN rejected outside REM, allowed inside REM
        List<Token> remWithAt = DartmouthBasicLexer.tokenizeDartmouthBasic("10 REM @ ~ `\n");
        if (remWithAt.size() != 4) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "REM should suppress unknown chars");
        }

        // 5. Immutability
        try {
            remWithAt.clear();
            return Verdict.fail(FailureIds.NO_ERROR, "expected unmodifiable token list");
        } catch (UnsupportedOperationException expected) {
            return Verdict.pass();
        }
    }

    private static Verdict testPbt() {
        SplitMix64 rng = new SplitMix64(20270101L);
        String[] vars = {"A", "B", "X", "Y", "I"};
        String[] keywords = {"LET", "PRINT", "GOTO", "END", "STOP"};
        for (int i = 0; i < 200; i++) {
            int ln = (i + 1) * 10;
            String kw = keywords[(int) rng.bounded(keywords.length)];
            String var = vars[(int) rng.bounded(vars.length)];
            String src = switch (kw) {
                case "LET" -> ln + " " + kw + " " + var + " = " + rng.bounded(100) + "\n";
                case "PRINT" -> ln + " " + kw + " " + var + "\n";
                case "GOTO" -> ln + " " + kw + " " + ln + "\n";
                default -> ln + " " + kw + "\n";
            };
            List<Token> tokens = DartmouthBasicLexer.tokenizeDartmouthBasic(src);
            if (!"LINE_NUM".equals(tokens.get(0).effectiveTypeName())
                    || !"KEYWORD".equals(tokens.get(1).effectiveTypeName())
                    || !kw.equals(tokens.get(1).getValue())
                    || !"EOF".equals(tokens.get(tokens.size() - 1).effectiveTypeName())) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "PBT invariant failed at " + i);
            }
        }
        return Verdict.pass();
    }

    private static Verdict testFuzz() {
        SplitMix64 rng = new SplitMix64(909090L);
        String[] chunks = {"10 ", "let ", "X", "=", "2", "^", "-", "(", ")", "REM ", "@", "\n", "\uD800", "\uDC00", "\"A\""};
        for (int i = 0; i < 10_000; i++) {
            int count = (int) rng.bounded(10);
            StringBuilder sb = new StringBuilder();
            for (int j = 0; j < count; j++) {
                sb.append(chunks[(int) rng.bounded(chunks.length)]);
            }
            try {
                DartmouthBasicLexer.tokenizeDartmouthBasic(sb.toString());
            } catch (DartmouthBasicLexerException err) {
                if (err.getCode().isEmpty()) {
                    return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "empty error code");
                }
            }
        }
        return Verdict.pass();
    }

    private static Verdict expectThrows(Runnable action, ErrorKind expected, String label) {
        try {
            action.run();
            return Verdict.fail(FailureIds.NO_ERROR, label + ": expected " + expected);
        } catch (DartmouthBasicLexerException err) {
            if (err.getKind() != expected) {
                return Verdict.fail(FailureIds.WRONG_ERROR, label + ": got " + err.getKind());
            }
            return Verdict.pass();
        }
    }
}
