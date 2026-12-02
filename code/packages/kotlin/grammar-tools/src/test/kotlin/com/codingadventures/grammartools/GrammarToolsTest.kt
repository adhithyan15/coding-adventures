package com.codingadventures.grammartools

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = GrammarToolsTest()

    add(suite, "tokenGrammar/emptyInput", t::emptyInput)
    add(suite, "tokenGrammar/simpleRegex", t::simpleRegex)
    add(suite, "tokenGrammar/simpleLiteral", t::simpleLiteral)
    add(suite, "tokenGrammar/aliasDefinition", t::aliasDefinition)
    add(suite, "tokenGrammar/keywordsSection", t::keywordsSection)
    add(suite, "tokenGrammar/reservedKeywords", t::reservedKeywords)
    add(suite, "tokenGrammar/skipSection", t::skipSection)
    add(suite, "tokenGrammar/errorsSection", t::errorsSection)
    add(suite, "tokenGrammar/modeDirective", t::modeDirective)
    add(suite, "tokenGrammar/escapesDirective", t::escapesDirective)
    add(suite, "tokenGrammar/caseSensitiveDirective", t::caseSensitiveDirective)
    add(suite, "tokenGrammar/magicCommentVersion", t::magicCommentVersion)
    add(suite, "tokenGrammar/patternGroup", t::patternGroup)
    add(suite, "tokenGrammar/contextKeywords", t::contextKeywords)
    add(suite, "tokenGrammar/tokenNames", t::tokenNames)
    add(suite, "tokenGrammar/effectiveTokenNames", t::effectiveTokenNames)
    add(suite, "tokenGrammar/unclosedRegex", t::unclosedRegex)
    add(suite, "tokenGrammar/duplicateGroup", t::duplicateGroup)
    add(suite, "tokenGrammar/reservedGroupName", t::reservedGroupName)

    add(suite, "tokenValidation/validGrammar", t::validGrammar)
    add(suite, "tokenValidation/duplicateNameWarning", t::duplicateNameWarning)
    add(suite, "tokenValidation/invalidRegexWarning", t::invalidRegexWarning)
    add(suite, "tokenValidation/nonUpperCaseWarning", t::nonUpperCaseWarning)
    add(suite, "tokenValidation/unknownMode", t::unknownMode)

    add(suite, "parserGrammar/simpleRule", t::simpleRule)
    add(suite, "parserGrammar/alternation", t::alternation)
    add(suite, "parserGrammar/sequence", t::sequence)
    add(suite, "parserGrammar/repetition", t::repetition)
    add(suite, "parserGrammar/oneOrMore", t::oneOrMore)
    add(suite, "parserGrammar/optional", t::optional)
    add(suite, "parserGrammar/literal", t::literal)
    add(suite, "parserGrammar/positiveLookahead", t::positiveLookahead)
    add(suite, "parserGrammar/negativeLookahead", t::negativeLookahead)
    add(suite, "parserGrammar/separatedRepetition", t::separatedRepetition)
    add(suite, "parserGrammar/ruleReferences", t::ruleReferences)
    add(suite, "parserGrammar/tokenReferences", t::tokenReferences)
    add(suite, "parserGrammar/magicVersion", t::magicVersion)

    add(suite, "parserValidation/validParserGrammar", t::validParserGrammar)
    add(suite, "parserValidation/undefinedRuleRef", t::undefinedRuleRef)
    add(suite, "parserValidation/undefinedTokenRef", t::undefinedTokenRef)
    add(suite, "parserValidation/syntheticTokensValid", t::syntheticTokensValid)
    add(suite, "parserValidation/unreachableRule", t::unreachableRule)

    add(suite, "crossValidation/consistentGrammars", t::consistentGrammars)
    add(suite, "crossValidation/missingToken", t::missingToken)
    add(suite, "crossValidation/unusedToken", t::unusedToken)

    exitProcess(L0Runner.runMain(suite, args))
}

