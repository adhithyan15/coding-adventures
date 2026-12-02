-- Tests for grammar-tools — comprehensive test suite using
-- coding_adventures.test_bootstrap.
--
-- This test file covers all three modules:
--   1. Token grammar parsing and validation
--   2. Parser grammar parsing and validation
--   3. Cross-validation between token and parser grammars

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local grammar_tools = require("coding_adventures.grammar_tools")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

local function test(id, fn)
    suite:add(id, function()
        fn()
        return Verdict.pass()
    end)
end

-- ============================================================================
-- Utility: check that an issue list contains a string
-- ============================================================================

local function has_issue(issues, pattern)
    for _, issue in ipairs(issues) do
        if issue:find(pattern, 1, true) then
            return true
        end
    end
    return false
end

-- ============================================================================
-- Module basics
-- ============================================================================

test("module/has-version", function()
    expect(grammar_tools.VERSION).to_be("0.1.0")
end)

test("module/exports-types-and-functions", function()
    expect(grammar_tools.TokenDefinition).is_not.to_be_nil()
    expect(grammar_tools.PatternGroup).is_not.to_be_nil()
    expect(grammar_tools.TokenGrammar).is_not.to_be_nil()
    expect(grammar_tools.GrammarRule).is_not.to_be_nil()
    expect(grammar_tools.ParserGrammar).is_not.to_be_nil()
    expect(type(grammar_tools.parse_token_grammar)).to_be("function")
    expect(type(grammar_tools.parse_parser_grammar)).to_be("function")
    expect(type(grammar_tools.validate_token_grammar)).to_be("function")
    expect(type(grammar_tools.validate_parser_grammar)).to_be("function")
    expect(type(grammar_tools.cross_validate)).to_be("function")
end)

-- ============================================================================
-- TokenDefinition
-- ============================================================================

test("token-definition/creates-with-all-fields", function()
    local defn = grammar_tools.TokenDefinition.new({
        name = "NUMBER",
        pattern = "[0-9]+",
        is_regex = true,
        line_number = 5,
        alias = "NUM",
    })
    expect(defn.name).to_be("NUMBER")
    expect(defn.pattern).to_be("[0-9]+")
    expect(defn.is_regex).to_be(true)
    expect(defn.line_number).to_be(5)
    expect(defn.alias).to_be("NUM")
end)

test("token-definition/defaults-fields", function()
    local defn = grammar_tools.TokenDefinition.new({})
    expect(defn.name).to_be("")
    expect(defn.pattern).to_be("")
    expect(defn.is_regex).to_be(false)
    expect(defn.line_number).to_be(0)
    expect(defn.alias).to_be("")
end)

-- ============================================================================
-- PatternGroup
-- ============================================================================

test("pattern-group/creates-with-name-and-defs", function()
    local group = grammar_tools.PatternGroup.new("tag", {})
    expect(group.name).to_be("tag")
    expect(group.definitions).to_equal({})
end)

test("pattern-group/defaults-definitions-empty", function()
    local group = grammar_tools.PatternGroup.new("cdata")
    expect(group.definitions).to_equal({})
end)

-- ============================================================================
-- TokenGrammar construction
-- ============================================================================

test("token-grammar/creates-empty-grammar", function()
    local g = grammar_tools.TokenGrammar.new()
    expect(g.definitions).to_equal({})
    expect(g.keywords).to_equal({})
    expect(g.mode).to_be("")
    expect(g.escape_mode).to_be("")
    expect(g.skip_definitions).to_equal({})
    expect(g.error_definitions).to_equal({})
    expect(g.reserved_keywords).to_equal({})
    expect(g.groups).to_equal({})
end)

-- ============================================================================
-- parse_token_grammar — happy paths
-- ============================================================================

test("parse-token/basic-definitions", function()
    local source = [[
NAME = /[a-zA-Z_]+/
EQUALS = "="
keywords:
  if
  else
]]
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.definitions).to_be(2)
    expect(grammar.definitions[1].name).to_be("NAME")
    expect(grammar.definitions[1].pattern).to_be("[a-zA-Z_]+")
    expect(grammar.definitions[1].is_regex).to_be(true)
    expect(grammar.definitions[2].name).to_be("EQUALS")
    expect(grammar.definitions[2].pattern).to_be("=")
    expect(grammar.definitions[2].is_regex).to_be(false)
    expect(#grammar.keywords).to_be(2)
    expect(grammar.keywords[1]).to_be("if")
    expect(grammar.keywords[2]).to_be("else")
end)

test("parse-token/mode-directive", function()
    local grammar, err = grammar_tools.parse_token_grammar("mode: indentation\nNAME = /[a-z]+/")
    expect(err).to_be_nil()
    expect(grammar.mode).to_be("indentation")
end)

test("parse-token/layout-keywords-section", function()
    local source = "mode: layout\nNAME = /[a-z]+/\nlayout_keywords:\n  let\n  where\n  do\n  of"
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.mode).to_be("layout")
    expect(grammar.layout_keywords).to_equal({ "let", "where", "do", "of" })
end)

test("parse-token/escapes-directive", function()
    local grammar, err = grammar_tools.parse_token_grammar("escapes: none\nNAME = /[a-z]+/")
    expect(err).to_be_nil()
    expect(grammar.escape_mode).to_be("none")
end)

