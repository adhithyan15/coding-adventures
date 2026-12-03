-- Tests for mosaic_lexer
-- =====================
--
-- Comprehensive test_bootstrap suite for the hand-written Mosaic lexer.
--
-- Coverage:
--   - Module loads and exposes the public API
--   - VERSION string is present
--   - Empty input -> only EOF
--   - Whitespace and comments are skipped silently
--   - All control keywords: component, slot, when, each, as, from, import
--   - All type keywords: text, number, bool, image, color, node, list, true, false
--   - Structural tokens: { } < > : ; @ , . =
--   - String literals (with escape sequences)
--   - HEX_COLOR: #rgb, #rrggbb, #rrggbbaa
--   - DIMENSION: 16dp, 1.5sp, 100%
--   - NUMBER: integers, negative, floats
--   - NAME: plain identifiers, hyphenated CSS-style names
--   - Position tracking (line and col)
--   - Error handling: unexpected characters, unterminated strings

package.path = (
    "../src/?.lua;"          ..
    "../src/?/init.lua;"     ..
    "../../test_bootstrap/src/?.lua;" ..
    "../../test_bootstrap/src/?/init.lua;" ..
    package.path
)

local lexer = require("coding_adventures.mosaic_lexer")
local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

local suite = Harness.Suite.new()

local function test(id, fn)
    suite:add(id, function(ctx)
        fn(ctx)
        return Verdict.pass()
    end)
end

-- ============================================================================
-- Helpers
-- ============================================================================

