package com.codingadventures.dartmouthbasiclexer;

import com.codingadventures.grammartools.TokenGrammar;
import com.codingadventures.grammartools.TokenGrammarError;
import com.codingadventures.grammartools.TokenGrammarParser;
import com.codingadventures.lexer.GrammarLexer;
import com.codingadventures.lexer.LexerError;
import com.codingadventures.lexer.Token;
import com.codingadventures.lexer.TokenType;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

public final class DartmouthBasicLexer {
    private static final TokenGrammar TOKEN_GRAMMAR = loadTokenGrammarFromResource();
    private static final Set<String> UPPERCASE_KEYWORDS = buildUppercaseKeywords(TOKEN_GRAMMAR);

    private DartmouthBasicLexer() {}

    public static TokenGrammar loadTokenGrammar() {
        return TOKEN_GRAMMAR;
    }

    public static GrammarLexer createDartmouthBasicLexer() {
        return new GrammarLexer(TOKEN_GRAMMAR);
    }

    public static List<Token> relabelLineNumbers(List<Token> tokens) {
        validateTokenList(tokens);
        List<Token> result = new ArrayList<>(tokens.size());
        boolean atLineStart = true;
        for (Token token : tokens) {
            Token current = token;
            String typeName = token.effectiveTypeName();
            if (atLineStart && Constants.TOKEN_TYPE_NUMBER.equals(typeName)) {
                current = new Token(
                        TokenType.GRAMMAR,
                        token.getValue(),
                        token.getLine(),
                        token.getColumn(),
                        Constants.TOKEN_TYPE_LINE_NUM,
                        token.getFlags());
                atLineStart = false;
            } else if (atLineStart) {
                atLineStart = false;
            }
            if (Constants.TOKEN_TYPE_NEWLINE.equals(current.effectiveTypeName())) {
                atLineStart = true;
            }
            result.add(current);
        }
        return List.copyOf(result);
    }

    public static List<Token> suppressRemContent(List<Token> tokens) {
        validateTokenList(tokens);
        List<Token> result = new ArrayList<>(tokens.size());
        boolean suppressing = false;
        for (Token token : tokens) {
            String typeName = token.effectiveTypeName();
            if (suppressing) {
                if (Constants.TOKEN_TYPE_NEWLINE.equals(typeName)) {
                    suppressing = false;
                    result.add(token);
                }
                continue;
            }
            result.add(token);
            if (Constants.TOKEN_TYPE_KEYWORD.equals(typeName)
                    && Constants.KEYWORD_REM.equals(token.getValue().toUpperCase(java.util.Locale.ROOT))) {
                suppressing = true;
            }
        }
        return List.copyOf(result);
    }

    public static List<Token> tokenizeDartmouthBasic(String source) {
        validateSource(source);
        List<Token> raw;
        try {
            raw = createDartmouthBasicLexer().tokenize(source);
        } catch (LexerError error) {
            throw DartmouthBasicLexerException.lexicalError();
        }
        List<Token> normalized = promoteAndNormalizeKeywords(raw);
        List<Token> relabeled = relabelLineNumbers(normalized);
        List<Token> filtered = suppressRemContent(relabeled);
        for (Token token : filtered) {
            if (Constants.TOKEN_TYPE_UNKNOWN.equals(token.effectiveTypeName())) {
                throw DartmouthBasicLexerException.lexicalError();
            }
        }
        return filtered;
    }

    private static Set<String> buildUppercaseKeywords(TokenGrammar grammar) {
        Set<String> set = new HashSet<>();
        for (String keyword : grammar.getKeywords()) {
            set.add(keyword.toUpperCase(Locale.ROOT));
        }
        return Set.copyOf(set);
    }

    private static List<Token> promoteAndNormalizeKeywords(List<Token> tokens) {
        List<Token> result = new ArrayList<>(tokens.size());
        for (Token token : tokens) {
            String typeName = token.effectiveTypeName();
            if (Constants.TOKEN_TYPE_NAME.equals(typeName) || Constants.TOKEN_TYPE_KEYWORD.equals(typeName)) {
                String upper = token.getValue().toUpperCase(Locale.ROOT);
                if (Constants.TOKEN_TYPE_KEYWORD.equals(typeName) || UPPERCASE_KEYWORDS.contains(upper)) {
                    result.add(new Token(TokenType.KEYWORD, upper, token.getLine(), token.getColumn(),
                            Constants.TOKEN_TYPE_KEYWORD, token.getFlags()));
                    continue;
                }
            }
            result.add(token);
        }
        return result;
    }

    private static void validateSource(String source) {
        if (source == null) {
            throw DartmouthBasicLexerException.nullInput();
        }
        int length = source.length();
        if (length > Constants.MAX_SOURCE_LENGTH) {
            throw DartmouthBasicLexerException.sourceTooLarge();
        }
        int index = 0;
        while (index < length) {
            char unit = source.charAt(index);
            if (isHighSurrogate(unit)) {
                if (index + 1 >= length || !isLowSurrogate(source.charAt(index + 1))) {
                    throw DartmouthBasicLexerException.invalidSurrogates();
                }
                index += 2;
            } else if (isLowSurrogate(unit)) {
                throw DartmouthBasicLexerException.invalidSurrogates();
            } else {
                index += 1;
            }
        }
    }

    private static void validateTokenList(List<Token> tokens) {
        if (tokens == null) {
            throw DartmouthBasicLexerException.nullInput();
        }
        for (Token token : tokens) {
            if (token == null) {
                throw DartmouthBasicLexerException.nullInput();
            }
        }
    }

    private static boolean isHighSurrogate(char unit) {
        return unit >= Constants.HIGH_SURROGATE_START && unit <= Constants.HIGH_SURROGATE_END;
    }

    private static boolean isLowSurrogate(char unit) {
        return unit >= Constants.LOW_SURROGATE_START && unit <= Constants.LOW_SURROGATE_END;
    }

    private static TokenGrammar loadTokenGrammarFromResource() {
        try (InputStream stream = DartmouthBasicLexer.class.getClassLoader()
                .getResourceAsStream(Constants.TOKENS_RESOURCE)) {
            if (stream == null) {
                throw DartmouthBasicLexerException.grammarLoadFailed();
            }
            String text = new String(stream.readAllBytes(), StandardCharsets.UTF_8);
            return TokenGrammarParser.parse(text);
        } catch (IOException | TokenGrammarError error) {
            throw DartmouthBasicLexerException.grammarLoadFailed();
        }
    }
}