test("parse-token/skip-section", function()
    local source = "NAME = /[a-z]+/\nskip:\n  WHITESPACE = /[ \\t]+/\n  COMMENT = /#[^\\n]*/"
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.skip_definitions).to_be(2)
    expect(grammar.skip_definitions[1].name).to_be("WHITESPACE")
    expect(grammar.skip_definitions[2].name).to_be("COMMENT")
end)

test("parse-token/reserved-section", function()
    local source = "NAME = /[a-z]+/\nreserved:\n  class\n  import"
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.reserved_keywords).to_be(2)
    expect(grammar.reserved_keywords[1]).to_be("class")
    expect(grammar.reserved_keywords[2]).to_be("import")
end)

test("parse-token/errors-section-regex", function()
    local source = 'NAME = /[a-z]+/\nerrors:\n  BAD_STRING = /"[^"\\n]*/\n  BAD_CHAR = /./'
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.error_definitions).to_be(2)
    expect(grammar.error_definitions[1].name).to_be("BAD_STRING")
    expect(grammar.error_definitions[1].is_regex).to_be(true)
    expect(grammar.error_definitions[2].name).to_be("BAD_CHAR")
end)

test("parse-token/errors-section-literal", function()
    local source = 'NAME = /[a-z]+/\nerrors:\n  BAD_EQ = "=="'
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.error_definitions).to_be(1)
    expect(grammar.error_definitions[1].pattern).to_be("==")
end)

test("parse-token/regex-alias", function()
    local source = 'STRING_DQ = /"[^"]*"/ -> STRING'
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.definitions[1].alias).to_be("STRING")
end)

test("parse-token/literal-alias", function()
    local source = 'PLUS_SIGN = "+" -> PLUS'
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.definitions[1].alias).to_be("PLUS")
end)

test("parse-token/comments-and-blank-lines", function()
    local source = "# comment\nNAME = /[a-z]+/\n# another comment\n\n"
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.definitions).to_be(1)
end)

test("parse-token/exits-section-on-non-indented", function()
    local source = "keywords:\n  if\nNAME = /[a-z]+/"
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.keywords).to_be(1)
    expect(grammar.keywords[1]).to_be("if")
    expect(#grammar.definitions).to_be(1)
    expect(grammar.definitions[1].name).to_be("NAME")
end)

