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
end)
