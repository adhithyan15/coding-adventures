-- Tests for coding_adventures.grammar_tools.compiler
-- ============================================================================
--
-- The compiler transforms in-memory TokenGrammar and ParserGrammar tables
-- into Lua source code.  Tests verify:
--
--   1. The generated code contains expected header / DO NOT EDIT comment.
--   2. The generated code is valid Lua (loadable via load()).
--   3. Loading the generated code recreates an equivalent grammar table.
--   4. All grammar features round-trip: aliases, skip patterns, error
--      patterns, groups, keywords, mode, escape_mode, case_sensitive,
--      case_insensitive.
--   5. Edge cases: empty grammars, special chars in patterns.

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

-- ===========================================================================
-- Helpers: eval generated Lua code and return the grammar object.
-- ===========================================================================

local function eval_token_grammar(code)
    local fn, err = load(code)
    if not fn then
        error("Failed to load generated code: " .. tostring(err) .. "\n\nCode:\n" .. code)
    end
    local mod = fn()
    return mod.token_grammar()
end

local function eval_parser_grammar(code)
    local fn, err = load(code)
    if not fn then
        error("Failed to load generated code: " .. tostring(err) .. "\n\nCode:\n" .. code)
    end
    local mod = fn()
    return mod.parser_grammar()
end

local function parse_tokens(source)
    local g, err = grammar_tools.parse_token_grammar(source)
    assert(g ~= nil, "parse_token_grammar failed: " .. tostring(err))
    return g
end

local function parse_grammar(source)
    local g, err = grammar_tools.parse_parser_grammar(source)
    assert(g ~= nil, "parse_parser_grammar failed: " .. tostring(err))
    return g
end

-- ===========================================================================
-- compile_token_grammar — output structure
-- ===========================================================================

test("token-structure/do-not-edit-header", function()
    local g = grammar_tools.TokenGrammar.new()
    local code = grammar_tools.compile_token_grammar(g)
    expect(code:find("DO NOT EDIT", 1, true)).to_be_truthy()
end)

test("token-structure/includes-source-file", function()
    local g = grammar_tools.TokenGrammar.new()
    local code = grammar_tools.compile_token_grammar(g, "json.tokens")
    expect(code:find("json.tokens", 1, true)).to_be_truthy()
end)

test("token-structure/omits-source-when-empty", function()
    local g = grammar_tools.TokenGrammar.new()
    local code = grammar_tools.compile_token_grammar(g, "")
    expect(code:find("Source:", 1, true)).to_be_falsy()
end)

test("token-structure/includes-require-grammar-tools", function()
    local g = grammar_tools.TokenGrammar.new()
    local code = grammar_tools.compile_token_grammar(g)
    expect(code:find("grammar_tools", 1, true)).to_be_truthy()
end)

test("token-structure/includes-token-grammar-function", function()
    local g = grammar_tools.TokenGrammar.new()
    local code = grammar_tools.compile_token_grammar(g)
    expect(code:find("token_grammar", 1, true)).to_be_truthy()
end)

-- ===========================================================================
-- compile_token_grammar — round-trip tests
-- ===========================================================================

test("token-roundtrip/empty-grammar", function()
    local original = grammar_tools.TokenGrammar.new()
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    expect(loaded.definitions).to_equal({})
    expect(loaded.keywords).to_equal({})
    expect(loaded.version).to_be(0)
    expect(loaded.case_insensitive).to_be(false)
end)