test("parse-token/alternate-section-headers", function()
    local g1, _ = grammar_tools.parse_token_grammar("NAME = /[a-z]+/\nkeywords :\n  for")
    expect(#g1.keywords).to_be(1)
    expect(g1.keywords[1]).to_be("for")

    local g2, _ = grammar_tools.parse_token_grammar("NAME = /[a-z]+/\nreserved :\n  yield")
    expect(#g2.reserved_keywords).to_be(1)
    expect(g2.reserved_keywords[1]).to_be("yield")

    local g3, _ = grammar_tools.parse_token_grammar("NAME = /[a-z]+/\nskip :\n  WS = /[ ]+/")
    expect(#g3.skip_definitions).to_be(1)

    local g4, _ = grammar_tools.parse_token_grammar("NAME = /[a-z]+/\nerrors :\n  BAD = /./")
    expect(#g4.error_definitions).to_be(1)
end)

test("parse-token/starlark-like-token-file", function()
    local source = [[
mode: indentation

NAME = /[a-zA-Z_][a-zA-Z0-9_]*/
INT = /[0-9]+/
EQUALS = "="
PLUS = "+"
COLON = ":"
LPAREN = "("
RPAREN = ")"
COMMA = ","

keywords:
  def
  return
  if
  else
  for
  in
  pass

reserved:
  class
  import

skip:
  WHITESPACE = /[ \t]+/
  COMMENT = /#[^\n]*/
]]
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.mode).to_be("indentation")
    expect(#grammar.reserved_keywords).to_be(2)
    expect(#grammar.skip_definitions).to_be(2)
    expect(#grammar.definitions).to_be(8)
end)

test("parse-token/basic-group", function()
    local source = 'TEXT = /[^<]+/\nTAG_OPEN = "<"\n\ngroup tag:\n  TAG_NAME = /[a-zA-Z]+/\n  TAG_CLOSE = ">"\n'
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.definitions).to_be(2)
    expect(grammar.groups["tag"]).is_not.to_be_nil()
    expect(grammar.groups["tag"].name).to_be("tag")
    expect(#grammar.groups["tag"].definitions).to_be(2)
    expect(grammar.groups["tag"].definitions[1].name).to_be("TAG_NAME")
    expect(grammar.groups["tag"].definitions[2].name).to_be("TAG_CLOSE")
end)

test("parse-token/multiple-groups", function()
    local source = 'TEXT = /[^<]+/\n\ngroup tag:\n  TAG_NAME = /[a-zA-Z]+/\n\ngroup cdata:\n  CDATA_TEXT = /[^]]+/\n  CDATA_END = "]]>"\n'
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.groups["tag"]).is_not.to_be_nil()
    expect(grammar.groups["cdata"]).is_not.to_be_nil()
    expect(#grammar.groups["tag"].definitions).to_be(1)
    expect(#grammar.groups["cdata"].definitions).to_be(2)
end)

test("parse-token/group-with-alias", function()
    local source = 'TEXT = /[^<]+/\n\ngroup tag:\n  ATTR_VALUE_DQ = /"[^"]*"/ -> ATTR_VALUE\n'
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    local group = grammar.groups["tag"]
    expect(group.definitions[1].name).to_be("ATTR_VALUE_DQ")
    expect(group.definitions[1].alias).to_be("ATTR_VALUE")
end)

test("parse-token/group-with-literal-and-regex", function()
    local source = 'TEXT = /[^<]+/\n\ngroup tag:\n  EQUALS = "="\n  TAG_NAME = /[a-zA-Z]+/\n'
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    local group = grammar.groups["tag"]
    expect(group.definitions[1].is_regex).to_be(false)
    expect(group.definitions[1].pattern).to_be("=")
    expect(group.definitions[2].is_regex).to_be(true)
end)

test("parse-token/empty-groups-map", function()
    local source = 'NUMBER = /[0-9]+/\nPLUS = "+"\n'
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(type(grammar.groups)).to_be("table")
    local count = 0
    for _ in pairs(grammar.groups) do count = count + 1 end
    expect(count).to_be(0)
end)

test("parse-token/groups-and-skip-together", function()
    local source = 'skip:\n  WS = /[ \\t]+/\n\nTEXT = /[^<]+/\n\ngroup tag:\n  TAG_NAME = /[a-zA-Z]+/\n'
    local grammar, err = grammar_tools.parse_token_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.skip_definitions).to_be(1)
    expect(#grammar.definitions).to_be(1)
    expect(grammar.groups["tag"]).is_not.to_be_nil()
end)

-- ============================================================================
-- parse_token_grammar — error paths
-- ============================================================================

test("parse-token-errors/missing-mode-value", function()
    local _, err = grammar_tools.parse_token_grammar("mode:")
    expect(err).is_not.to_be_nil()
    expect(err:find("Missing value after 'mode:'")).to_be_truthy()
end)

test("parse-token-errors/missing-escapes-value", function()
    local _, err = grammar_tools.parse_token_grammar("escapes:")
    expect(err).is_not.to_be_nil()
    expect(err:find("Missing value after 'escapes:'")).to_be_truthy()
end)

test("parse-token-errors/unclosed-regex", function()
    local _, err = grammar_tools.parse_token_grammar("FOO = /unclosed")
    expect(err).is_not.to_be_nil()
    expect(err:find("Unclosed regex")).to_be_truthy()
end)

test("parse-token-errors/unclosed-literal", function()
    local _, err = grammar_tools.parse_token_grammar('FOO = "unclosed')
    expect(err).is_not.to_be_nil()
    expect(err:find("Unclosed literal")).to_be_truthy()
end)

test("parse-token-errors/empty-regex", function()
    local _, err = grammar_tools.parse_token_grammar("FOO = //")
    expect(err).is_not.to_be_nil()
    expect(err:find("Empty regex")).to_be_truthy()
end)

test("parse-token-errors/empty-literal", function()
    local _, err = grammar_tools.parse_token_grammar('FOO = ""')
    expect(err).is_not.to_be_nil()
    expect(err:find("Empty literal")).to_be_truthy()
end)

test("parse-token-errors/missing-alias-after-arrow", function()
    local _, err = grammar_tools.parse_token_grammar("FOO = /x/ ->")
    expect(err).is_not.to_be_nil()
    expect(err:find("Missing alias")).to_be_truthy()
end)

test("parse-token-errors/missing-alias-on-literal", function()
    local _, err = grammar_tools.parse_token_grammar('FOO = "+" ->')
    expect(err).is_not.to_be_nil()
    expect(err:find("Missing alias")).to_be_truthy()
end)

test("parse-token-errors/unexpected-text-after-regex", function()
    local _, err = grammar_tools.parse_token_grammar("FOO = /abc/ extra")
    expect(err).is_not.to_be_nil()
    expect(err:find("Unexpected text")).to_be_truthy()
end)

test("parse-token-errors/unexpected-text-after-literal", function()
    local _, err = grammar_tools.parse_token_grammar('FOO = "+" extra')
    expect(err).is_not.to_be_nil()
    expect(err:find("Unexpected text")).to_be_truthy()
end)

test("parse-token-errors/bad-pattern-delimiter", function()
    local _, err = grammar_tools.parse_token_grammar("FOO = xyz")
    expect(err).is_not.to_be_nil()
    expect(err:find("Pattern must be")).to_be_truthy()
end)

test("parse-token-errors/missing-token-name", function()
    local _, err = grammar_tools.parse_token_grammar(" = /abc/")
    expect(err).is_not.to_be_nil()
    expect(err:find("Missing token name")).to_be_truthy()
end)

test("parse-token-errors/missing-pattern-after-equals", function()
    local _, err = grammar_tools.parse_token_grammar("FOO = ")
    expect(err).is_not.to_be_nil()
    expect(err:find("Missing pattern")).to_be_truthy()
end)

test("parse-token-errors/line-without-equals", function()
    local _, err = grammar_tools.parse_token_grammar("FOO /abc/")
    expect(err).is_not.to_be_nil()
    expect(err:find("Expected token definition")).to_be_truthy()
end)

test("parse-token-errors/skip-without-equals", function()
    local _, err = grammar_tools.parse_token_grammar("skip:\n  BAD_PATTERN")
    expect(err).is_not.to_be_nil()
    expect(err:find("Expected skip pattern")).to_be_truthy()
end)

test("parse-token-errors/incomplete-skip", function()
    local _, err = grammar_tools.parse_token_grammar("skip:\n  BAD =")
    expect(err).is_not.to_be_nil()
    expect(err:find("Incomplete skip")).to_be_truthy()
end)

test("parse-token-errors/error-without-equals", function()
    local _, err = grammar_tools.parse_token_grammar("NAME = /x/\nerrors:\n  BAD_PATTERN")
    expect(err).is_not.to_be_nil()
    expect(err:find("Expected error pattern")).to_be_truthy()
end)

test("parse-token-errors/incomplete-error", function()
    local _, err = grammar_tools.parse_token_grammar("NAME = /x/\nerrors:\n  BAD =")
    expect(err).is_not.to_be_nil()
    expect(err:find("Incomplete error pattern")).to_be_truthy()
end)

test("parse-token-errors/missing-group-name", function()
    local _, err = grammar_tools.parse_token_grammar("TEXT = /abc/\ngroup :\n  FOO = /x/\n")
    expect(err).is_not.to_be_nil()
    expect(err:find("Missing group name")).to_be_truthy()
end)

test("parse-token-errors/uppercase-group-name", function()
    local _, err = grammar_tools.parse_token_grammar("TEXT = /abc/\ngroup Tag:\n  FOO = /x/\n")
    expect(err).is_not.to_be_nil()
    expect(err:find("Invalid group name")).to_be_truthy()
end)

test("parse-token-errors/digit-start-group-name", function()
    local _, err = grammar_tools.parse_token_grammar("TEXT = /abc/\ngroup 1tag:\n  FOO = /x/\n")
    expect(err).is_not.to_be_nil()
    expect(err:find("Invalid group name")).to_be_truthy()
end)

test("parse-token-errors/reserved-group-default", function()
    local _, err = grammar_tools.parse_token_grammar("TEXT = /abc/\ngroup default:\n  FOO = /x/\n")
    expect(err).is_not.to_be_nil()
    expect(err:find("Reserved group name")).to_be_truthy()
end)

test("parse-token-errors/reserved-group-skip", function()
    local _, err = grammar_tools.parse_token_grammar("TEXT = /abc/\ngroup skip:\n  FOO = /x/\n")
    expect(err).is_not.to_be_nil()
    expect(err:find("Reserved group name")).to_be_truthy()
end)

test("parse-token-errors/reserved-group-keywords", function()
    local _, err = grammar_tools.parse_token_grammar("TEXT = /abc/\ngroup keywords:\n  FOO = /x/\n")
    expect(err).is_not.to_be_nil()
    expect(err:find("Reserved group name")).to_be_truthy()
end)

test("parse-token-errors/reserved-group-reserved", function()
    local _, err = grammar_tools.parse_token_grammar("TEXT = /abc/\ngroup reserved:\n  FOO = /x/\n")
    expect(err).is_not.to_be_nil()
    expect(err:find("Reserved group name")).to_be_truthy()
end)

test("parse-token-errors/reserved-group-errors", function()
    local _, err = grammar_tools.parse_token_grammar("TEXT = /abc/\ngroup errors:\n  FOO = /x/\n")
    expect(err).is_not.to_be_nil()
    expect(err:find("Reserved group name")).to_be_truthy()
end)

test("parse-token-errors/duplicate-group-name", function()
    local source = "TEXT = /abc/\ngroup tag:\n  FOO = /x/\ngroup tag:\n  BAR = /y/\n"
    local _, err = grammar_tools.parse_token_grammar(source)
    expect(err).is_not.to_be_nil()
    expect(err:find("Duplicate group name")).to_be_truthy()
end)

test("parse-token-errors/bad-definition-in-group", function()
    local source = "TEXT = /abc/\ngroup tag:\n  not a definition\n"
    local _, err = grammar_tools.parse_token_grammar(source)
    expect(err).is_not.to_be_nil()
    expect(err:find("Expected token definition")).to_be_truthy()
end)

test("parse-token-errors/incomplete-definition-in-group", function()
    local source = "TEXT = /abc/\ngroup tag:\n  FOO = \n"
    local _, err = grammar_tools.parse_token_grammar(source)
    expect(err).is_not.to_be_nil()
    expect(err:find("Incomplete definition")).to_be_truthy()
end)

-- ============================================================================
-- TokenGrammar: token_names and effective_token_names
-- ============================================================================

test("token-names/includes-original-and-alias", function()
    local source = 'STRING_DQ = /"[^"]*"/ -> STRING'
    local grammar, _ = grammar_tools.parse_token_grammar(source)
    local names = grammar:token_names()
    expect(names["STRING_DQ"]).to_be(true)
    expect(names["STRING"]).to_be(true)
end)

test("token-names/includes-names-from-groups", function()
    local source = 'TEXT = /[^<]+/\n\ngroup tag:\n  TAG_NAME = /[a-zA-Z]+/\n  ATTR_DQ = /"[^"]*"/ -> ATTR_VALUE\n'
    local grammar, _ = grammar_tools.parse_token_grammar(source)
    local names = grammar:token_names()
    expect(names["TEXT"]).to_be(true)
    expect(names["TAG_NAME"]).to_be(true)
    expect(names["ATTR_DQ"]).to_be(true)
    expect(names["ATTR_VALUE"]).to_be(true)
end)

test("token-names/excludes-error-definitions", function()
    local source = 'NAME = /[a-z]+/\nerrors:\n  BAD_STRING = /"[^"\\n]*/\n'
    local grammar, _ = grammar_tools.parse_token_grammar(source)
    local names = grammar:token_names()
    expect(names["BAD_STRING"]).to_be_nil()
end)

test("effective-token-names/prefers-alias", function()
    local source = 'TEXT = /[^<]+/\n\ngroup tag:\n  ATTR_DQ = /"[^"]*"/ -> ATTR_VALUE\n'
    local grammar, _ = grammar_tools.parse_token_grammar(source)
    local names = grammar:effective_token_names()
    expect(names["TEXT"]).to_be(true)
    expect(names["ATTR_VALUE"]).to_be(true)
    expect(names["ATTR_DQ"]).to_be_nil()
end)

-- ============================================================================
-- validate_token_grammar
-- ============================================================================

test("validate-token/clean-grammar", function()
    local source = "NAME = /[a-z]+/\nNUMBER = /[0-9]+/"
    local grammar, _ = grammar_tools.parse_token_grammar(source)
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(#issues).to_be(0)
end)

test("validate-token/duplicate-token-names", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.definitions = {
        grammar_tools.TokenDefinition.new({ name = "FOO", pattern = "x", is_regex = true, line_number = 1 }),
        grammar_tools.TokenDefinition.new({ name = "FOO", pattern = "y", is_regex = true, line_number = 2 }),
    }
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "Duplicate")).to_be(true)
end)

test("validate-token/empty-pattern", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.definitions = {
        grammar_tools.TokenDefinition.new({ name = "FOO", pattern = "", is_regex = true, line_number = 1 }),
    }
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "Empty pattern")).to_be(true)
end)

test("validate-token/non-uppercase-name", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.definitions = {
        grammar_tools.TokenDefinition.new({ name = "foo", pattern = "x", is_regex = true, line_number = 1 }),
    }
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "should be UPPER_CASE")).to_be(true)
end)

test("validate-token/non-uppercase-alias", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.definitions = {
        grammar_tools.TokenDefinition.new({ name = "FOO", pattern = "x", is_regex = true, line_number = 1, alias = "bar" }),
    }
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "Alias 'bar'")).to_be(true)
end)

