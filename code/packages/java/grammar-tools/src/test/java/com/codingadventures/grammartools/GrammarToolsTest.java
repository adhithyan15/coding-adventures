package com.codingadventures.grammartools;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;
import java.util.Set;

public final class GrammarToolsTest {

    private GrammarToolsTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();

        test(suite, "TokenGrammarParserTests/emptyInput", TokenGrammarParserTests::emptyInput);
        test(suite, "TokenGrammarParserTests/commentsAndBlanks", TokenGrammarParserTests::commentsAndBlanks);
        test(suite, "TokenGrammarParserTests/simpleRegexDefinition", TokenGrammarParserTests::simpleRegexDefinition);
        test(suite, "TokenGrammarParserTests/simpleLiteralDefinition", TokenGrammarParserTests::simpleLiteralDefinition);
        test(suite, "TokenGrammarParserTests/aliasDefinition", TokenGrammarParserTests::aliasDefinition);
        test(suite, "TokenGrammarParserTests/keywordsSection", TokenGrammarParserTests::keywordsSection);
        test(suite, "TokenGrammarParserTests/reservedKeywords", TokenGrammarParserTests::reservedKeywords);
        test(suite, "TokenGrammarParserTests/skipSection", TokenGrammarParserTests::skipSection);
        test(suite, "TokenGrammarParserTests/errorsSection", TokenGrammarParserTests::errorsSection);
        test(suite, "TokenGrammarParserTests/modeDirective", TokenGrammarParserTests::modeDirective);
        test(suite, "TokenGrammarParserTests/escapesDirective", TokenGrammarParserTests::escapesDirective);
        test(suite, "TokenGrammarParserTests/caseSensitiveDirective", TokenGrammarParserTests::caseSensitiveDirective);
        test(suite, "TokenGrammarParserTests/magicCommentVersion", TokenGrammarParserTests::magicCommentVersion);
        test(suite, "TokenGrammarParserTests/magicCommentCaseInsensitive", TokenGrammarParserTests::magicCommentCaseInsensitive);
        test(suite, "TokenGrammarParserTests/patternGroup", TokenGrammarParserTests::patternGroup);
        test(suite, "TokenGrammarParserTests/contextKeywords", TokenGrammarParserTests::contextKeywords);
        test(suite, "TokenGrammarParserTests/tokenNames", TokenGrammarParserTests::tokenNames);
        test(suite, "TokenGrammarParserTests/effectiveTokenNames", TokenGrammarParserTests::effectiveTokenNames);
        test(suite, "TokenGrammarParserTests/missingModeValue", TokenGrammarParserTests::missingModeValue);
        test(suite, "TokenGrammarParserTests/unclosedRegex", TokenGrammarParserTests::unclosedRegex);
        test(suite, "TokenGrammarParserTests/emptyPattern", TokenGrammarParserTests::emptyPattern);
        test(suite, "TokenGrammarParserTests/duplicateGroupName", TokenGrammarParserTests::duplicateGroupName);
        test(suite, "TokenGrammarParserTests/reservedGroupName", TokenGrammarParserTests::reservedGroupName);
        test(suite, "TokenGrammarParserTests/multipleDefinitions", TokenGrammarParserTests::multipleDefinitions);
        test(suite, "TokenGrammarParserTests/regexWithBrackets", TokenGrammarParserTests::regexWithBrackets);
        test(suite, "TokenGrammarParserTests/findClosingSlashSkipsEscaped", TokenGrammarParserTests::findClosingSlashSkipsEscaped);
        test(suite, "TokenGrammarParserTests/findClosingSlashSkipsBrackets", TokenGrammarParserTests::findClosingSlashSkipsBrackets);

        test(suite, "TokenGrammarValidatorTests/validGrammar", TokenGrammarValidatorTests::validGrammar);
        test(suite, "TokenGrammarValidatorTests/duplicateNames", TokenGrammarValidatorTests::duplicateNames);
        test(suite, "TokenGrammarValidatorTests/invalidRegex", TokenGrammarValidatorTests::invalidRegex);
        test(suite, "TokenGrammarValidatorTests/nonUpperCaseName", TokenGrammarValidatorTests::nonUpperCaseName);
        test(suite, "TokenGrammarValidatorTests/unknownMode", TokenGrammarValidatorTests::unknownMode);
        test(suite, "TokenGrammarValidatorTests/unknownEscapeMode", TokenGrammarValidatorTests::unknownEscapeMode);
        test(suite, "TokenGrammarValidatorTests/emptyGroup", TokenGrammarValidatorTests::emptyGroup);

