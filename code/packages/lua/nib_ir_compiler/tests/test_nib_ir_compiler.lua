package.path = "../src/?.lua;" ..
    "../src/?/init.lua;" ..
    "../../test_bootstrap/src/?.lua;" ..
    "../../test_bootstrap/src/?/init.lua;" ..
    "../../compiler_ir/src/?.lua;" ..
    "../../compiler_ir/src/?/init.lua;" ..
    "../../nib_type_checker/src/?.lua;" ..
    "../../nib_type_checker/src/?/init.lua;" ..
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
local nib_type_checker = require("coding_adventures.nib_type_checker")
local compiler = require("coding_adventures.nib_ir_compiler")
local ir = require("coding_adventures.compiler_ir")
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

local function compile_source(source)
    local ast = nib_parser.parse(source)
    local typed = nib_type_checker.check(ast)
    expect(typed.ok).to_be(true)
    return compiler.compile_nib(typed.typed_ast).program
end

add_test("nib_ir_compiler/emits_entrypoint_and_halt", function()
    local program = compile_source("fn main() -> u4 { return 7; }")
    local opcodes = {}
    for _, instr in ipairs(program.instructions) do
        opcodes[#opcodes + 1] = instr.opcode
    end
    expect(#opcodes).to_be_greater_than(0)
    expect(opcodes[1]).to_be(ir.IrOp.LABEL)
end)

add_test("nib_ir_compiler/emits_call_and_add_shapes", function()
    local program = compile_source("fn add(a: u4, b: u4) -> u4 { return a +% b; } fn main() -> u4 { return add(3, 4); }")
    local saw_call = false
    local saw_add = false
    for _, instr in ipairs(program.instructions) do
        saw_call = saw_call or instr.opcode == ir.IrOp.CALL
        saw_add = saw_add or instr.opcode == ir.IrOp.ADD or instr.opcode == ir.IrOp.ADD_IMM
    end
    expect(saw_call).to_be(true)
    expect(saw_add).to_be(true)
end)

add_test("nib_ir_compiler/emits_add_for_plain_two_operand_add_expr_wrapped_in_shift_expr", function()
    -- Regression test: add_expr = shift_expr { (PLUS|MINUS|...) shift_expr }
    -- (#11257). Nib's lexer does not tokenize SHL/SHR,
    -- so every operand of a plain `a + b` is parsed as a shift_expr node
    -- that transparently wraps a single mul_expr child. Before shift_expr
    -- was added to this compiler's expression_rules allowlist,
    -- expression_children(add_expr) filtered out both shift_expr operands,
    -- so compile_add saw zero operands and emitted nothing for the add.
    local program = compile_source("fn add(a: u4, b: u4) -> u4 { return a + b; } fn main() -> u4 { return add(3, 4); }")
    local saw_add = false
    for _, instr in ipairs(program.instructions) do
        saw_add = saw_add or instr.opcode == ir.IrOp.ADD or instr.opcode == ir.IrOp.ADD_IMM
    end
    expect(saw_add).to_be(true)
end)

add_test("nib_ir_compiler/emits_loop_control_flow", function()
    local program = compile_source([[
        fn count_to(n: u4) -> u4 {
            let acc: u4 = 0;
            for i: u4 in 0..n {
                acc = acc +% 1;
            }
            return acc;
        }
    ]])
    local saw_branch = false
    local saw_jump = false
    for _, instr in ipairs(program.instructions) do
        saw_branch = saw_branch or instr.opcode == ir.IrOp.BRANCH_Z
        saw_jump = saw_jump or instr.opcode == ir.IrOp.JUMP
    end
    expect(saw_branch).to_be(true)
    expect(saw_jump).to_be(true)
end)

os.exit(Harness.run_main(suite), true)