test("validate-token/unknown-lexer-mode", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.mode = "unknown"
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "Unknown lexer mode")).to_be(true)
end)

test("validate-token/valid-mode-indentation", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.mode = "indentation"
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "Unknown lexer mode")).to_be(false)
end)

test("validate-token/valid-mode-layout", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.mode = "layout"
    grammar.layout_keywords = { "let" }
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "Unknown lexer mode")).to_be(false)
end)

test("validate-token/requires-layout-keywords", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.mode = "layout"
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "layout_keywords")).to_be(true)
end)

test("validate-token/unknown-escape-mode", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.escape_mode = "backslash"
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "Unknown escape mode")).to_be(true)
end)

test("validate-token/valid-escape-mode-none", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.escape_mode = "none"
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "Unknown escape mode")).to_be(false)
end)

test("validate-token/empty-pattern-group", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.groups["empty"] = grammar_tools.PatternGroup.new("empty")
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "Empty pattern group")).to_be(true)
end)

test("validate-token/validates-group-definitions", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.groups["tag"] = grammar_tools.PatternGroup.new("tag", {
        grammar_tools.TokenDefinition.new({ name = "foo", pattern = "x", is_regex = true, line_number = 5 }),
    })
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "should be UPPER_CASE")).to_be(true)
end)