        test(suite, "ParserGrammarParserTests/simpleRule", ParserGrammarParserTests::simpleRule);
        test(suite, "ParserGrammarParserTests/alternation", ParserGrammarParserTests::alternation);
        test(suite, "ParserGrammarParserTests/sequence", ParserGrammarParserTests::sequence);
        test(suite, "ParserGrammarParserTests/repetition", ParserGrammarParserTests::repetition);
        test(suite, "ParserGrammarParserTests/oneOrMore", ParserGrammarParserTests::oneOrMore);
        test(suite, "ParserGrammarParserTests/optional", ParserGrammarParserTests::optional);
        test(suite, "ParserGrammarParserTests/group", ParserGrammarParserTests::group);
        test(suite, "ParserGrammarParserTests/literal", ParserGrammarParserTests::literal);
        test(suite, "ParserGrammarParserTests/positiveLookahead", ParserGrammarParserTests::positiveLookahead);
        test(suite, "ParserGrammarParserTests/negativeLookahead", ParserGrammarParserTests::negativeLookahead);
        test(suite, "ParserGrammarParserTests/separatedRepetition", ParserGrammarParserTests::separatedRepetition);
        test(suite, "ParserGrammarParserTests/separatedRepetitionAtLeastOne", ParserGrammarParserTests::separatedRepetitionAtLeastOne);
        test(suite, "ParserGrammarParserTests/multipleRules", ParserGrammarParserTests::multipleRules);
        test(suite, "ParserGrammarParserTests/ruleReferences", ParserGrammarParserTests::ruleReferences);
        test(suite, "ParserGrammarParserTests/tokenReferences", ParserGrammarParserTests::tokenReferences);
        test(suite, "ParserGrammarParserTests/magicVersion", ParserGrammarParserTests::magicVersion);
        test(suite, "ParserGrammarParserTests/unexpectedToken", ParserGrammarParserTests::unexpectedToken);

        test(suite, "ParserGrammarValidatorTests/validGrammar", ParserGrammarValidatorTests::validGrammar);
        test(suite, "ParserGrammarValidatorTests/duplicateRuleName", ParserGrammarValidatorTests::duplicateRuleName);
        test(suite, "ParserGrammarValidatorTests/undefinedRuleRef", ParserGrammarValidatorTests::undefinedRuleRef);
        test(suite, "ParserGrammarValidatorTests/undefinedTokenRef", ParserGrammarValidatorTests::undefinedTokenRef);
        test(suite, "ParserGrammarValidatorTests/syntheticTokensAlwaysValid", ParserGrammarValidatorTests::syntheticTokensAlwaysValid);
        test(suite, "ParserGrammarValidatorTests/unreachableRule", ParserGrammarValidatorTests::unreachableRule);

        test(suite, "CrossValidatorTests/consistentGrammars", CrossValidatorTests::consistentGrammars);
        test(suite, "CrossValidatorTests/missingToken", CrossValidatorTests::missingToken);
        test(suite, "CrossValidatorTests/unusedToken", CrossValidatorTests::unusedToken);
        test(suite, "CrossValidatorTests/syntheticTokensValid", CrossValidatorTests::syntheticTokensValid);
        test(suite, "CrossValidatorTests/aliasedTokenUsed", CrossValidatorTests::aliasedTokenUsed);
        test(suite, "CrossValidatorTests/indentDedenValidInIndentMode", CrossValidatorTests::indentDedenValidInIndentMode);

