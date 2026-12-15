package com.codingadventures.jsonparser;

import com.codingadventures.grammartools.ParserGrammar;
import com.codingadventures.grammartools.ParserGrammarError;
import com.codingadventures.grammartools.ParserGrammarParser;
import com.codingadventures.jsonlexer.JsonLexer;
import com.codingadventures.lexer.LexerError;
import com.codingadventures.lexer.Token;
import com.codingadventures.parser.ASTNode;
import com.codingadventures.parser.GrammarParseError;
import com.codingadventures.parser.GrammarParser;
import java.util.List;

/**
 * JsonParser - parses JSON text into a generic AST using the grammar-driven
 * parser.
 *
 * <h2>The grammar</h2>
 *
 * <p>JSON needs only four rules. A verbatim copy of
 * {@code code/grammars/json/json.grammar} is embedded below as a string
 * constant (library code must not read the host filesystem).
 *
 * <pre>
 *   value  = object | array | STRING | NUMBER | TRUE | FALSE | NULL ;
 *   object = LBRACE [ pair { COMMA pair } ] RBRACE ;
 *   pair   = STRING COLON value ;
 *   array  = LBRACKET [ value { COMMA value } ] RBRACKET ;
 * </pre>
 *
 * <h2>The AST</h2>
 *
 * <p>For {@code {"a": 1}} the result is a tree of {@link ASTNode}s whose
 * children are either nested nodes or lexer {@link Token}s:
 *
 * <pre>
 *   value
 *     object
 *       LBRACE  pair(STRING COLON value(NUMBER))  RBRACE
 * </pre>
 *
 * <p>Turning this tree into typed values is the job of json-value.
 */
public final class JsonParser {

    /** Verbatim copy of {@code code/grammars/json/json.grammar} (comments trimmed). */
    static final String PARSER_GRAMMAR_SOURCE =
            """
            # Parser grammar for JSON (RFC 8259)
            # @version 1
            value    = object | array | STRING | NUMBER | TRUE | FALSE | NULL ;
            object   = LBRACE [ pair { COMMA pair } ] RBRACE ;
            pair     = STRING COLON value ;
            array    = LBRACKET [ value { COMMA value } ] RBRACKET ;
            """;

    private static final ParserGrammar GRAMMAR = loadGrammar();

    private static ParserGrammar loadGrammar() {
        try {
            return ParserGrammarParser.parse(PARSER_GRAMMAR_SOURCE);
        } catch (ParserGrammarError e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    /** Creates a parser instance (kept for the package's original scaffold API). */
    public JsonParser() {}

    /** Returns the package name; retained from the original scaffold. */
    public String ping() {
        return "json-parser";
    }

    /** Returns the parsed JSON parser grammar. */
    public static ParserGrammar parserGrammar() {
        return GRAMMAR;
    }

    /**
     * Parses already-tokenized JSON.
     *
     * @param tokens tokens ending in EOF, as produced by {@link JsonLexer#tokenize}
     * @return the root {@code value} node
     * @throws GrammarParseError if the tokens do not form a JSON value
     */
    public static ASTNode parseTokens(List<Token> tokens) throws GrammarParseError {
        ASTNode root = new GrammarParser(GRAMMAR).parse(tokens);
        // The generic parser stops after the first complete value. JSON text is
        // exactly one value, so anything left over before EOF is an error.
        int consumed = countTokens(root);
        if (consumed < tokens.size() - 1) {
            throw new GrammarParseError("Unexpected token after JSON value", tokens.get(consumed));
        }
        return root;
    }

    /**
     * Tokenizes and parses JSON text.
     *
     * @param source JSON text
     * @return the root {@code value} node of the AST
     * @throws LexerError if the text contains an untokenizable character
     * @throws GrammarParseError if the tokens do not form exactly one JSON value
     */
    public static ASTNode parse(String source) throws LexerError, GrammarParseError {
        return parseTokens(JsonLexer.tokenize(source));
    }

    /** Counts the lexer tokens (leaves) beneath a node. */
    private static int countTokens(ASTNode node) {
        int count = 0;
        for (Object child : node.getChildren()) {
            count += child instanceof ASTNode n ? countTokens(n) : 1;
        }
        return count;
    }
}
