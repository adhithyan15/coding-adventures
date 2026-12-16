package com.codingadventures.jsonlexer;

import com.codingadventures.grammartools.TokenGrammar;
import com.codingadventures.grammartools.TokenGrammarError;
import com.codingadventures.grammartools.TokenGrammarParser;
import com.codingadventures.lexer.GrammarLexer;
import com.codingadventures.lexer.LexerError;
import com.codingadventures.lexer.Token;
import java.util.List;

/**
 * JsonLexer - tokenizes JSON text (RFC 8259) with the grammar-driven lexer.
 *
 * <h2>How it works</h2>
 *
 * <p>The repository keeps the canonical JSON token definitions in
 * {@code code/grammars/json/json.tokens}. Reusable library code must not read
 * the host filesystem (see the capability rules in the repo's CLAUDE.md), so
 * this class carries a verbatim copy of that file as a string constant and
 * hands it to the generic {@link TokenGrammarParser}. The result is a
 * {@link TokenGrammar} which the generic {@link GrammarLexer} turns into a
 * token stream. There is no JSON-specific scanning code here at all: the
 * grammar is the lexer.
 *
 * <h2>The token stream</h2>
 *
 * <pre>
 *   {"a": [1, true]}
 *
 *   LBRACE  STRING("a")  COLON  LBRACKET  NUMBER("1")  COMMA  TRUE  RBRACKET  RBRACE  EOF
 * </pre>
 *
 * Whitespace is skipped by the grammar; it never appears as a token.
 *
 * <h2>Two things a consumer must know</h2>
 *
 * <ol>
 *   <li>The Java {@code GrammarLexer} returns a STRING token's text exactly as
 *       matched: the surrounding quotes and the raw escape sequences are still
 *       there. (The grammar's {@code escapes: none} directive therefore has no
 *       visible effect in this lane.) Stripping quotes and decoding escapes is
 *       the job of json-value.
 *   <li>The NUMBER pattern is deliberately loose (it also matches things like
 *       {@code 01} or {@code 1e}); strict RFC 8259 validation of numbers is the
 *       consumer's job too.
 * </ol>
 */
public final class JsonLexer {

    /**
     * Copy of {@code code/grammars/json/json.tokens}. Backslashes are doubled
     * because this is a Java text block.
     *
     * <p>One deliberate difference: the STRING pattern uses possessive
     * quantifiers ({@code ++}, {@code *+}). It accepts exactly the same
     * strings as the shared grammar, but {@code java.util.regex} implements
     * the shared form {@code (a|b)*} with one stack frame per character, so a
     * string of a few thousand characters would overflow the stack. Matching
     * runs of ordinary characters in one step avoids that.
     */
    static final String TOKEN_GRAMMAR_SOURCE =
            """
            # Token definitions for JSON (RFC 8259)
            # @version 1

            escapes: none

            STRING   = /"(?:[^"\\\\]++|\\\\["\\\\\\x2fbfnrt]|\\\\u[0-9a-fA-F]{4})*+"/

            NUMBER   = /-?[0-9]+\\.?[0-9]*[eE]?[-+]?[0-9]*/

            TRUE     = "true"
            FALSE    = "false"
            NULL     = "null"

            LBRACE   = "{"
            RBRACE   = "}"
            LBRACKET = "["
            RBRACKET = "]"
            COLON    = ":"
            COMMA    = ","

            skip:
              WHITESPACE = /[ \\t\\r\\n]+/
            """;

    // The grammar is parsed once; TokenGrammar is only read afterwards.
    private static final TokenGrammar GRAMMAR = loadGrammar();

    private static TokenGrammar loadGrammar() {
        try {
            return TokenGrammarParser.parse(TOKEN_GRAMMAR_SOURCE);
        } catch (TokenGrammarError e) {
            // The embedded text is a compile-time constant, so this can only
            // happen through a programming error in this file.
            throw new ExceptionInInitializerError(e);
        }
    }

    /** Creates a lexer instance (kept for the package's original scaffold API). */
    public JsonLexer() {}

    /** Returns the package name; retained from the original scaffold. */
    public String ping() {
        return "json-lexer";
    }

    /** Returns the parsed JSON token grammar. */
    public static TokenGrammar tokenGrammar() {
        return GRAMMAR;
    }

    /** Creates a fresh {@link GrammarLexer} configured for JSON. */
    public static GrammarLexer createLexer() {
        return new GrammarLexer(GRAMMAR);
    }

    /**
     * Tokenizes JSON text. The returned list always ends with an EOF token.
     *
     * @param source JSON text
     * @return the tokens, with type names such as {@code STRING} or {@code LBRACE}
     * @throws LexerError if a character cannot start any token
     */
    public static List<Token> tokenize(String source) throws LexerError {
        return createLexer().tokenize(source);
    }
}
