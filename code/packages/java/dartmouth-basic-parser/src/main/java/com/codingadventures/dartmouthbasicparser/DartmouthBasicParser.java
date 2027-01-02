package com.codingadventures.dartmouthbasicparser;

import com.codingadventures.dartmouthbasiclexer.DartmouthBasicLexer;
import com.codingadventures.dartmouthbasiclexer.DartmouthBasicLexerException;
import com.codingadventures.grammartools.ParserGrammar;
import com.codingadventures.grammartools.ParserGrammarError;
import com.codingadventures.grammartools.ParserGrammarParser;
import com.codingadventures.lexer.Token;
import com.codingadventures.parser.ASTNode;
import com.codingadventures.parser.GrammarParseError;
import com.codingadventures.parser.GrammarParser;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.List;

public final class DartmouthBasicParser {
    private static final ParserGrammar PARSER_GRAMMAR = loadParserGrammarFromResource();

    private final List<Token> tokens;

    public DartmouthBasicParser(String source) {
        this.tokens = prepareTokens(tokenizeValidated(source));
    }

    private DartmouthBasicParser(List<Token> tokens, boolean direct) {
        this.tokens = prepareTokens(tokens);
    }

    public static DartmouthBasicParser fromTokens(List<Token> tokens) {
        return new DartmouthBasicParser(tokens, true);
    }

    public static ParserGrammar loadParserGrammar() {
        return PARSER_GRAMMAR;
    }

    public static ASTNode parseDartmouthBasic(String source) {
        return new DartmouthBasicParser(source).parse();
    }

    public static ASTNode parseDartmouthBasicTokens(List<Token> tokens) {
        return fromTokens(tokens).parse();
    }

    public List<Token> getTokens() {
        return tokens;
    }

    public ASTNode parse() {
        if (tokens.isEmpty()) {
            throw DartmouthBasicParseException.syntaxError();
        }
        GrammarParser parser = new GrammarParser(PARSER_GRAMMAR);
        ASTNode root;
        try {
            root = parser.parse(tokens);
        } catch (GrammarParseError error) {
            throw DartmouthBasicParseException.syntaxError();
        } catch (StackOverflowError error) {
            throw DartmouthBasicParseException.nestingTooDeep();
        }
        int consumed = countConsumedTokens(root);
        int nonEof = countLeadingNonEofTokens(tokens);
        if (consumed != nonEof) {
            throw DartmouthBasicParseException.syntaxError();
        }
        // GrammarParser double-wraps the start rule node (program -> [program -> ...]); unwrap once.
        if (root.getChildren().size() == 1
                && root.getChildren().get(0) instanceof ASTNode inner
                && root.getRuleName().equals(inner.getRuleName())) {
            return inner;
        }
        return root;
    }

    private static int countConsumedTokens(ASTNode node) {
        int count = 0;
        for (Object child : node.getChildren()) {
            if (child instanceof Token) {
                count += 1;
            } else if (child instanceof ASTNode nested) {
                count += countConsumedTokens(nested);
            }
        }
        return count;
    }

    private static int countLeadingNonEofTokens(List<Token> tokens) {
        int count = 0;
        for (Token token : tokens) {
            if (Constants.TOKEN_TYPE_EOF.equals(token.effectiveTypeName())) {
                break;
            }
            count += 1;
        }
        return count;
    }

    private static List<Token> tokenizeValidated(String source) {
        validateSource(source);
        try {
            return DartmouthBasicLexer.tokenizeDartmouthBasic(source);
        } catch (DartmouthBasicLexerException error) {
            throw error.getKind() == com.codingadventures.dartmouthbasiclexer.ErrorKind.LEXICAL_ERROR
                    ? DartmouthBasicParseException.lexicalError()
                    : DartmouthBasicParseException.grammarLoadFailed();
        }
    }

    private static void validateSource(String source) {
        if (source == null) {
            throw DartmouthBasicParseException.nullInput();
        }
        int length = source.length();
        if (length > Constants.MAX_SOURCE_LENGTH) {
            throw DartmouthBasicParseException.sourceTooLarge();
        }
        int index = 0;
        while (index < length) {
            char unit = source.charAt(index);
            if (isHighSurrogate(unit)) {
                if (index + 1 >= length || !isLowSurrogate(source.charAt(index + 1))) {
                    throw DartmouthBasicParseException.invalidSurrogates();
                }
                index += 2;
            } else if (isLowSurrogate(unit)) {
                throw DartmouthBasicParseException.invalidSurrogates();
            } else {
                index += 1;
            }
        }
    }

