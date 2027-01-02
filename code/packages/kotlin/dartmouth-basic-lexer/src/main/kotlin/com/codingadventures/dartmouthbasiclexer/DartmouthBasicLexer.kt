package com.codingadventures.dartmouthbasiclexer

import com.codingadventures.grammartools.TokenGrammar
import com.codingadventures.grammartools.parseTokenGrammar
import com.codingadventures.lexer.GrammarLexer
import com.codingadventures.lexer.LexerError
import com.codingadventures.lexer.Token
import com.codingadventures.lexer.TokenType
import java.nio.charset.StandardCharsets
import java.util.Locale

object DartmouthBasicLexer {
    private val tokenGrammar: TokenGrammar = loadTokenGrammarFromResource()
    private val uppercaseKeywords: Set<String> = tokenGrammar.keywords.mapTo(HashSet()) { it.uppercase(Locale.ROOT) }

    fun loadTokenGrammar(): TokenGrammar = tokenGrammar

    fun createDartmouthBasicLexer(): GrammarLexer = GrammarLexer(tokenGrammar)

    fun relabelLineNumbers(tokens: List<Token?>?): List<Token> {
        val checked = validateTokenList(tokens)
        val result = ArrayList<Token>(checked.size)
        var atLineStart = true
        for (token in checked) {
            var current = token
            val typeName = token.effectiveTypeName()
            if (atLineStart && typeName == Constants.TOKEN_TYPE_NUMBER) {
                current = Token(
                    type = TokenType.GRAMMAR,
                    value = token.value,
                    line = token.line,
                    column = token.column,
                    typeName = Constants.TOKEN_TYPE_LINE_NUM,
                    flags = token.flags,
                )
                atLineStart = false
            } else if (atLineStart) {
                atLineStart = false
            }
            if (current.effectiveTypeName() == Constants.TOKEN_TYPE_NEWLINE) {
                atLineStart = true
            }
            result.add(current)
        }
        return java.util.List.copyOf(result)
    }

    fun suppressRemContent(tokens: List<Token?>?): List<Token> {
        val checked = validateTokenList(tokens)
        val result = ArrayList<Token>(checked.size)
        var suppressing = false
        for (token in checked) {
            val typeName = token.effectiveTypeName()
            if (suppressing) {
                if (typeName == Constants.TOKEN_TYPE_NEWLINE) {
                    suppressing = false
                    result.add(token)
                }
                continue
            }
            result.add(token)
            if (typeName == Constants.TOKEN_TYPE_KEYWORD &&
                token.value.uppercase(Locale.ROOT) == Constants.KEYWORD_REM
            ) {
                suppressing = true
            }
        }
        return java.util.List.copyOf(result)
    }

    fun tokenizeDartmouthBasic(source: String?): List<Token> {
        val checked = validateSource(source)
        val raw = try {
            createDartmouthBasicLexer().tokenize(checked)
        } catch (_: LexerError) {
            throw DartmouthBasicLexerException.LexicalErrorException()
        }
        val normalized = raw.map { token ->
            val typeName = token.effectiveTypeName()
            val upper = token.value.uppercase(Locale.ROOT)
            if (typeName == Constants.TOKEN_TYPE_KEYWORD ||
                (typeName == Constants.TOKEN_TYPE_NAME && upper in uppercaseKeywords)
            ) {
                Token(TokenType.KEYWORD, upper, token.line, token.column, Constants.TOKEN_TYPE_KEYWORD, token.flags)
            } else {
                token
            }
        }
        val relabeled = relabelLineNumbers(normalized)
        val filtered = suppressRemContent(relabeled)
        if (filtered.any { it.effectiveTypeName() == Constants.TOKEN_TYPE_UNKNOWN }) {
            throw DartmouthBasicLexerException.LexicalErrorException()
        }
        return filtered
    }

    private fun validateSource(source: String?): String {
        if (source == null) {
            throw DartmouthBasicLexerException.NullInputException()
        }
        if (source.length > Constants.MAX_SOURCE_LENGTH) {
            throw DartmouthBasicLexerException.SourceTooLargeException()
        }
        var index = 0
        while (index < source.length) {
            val unit = source[index]
            if (isHighSurrogate(unit)) {
                if (index + 1 >= source.length || !isLowSurrogate(source[index + 1])) {
                    throw DartmouthBasicLexerException.InvalidSurrogatesException()
                }
                index += 2
            } else if (isLowSurrogate(unit)) {
                throw DartmouthBasicLexerException.InvalidSurrogatesException()
            } else {
                index += 1
            }
        }
        return source
    }

    private fun validateTokenList(tokens: List<Token?>?): List<Token> {
        if (tokens == null) {
            throw DartmouthBasicLexerException.NullInputException()
        }
        val out = ArrayList<Token>(tokens.size)
        for (token in tokens) {
            if (token == null) {
                throw DartmouthBasicLexerException.NullInputException()
            }
            out.add(token)
        }
        return out
    }

    private fun isHighSurrogate(unit: Char): Boolean =
        unit in Constants.HIGH_SURROGATE_START..Constants.HIGH_SURROGATE_END

    private fun isLowSurrogate(unit: Char): Boolean =
        unit in Constants.LOW_SURROGATE_START..Constants.LOW_SURROGATE_END

    private fun loadTokenGrammarFromResource(): TokenGrammar {
        val stream = DartmouthBasicLexer::class.java.classLoader
            .getResourceAsStream(Constants.TOKENS_RESOURCE)
            ?: throw DartmouthBasicLexerException.GrammarLoadFailedException()
        return try {
            val text = stream.use { String(it.readAllBytes(), StandardCharsets.UTF_8) }
            parseTokenGrammar(text)
        } catch (_: Throwable) {
            throw DartmouthBasicLexerException.GrammarLoadFailedException()
        }
    }
}