test("validate-token/validates-skip-definitions", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.skip_definitions = {
        grammar_tools.TokenDefinition.new({ name = "ws", pattern = "x", is_regex = true, line_number = 1 }),
    }
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "should be UPPER_CASE")).to_be(true)
end)

test("validate-token/validates-error-definitions", function()
    local grammar = grammar_tools.TokenGrammar.new()
    grammar.error_definitions = {
        grammar_tools.TokenDefinition.new({ name = "bad", pattern = "x", is_regex = true, line_number = 1 }),
    }
    local issues = grammar_tools.validate_token_grammar(grammar)
    expect(has_issue(issues, "should be UPPER_CASE")).to_be(true)
end)

-- ============================================================================
-- parse_parser_grammar — happy paths
-- ============================================================================

test("parse-parser/sequence-and-repetition", function()
    local source = "expression = term { ( PLUS | MINUS ) term } ;\nterm = NUMBER ;\n"
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.rules).to_be(2)
    expect(grammar.rules[1].name).to_be("expression")
    expect(grammar.rules[2].name).to_be("term")
end)

test("parse-parser/alternation", function()
    local source = "expr = NUMBER | NAME ;"
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.rules[1].body.type).to_be("alternation")
    expect(#grammar.rules[1].body.choices).to_be(2)
end)

test("parse-parser/optional", function()
    local source = "expr = NUMBER [ PLUS NUMBER ] ;"
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.rules[1].body.type).to_be("sequence")
    expect(grammar.rules[1].body.elements[2].type).to_be("optional")
end)

test("parse-parser/repetition", function()
    local source = "list = { NUMBER } ;"
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.rules[1].body.type).to_be("repetition")
end)

test("parse-parser/group", function()
    local source = "expr = ( NUMBER ) ;"
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.rules[1].body.type).to_be("group")
end)

test("parse-parser/literal-strings", function()
    local source = 'expr = NUMBER "+" NUMBER ;'
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.rules[1].body.type).to_be("sequence")
    expect(grammar.rules[1].body.elements[2].type).to_be("literal")
    expect(grammar.rules[1].body.elements[2].value).to_be("+")
end)

