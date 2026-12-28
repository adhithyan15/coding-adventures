-- Differential test of how the Lua engine compiles optional groups.
--
-- Lua patterns cannot make a group optional, so compile_pattern() turns some
-- `(?:A)?` patterns into two patterns tried in order. That rewrite touches
-- regexes shared by many grammars, so it is checked against every `.tokens`
-- pattern in the repository that has a `(?:...)?` group.
--
-- The fixtures record, for each sample input, the match length given by two
-- references (-1 = no match, -2 = the compiled Lua pattern raised an error):
--
--   python  what Python's `re` matches (the behaviour grammars are written for)
--   before  what this engine matched before optional groups were expanded
--
-- The rule: the engine may differ from `before` only by agreeing with
-- `python`. No input gets worse.

package.path = (
    "../src/?.lua;" ..
    "../src/?/init.lua;" ..
    "../../grammar_tools/src/?.lua;" ..
    "../../grammar_tools/src/?/init.lua;" ..
    "../../state_machine/src/?.lua;" ..
    "../../state_machine/src/?/init.lua;" ..
    "../../directed_graph/src/?.lua;" ..
    "../../directed_graph/src/?/init.lua;" ..
    package.path
)

local GrammarLexer = require("coding_adventures.lexer").GrammarLexer
local fixtures = require("optional_group_fixtures")

-- The match length of one pattern at the start of `input`, found the way the
-- lexer finds it: the first compiled pattern that matches at position 1 wins.
local function match_length(pattern, input)
    local ok, length = pcall(function()
        local grammar = { definitions = { { name = "T", pattern = pattern, is_regex = true } } }
        for _, compiled in ipairs(GrammarLexer.new(input, grammar)._patterns) do
            local from, to = input:find(compiled.pattern)
            if from == 1 then return to end
        end
        return -1
    end)
    return ok and length or -2
end

describe("optional group compilation", function()
    it("changes a match only to agree with Python", function()
        local checked, improved, worse = 0, 0, {}
        for _, fixture in ipairs(fixtures) do
            assert.are.equal(#fixture.inputs, #fixture.python)
            assert.are.equal(#fixture.inputs, #fixture.before)
            for i, input in ipairs(fixture.inputs) do
                local now = match_length(fixture.pattern, input)
                checked = checked + 1
                if now ~= fixture.before[i] then
                    if now == fixture.python[i] then
                        improved = improved + 1
                    else
                        worse[#worse + 1] = string.format("%s on %q: before %d, now %d, python %d",
                            fixture.name, input, fixture.before[i], now, fixture.python[i])
                    end
                end
            end
        end
        assert.are.same({}, worse)
        -- Guard against an empty or truncated fixture file passing vacuously.
        assert.is_true(#fixtures >= 66)
        assert.is_true(checked >= 66 * 10)
        -- The number groups really are expanded.
        assert.is_true(improved > 0)
    end)
end)
