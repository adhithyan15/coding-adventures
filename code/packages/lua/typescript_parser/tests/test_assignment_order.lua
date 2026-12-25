-- assignment_expression ordering (#22207)
-- =======================================
--
-- The grammar parser is an ordered-choice packrat PEG: an alternation
-- commits to the FIRST alternative that matches and never revisits that
-- choice when a later token fails. ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8
-- listed conditional_expression first, so in `x = 5;` the conditional
-- matched `x`, the alternation was done, and the statement then failed at
-- `=`. The conditional also matches a prefix of `(a) => a` and `x as T`, so
-- arrows, `as` and `satisfies` were unreachable in ts3.0-ts5.8 (ts4.0
-- included).
--
-- The grammars now list the assignment form first and the conditional
-- last. Which versions have which form:
--
--   form                          versions
--   ----------------------------  ---------------
--   x = 5;  a.b = c;  ...         all six
--   x ??= y;                      ts5.0, ts5.8
--   (a) => a                      ts2.0 and later
--   async arrow, as, satisfies    ts3.0 and later
--
-- The negative control moves the conditional back to the front of a copy
-- of each compiled grammar and checks that `x = 5;` fails again.

package.path = (
    "../src/?.lua;"                                              ..
    "../src/?/init.lua;"                                         ..
    "../../grammar_tools/src/?.lua;"                             ..
    "../../grammar_tools/src/?/init.lua;"                        ..
    "../../lexer/src/?.lua;"                                     ..
    "../../lexer/src/?/init.lua;"                                ..
    "../../state_machine/src/?.lua;"                             ..
    "../../state_machine/src/?/init.lua;"                        ..
    "../../directed_graph/src/?.lua;"                            ..
    "../../directed_graph/src/?/init.lua;"                       ..
    "../../typescript_lexer/src/?.lua;"                          ..
    "../../typescript_lexer/src/?/init.lua;"                     ..
    "../../parser/src/?.lua;"                                    ..
    "../../parser/src/?/init.lua;"                               ..
    package.path
)

local typescript_parser = require("coding_adventures.typescript_parser")
local typescript_lexer  = require("coding_adventures.typescript_lexer")
local parser_pkg        = require("coding_adventures.parser")
local gt                = require("coding_adventures.grammar_tools")

local VERSIONS = { "ts1.0", "ts2.0", "ts3.0", "ts4.0", "ts5.0", "ts5.8" }
local TS2_PLUS = { "ts2.0", "ts3.0", "ts4.0", "ts5.0", "ts5.8" }
local TS3_PLUS = { "ts3.0", "ts4.0", "ts5.0", "ts5.8" }

--- Every node whose rule is `rule_name`, depth first.
local function find_nodes(node, rule_name, out)
    out = out or {}
    if type(node) ~= "table" or not node.rule_name then return out end
    if node.rule_name == rule_name then out[#out + 1] = node end
    for _, child in ipairs(node.children or {}) do
        find_nodes(child, rule_name, out)
    end
    return out
end

--- Every assignment_expression built by the assignment form, i.e. whose
--- first child is the left_hand_side_expression.
local function assignment_nodes(ast)
    local out = {}
    for _, node in ipairs(find_nodes(ast, "assignment_expression")) do
        local first = node.children[1]
        if type(first) == "table" and first.rule_name == "left_hand_side_expression" then
            out[#out + 1] = node
        end
    end
    return out
end

local function parse(source, version)
    local ok, result = pcall(typescript_parser.parse, source, version)
    assert(ok, version .. ": " .. source .. " failed to parse: " .. tostring(result))
    return result
end

describe("assignment_expression order (#22207)", function()
    it("parses assignments under every version", function()
        local cases = {
            { "x = 5;", VERSIONS },
            { "a.b = c;", VERSIONS },
            { "a[i] += 1;", VERSIONS },
            { "x = y = z;", VERSIONS },
            { "x ??= y;", { "ts5.0", "ts5.8" } },
        }
        for _, case in ipairs(cases) do
            for _, version in ipairs(case[2]) do
                local nodes = assignment_nodes(parse(case[1], version))
                assert.is_true(#nodes > 0, version .. ": " .. case[1] .. " is not an assignment")
                assert.are.equal("assignment_operator", nodes[1].children[2].rule_name)
            end
        end
    end)

    it("nests a chained assignment to the right", function()
        for _, version in ipairs(VERSIONS) do
            local nodes = assignment_nodes(parse("x = y = z;", version))
            assert.are.equal(2, #nodes, version)
            assert.are.equal(nodes[2], nodes[1].children[3], version)
        end
    end)

    it("still parses conditionals, arrows, async arrows, yield, as and satisfies", function()
        local cases = {
            { "a ? b : c;", "conditional_expression", VERSIONS },
            { "(a) => a;", "arrow_function", TS2_PLUS },
            { "a => a;", "arrow_function", TS2_PLUS },
            { "x = (a) => a;", "arrow_function", TS2_PLUS },
            { "async (a) => a;", "async_arrow_function", TS3_PLUS },
            { "function* g() { yield x; }", "yield_expression", TS3_PLUS },
            { "x as T;", "ts_as_expression", TS3_PLUS },
            { "x satisfies T;", "ts_satisfies_expression", TS3_PLUS },
            { "x = y as T;", "ts_as_expression", TS3_PLUS },
        }
        for _, case in ipairs(cases) do
            for _, version in ipairs(case[3]) do
                local found = find_nodes(parse(case[1], version), case[2])
                assert.is_true(#found > 0, version .. ": " .. case[1] .. " has no " .. case[2])
            end
        end
        -- A conditional is not mistaken for an assignment.
        for _, version in ipairs(VERSIONS) do
            assert.are.equal(0, #assignment_nodes(parse("a ? b : c;", version)), version)
        end
    end)

    -- A copy of `grammar` with conditional_expression moved back to the
    -- front of assignment_expression, the order ts5.8 had before #22207.
    -- The cached grammar itself is left alone.
    local function conditional_first(grammar)
        local copy = gt.ParserGrammar.new({})
        copy.version = grammar.version
        for _, rule in ipairs(grammar.rules) do
            if rule.name == "assignment_expression" then
                assert.are.equal("alternation", rule.body.type)
                local conditional, others = nil, {}
                for _, choice in ipairs(rule.body.choices) do
                    if choice.type == "rule_reference" and choice.name == "conditional_expression" then
                        conditional = choice
                    else
                        others[#others + 1] = choice
                    end
                end
                assert.is_not_nil(conditional)
                table.insert(others, 1, conditional)
                rule = {
                    name = rule.name,
                    body = { type = "alternation", choices = others },
                    line_number = rule.line_number,
                }
            end
            copy.rules[#copy.rules + 1] = rule
        end
        return copy
    end

    it("negative control: the conditional-first order fails x = 5;", function()
        for _, version in ipairs(VERSIONS) do
            local legacy = conditional_first(typescript_parser.get_grammar(version))
            local function parses(source)
                local tokens = typescript_lexer.tokenize(source, version)
                local ok, ast = pcall(function()
                    return parser_pkg.GrammarParser.new(tokens, legacy):parse()
                end)
                return ok and ast ~= nil
            end
            assert.is_false(parses("x = 5;"), version .. ": conditional-first parsed x = 5;")
            -- The rebuilt grammar is otherwise intact.
            assert.is_true(parses("a ? b : c;"), version .. ": conditional-first failed a ? b : c;")
        end
    end)
end)