test("parse-parser/distinguishes-rule-and-token-refs", function()
    local source = "program = expr ; expr = NUMBER ;"
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    local ref = grammar.rules[1].body
    expect(ref.type).to_be("rule_reference")
    expect(ref.is_token).to_be(false)
    expect(ref.name).to_be("expr")

    local tok_ref = grammar.rules[2].body
    expect(tok_ref.type).to_be("rule_reference")
    expect(tok_ref.is_token).to_be(true)
    expect(tok_ref.name).to_be("NUMBER")
end)

test("parse-parser/multiple-rules", function()
    local source = "a = NUMBER ; b = NAME ; c = STRING ;"
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.rules).to_be(3)
end)

test("parse-parser/handles-comments", function()
    local source = "# comment\nexpr = NUMBER ; # inline comment"
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.rules).to_be(1)
end)

test("parse-parser/nested-alternation-in-group", function()
    local source = "expr = ( NUMBER | NAME | STRING ) ;"
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.rules[1].body.type).to_be("group")
    expect(grammar.rules[1].body.element.type).to_be("alternation")
    expect(#grammar.rules[1].body.element.choices).to_be(3)
end)

test("parse-parser/tracks-line-numbers", function()
    local source = "\nexpr = NUMBER ;\nterm = NAME ;"
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.rules[1].line_number).to_be(2)
    expect(grammar.rules[2].line_number).to_be(3)
end)