    private static List<Token> prepareTokens(List<Token> tokens) {
        if (tokens == null) {
            throw DartmouthBasicParseException.nullInput();
        }
        if (tokens.size() > Constants.MAX_TOKEN_COUNT) {
            throw DartmouthBasicParseException.tokenCountExceeded();
        }
        for (Token token : tokens) {
            if (token == null) {
                throw DartmouthBasicParseException.nullInput();
            }
        }
        List<Token> snapshot = List.copyOf(tokens);
        validateTokens(snapshot);
        return snapshot;
    }

    private static void validateTokens(List<Token> tokens) {
        int parenDepth = 0;
        int caretChain = 0;
        int minusChain = 0;
        boolean prevWasExprValue = false;
        boolean atLineStart = true;
        Deque<Integer> caretStack = new ArrayDeque<>();

        for (Token token : tokens) {
            String type = token.effectiveTypeName();
            if (Constants.TOKEN_TYPE_NEWLINE.equals(type)) {
                if (atLineStart) {
                    throw DartmouthBasicParseException.syntaxError();
                }
                caretChain = 0;
                minusChain = 0;
                prevWasExprValue = false;
                atLineStart = true;
                continue;
            }
            if (!Constants.TOKEN_TYPE_EOF.equals(type)) {
                atLineStart = false;
            }
            if (Constants.TOKEN_TYPE_LPAREN.equals(type)) {
                caretStack.push(caretChain);
                caretChain = 0;
                minusChain = 0;
                prevWasExprValue = false;
                parenDepth += 1;
                if (parenDepth > Constants.MAX_NESTING_DEPTH) {
                    throw DartmouthBasicParseException.nestingTooDeep();
                }
            } else if (Constants.TOKEN_TYPE_RPAREN.equals(type)) {
                minusChain = 0;
                if (parenDepth > 0) {
                    parenDepth -= 1;
                    caretChain = caretStack.pop();
                } else {
                    caretChain = 0;
                }
                prevWasExprValue = true;
            } else if (Constants.TOKEN_TYPE_CARET.equals(type)) {
                minusChain = 0;
                caretChain += 1;
                prevWasExprValue = false;
                if (parenDepth + caretChain > Constants.MAX_NESTING_DEPTH) {
                    throw DartmouthBasicParseException.nestingTooDeep();
                }
            } else if (Constants.TOKEN_TYPE_MINUS.equals(type)) {
                if (prevWasExprValue) {
                    caretChain = 0;
                    minusChain = 0;
                } else {
                    minusChain += 1;
                    if (parenDepth + caretChain + minusChain > Constants.MAX_NESTING_DEPTH) {
                        throw DartmouthBasicParseException.nestingTooDeep();
                    }
                }
                prevWasExprValue = false;
            } else if (Constants.EXPR_ATOM_TOKEN_TYPES.contains(type)) {
                minusChain = 0;
                prevWasExprValue = true;
            } else if (!Constants.TOKEN_TYPE_EOF.equals(type)) {
                caretChain = 0;
                minusChain = 0;
                prevWasExprValue = false;
            }
        }
    }

    private static boolean isHighSurrogate(char unit) {
        return unit >= Constants.HIGH_SURROGATE_START && unit <= Constants.HIGH_SURROGATE_END;
    }

    private static boolean isLowSurrogate(char unit) {
        return unit >= Constants.LOW_SURROGATE_START && unit <= Constants.LOW_SURROGATE_END;
    }

    private static ParserGrammar loadParserGrammarFromResource() {
        try (InputStream stream = DartmouthBasicParser.class.getClassLoader()
                .getResourceAsStream(Constants.GRAMMAR_RESOURCE)) {
            if (stream == null) {
                throw DartmouthBasicParseException.grammarLoadFailed();
            }
            String text = new String(stream.readAllBytes(), StandardCharsets.UTF_8);
            return ParserGrammarParser.parse(text);
        } catch (IOException | ParserGrammarError error) {
            throw DartmouthBasicParseException.grammarLoadFailed();
        }
    }
}