private fun add(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

class GrammarToolsTest {

    // === Token Grammar Parsing ===

    fun emptyInput() {
        val g = parseTokenGrammar("")
        expect(g.definitions.isEmpty()).toBeTrue()
    }

    fun simpleRegex() {
        val g = parseTokenGrammar("NUMBER = /[0-9]+/\n")
        expect(g.definitions.size).toBe(1)
        expect(g.definitions[0].name).toBe("NUMBER")
        expect(g.definitions[0].pattern).toBe("[0-9]+")
        expect(g.definitions[0].isRegex).toBeTrue()
    }

    fun simpleLiteral() {
        val g = parseTokenGrammar("PLUS = \"+\"\n")
        expect(g.definitions[0].pattern).toBe("+")
        expect(g.definitions[0].isRegex).toBeFalse()
    }

    fun aliasDefinition() {
        val g = parseTokenGrammar("STRING_DQ = /\"[^\"]*\"/ -> STRING\n")
        expect(g.definitions[0].alias).toBe("STRING")
    }

    fun keywordsSection() {
        val g = parseTokenGrammar("NAME = /[a-z]+/\nkeywords:\n  if\n  else\n")
        expect(g.keywords).toBe(listOf("if", "else"))
    }

    fun reservedKeywords() {
        val g = parseTokenGrammar("NAME = /[a-z]+/\nreserved:\n  class\n")
        expect(g.reservedKeywords).toBe(listOf("class"))
    }

    fun skipSection() {
        val g = parseTokenGrammar("NAME = /[a-z]+/\nskip:\n  WS = /[ \\t]+/\n")
        expect(g.skipDefinitions.size).toBe(1)
    }

    fun errorsSection() {
        val g = parseTokenGrammar("NAME = /[a-z]+/\nerrors:\n  BAD = /[^\\n]*/\n")
        expect(g.errorDefinitions.size).toBe(1)
    }

    fun modeDirective() {
        val g = parseTokenGrammar("mode: indentation\nNAME = /[a-z]+/\n")
        expect(g.mode).toBe("indentation")
    }

    fun escapesDirective() {
        val g = parseTokenGrammar("escapes: none\nSTRING = /\"[^\"]*\"/\n")
        expect(g.escapeMode).toBe("none")
    }

    fun caseSensitiveDirective() {
        val g = parseTokenGrammar("case_sensitive: false\nNAME = /[a-z]+/\n")
        expect(g.caseSensitive).toBeFalse()
    }

    fun magicCommentVersion() {
        val g = parseTokenGrammar("# @version 2\nNUMBER = /[0-9]+/\n")
        expect(g.version).toBe(2)
    }

    fun patternGroup() {
        val g = parseTokenGrammar("OPEN = \"<\"\ngroup tag:\n  ATTR = /[a-z]+/\n")
        expect("tag" in g.groups).toBeTrue()
        expect(g.groups["tag"]!!.definitions.size).toBe(1)
    }

    fun contextKeywords() {
        val g = parseTokenGrammar("NAME = /[a-z]+/\ncontext_keywords:\n  async\n")
        expect(g.contextKeywords).toBe(listOf("async"))
    }

    fun tokenNames() {
        val g = parseTokenGrammar("NUM = /[0-9]+/\nSTR_DQ = /\".*\"/ -> STR\n")
        val names = g.tokenNames()
        expect("NUM" in names).toBeTrue()
        expect("STR_DQ" in names).toBeTrue()
        expect("STR" in names).toBeTrue()
    }

    fun effectiveTokenNames() {
        val g = parseTokenGrammar("NUM = /[0-9]+/\nSTR_DQ = /\".*\"/ -> STR\n")
        val names = g.effectiveTokenNames()
        expect("NUM" in names).toBeTrue()
        expect("STR_DQ" in names).toBeFalse()
        expect("STR" in names).toBeTrue()
    }

    fun unclosedRegex() {
        expectThrown { parseTokenGrammar("BAD = /unclosed\n") }.toThrow<TokenGrammarError>()
    }

    fun duplicateGroup() {
        expectThrown { parseTokenGrammar("group a:\n  X = \"x\"\ngroup a:\n  Y = \"y\"\n") }.toThrow<TokenGrammarError>()
    }

    fun reservedGroupName() {
        expectThrown { parseTokenGrammar("group default:\n  X = \"x\"\n") }.toThrow<TokenGrammarError>()
    }

    // === Token Grammar Validation ===

    fun validGrammar() {
        val g = parseTokenGrammar("NUMBER = /[0-9]+/\n")
        expect(validateTokenGrammar(g).isEmpty()).toBeTrue()
    }

    fun duplicateNameWarning() {
        val g = TokenGrammar(definitions = mutableListOf(
            TokenDefinition("NUM", "[0-9]+", true, 1),
            TokenDefinition("NUM", "[0-9]+", true, 2)
        ))
        expect(validateTokenGrammar(g).any { "Duplicate" in it }).toBeTrue()
    }

    fun invalidRegexWarning() {
        val g = TokenGrammar(definitions = mutableListOf(
            TokenDefinition("BAD", "[unclosed", true, 1)
        ))
        expect(validateTokenGrammar(g).any { "Invalid regex" in it }).toBeTrue()
    }

    fun nonUpperCaseWarning() {
        val g = TokenGrammar(definitions = mutableListOf(
            TokenDefinition("number", "[0-9]+", true, 1)
        ))
        expect(validateTokenGrammar(g).any { "UPPER_CASE" in it }).toBeTrue()
    }

    fun unknownMode() {
        val g = TokenGrammar(mode = "bad")
        expect(validateTokenGrammar(g).any { "Unknown lexer mode" in it }).toBeTrue()
    }

    // === Parser Grammar Parsing ===

    fun simpleRule() {
        val g = parseParserGrammar("program = NUMBER ;")
        expect(g.rules.size).toBe(1)
        expect(g.rules[0].name).toBe("program")
    }

    fun alternation() {
        val g = parseParserGrammar("expr = NUMBER | NAME ;")
        expect(g.rules[0].body).toBeInstanceOf<Alternation>()
    }

    fun sequence() {
        val g = parseParserGrammar("a = NAME EQUALS NUMBER ;")
        expect(g.rules[0].body).toBeInstanceOf<Sequence>()
    }

    fun repetition() {
        val g = parseParserGrammar("list = { item } ;")
        expect(g.rules[0].body).toBeInstanceOf<Repetition>()
    }

    fun oneOrMore() {
        val g = parseParserGrammar("list = { item }+ ;")
        expect(g.rules[0].body).toBeInstanceOf<OneOrMoreRepetition>()
    }

    fun optional() {
        val g = parseParserGrammar("call = NAME [ args ] ;")
        expect(g.rules[0].body).toBeInstanceOf<Sequence>()
    }

    fun literal() {
        val g = parseParserGrammar("op = \"+\" ;")
        expect(g.rules[0].body).toBeInstanceOf<Literal>()
        expect((g.rules[0].body as Literal).value).toBe("+")
    }

    fun positiveLookahead() {
        val g = parseParserGrammar("c = &NUMBER item ;")
        expect(g.rules[0].body).toBeInstanceOf<Sequence>()
    }

    fun negativeLookahead() {
        val g = parseParserGrammar("c = !NUMBER item ;")
        expect(g.rules[0].body).toBeInstanceOf<Sequence>()
    }

    fun separatedRepetition() {
        val g = parseParserGrammar("args = { expr // COMMA } ;")
        expect(g.rules[0].body).toBeInstanceOf<SeparatedRepetition>()
    }

    fun ruleReferences() {
        val g = parseParserGrammar("p = { stmt } ;\nstmt = expr ;")
        expect("stmt" in g.ruleReferences()).toBeTrue()
        expect("expr" in g.ruleReferences()).toBeTrue()
    }

    fun tokenReferences() {
        val g = parseParserGrammar("a = NAME EQUALS NUMBER ;")
        expect("NAME" in g.tokenReferences()).toBeTrue()
        expect("EQUALS" in g.tokenReferences()).toBeTrue()
    }

    fun magicVersion() {
        val g = parseParserGrammar("# @version 3\nexpr = NUMBER ;")
        expect(g.version).toBe(3)
    }

    // === Parser Grammar Validation ===

    fun validParserGrammar() {
        val g = parseParserGrammar("p = { s } ;\ns = NUMBER ;")
        expect(validateParserGrammar(g).isEmpty()).toBeTrue()
    }

    fun undefinedRuleRef() {
        val g = parseParserGrammar("p = undef ;")
        expect(validateParserGrammar(g).any { "Undefined rule" in it }).toBeTrue()
    }

    fun undefinedTokenRef() {
        val g = parseParserGrammar("p = MISSING ;")
        expect(validateParserGrammar(g, setOf("NUMBER")).any { "Undefined token" in it }).toBeTrue()
    }

    fun syntheticTokensValid() {
        val g = parseParserGrammar("p = NEWLINE EOF ;")
        expect(validateParserGrammar(g, emptySet()).any { "Undefined token" in it }).toBeFalse()
    }

    fun unreachableRule() {
        val g = parseParserGrammar("start = NUMBER ;\nunused = NAME ;")
        expect(validateParserGrammar(g).any { "unreachable" in it }).toBeTrue()
    }

    // === Cross Validation ===

    fun consistentGrammars() {
        val tg = parseTokenGrammar("NUMBER = /[0-9]+/\nNAME = /[a-z]+/\n")
        val pg = parseParserGrammar("expr = NUMBER | NAME ;")
        expect(crossValidate(tg, pg).isEmpty()).toBeTrue()
    }

    fun missingToken() {
        val tg = parseTokenGrammar("NUMBER = /[0-9]+/\n")
        val pg = parseParserGrammar("expr = NUMBER | MISSING ;")
        expect(crossValidate(tg, pg).any { "Error:" in it && "MISSING" in it }).toBeTrue()
    }

    fun unusedToken() {
        val tg = parseTokenGrammar("NUMBER = /[0-9]+/\nUNUSED = \"~\"\n")
        val pg = parseParserGrammar("expr = NUMBER ;")
        expect(crossValidate(tg, pg).any { "Warning:" in it && "UNUSED" in it }).toBeTrue()
    }
}
