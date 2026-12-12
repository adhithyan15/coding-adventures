package.path = "../src/?.lua;" ..
    "../src/?/init.lua;" ..
    "../../test_bootstrap/src/?.lua;" ..
    "../../test_bootstrap/src/?/init.lua;" ..
    "../../nib_parser/src/?.lua;" ..
    "../../nib_parser/src/?/init.lua;" ..
    "../../type_checker_protocol/src/?.lua;" ..
    "../../type_checker_protocol/src/?/init.lua;" ..
    "../../nib_lexer/src/?.lua;" ..
    "../../nib_lexer/src/?/init.lua;" ..
    "../../parser/src/?.lua;" ..
    "../../parser/src/?/init.lua;" ..
    "../../lexer/src/?.lua;" ..
    "../../lexer/src/?/init.lua;" ..
    "../../grammar_tools/src/?.lua;" ..
    "../../grammar_tools/src/?/init.lua;" ..
    "../../state_machine/src/?.lua;" ..
    "../../state_machine/src/?/init.lua;" ..
    "../../directed_graph/src/?.lua;" ..
    "../../directed_graph/src/?/init.lua;" ..
    package.path

local nib_parser = require("coding_adventures.nib_parser")
local checker = require("coding_adventures.nib_type_checker")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Expect = tb.Expect
local Verdict = tb.Verdict
local expect = Expect.expect

local suite = Harness.Suite.new()

local function add_test(id, fn)
    suite:add(id, function(ctx)
        local ok, err = pcall(fn, ctx)
        if ok then
            return Verdict.pass()
        end
        if type(err) == "table" and getmetatable(err) == Expect.AssertionError then
            return Verdict.fail("not-deep-equal", tostring(err))
        end
        error(err, 0)
    end)
end

add_test("nib_type_checker/accepts_function_calls_and_returns", function()
    local ast = nib_parser.parse("fn add(a: u4, b: u4) -> u4 { return a +% b; } fn main() -> u4 { return add(3, 4); }")
    local result = checker.check(ast)
    expect(result.ok).to_be(true)
end)

add_test("nib_type_checker/accepts_the_loop_subset", function()
    local ast = nib_parser.parse([[
        fn count_to(n: u4) -> u4 {
            let acc: u4 = 0;
            for i: u4 in 0..n {
                acc = acc +% 1;
            }
            return acc;
        }
    ]])
    local result = checker.check(ast)
    expect(result.ok).to_be(true)
end)

add_test("nib_type_checker/reports_assignment_mismatches", function()
    local ast = nib_parser.parse("fn main() { let flag: bool = true; flag = 1; }")
    local result = checker.check(ast)
    expect(result.ok).to_be(false)
end)

add_test("nib_type_checker/reports_arity_mismatches", function()
    local ast = nib_parser.parse("fn add(a: u4, b: u4) -> u4 { return a +% b; } fn main() -> u4 { return add(1); }")
    local result = checker.check(ast)
    expect(result.ok).to_be(false)
end)

add_test("nib_type_checker/reports_type_mismatches_in_plain_two_operand_add_expr", function()
    -- Regression test: add_expr = shift_expr { (PLUS|MINUS|...) shift_expr }
    -- (#11257). Nib's lexer does not tokenize SHL/SHR,
    -- so every operand of a plain `a + b` is parsed as a shift_expr node
    -- that transparently wraps a single mul_expr child. Before shift_expr
    -- was added to this checker's expression_rules allowlist,
    -- expression_children(add_expr) filtered out both shift_expr operands,
    -- so check_expr's add_expr branch never saw >= 2 operands and silently
    -- fell through to the single-child passthrough, inferring only the
    -- left operand's type and never comparing it against the right
    -- operand -- so a u4 + u8 mismatch went unreported.
    local ast = nib_parser.parse("fn main() -> u4 { let a: u4 = 1; let b: u8 = 2; let c: u4 = a + b; return c; }")
    local result = checker.check(ast)
    expect(result.ok).to_be(false)
end)

os.exit(Harness.run_main(suite), true)
