-- ts5.8 grammar gaps (#21879)
-- ===========================
--
-- The grammar parser is an ordered-choice packrat PEG: an alternation
-- commits to the FIRST alternative that matches and never comes back when
-- a later token fails. Contextual words such as `keyof`, `readonly`,
-- `infer`, `type` and `as` lex as NAME, so a rule that accepts a bare NAME
-- matches a prefix of the form that starts with the word. ts5.8.grammar
-- had six gaps of that kind or of plain omission; the compiled
-- _grammar_ts5_8.lua is regenerated from the fixed grammar:
--
--   rule                  source that did not parse
--   --------------------  ------------------------------------
--   primary_type          keyof T, readonly T[], infer U
--   conditional_type      T extends U ? X : Y
--   import/export spec.   { type X }, { type X as Y }
--   typed_parameter_list  f(a, b,)
--   call_expression       super(1)
--   ts_as_expression      x as const, x as unknown as T
--
-- The second block checks the forms the new ordering must keep:
-- `{ type }` and `{ type as t }` still import a binding NAMED `type`, a
-- rest parameter still follows a comma, and generic array types and
-- unions still parse.
--
-- Slice B1 added five more forms:
--
--   rule                      source that did not parse
--   ------------------------  ---------------------------------------
--   call / member_expression  f<T>(x), new Set<string>()
--   type_member               { a: string; b: number }, { a, b }
--   union / intersection      type X = | A | B
--   property_name, member     { default: 1 }, x.new, { new: number }
--   array_type                (typeof X)[number], T["k"], T[K][]
--
-- `a < b > (c)` is read as tsc reads it, a call with type argument `b`;
-- `a < b > c` and `a < b && c > (d)` stay comparisons.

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

local function parse(source)
    local ok, result = pcall(typescript_parser.parse, source, "ts5.8")
    assert(ok, "ts5.8: " .. source .. " failed to parse: " .. tostring(result))
    return result
end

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

--- The values of a node's direct token children, joined by spaces.
local function tokens_of(node)
    local values = {}
    for _, child in ipairs(node.children) do
        if not child.rule_name then values[#values + 1] = child.value end
    end
    return table.concat(values, " ")
end

--- tokens_of for every `rule_name` node, joined by " | ".
local function all_tokens(ast, rule_name)
    local parts = {}
    for _, node in ipairs(find_nodes(ast, rule_name)) do
        parts[#parts + 1] = tokens_of(node)
    end
    return table.concat(parts, " | ")
end

--- The rule names of a node's direct child nodes, in order.
local function child_rules(node)
    local rules = {}
    for _, child in ipairs(node.children) do
        if child.rule_name then rules[#rules + 1] = child.rule_name end
    end
    return rules
end

--- True if `list` contains `value`.
local function contains(list, value)
    for _, item in ipairs(list) do
        if item == value then return true end
    end
    return false
end

--- True if some `rule_name` node's direct tokens are exactly `want`.
local function some_tokens_equal(ast, rule_name, want)
    for _, node in ipairs(find_nodes(ast, rule_name)) do
        if tokens_of(node) == want then return true end
    end
    return false
end

--- True if some `rule_name` node's direct tokens start with `first`.
local function some_starts_with(ast, rule_name, first)
    for _, node in ipairs(find_nodes(ast, rule_name)) do
        local child = node.children[1]
        if child and not child.rule_name and child.value == first then return true end
    end
    return false
end

describe("ts5.8 grammar gaps (#21879): new forms", function()
    it("parses the keyof type operator", function()
        assert.is_true(some_starts_with(parse("let k: keyof T;"), "primary_type", "keyof"))
    end)

    it("parses readonly array types", function()
        assert.is_true(some_starts_with(parse("let m: readonly number[];"), "primary_type", "readonly"))
    end)

    it("builds the extends form of conditional_type, with infer", function()
        local ast = parse("type A<T> = T extends Array<infer U> ? U : never;")
        local found = false
        for _, node in ipairs(find_nodes(ast, "conditional_type")) do
            if tokens_of(node) == "extends ? :" then found = true end
        end
        assert.is_true(found, "no conditional_type with `extends ? :`")
        local infer = false
        for _, node in ipairs(find_nodes(ast, "primary_type")) do
            if tokens_of(node) == "infer U" then infer = true end
        end
        assert.is_true(infer, "no `infer U` primary_type")
    end)

    it("parses type-only import specifiers", function()
        assert.are.equal("type X | y",
            all_tokens(parse('import { type X, y } from "z";'), "import_specifier"))
        assert.are.equal("type X as Y",
            all_tokens(parse('import { type X as Y } from "z";'), "import_specifier"))
    end)

    it("parses type-only export specifiers", function()
        assert.are.equal("type X | y", all_tokens(parse("export { type X, y };"), "export_specifier"))
    end)

    it("accepts a trailing comma after the last typed parameter", function()
        local list = find_nodes(parse("function f(a: number, b: string,) {}"), "typed_parameter_list")[1]
        assert.are.equal(2, #find_nodes(list, "typed_parameter"))
        assert.are.equal(",", list.children[#list.children].value)
    end)

    it("parses super(...) as a call_expression", function()
        local ast = parse("class A extends B { constructor() { super(1); } }")
        assert.is_true(some_starts_with(ast, "call_expression", "super"))
    end)

    it("parses as const", function()
        assert.are.equal("as const", all_tokens(parse("const a = [1, 2] as const;"), "ts_as_expression"))
    end)

    it("parses an as chain", function()
        local ast = parse("const a = b as unknown as C;")
        local nodes = find_nodes(ast, "ts_as_expression")
        assert.are.equal(1, #nodes)
        assert.are.equal("as as", tokens_of(nodes[1]))
        local types = 0
        for _, child in ipairs(nodes[1].children) do
            if child.rule_name == "type_expression" then types = types + 1 end
        end
        assert.are.equal(2, types)
    end)
end)

describe("ts5.8 grammar gaps (#21879 slice B1): new forms", function()
    it("parses type arguments on new", function()
        local found = false
        for _, node in ipairs(find_nodes(parse("new Set<string>();"), "member_expression")) do
            local first = node.children[1]
            if not first.rule_name and first.value == "new"
                and contains(child_rules(node), "type_arguments") then
                found = true
            end
        end
        assert.is_true(found, "no `new` member_expression with type_arguments")
        local ast = parse("new Map<number, number>();")
        assert.are.equal(1, #find_nodes(ast, "type_arguments"))
        assert.are.equal(",", all_tokens(ast, "type_argument_list"))
    end)

    it("parses type arguments on a call", function()
        local calls = find_nodes(parse("f<T>(x);"), "call_expression")
        assert.are.equal(1, #calls)
        local rules = child_rules(calls[1])
        assert.are.same({ "type_arguments", "arguments" }, { rules[#rules - 1], rules[#rules] })
    end)

    it("reads a < b > (c) as tsc does: a call with type argument b", function()
        local ast = parse("a < b > (c);")
        local calls = find_nodes(ast, "call_expression")
        assert.are.equal(1, #calls)
        assert.is_true(contains(child_rules(calls[1]), "type_arguments"))
        assert.is_false(some_tokens_equal(ast, "relational_expression", "< >"))
    end)

    it("separates type members with ; or , and lets the last one omit it", function()
        assert.are.equal("; | ", all_tokens(parse("let t: { a: string; b: number };"), "type_member"))
        assert.are.equal(", | ", all_tokens(parse("let u: { a: string, b: number };"), "type_member"))
    end)

    it("accepts a leading | or & in unions and intersections", function()
        assert.is_true(some_tokens_equal(parse("type X = | A | B;"), "union_type", "| |"))
        assert.is_true(some_tokens_equal(parse("type Y = & A & B;"), "intersection_type", "& &"))
    end)

    it("accepts reserved words as property names", function()
        assert.are.equal("default | new",
            all_tokens(parse("let o = { default: false, new: 1 };"), "reserved_word"))
        assert.are.equal("default | new", all_tokens(parse("x.default; y.new;"), "reserved_word"))
        assert.are.equal("default | delete",
            all_tokens(parse("interface I { default: string; delete(): void }"), "reserved_word"))
        local ast = parse("let t: { new: number };")
        assert.are.equal("new", all_tokens(ast, "reserved_word"))
        assert.are.equal(0, #find_nodes(ast, "construct_signature"))
    end)

    it("parses indexed access types", function()
        local indexed = {}
        for _, node in ipairs(find_nodes(parse("type A = (typeof X)[number];"), "array_type")) do
            if contains(child_rules(node), "type_expression") then indexed[#indexed + 1] = node end
        end
        assert.are.equal(1, #indexed)
        assert.are.equal("[ ]", tokens_of(indexed[1]))
        assert.are.equal(1, #find_nodes(parse('type B = T["k"];'), "literal_type"))
        assert.is_true(some_tokens_equal(parse("type C = T[K][];"), "array_type", "[ ] [ ]"))
    end)

    it("lets the member of a mapped type end with ;", function()
        local ast = parse("type M = { [K in T]: X; };")
        local mapped = find_nodes(ast, "mapped_type")
        assert.are.equal(1, #mapped)
        assert.are.equal("; }", tokens_of(mapped[1]):sub(-3))
        assert.are.equal(0, #find_nodes(ast, "object_type"))
    end)
end)

describe("ts5.8 grammar gaps (#21879): kept forms", function()
    it("still imports a binding named type", function()
        assert.are.equal("type", all_tokens(parse('import { type } from "z";'), "import_specifier"))
    end)

    it("still imports a binding named type with an alias", function()
        assert.are.equal("type as t", all_tokens(parse('import { type as t } from "z";'), "import_specifier"))
    end)

    it("still parses a rest parameter after a comma", function()
        assert.are.equal(1, #find_nodes(parse("function f(a, ...r) {}"), "rest_typed_parameter"))
    end)

    it("still parses generic array types", function()
        local ast = parse("let z: Foo<Bar>[];")
        local refs = {}
        for _, node in ipairs(find_nodes(ast, "type_reference")) do
            refs[#refs + 1] = node.children[1].value
        end
        assert.are.same({ "Foo", "Bar" }, refs)
        assert.are.equal(1, #find_nodes(ast, "type_arguments"))
    end)

    it("still parses union types", function()
        local found = false
        for _, node in ipairs(find_nodes(parse("let u: A | B | C;"), "union_type")) do
            if tokens_of(node) == "| |" then found = true end
        end
        assert.is_true(found)
    end)

    it("still reads comparisons that are not calls", function()
        local ast = parse("a < b > c;")
        assert.are.equal(0, #find_nodes(ast, "type_arguments"))
        assert.are.equal(0, #find_nodes(ast, "call_expression"))
        assert.is_true(some_tokens_equal(ast, "relational_expression", "< >"))
        assert.are.equal(0, #find_nodes(parse("a < b && c > (d);"), "type_arguments"))
    end)

    it("still parses nested generic calls", function()
        assert.are.equal(2, #find_nodes(parse("f<Array<number> >(x);"), "type_arguments"))
        local ast = parse("f<Map<string, Set<Array<T> > > >(x);")
        assert.are.equal(4, #find_nodes(ast, "type_arguments"))
        assert.are.equal(1, #find_nodes(ast, "call_expression"))
    end)

    -- Flat lists of comparisons parse at any practical length. Each `a < b`
    -- could start a type argument list, and without the grammar's fast-fail
    -- check each later one nested inside the one before, so the rule depth
    -- grew with the length of the list. n items must give n comparisons and
    -- no type arguments; a chain of n names joined by `<` must give one
    -- comparison with n - 1 operators.
    for _, n in ipairs({ 50, 200 }) do
        it("still reads flat lists of " .. n .. " comparisons as comparisons", function()
            local pairs_, items, names, ops = {}, {}, {}, {}
            for k = 1, n do
                pairs_[k] = "a < b"
                items[k] = "i < " .. (k - 1)
                names[k] = "a"
            end
            for k = 1, n - 1 do ops[k] = "<" end
            local sources = {
                "f(" .. table.concat(pairs_, ", ") .. ");",
                "x = [" .. table.concat(items, ", ") .. "];",
            }
            for _, source in ipairs(sources) do
                local ast = parse(source)
                assert.are.equal(0, #find_nodes(ast, "type_arguments"))
                local count = 0
                for _, node in ipairs(find_nodes(ast, "relational_expression")) do
                    if tokens_of(node) == "<" then count = count + 1 end
                end
                assert.are.equal(n, count)
            end
            local ast = parse("x = " .. table.concat(names, " < ") .. ";")
            assert.are.equal(0, #find_nodes(ast, "type_arguments"))
            assert.is_true(some_tokens_equal(ast, "relational_expression", table.concat(ops, " ")))
        end)
    end

    -- Lua's own stack is deep: before the fix the nesting overflowed it
    -- between 4,000 and 5,000 items, so a 5,000-item list is checked too.
    it("still reads a flat list of 5,000 comparisons as comparisons", function()
        local pairs_ = {}
        for k = 1, 5000 do pairs_[k] = "a < b" end
        local ast = parse("f(" .. table.concat(pairs_, ", ") .. ");")
        assert.are.equal(0, #find_nodes(ast, "type_arguments"))
    end)

    it("still parses a mapped type without a separator", function()
        local ast = parse("type M = { [K in T]: X };")
        assert.are.equal(1, #find_nodes(ast, "mapped_type"))
        assert.are.equal(0, #find_nodes(ast, "object_type"))
    end)

    it("keeps a quoted property name a STRING", function()
        local ast = parse('x = { "default": 1 };')
        assert.are.equal(0, #find_nodes(ast, "reserved_word"))
        local names = find_nodes(ast, "property_name")
        assert.are.equal(1, #names)
        assert.are.equal("STRING", names[1].children[1].type)
    end)

    it("still rejects members with no separator and a string after a dot", function()
        for _, source in ipairs({ "let t: { a: string b: number };", 'x."new";' }) do
            local ok = pcall(typescript_parser.parse, source, "ts5.8")
            assert.is_false(ok, source .. " should not parse")
        end
    end)
end)