        System.exit(L0Runner.runMain(suite, args));
    }

    private static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
                    } catch (RuntimeException | Error e) {
                        throw e;
                    } catch (Throwable t) {
                        throw new AssertionError(t);
                    }
                });
    }

    // =========================================================================
    // Token Grammar Parsing
    // =========================================================================

    static final class TokenGrammarParserTests {

        static void emptyInput() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("");
            expect(g.getDefinitions().isEmpty()).toBeTrue();
            expect(g.getKeywords().isEmpty()).toBeTrue();
        }

        static void commentsAndBlanks() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("# comment\n\n# another comment\n");
            expect(g.getDefinitions().isEmpty()).toBeTrue();
        }

        static void simpleRegexDefinition() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("NUMBER = /[0-9]+/\n");
            expect(g.getDefinitions().size()).toBe(1);
            TokenDefinition d = g.getDefinitions().get(0);
            expect(d.getName()).toBe("NUMBER");
            expect(d.getPattern()).toBe("[0-9]+");
            expect(d.isRegex()).toBeTrue();
            expect(d.getLineNumber()).toBe(1);
            expect(d.getAlias()).toBeNull();
        }

        static void simpleLiteralDefinition() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("PLUS = \"+\"\n");
            expect(g.getDefinitions().size()).toBe(1);
            TokenDefinition d = g.getDefinitions().get(0);
            expect(d.getName()).toBe("PLUS");
            expect(d.getPattern()).toBe("+");
            expect(d.isRegex()).toBeFalse();
        }

        static void aliasDefinition() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("STRING_DQ = /\"[^\"]*\"/ -> STRING\n");
            TokenDefinition d = g.getDefinitions().get(0);
            expect(d.getName()).toBe("STRING_DQ");
            expect(d.getAlias()).toBe("STRING");
        }

        static void keywordsSection() throws TokenGrammarError {
            String src = "NUMBER = /[0-9]+/\nkeywords:\n  if\n  else\n  while\n";
            TokenGrammar g = TokenGrammarParser.parse(src);
            expect(g.getKeywords()).toEqual(List.of("if", "else", "while"));
        }

        static void reservedKeywords() throws TokenGrammarError {
            String src = "NUMBER = /[0-9]+/\nreserved:\n  class\n  import\n";
            TokenGrammar g = TokenGrammarParser.parse(src);
            expect(g.getReservedKeywords()).toEqual(List.of("class", "import"));
        }

        static void skipSection() throws TokenGrammarError {
            String src = "NUMBER = /[0-9]+/\nskip:\n  WS = /[ \\t]+/\n  COMMENT = /\\/\\/.*/\n";
            TokenGrammar g = TokenGrammarParser.parse(src);
            expect(g.getSkipDefinitions().size()).toBe(2);
            expect(g.getSkipDefinitions().get(0).getName()).toBe("WS");
        }

        static void errorsSection() throws TokenGrammarError {
            String src = "NUMBER = /[0-9]+/\nerrors:\n  BAD_STRING = /\"[^\"\\n]*/\n";
            TokenGrammar g = TokenGrammarParser.parse(src);
            expect(g.getErrorDefinitions().size()).toBe(1);
            expect(g.getErrorDefinitions().get(0).getName()).toBe("BAD_STRING");
        }

        static void modeDirective() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("mode: indentation\nNUMBER = /[0-9]+/\n");
            expect(g.getMode()).toBe("indentation");
        }

        static void escapesDirective() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("escapes: none\nSTRING = /\"[^\"]*\"/\n");
            expect(g.getEscapeMode()).toBe("none");
        }

        static void caseSensitiveDirective() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("case_sensitive: false\nNUMBER = /[0-9]+/\n");
            expect(g.isCaseSensitive()).toBeFalse();
        }

        static void magicCommentVersion() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("# @version 2\nNUMBER = /[0-9]+/\n");
            expect(g.getVersion()).toBe(2);
        }

        static void magicCommentCaseInsensitive() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("# @case_insensitive true\nNUMBER = /[0-9]+/\n");
            expect(g.isCaseInsensitive()).toBeTrue();
        }

        static void patternGroup() throws TokenGrammarError {
            String src = "OPEN = \"<\"\ngroup tag:\n  ATTR_NAME = /[a-zA-Z]+/\n  EQUALS = \"=\"\n";
            TokenGrammar g = TokenGrammarParser.parse(src);
            expect(g.getGroups().containsKey("tag")).toBeTrue();
            expect(g.getGroups().get("tag").getDefinitions().size()).toBe(2);
        }

        static void contextKeywords() throws TokenGrammarError {
            String src = "NAME = /[a-z]+/\ncontext_keywords:\n  async\n  await\n";
            TokenGrammar g = TokenGrammarParser.parse(src);
            expect(g.getContextKeywords()).toEqual(List.of("async", "await"));
        }

        static void tokenNames() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("NUMBER = /[0-9]+/\nSTRING_DQ = /\".*\"/ -> STRING\n");
            Set<String> names = g.tokenNames();
            expect(names.contains("NUMBER")).toBeTrue();
            expect(names.contains("STRING_DQ")).toBeTrue();
            expect(names.contains("STRING")).toBeTrue();
        }

        static void effectiveTokenNames() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("NUMBER = /[0-9]+/\nSTRING_DQ = /\".*\"/ -> STRING\n");
            Set<String> names = g.effectiveTokenNames();
            expect(names.contains("NUMBER")).toBeTrue();
            expect(names.contains("STRING_DQ")).toBeFalse();
            expect(names.contains("STRING")).toBeTrue();
        }

        static void missingModeValue() {
            expectThrown(() -> TokenGrammarParser.parse("mode:\n")).toThrow(TokenGrammarError.class);
        }

        static void unclosedRegex() {
            expectThrown(() -> TokenGrammarParser.parse("BAD = /unclosed\n")).toThrow(TokenGrammarError.class);
        }

        static void emptyPattern() {
            expectThrown(() -> TokenGrammarParser.parse("BAD = //\n")).toThrow(TokenGrammarError.class);
        }

        static void duplicateGroupName() {
            String src = "group tag:\n  A = \"a\"\ngroup tag:\n  B = \"b\"\n";
            expectThrown(() -> TokenGrammarParser.parse(src)).toThrow(TokenGrammarError.class);
        }

        static void reservedGroupName() {
            expectThrown(() -> TokenGrammarParser.parse("group default:\n  A = \"a\"\n")).toThrow(TokenGrammarError.class);
        }

        static void multipleDefinitions() throws TokenGrammarError {
            String src = "NUMBER = /[0-9]+/\nPLUS = \"+\"\nMINUS = \"-\"\n";
            TokenGrammar g = TokenGrammarParser.parse(src);
            expect(g.getDefinitions().size()).toBe(3);
        }

        static void regexWithBrackets() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("REGEX = /[a/b]+/\n");
            expect(g.getDefinitions().get(0).getPattern()).toBe("[a/b]+");
        }

        static void findClosingSlashSkipsEscaped() {
            expect(TokenGrammarParser.findClosingSlash("/ab\\/cd/")).toBe(7);
        }

        static void findClosingSlashSkipsBrackets() {
            expect(TokenGrammarParser.findClosingSlash("/[a/b]/")).toBe(6);
        }
    }

    // =========================================================================
    // Token Grammar Validation
    // =========================================================================

    static final class TokenGrammarValidatorTests {

        static void validGrammar() throws TokenGrammarError {
            TokenGrammar g = TokenGrammarParser.parse("NUMBER = /[0-9]+/\nPLUS = \"+\"\n");
            List<String> issues = TokenGrammarValidator.validate(g);
            expect(issues.isEmpty()).toBeTrue();
        }

        static void duplicateNames() throws TokenGrammarError {
            TokenGrammar g = new TokenGrammar();
            g.getDefinitions().add(new TokenDefinition("NUM", "[0-9]+", true, 1));
            g.getDefinitions().add(new TokenDefinition("NUM", "[0-9]+", true, 2));
            List<String> issues = TokenGrammarValidator.validate(g);
            expect(issues.stream().anyMatch(s -> s.contains("Duplicate"))).toBeTrue();
        }

        static void invalidRegex() throws TokenGrammarError {
            TokenGrammar g = new TokenGrammar();
            g.getDefinitions().add(new TokenDefinition("BAD", "[unclosed", true, 1));
            List<String> issues = TokenGrammarValidator.validate(g);
            expect(issues.stream().anyMatch(s -> s.contains("Invalid regex"))).toBeTrue();
        }

        static void nonUpperCaseName() throws TokenGrammarError {
            TokenGrammar g = new TokenGrammar();
            g.getDefinitions().add(new TokenDefinition("number", "[0-9]+", true, 1));
            List<String> issues = TokenGrammarValidator.validate(g);
            expect(issues.stream().anyMatch(s -> s.contains("UPPER_CASE"))).toBeTrue();
        }

        static void unknownMode() {
            TokenGrammar g = new TokenGrammar();
            g.setMode("unknown_mode");
            List<String> issues = TokenGrammarValidator.validate(g);
            expect(issues.stream().anyMatch(s -> s.contains("Unknown lexer mode"))).toBeTrue();
        }

        static void unknownEscapeMode() {
            TokenGrammar g = new TokenGrammar();
            g.setEscapeMode("bad");
            List<String> issues = TokenGrammarValidator.validate(g);
            expect(issues.stream().anyMatch(s -> s.contains("Unknown escape mode"))).toBeTrue();
        }

        static void emptyGroup() throws TokenGrammarError {
            TokenGrammar g = new TokenGrammar();
            g.getGroups().put("empty", new PatternGroup("empty", List.of()));
            List<String> issues = TokenGrammarValidator.validate(g);
            expect(issues.stream().anyMatch(s -> s.contains("Empty pattern group"))).toBeTrue();
        }
    }

    // =========================================================================
    // Parser Grammar Parsing
    // =========================================================================

    static final class ParserGrammarParserTests {

        static void simpleRule() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("program = statement ;");
            expect(g.getRules().size()).toBe(1);
            expect(g.getRules().get(0).name()).toBe("program");
        }

        static void alternation() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("expr = NUMBER | NAME ;");
            GrammarElement body = g.getRules().get(0).body();
            expect(body).toBeInstanceOf(GrammarElement.Alternation.class);
            expect(((GrammarElement.Alternation) body).choices().size()).toBe(2);
        }

        static void sequence() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("assign = NAME EQUALS NUMBER SEMI ;");
            GrammarElement body = g.getRules().get(0).body();
            expect(body).toBeInstanceOf(GrammarElement.Sequence.class);
        }

        static void repetition() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("list = { item } ;");
            GrammarElement body = g.getRules().get(0).body();
            expect(body).toBeInstanceOf(GrammarElement.Repetition.class);
        }

        static void oneOrMore() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("list = { item }+ ;");
            GrammarElement body = g.getRules().get(0).body();
            expect(body).toBeInstanceOf(GrammarElement.OneOrMoreRepetition.class);
        }

        static void optional() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("call = NAME LPAREN [ args ] RPAREN ;");
            GrammarElement body = g.getRules().get(0).body();
            expect(body).toBeInstanceOf(GrammarElement.Sequence.class);
        }

        static void group() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("expr = term (PLUS | MINUS) term ;");
            GrammarElement body = g.getRules().get(0).body();
            expect(body).toBeInstanceOf(GrammarElement.Sequence.class);
        }

        static void literal() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("op = \"+\" ;");
            GrammarElement body = g.getRules().get(0).body();
            expect(body).toBeInstanceOf(GrammarElement.Literal.class);
            expect(((GrammarElement.Literal) body).value()).toBe("+");
        }

        static void positiveLookahead() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("check = &NUMBER item ;");
            GrammarElement body = g.getRules().get(0).body();
            expect(body).toBeInstanceOf(GrammarElement.Sequence.class);
        }

        static void negativeLookahead() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("check = !NUMBER item ;");
            GrammarElement body = g.getRules().get(0).body();
            expect(body).toBeInstanceOf(GrammarElement.Sequence.class);
        }

        static void separatedRepetition() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("args = { expr // COMMA } ;");
            GrammarElement body = g.getRules().get(0).body();
            expect(body).toBeInstanceOf(GrammarElement.SeparatedRepetition.class);
            GrammarElement.SeparatedRepetition sep = (GrammarElement.SeparatedRepetition) body;
            expect(sep.atLeastOne()).toBeFalse();
        }

        static void separatedRepetitionAtLeastOne() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("args = { expr // COMMA }+ ;");
            GrammarElement body = g.getRules().get(0).body();
            expect(body).toBeInstanceOf(GrammarElement.SeparatedRepetition.class);
            expect(((GrammarElement.SeparatedRepetition) body).atLeastOne()).toBeTrue();
        }

        static void multipleRules() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("a = NUMBER ;\nb = NAME ;");
            expect(g.getRules().size()).toBe(2);
        }

        static void ruleReferences() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("program = { statement } ;\nstatement = expr SEMI ;");
            expect(g.ruleReferences().contains("statement")).toBeTrue();
            expect(g.ruleReferences().contains("expr")).toBeTrue();
        }

        static void tokenReferences() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("assign = NAME EQUALS NUMBER ;");
            Set<String> refs = g.tokenReferences();
            expect(refs.contains("NAME")).toBeTrue();
            expect(refs.contains("EQUALS")).toBeTrue();
            expect(refs.contains("NUMBER")).toBeTrue();
        }

        static void magicVersion() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("# @version 3\nexpr = NUMBER ;");
            expect(g.getVersion()).toBe(3);
        }

        static void unexpectedToken() {
            expectThrown(() -> ParserGrammarParser.parse("123")).toThrow(ParserGrammarError.class);
        }
    }

    // =========================================================================
    // Parser Grammar Validation
    // =========================================================================

    static final class ParserGrammarValidatorTests {

        static void validGrammar() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("program = { statement } ;\nstatement = NUMBER ;");
            List<String> issues = ParserGrammarValidator.validate(g, null);
            expect(issues.isEmpty()).toBeTrue();
        }

        static void duplicateRuleName() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("a = NUMBER ;\na = NAME ;");
            List<String> issues = ParserGrammarValidator.validate(g, null);
            expect(issues.stream().anyMatch(s -> s.contains("Duplicate rule name"))).toBeTrue();
        }

        static void undefinedRuleRef() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("program = undefined_rule ;");
            List<String> issues = ParserGrammarValidator.validate(g, null);
            expect(issues.stream().anyMatch(s -> s.contains("Undefined rule reference"))).toBeTrue();
        }

        static void undefinedTokenRef() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("program = NONEXISTENT ;");
            Set<String> tokenNames = Set.of("NUMBER", "NAME");
            List<String> issues = ParserGrammarValidator.validate(g, tokenNames);
            expect(issues.stream().anyMatch(s -> s.contains("Undefined token reference"))).toBeTrue();
        }

        static void syntheticTokensAlwaysValid() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("program = NEWLINE EOF ;");
            List<String> issues = ParserGrammarValidator.validate(g, Set.of());
            expect(issues.stream().anyMatch(s -> s.contains("Undefined token"))).toBeFalse();
        }

        static void unreachableRule() throws ParserGrammarError {
            ParserGrammar g = ParserGrammarParser.parse("start = NUMBER ;\nunused = NAME ;");
            List<String> issues = ParserGrammarValidator.validate(g, null);
            expect(issues.stream().anyMatch(s -> s.contains("unreachable"))).toBeTrue();
        }
    }

    // =========================================================================
    // Cross Validation
    // =========================================================================

    static final class CrossValidatorTests {

        static void consistentGrammars() throws Exception {
            TokenGrammar tg = TokenGrammarParser.parse("NUMBER = /[0-9]+/\nNAME = /[a-z]+/\n");
            ParserGrammar pg = ParserGrammarParser.parse("expr = NUMBER | NAME ;");
            List<String> issues = CrossValidator.crossValidate(tg, pg);
            expect(issues.isEmpty()).toBeTrue();
        }

        static void missingToken() throws Exception {
            TokenGrammar tg = TokenGrammarParser.parse("NUMBER = /[0-9]+/\n");
            ParserGrammar pg = ParserGrammarParser.parse("expr = NUMBER | NONEXISTENT ;");
            List<String> issues = CrossValidator.crossValidate(tg, pg);
            expect(issues.stream().anyMatch(s -> s.startsWith("Error:") && s.contains("NONEXISTENT"))).toBeTrue();
        }

        static void unusedToken() throws Exception {
            TokenGrammar tg = TokenGrammarParser.parse("NUMBER = /[0-9]+/\nUNUSED = \"~\"\n");
            ParserGrammar pg = ParserGrammarParser.parse("expr = NUMBER ;");
            List<String> issues = CrossValidator.crossValidate(tg, pg);
            expect(issues.stream().anyMatch(s -> s.startsWith("Warning:") && s.contains("UNUSED"))).toBeTrue();
        }

        static void syntheticTokensValid() throws Exception {
            TokenGrammar tg = TokenGrammarParser.parse("NUMBER = /[0-9]+/\n");
            ParserGrammar pg = ParserGrammarParser.parse("program = NUMBER NEWLINE EOF ;");
            List<String> issues = CrossValidator.crossValidate(tg, pg);
            expect(issues.stream().anyMatch(s -> s.contains("NEWLINE") || s.contains("EOF"))).toBeFalse();
        }

        static void aliasedTokenUsed() throws Exception {
            TokenGrammar tg = TokenGrammarParser.parse("STRING_DQ = /\"[^\"]*\"/ -> STRING\n");
            ParserGrammar pg = ParserGrammarParser.parse("value = STRING ;");
            List<String> issues = CrossValidator.crossValidate(tg, pg);
            expect(issues.stream().anyMatch(s -> s.startsWith("Warning:"))).toBeFalse();
        }

        static void indentDedenValidInIndentMode() throws Exception {
            TokenGrammar tg = TokenGrammarParser.parse("mode: indentation\nNUMBER = /[0-9]+/\n");
            ParserGrammar pg = ParserGrammarParser.parse("block = INDENT { NUMBER } DEDENT ;");
            List<String> issues = CrossValidator.crossValidate(tg, pg);
            expect(issues.stream().anyMatch(s -> s.contains("INDENT") || s.contains("DEDENT"))).toBeFalse();
        }
    }
}