test("parse-parser/complex-expression-grammar", function()
    local source = [[
program = { statement } ;
statement = assignment | expr_stmt ;
assignment = NAME EQUALS expression NEWLINE ;
expr_stmt = expression NEWLINE ;
expression = term { ( PLUS | MINUS ) term } ;
term = factor { ( STAR | SLASH ) factor } ;
factor = NUMBER | NAME | "(" expression ")" ;
]]
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(#grammar.rules).to_be(7)
end)

test("parse-parser/single-element-not-wrapped-in-sequence", function()
    local source = "expr = NUMBER ;"
    local grammar, err = grammar_tools.parse_parser_grammar(source)
    expect(err).to_be_nil()
    expect(grammar.rules[1].body.type).to_be("rule_reference")
end)

-- ============================================================================
-- parse_parser_grammar — error paths
-- ============================================================================

test("parse-parser-errors/unterminated-string-literal", function()
    local _, err = grammar_tools.parse_parser_grammar('expr = "unclosed ;')
    expect(err).is_not.to_be_nil()
    expect(err:find("Unterminated string")).to_be_truthy()
end)

test("parse-parser-errors/unexpected-character", function()
    local _, err = grammar_tools.parse_parser_grammar("expr = @ ;")
    expect(err).is_not.to_be_nil()
    expect(err:find("Unexpected character")).to_be_truthy()
end)

test("parse-parser-errors/missing-semicolon", function()
    local _, err = grammar_tools.parse_parser_grammar("expr = NUMBER")
    expect(err).is_not.to_be_nil()
    expect(err:find("Expected SEMI")).to_be_truthy()
end)

test("parse-parser-errors/missing-equals", function()
    local _, err = grammar_tools.parse_parser_grammar("expr NUMBER ;")
    expect(err).is_not.to_be_nil()
    expect(err:find("Expected EQUALS")).to_be_truthy()
end)

test("parse-parser-errors/empty-sequence-before-pipe", function()
    local _, err = grammar_tools.parse_parser_grammar("expr = | NUMBER ;")
    expect(err).is_not.to_be_nil()
    expect(err:find("Expected at least one element")).to_be_truthy()
end)

test("parse-parser-errors/unclosed-brace", function()
    local _, err = grammar_tools.parse_parser_grammar("expr = { NUMBER ;")
    expect(err).is_not.to_be_nil()
    expect(err:find("Expected RBRACE")).to_be_truthy()
end)

test("parse-parser-errors/unclosed-bracket", function()
    local _, err = grammar_tools.parse_parser_grammar("expr = [ NUMBER ;")
    expect(err).is_not.to_be_nil()
    expect(err:find("Expected RBRACKET")).to_be_truthy()
end)

test("parse-parser-errors/unclosed-paren", function()
    local _, err = grammar_tools.parse_parser_grammar("expr = ( NUMBER ;")
    expect(err).is_not.to_be_nil()
    expect(err:find("Expected RPAREN")).to_be_truthy()
end)

test("parse-parser-errors/unexpected-token-at-rule-start", function()
    local _, err = grammar_tools.parse_parser_grammar("; = NUMBER ;")
    expect(err).is_not.to_be_nil()
    expect(err:find("Expected IDENT")).to_be_truthy()
end)

-- ============================================================================
-- ParserGrammar: rule_names, rule_references, token_references
-- ============================================================================

test("parser-grammar/rule-names", function()
    local source = "program = statement ;\nstatement = NAME ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local names = grammar:rule_names()
    expect(names["program"]).to_be(true)
    expect(names["statement"]).to_be(true)
end)

test("parser-grammar/rule-references-lowercase", function()
    local source = "program = statement ;\nstatement = NAME ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local refs = grammar:rule_references()
    expect(refs["statement"]).to_be(true)
    expect(refs["program"]).to_be_nil()
end)

test("parser-grammar/rule-references-nested", function()
    local source = "program = { statement } ;\nstatement = expr ;\nexpr = NUMBER ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local refs = grammar:rule_references()
    expect(refs["statement"]).to_be(true)
    expect(refs["expr"]).to_be(true)
end)

test("parser-grammar/token-references-uppercase", function()
    local source = "expr = NUMBER PLUS NAME ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local refs = grammar:token_references()
    expect(refs["NUMBER"]).to_be(true)
    expect(refs["PLUS"]).to_be(true)
    expect(refs["NAME"]).to_be(true)
end)

test("parser-grammar/token-references-alternation", function()
    local source = "expr = NUMBER | STRING ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local refs = grammar:token_references()
    expect(refs["NUMBER"]).to_be(true)
    expect(refs["STRING"]).to_be(true)
end)

test("parser-grammar/token-references-optional", function()
    local source = "expr = [ NUMBER ] ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local refs = grammar:token_references()
    expect(refs["NUMBER"]).to_be(true)
end)

test("parser-grammar/token-references-group", function()
    local source = "expr = ( NUMBER ) ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local refs = grammar:token_references()
    expect(refs["NUMBER"]).to_be(true)
end)

test("parser-grammar/token-references-repetition", function()
    local source = "expr = { NUMBER } ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local refs = grammar:token_references()
    expect(refs["NUMBER"]).to_be(true)
end)

-- ============================================================================
-- validate_parser_grammar
-- ============================================================================

test("validate-parser/clean-grammar", function()
    local source = "program = { statement } ;\nstatement = NAME NUMBER ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local token_names = { NAME = true, NUMBER = true }
    local issues = grammar_tools.validate_parser_grammar(grammar, token_names)
    expect(#issues).to_be(0)
end)

test("validate-parser/duplicate-rule-names", function()
    local source = "expr = NUMBER ;\nexpr = NAME ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local issues = grammar_tools.validate_parser_grammar(grammar, nil)
    expect(has_issue(issues, "Duplicate rule name")).to_be(true)
end)

test("validate-parser/non-lowercase-rule-names", function()
    local source = "Program = NUMBER ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local issues = grammar_tools.validate_parser_grammar(grammar, nil)
    expect(has_issue(issues, "should be lowercase")).to_be(true)
end)

test("validate-parser/undefined-rule-references", function()
    local source = "program = statement ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local issues = grammar_tools.validate_parser_grammar(grammar, nil)
    expect(has_issue(issues, "Undefined rule reference")).to_be(true)
    expect(has_issue(issues, "statement")).to_be(true)
end)

test("validate-parser/undefined-token-references", function()
    local source = "expr = SEMICOLON ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local token_names = { NUMBER = true, NAME = true }
    local issues = grammar_tools.validate_parser_grammar(grammar, token_names)
    expect(has_issue(issues, "Undefined token reference")).to_be(true)
    expect(has_issue(issues, "SEMICOLON")).to_be(true)
end)

test("validate-parser/ignores-undefined-tokens-when-nil", function()
    local source = "expr = SEMICOLON ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local issues = grammar_tools.validate_parser_grammar(grammar, nil)
    expect(has_issue(issues, "Undefined token reference")).to_be(false)
end)

test("validate-parser/allows-synthetic-tokens", function()
    local source = "stmt = NAME NEWLINE ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local token_names = { NAME = true }
    local issues = grammar_tools.validate_parser_grammar(grammar, token_names)
    expect(has_issue(issues, "NEWLINE")).to_be(false)
end)

test("validate-parser/reports-unreachable-rules", function()
    local source = "program = NUMBER ;\northan = NAME ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local issues = grammar_tools.validate_parser_grammar(grammar, nil)
    expect(has_issue(issues, "unreachable")).to_be(true)
    expect(has_issue(issues, "orthan")).to_be(true)
end)

test("validate-parser/start-rule-not-unreachable", function()
    local source = "program = NUMBER ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local issues = grammar_tools.validate_parser_grammar(grammar, nil)
    expect(has_issue(issues, "unreachable")).to_be(false)
end)

test("validate-parser/empty-grammar", function()
    local source = ""
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local issues = grammar_tools.validate_parser_grammar(grammar, nil)
    expect(#issues).to_be(0)
end)

-- ============================================================================
-- cross_validate
-- ============================================================================

test("cross-validate/clean-pair", function()
    local token_grammar, _ = grammar_tools.parse_token_grammar("NAME = /[a-z]+/\nNUMBER = /[0-9]+/\n")
    local parser_grammar, _ = grammar_tools.parse_parser_grammar("expr = NAME NUMBER ;\n")
    local issues = grammar_tools.cross_validate(token_grammar, parser_grammar)
    expect(#issues).to_be(0)
end)

test("cross-validate/missing-token-reference", function()
    local token_grammar, _ = grammar_tools.parse_token_grammar("NAME = /[a-z]+/\n")
    local parser_grammar, _ = grammar_tools.parse_parser_grammar("expr = NAME SEMICOLON ;\n")
    local issues = grammar_tools.cross_validate(token_grammar, parser_grammar)
    expect(has_issue(issues, "Error:")).to_be(true)
    expect(has_issue(issues, "SEMICOLON")).to_be(true)
end)

test("cross-validate/unused-token-warning", function()
    local token_grammar, _ = grammar_tools.parse_token_grammar("NAME = /[a-z]+/\nUNUSED = /[0-9]+/\n")
    local parser_grammar, _ = grammar_tools.parse_parser_grammar("expr = NAME ;\n")
    local issues = grammar_tools.cross_validate(token_grammar, parser_grammar)
    expect(has_issue(issues, "Warning:")).to_be(true)
    expect(has_issue(issues, "UNUSED")).to_be(true)
end)

test("cross-validate/synthetic-tokens-valid", function()
    local token_grammar, _ = grammar_tools.parse_token_grammar("NAME = /[a-z]+/\n")
    local parser_grammar, _ = grammar_tools.parse_parser_grammar("stmt = NAME NEWLINE ;\n")
    local issues = grammar_tools.cross_validate(token_grammar, parser_grammar)
    expect(has_issue(issues, "NEWLINE")).to_be(false)
end)

test("cross-validate/indentation-adds-indent-dedent", function()
    local token_grammar, _ = grammar_tools.parse_token_grammar("mode: indentation\nNAME = /[a-z]+/\n")
    local parser_grammar, _ = grammar_tools.parse_parser_grammar("block = INDENT NAME DEDENT ;\n")
    local issues = grammar_tools.cross_validate(token_grammar, parser_grammar)
    expect(has_issue(issues, "INDENT")).to_be(false)
    expect(has_issue(issues, "DEDENT")).to_be(false)
end)

test("cross-validate/alias-considered-used", function()
    local token_grammar, _ = grammar_tools.parse_token_grammar('STRING_DQ = /"[^"]*"/ -> STRING\n')
    local parser_grammar, _ = grammar_tools.parse_parser_grammar("expr = STRING ;\n")
    local issues = grammar_tools.cross_validate(token_grammar, parser_grammar)
    expect(has_issue(issues, "Warning:")).to_be(false)
end)

test("cross-validate/token-without-alias-unused-warning", function()
    local token_grammar, _ = grammar_tools.parse_token_grammar('STRING_DQ = /"[^"]*"/ -> STRING\nUNUSED = /./\n')
    local parser_grammar, _ = grammar_tools.parse_parser_grammar("expr = STRING ;\n")
    local issues = grammar_tools.cross_validate(token_grammar, parser_grammar)
    expect(has_issue(issues, "UNUSED")).to_be(true)
end)

-- ============================================================================
-- Element constructors
-- ============================================================================

test("elements/rule-reference", function()
    local elem = grammar_tools.make_rule_reference("expr", false)
    expect(elem.type).to_be("rule_reference")
    expect(elem.name).to_be("expr")
    expect(elem.is_token).to_be(false)
end)

test("elements/literal", function()
    local elem = grammar_tools.make_literal("+")
    expect(elem.type).to_be("literal")
    expect(elem.value).to_be("+")
end)

test("elements/sequence", function()
    local elem = grammar_tools.make_sequence({})
    expect(elem.type).to_be("sequence")
end)

test("elements/alternation", function()
    local elem = grammar_tools.make_alternation({})
    expect(elem.type).to_be("alternation")
end)

test("elements/repetition", function()
    local inner = grammar_tools.make_literal("x")
    local elem = grammar_tools.make_repetition(inner)
    expect(elem.type).to_be("repetition")
    expect(elem.element.type).to_be("literal")
end)

test("elements/optional", function()
    local inner = grammar_tools.make_literal("x")
    local elem = grammar_tools.make_optional(inner)
    expect(elem.type).to_be("optional")
end)

test("elements/group", function()
    local inner = grammar_tools.make_literal("x")
    local elem = grammar_tools.make_group(inner)
    expect(elem.type).to_be("group")
end)

-- ============================================================================
-- GrammarRule
-- ============================================================================

test("grammar-rule/creates-with-name-body-line", function()
    local body = grammar_tools.make_literal("x")
    local rule = grammar_tools.GrammarRule.new("expr", body, 42)
    expect(rule.name).to_be("expr")
    expect(rule.body.type).to_be("literal")
    expect(rule.line_number).to_be(42)
end)

-- ============================================================================
-- ParserGrammar construction
-- ============================================================================

test("parser-grammar/creates-empty", function()
    local g = grammar_tools.ParserGrammar.new()
    expect(g.rules).to_equal({})
end)

test("parser-grammar/creates-with-rules", function()
    local body = grammar_tools.make_literal("x")
    local rule = grammar_tools.GrammarRule.new("expr", body, 1)
    local g = grammar_tools.ParserGrammar.new({ rule })
    expect(#g.rules).to_be(1)
end)

-- ============================================================================
-- Edge cases: collect_rule_refs and collect_token_refs with nil
-- ============================================================================

test("edge-cases/literal-has-no-references", function()
    local source = 'expr = "+" ;'
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local rule_refs = grammar:rule_references()
    local token_refs = grammar:token_references()
    local rule_count = 0
    for _ in pairs(rule_refs) do rule_count = rule_count + 1 end
    local token_count = 0
    for _ in pairs(token_refs) do token_count = token_count + 1 end
    expect(rule_count).to_be(0)
    expect(token_count).to_be(0)
end)

test("edge-cases/deeply-nested-structures", function()
    local source = "expr = { [ ( NUMBER | name ) ] } ;\nname = NAME ;\n"
    local grammar, _ = grammar_tools.parse_parser_grammar(source)
    local rule_refs = grammar:rule_references()
    local token_refs = grammar:token_references()
    expect(rule_refs["name"]).to_be(true)
    expect(token_refs["NUMBER"]).to_be(true)
    expect(token_refs["NAME"]).to_be(true)
end)

os.exit(Harness.run_main(suite), true)
