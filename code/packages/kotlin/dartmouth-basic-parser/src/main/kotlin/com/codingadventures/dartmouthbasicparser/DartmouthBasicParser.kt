package com.codingadventures.dartmouthbasicparser

import com.codingadventures.dartmouthbasiclexer.DartmouthBasicLexer
import com.codingadventures.dartmouthbasiclexer.DartmouthBasicLexerException
import com.codingadventures.dartmouthbasiclexer.ErrorKind as LexerErrorKind
import com.codingadventures.grammartools.ParserGrammar
import com.codingadventures.grammartools.parseParserGrammar
import com.codingadventures.lexer.Token
import com.codingadventures.parser.ASTNode
import com.codingadventures.parser.GrammarParseError
import com.codingadventures.parser.GrammarParser
import java.nio.charset.StandardCharsets

class DartmouthBasicParser private constructor(
    val tokens: List<Token>,
    @Suppress("UNUSED_PARAMETER") validated: Boolean,
) {
    constructor(source: String?) : this(prepareTokens(tokenizeValidated(source)), true)

    fun parse(): ASTNode {
        if (tokens.isEmpty()) {
            throw DartmouthBasicParseException.SyntaxErrorException()
        }
        val parser = GrammarParser(parserGrammar)
        val root = try {
            parser.parse(tokens)
        } catch (_: GrammarParseError) {
            throw DartmouthBasicParseException.SyntaxErrorException()
        } catch (_: StackOverflowError) {
            throw DartmouthBasicParseException.NestingTooDeepException()
        }
        if (countConsumedTokens(root) != countLeadingNonEofTokens(tokens)) {
            throw DartmouthBasicParseException.SyntaxErrorException()
        }
        // GrammarParser double-wraps the start rule node (program -> [program -> ...]); unwrap once.
        val first = root.children.singleOrNull()
        return if (first is ASTNode && first.ruleName == root.ruleName) first else root
    }

    companion object {
        private val parserGrammar: ParserGrammar = loadParserGrammarFromResource()

        fun fromTokens(tokens: List<Token?>?): DartmouthBasicParser =
            DartmouthBasicParser(prepareTokens(tokens), true)

        fun loadParserGrammar(): ParserGrammar = parserGrammar

        fun parseDartmouthBasic(source: String?): ASTNode =
            DartmouthBasicParser(source).parse()

        fun parseDartmouthBasicTokens(tokens: List<Token?>?): ASTNode =
            fromTokens(tokens).parse()

        private fun countConsumedTokens(node: ASTNode): Int {
            var count = 0
            for (child in node.children) {
                when (child) {
                    is Token -> count += 1
                    is ASTNode -> count += countConsumedTokens(child)
                }
            }
            return count
        }

        private fun countLeadingNonEofTokens(tokens: List<Token>): Int {
            var count = 0
            for (token in tokens) {
                if (token.effectiveTypeName() == Constants.TOKEN_TYPE_EOF) {
                    break
                }
                count += 1
            }
            return count
        }

        private fun tokenizeValidated(source: String?): List<Token> {
            val checked = validateSource(source)
            return try {
                DartmouthBasicLexer.tokenizeDartmouthBasic(checked)
            } catch (error: DartmouthBasicLexerException) {
                throw if (error.kind == LexerErrorKind.LEXICAL_ERROR) {
                    DartmouthBasicParseException.LexicalErrorException()
                } else {
                    DartmouthBasicParseException.GrammarLoadFailedException()
                }
            }
        }

        private fun validateSource(source: String?): String {
            if (source == null) {
                throw DartmouthBasicParseException.NullInputException()
            }
            if (source.length > Constants.MAX_SOURCE_LENGTH) {
                throw DartmouthBasicParseException.SourceTooLargeException()
            }
            var index = 0
            while (index < source.length) {
                val unit = source[index]
                if (isHighSurrogate(unit)) {
                    if (index + 1 >= source.length || !isLowSurrogate(source[index + 1])) {
                        throw DartmouthBasicParseException.InvalidSurrogatesException()
                    }
                    index += 2
                } else if (isLowSurrogate(unit)) {
                    throw DartmouthBasicParseException.InvalidSurrogatesException()
                } else {
                    index += 1
                }
            }
            return source
        }

        private fun prepareTokens(tokens: List<Token?>?): List<Token> {
            if (tokens == null) {
                throw DartmouthBasicParseException.NullInputException()
            }
            if (tokens.size > Constants.MAX_TOKEN_COUNT) {
                throw DartmouthBasicParseException.TokenCountExceededException()
            }
            val copy = ArrayList<Token>(tokens.size)
            for (token in tokens) {
                if (token == null) {
                    throw DartmouthBasicParseException.NullInputException()
                }
                copy.add(token)
            }
            val snapshot = java.util.List.copyOf(copy)
            validateTokens(snapshot)
            return snapshot
        }

        private fun validateTokens(tokens: List<Token>) {
            var parenDepth = 0
            var caretChain = 0
            var minusChain = 0
            var prevWasExprValue = false
            var atLineStart = true
            val caretStack = ArrayDeque<Int>()

            for (token in tokens) {
                val type = token.effectiveTypeName()
                if (type == Constants.TOKEN_TYPE_NEWLINE) {
                    if (atLineStart) {
                        throw DartmouthBasicParseException.SyntaxErrorException()
                    }
                    caretChain = 0
                    minusChain = 0
                    prevWasExprValue = false
                    atLineStart = true
                    continue
                }
                if (type != Constants.TOKEN_TYPE_EOF) {
                    atLineStart = false
                }
                when {
                    type == Constants.TOKEN_TYPE_LPAREN -> {
                        caretStack.addLast(caretChain)
                        caretChain = 0
                        minusChain = 0
                        prevWasExprValue = false
                        parenDepth += 1
                        if (parenDepth > Constants.MAX_NESTING_DEPTH) {
                            throw DartmouthBasicParseException.NestingTooDeepException()
                        }
                    }
                    type == Constants.TOKEN_TYPE_RPAREN -> {
                        minusChain = 0
                        if (parenDepth > 0) {
                            parenDepth -= 1
                            caretChain = caretStack.removeLast()
                        } else {
                            caretChain = 0
                        }
                        prevWasExprValue = true
                    }
                    type == Constants.TOKEN_TYPE_CARET -> {
                        minusChain = 0
                        caretChain += 1
                        prevWasExprValue = false
                        if (parenDepth + caretChain > Constants.MAX_NESTING_DEPTH) {
                            throw DartmouthBasicParseException.NestingTooDeepException()
                        }
                    }
                    type == Constants.TOKEN_TYPE_MINUS -> {
                        if (prevWasExprValue) {
                            caretChain = 0
                            minusChain = 0
                        } else {
                            minusChain += 1
                            if (parenDepth + caretChain + minusChain > Constants.MAX_NESTING_DEPTH) {
                                throw DartmouthBasicParseException.NestingTooDeepException()
                            }
                        }
                        prevWasExprValue = false
                    }
                    type in Constants.EXPR_ATOM_TOKEN_TYPES -> {
                        minusChain = 0
                        prevWasExprValue = true
                    }
                    type != Constants.TOKEN_TYPE_EOF -> {
                        caretChain = 0
                        minusChain = 0
                        prevWasExprValue = false
                    }
                }
            }
        }

        private fun isHighSurrogate(unit: Char): Boolean =
            unit in Constants.HIGH_SURROGATE_START..Constants.HIGH_SURROGATE_END

        private fun isLowSurrogate(unit: Char): Boolean =
            unit in Constants.LOW_SURROGATE_START..Constants.LOW_SURROGATE_END

        private fun loadParserGrammarFromResource(): ParserGrammar {
            val stream = DartmouthBasicParser::class.java.classLoader
                .getResourceAsStream(Constants.GRAMMAR_RESOURCE)
                ?: throw DartmouthBasicParseException.GrammarLoadFailedException()
            return try {
                val text = stream.use { String(it.readAllBytes(), StandardCharsets.UTF_8) }
                parseParserGrammar(text)
            } catch (_: Throwable) {
                throw DartmouthBasicParseException.GrammarLoadFailedException()
            }
        }
    }
}