test("token-roundtrip/regex-token", function()
    local original = parse_tokens("NUMBER = /[0-9]+/")
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    expect(#loaded.definitions).to_be(1)
    local defn = loaded.definitions[1]
    expect(defn.name).to_be("NUMBER")
    expect(defn.pattern).to_be("[0-9]+")
    expect(defn.is_regex).to_be(true)
end)

test("token-roundtrip/literal-token", function()
    local original = parse_tokens('PLUS = "+"')
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    local defn = loaded.definitions[1]
    expect(defn.name).to_be("PLUS")
    expect(defn.pattern).to_be("+")
    expect(defn.is_regex).to_be(false)
end)

test("token-roundtrip/alias", function()
    local original = parse_tokens('STRING_DQ = /"[^"]*"/ -> STRING')
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    expect(loaded.definitions[1].alias).to_be("STRING")
end)

test("token-roundtrip/no-alias-empty-string", function()
    local original = parse_tokens("NAME = /[a-z]+/")
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    expect(loaded.definitions[1].alias).to_be("")
end)

test("token-roundtrip/keywords", function()
    local source = "NAME = /[a-z]+/\nkeywords:\n  if\n  else\n  while\n"
    local original = parse_tokens(source)
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    expect(loaded.keywords).to_equal({"if", "else", "while"})
end)

test("token-roundtrip/skip-definitions", function()
    local source = "NAME = /[a-z]+/\nskip:\n  WHITESPACE = /[ \\t]+/\n"
    local original = parse_tokens(source)
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    expect(#loaded.skip_definitions).to_be(1)
    expect(loaded.skip_definitions[1].name).to_be("WHITESPACE")
end)

test("token-roundtrip/error-definitions", function()
    local source = 'STRING = /"[^"]*"/\nerrors:\n  BAD = /"[^"\\n]*/\n'
    local original = parse_tokens(source)
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    expect(#loaded.error_definitions).to_be(1)
    expect(loaded.error_definitions[1].name).to_be("BAD")
end)

test("token-roundtrip/mode", function()
    local source = "mode: indentation\nNAME = /[a-z]+/"
    local original = parse_tokens(source)
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    expect(loaded.mode).to_be("indentation")
end)

test("token-roundtrip/escape-mode", function()
    local source = 'escapes: none\nSTRING = /"[^"]*"/'
    local original = parse_tokens(source)
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    expect(loaded.escape_mode).to_be("none")
end)

test("token-roundtrip/pattern-groups", function()
    local source = 'TEXT = /[^<]+/\ngroup tag:\n  ATTR = /[a-z]+/\n  EQ = "="\n'
    local original = parse_tokens(source)
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    expect(loaded.groups["tag"]).is_not.to_be_nil()
    expect(#loaded.groups["tag"].definitions).to_be(2)
end)

test("token-roundtrip/multiple-tokens", function()
    local source = "STRING = /\"[^\"]*\"/\nNUMBER = /[0-9]+/\nNAME = /[a-z]+/"
    local original = parse_tokens(source)
    local code = grammar_tools.compile_token_grammar(original)
    local loaded = eval_token_grammar(code)
    expect(#loaded.definitions).to_be(3)
end)

-- ===========================================================================
-- compile_parser_grammar — output structure
-- ===========================================================================

test("parser-structure/do-not-edit-header", function()
    local g = grammar_tools.ParserGrammar.new()
    local code = grammar_tools.compile_parser_grammar(g)
    expect(code:find("DO NOT EDIT", 1, true)).to_be_truthy()
end)

test("parser-structure/includes-parser-grammar-function", function()
    local g = grammar_tools.ParserGrammar.new()
    local code = grammar_tools.compile_parser_grammar(g)
    expect(code:find("parser_grammar", 1, true)).to_be_truthy()
end)

test("parser-structure/includes-require-grammar-tools", function()
    local g = grammar_tools.ParserGrammar.new()
    local code = grammar_tools.compile_parser_grammar(g)
    expect(code:find("grammar_tools", 1, true)).to_be_truthy()
end)

test("parser-structure/includes-source-file", function()
    local g = grammar_tools.ParserGrammar.new()
    local code = grammar_tools.compile_parser_grammar(g, "json.grammar")
    expect(code:find("json.grammar", 1, true)).to_be_truthy()
end)

-- ===========================================================================
-- compile_parser_grammar — round-trip tests
-- ===========================================================================

test("parser-roundtrip/empty-grammar", function()
    local original = grammar_tools.ParserGrammar.new()
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    expect(loaded.version).to_be(0)
    expect(loaded.rules).to_equal({})
end)

test("parser-roundtrip/rule-reference", function()
    local original = parse_grammar("value = NUMBER ;")
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    expect(#loaded.rules).to_be(1)
    local rule = loaded.rules[1]
    expect(rule.name).to_be("value")
    expect(rule.body.type).to_be("rule_reference")
    expect(rule.body.name).to_be("NUMBER")
    expect(rule.body.is_token).to_be(true)
end)

test("parser-roundtrip/alternation", function()
    local original = parse_grammar("value = A | B | C ;")
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    local body = loaded.rules[1].body
    expect(body.type).to_be("alternation")
    expect(#body.choices).to_be(3)
end)

test("parser-roundtrip/sequence", function()
    local original = parse_grammar("pair = KEY COLON VALUE ;")
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    expect(loaded.rules[1].body.type).to_be("sequence")
end)

test("parser-roundtrip/repetition", function()
    local original = parse_grammar("stmts = { stmt } ;")
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    expect(loaded.rules[1].body.type).to_be("repetition")
end)

test("parser-roundtrip/optional", function()
    local original = parse_grammar("expr = NUMBER [ PLUS NUMBER ] ;")
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    local body = loaded.rules[1].body
    expect(body.type).to_be("sequence")
    expect(body.elements[2].type).to_be("optional")
end)

test("parser-roundtrip/literal", function()
    local original = parse_grammar('start = "hello" ;')
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    local body = loaded.rules[1].body
    expect(body.type).to_be("literal")
    expect(body.value).to_be("hello")
end)

test("parser-roundtrip/group", function()
    local original = parse_grammar("expr = ( A | B ) ;")
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    expect(loaded.rules[1].body.type).to_be("group")
end)

test("parser-roundtrip/positive-lookahead", function()
    local original = parse_grammar("expr = &NUMBER value ;")
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    local body = loaded.rules[1].body
    expect(body.type).to_be("sequence")
    expect(body.elements[1].type).to_be("positive_lookahead")
    expect(body.elements[1].element.type).to_be("rule_reference")
end)

test("parser-roundtrip/negative-lookahead", function()
    local original = parse_grammar('expr = !"end" stmt ;')
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    local body = loaded.rules[1].body
    expect(body.type).to_be("sequence")
    expect(body.elements[1].type).to_be("negative_lookahead")
    expect(body.elements[1].element.type).to_be("literal")
    expect(body.elements[1].element.value).to_be("end")
end)

test("parser-roundtrip/one-or-more", function()
    local original = parse_grammar("stmts = { stmt }+ ;")
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    expect(loaded.rules[1].body.type).to_be("one_or_more")
end)

test("parser-roundtrip/separated-repetition", function()
    local original = parse_grammar("args = { expr // COMMA }+ ;")
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    local body = loaded.rules[1].body
    expect(body.type).to_be("separated_repetition")
    expect(body.element.type).to_be("rule_reference")
    expect(body.separator.type).to_be("rule_reference")
    expect(body.at_least_one).to_be(true)
end)

test("parser-roundtrip/line-number-preserved", function()
    local original = parse_grammar("value = NUMBER ;")
    local code = grammar_tools.compile_parser_grammar(original)
    local loaded = eval_parser_grammar(code)
    expect(loaded.rules[1].line_number).to_be(1)
end)

test("parser-roundtrip/json-grammar-full", function()
    local source = [[
value    = object | array | STRING | NUMBER | TRUE | FALSE | NULL ;
object   = LBRACE [ pair { COMMA pair } ] RBRACE ;
pair     = STRING COLON value ;
array    = LBRACKET [ value { COMMA value } ] RBRACKET ;
]]
    local original = parse_grammar(source)
    local code = grammar_tools.compile_parser_grammar(original, "json.grammar")
    local loaded = eval_parser_grammar(code)
    expect(#loaded.rules).to_be(4)
    expect(loaded.rules[1].name).to_be("value")
    expect(loaded.rules[4].name).to_be("array")
end)

os.exit(Harness.run_main(suite), true)