local function types(tokens)
    local out = {}
    for _, tok in ipairs(tokens) do
        if tok.type ~= "EOF" then out[#out + 1] = tok.type end
    end
    return out
end

local function lex(src)
    local toks, err = lexer.tokenize(src)
    assert(toks, "unexpected lex error: " .. tostring(err))
    return toks
end

-- ============================================================================
-- Module surface
-- ============================================================================

test("module/loads-successfully", function()
    expect(lexer).to_be_defined()
end)

test("module/exposes-semver-version", function()
    expect(type(lexer.VERSION)).to_be("string")
    expect(lexer.VERSION:match("^%d+%.%d+%.%d+$") ~= nil).to_be(true)
end)

test("module/exposes-tokenize-function", function()
    expect(type(lexer.tokenize)).to_be("function")
end)

test("module/returns-tokens-and-nil-on-success", function()
    local toks, err = lexer.tokenize("")
    expect(type(toks)).to_be("table")
    expect(err).to_be_nil()
end)

-- ============================================================================
-- Empty and whitespace inputs
-- ============================================================================

test("whitespace/empty-string-only-eof", function()
    local toks = lex("")
    expect(#toks).to_be(1)
    expect(toks[1].type).to_be("EOF")
    expect(toks[1].value).to_be("")
end)

test("whitespace/whitespace-only-eof", function()
    local toks = lex("   \t\r\n  ")
    expect(#toks).to_be(1)
    expect(toks[1].type).to_be("EOF")
end)

test("whitespace/line-comment-skipped", function()
    local toks = lex("// this is a comment\n{}")
    expect(types(toks)).to_equal({"LBRACE", "RBRACE"})
end)

test("whitespace/block-comment-skipped", function()
    local toks = lex("/* skip me */ {}")
    expect(types(toks)).to_equal({"LBRACE", "RBRACE"})
end)

test("whitespace/multiline-block-comment-skipped", function()
    local toks = lex("/*\nline1\nline2\n*/ component")
    expect(types(toks)).to_equal({"COMPONENT"})
end)

-- ============================================================================
-- Control keywords
-- ============================================================================

test("control-keywords/component", function()
    local toks = lex("component")
    expect(toks[1].type).to_be("COMPONENT")
    expect(toks[1].value).to_be("component")
end)

test("control-keywords/slot", function()
    expect(lex("slot")[1].type).to_be("SLOT")
end)

test("control-keywords/when", function()
    expect(lex("when")[1].type).to_be("WHEN")
end)

test("control-keywords/each", function()
    expect(lex("each")[1].type).to_be("EACH")
end)

test("control-keywords/as", function()
    expect(lex("as")[1].type).to_be("AS")
end)

test("control-keywords/from", function()
    expect(lex("from")[1].type).to_be("FROM")
end)

test("control-keywords/import", function()
    expect(lex("import")[1].type).to_be("IMPORT")
end)

-- ============================================================================
-- Type keywords
-- ============================================================================

local type_kws = {"text", "number", "bool", "image", "color", "node", "list", "true", "false"}
for _, kw in ipairs(type_kws) do
    test("type-keywords/" .. kw, function()
        local toks = lex(kw)
        expect(toks[1].type).to_be("KEYWORD")
        expect(toks[1].value).to_be(kw)
    end)
end

-- ============================================================================
-- Structural tokens
-- ============================================================================

test("structural/lbrace", function()
    expect(lex("{")[1].type).to_be("LBRACE")
end)

test("structural/rbrace", function()
    expect(lex("}")[1].type).to_be("RBRACE")
end)

test("structural/langle", function()
    expect(lex("<")[1].type).to_be("LANGLE")
end)

test("structural/rangle", function()
    expect(lex(">")[1].type).to_be("RANGLE")
end)

test("structural/colon", function()
    expect(lex(":")[1].type).to_be("COLON")
end)

test("structural/semicolon", function()
    expect(lex(";")[1].type).to_be("SEMICOLON")
end)

test("structural/at", function()
    expect(lex("@")[1].type).to_be("AT")
end)

test("structural/comma", function()
    expect(lex(",")[1].type).to_be("COMMA")
end)

test("structural/dot", function()
    expect(lex(".")[1].type).to_be("DOT")
end)

test("structural/equals", function()
    expect(lex("=")[1].type).to_be("EQUALS")
end)

test("structural/all-in-sequence", function()
    local toks = lex("{}:<>;@,.")
    expect(types(toks)).to_equal(
        {"LBRACE","RBRACE","COLON","LANGLE","RANGLE","SEMICOLON","AT","COMMA","DOT"}
    )
end)

-- ============================================================================
-- String literals
-- ============================================================================

test("strings/simple-string", function()
    local toks = lex('"hello"')
    expect(toks[1].type).to_be("STRING")
    expect(toks[1].value).to_be("hello")
end)

test("strings/empty-string", function()
    local toks = lex('""')
    expect(toks[1].type).to_be("STRING")
    expect(toks[1].value).to_be("")
end)

test("strings/escape-sequences-preserved", function()
    local toks = lex('"a\\nb"')
    expect(toks[1].type).to_be("STRING")
    expect(toks[1].value).to_be("a\\nb")
end)

test("strings/embedded-escaped-quote", function()
    local toks = lex('"say \\"hi\\""')
    expect(toks[1].type).to_be("STRING")
end)

test("strings/unicode-escape", function()
    local toks = lex('"\\u0041"')
    expect(toks[1].type).to_be("STRING")
    expect(toks[1].value).to_be("\\u0041")
end)

-- ============================================================================
-- HEX_COLOR
-- ============================================================================

test("hex-color/rrggbb", function()
    local toks = lex("#2563eb")
    expect(toks[1].type).to_be("HEX_COLOR")
    expect(toks[1].value).to_be("#2563eb")
end)

test("hex-color/rgb", function()
    local toks = lex("#fff")
    expect(toks[1].type).to_be("HEX_COLOR")
    expect(toks[1].value).to_be("#fff")
end)

test("hex-color/rrggbbaa", function()
    local toks = lex("#ff000080")
    expect(toks[1].type).to_be("HEX_COLOR")
    expect(toks[1].value).to_be("#ff000080")
end)

test("hex-color/inside-property", function()
    local toks = lex("background: #2563eb;")
    expect(types(toks)).to_equal({"NAME","COLON","HEX_COLOR","SEMICOLON"})
end)

-- ============================================================================
-- DIMENSION and NUMBER
-- ============================================================================

test("dimension/16dp", function()
    local toks = lex("16dp")
    expect(toks[1].type).to_be("DIMENSION")
    expect(toks[1].value).to_be("16dp")
end)

test("dimension/1.5sp", function()
    local toks = lex("1.5sp")
    expect(toks[1].type).to_be("DIMENSION")
    expect(toks[1].value).to_be("1.5sp")
end)

test("dimension/100-percent", function()
    local toks = lex("100%")
    expect(toks[1].type).to_be("DIMENSION")
    expect(toks[1].value).to_be("100%")
end)

test("dimension/24px", function()
    local toks = lex("24px")
    expect(toks[1].type).to_be("DIMENSION")
    expect(toks[1].value).to_be("24px")
end)

test("number/42", function()
    local toks = lex("42")
    expect(toks[1].type).to_be("NUMBER")
    expect(toks[1].value).to_be("42")
end)

test("number/negative-3.14", function()
    local toks = lex("-3.14")
    expect(toks[1].type).to_be("NUMBER")
    expect(toks[1].value).to_be("-3.14")
end)

test("number/zero", function()
    local toks = lex("0")
    expect(toks[1].type).to_be("NUMBER")
    expect(toks[1].value).to_be("0")
end)

-- ============================================================================
-- NAME tokens
-- ============================================================================

test("name/plain-identifier", function()
    local toks = lex("Column")
    expect(toks[1].type).to_be("NAME")
    expect(toks[1].value).to_be("Column")
end)

test("name/underscore-identifier", function()
    local toks = lex("_my_var")
    expect(toks[1].type).to_be("NAME")
    expect(toks[1].value).to_be("_my_var")
end)

test("name/css-hyphenated-name", function()
    local toks = lex("corner-radius")
    expect(toks[1].type).to_be("NAME")
    expect(toks[1].value).to_be("corner-radius")
end)

test("name/a11y-label-hyphenated-name", function()
    local toks = lex("a11y-label")
    expect(toks[1].type).to_be("NAME")
    expect(toks[1].value).to_be("a11y-label")
end)

-- ============================================================================
-- Position tracking
-- ============================================================================

test("position/tracks-column-on-single-line", function()
    local toks = lex("component Foo")
    expect(toks[1].col).to_be(1)
    expect(toks[2].col).to_be(11)
end)

test("position/all-tokens-on-single-line-have-line-1", function()
    local toks = lex("component Foo { }")
    for _, tok in ipairs(toks) do
        expect(tok.line).to_be(1)
    end
end)

test("position/line-number-increments-after-newline", function()
    local toks = lex("component\nFoo")
    expect(toks[1].line).to_be(1)
    expect(toks[2].line).to_be(2)
end)

test("position/col-resets-to-1-after-newline", function()
    local toks = lex("component\nFoo")
    expect(toks[2].col).to_be(1)
end)

-- ============================================================================
-- Full component round-trip
-- ============================================================================

test("component/complete-component-declaration", function()
    local src = [[
component ProfileCard {
  slot name: text;
  slot count: number = 0;
  Column {
    Text { content: @name; }
  }
}
]]
    local toks = lex(src)
    expect(#toks).to_be_greater_than(15)
    expect(toks[1].type).to_be("COMPONENT")
    expect(toks[1].value).to_be("component")
    expect(toks[2].type).to_be("NAME")
    expect(toks[2].value).to_be("ProfileCard")
    expect(toks[#toks].type).to_be("EOF")
end)

test("component/when-block", function()
    local src = 'when @active { Text { content: "Online"; } }'
    local toks = lex(src)
    local t = types(toks)
    expect(t[1]).to_be("WHEN")
    expect(t[2]).to_be("AT")
    expect(t[3]).to_be("NAME")
    expect(t[4]).to_be("LBRACE")
end)

test("component/each-block", function()
    local src = 'each @items as item { }'
    local toks = lex(src)
    expect(types(toks)).to_equal({"EACH","AT","NAME","AS","NAME","LBRACE","RBRACE"})
end)

test("component/list-of-text-slot-type", function()
    local src = "list<text>"
    local toks = lex(src)
    expect(types(toks)).to_equal({"KEYWORD","LANGLE","KEYWORD","RANGLE"})
    expect(toks[1].value).to_be("list")
    expect(toks[3].value).to_be("text")
end)

test("component/property-with-dimension-value", function()
    local src = "padding: 16dp;"
    local toks = lex(src)
    expect(types(toks)).to_equal({"NAME","COLON","DIMENSION","SEMICOLON"})
    expect(toks[3].value).to_be("16dp")
end)

-- ============================================================================
-- Error handling
-- ============================================================================

test("errors/unexpected-character", function()
    local toks, err = lexer.tokenize("^")
    expect(toks).to_be_nil()
    expect(type(err)).to_be("string")
    expect(err).to_contain("unexpected character")
end)

test("errors/unterminated-string", function()
    local toks, err = lexer.tokenize('"hello')
    expect(toks).to_be_nil()
    expect(type(err)).to_be("string")
end)

test("errors/unterminated-block-comment", function()
    local toks, err = lexer.tokenize("/* not closed")
    expect(toks).to_be_nil()
    expect(type(err)).to_be("string")
end)

os.exit(Harness.run_main(suite), true)
