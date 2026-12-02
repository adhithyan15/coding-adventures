-- Tests for virtual-machine.
--
-- Comprehensive test suite covering both VirtualMachine (hard-coded
-- opcodes) and GenericVM (handler-based pluggable opcodes).  Targets 95%+
-- line coverage.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local vm_mod = require("coding_adventures.virtual_machine")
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

-- Shorthand aliases for readability
local I = vm_mod.instruction
local AC = vm_mod.assemble_code
local VM = vm_mod.VirtualMachine
local GVM = vm_mod.GenericVM

-- Opcode aliases
local LOAD_CONST    = vm_mod.OP_LOAD_CONST
local POP           = vm_mod.OP_POP
local DUP           = vm_mod.OP_DUP
local STORE_NAME    = vm_mod.OP_STORE_NAME
local LOAD_NAME     = vm_mod.OP_LOAD_NAME
local STORE_LOCAL   = vm_mod.OP_STORE_LOCAL
local LOAD_LOCAL    = vm_mod.OP_LOAD_LOCAL
local ADD           = vm_mod.OP_ADD
local SUB           = vm_mod.OP_SUB
local MUL           = vm_mod.OP_MUL
local DIV           = vm_mod.OP_DIV
local CMP_EQ        = vm_mod.OP_CMP_EQ
local CMP_LT        = vm_mod.OP_CMP_LT
local CMP_GT        = vm_mod.OP_CMP_GT
local JUMP          = vm_mod.OP_JUMP
local JUMP_IF_FALSE = vm_mod.OP_JUMP_IF_FALSE
local JUMP_IF_TRUE  = vm_mod.OP_JUMP_IF_TRUE
local CALL          = vm_mod.OP_CALL
local RETURN        = vm_mod.OP_RETURN
local PRINT         = vm_mod.OP_PRINT
local HALT          = vm_mod.OP_HALT

-- =========================================================================
-- MODULE BASICS
-- =========================================================================

test("module/has-version", function()
    expect(vm_mod.VERSION).to_be("0.1.0")
end)

test("module/exports-all-opcode-constants", function()
    expect(LOAD_CONST).to_be(0x01)
    expect(POP).to_be(0x02)
    expect(DUP).to_be(0x03)
    expect(STORE_NAME).to_be(0x10)
    expect(LOAD_NAME).to_be(0x11)
    expect(STORE_LOCAL).to_be(0x12)
    expect(LOAD_LOCAL).to_be(0x13)
    expect(ADD).to_be(0x20)
    expect(SUB).to_be(0x21)
    expect(MUL).to_be(0x22)
    expect(DIV).to_be(0x23)
    expect(CMP_EQ).to_be(0x30)
    expect(CMP_LT).to_be(0x31)
    expect(CMP_GT).to_be(0x32)
    expect(JUMP).to_be(0x40)
    expect(JUMP_IF_FALSE).to_be(0x41)
    expect(JUMP_IF_TRUE).to_be(0x42)
    expect(CALL).to_be(0x50)
    expect(RETURN).to_be(0x51)
    expect(PRINT).to_be(0x60)
    expect(HALT).to_be(0xFF)
end)

-- =========================================================================
-- INSTRUCTION
-- =========================================================================

test("instruction/creates-with-opcode-and-operand", function()
    local instr = I(LOAD_CONST, 1)
    expect(instr.opcode).to_be(LOAD_CONST)
    expect(instr.operand).to_be(1)
end)

test("instruction/creates-with-opcode-only", function()
    local instr = I(ADD)
    expect(instr.opcode).to_be(ADD)
    expect(instr.operand).to_be_nil()
end)

test("instruction/formats-with-operand", function()
    local s = vm_mod.instruction_tostring(I(LOAD_CONST, 1))
    expect(s).to_be("Instruction(0x01, 1)")
end)

test("instruction/formats-without-operand", function()
    local s = vm_mod.instruction_tostring(I(ADD))
    expect(s).to_be("Instruction(0x20)")
end)

-- =========================================================================
-- CODE OBJECT (assemble_code)
-- =========================================================================

test("assemble_code/bundles-instructions-constants-names", function()
    local code = AC(
        { I(LOAD_CONST, 1), I(HALT) },
        { 42 },
        { "x" }
    )
    expect(#code.instructions).to_be(2)
    expect(code.constants[1]).to_be(42)
    expect(code.names[1]).to_be("x")
end)

test("assemble_code/defaults-constants-and-names-to-empty", function()
    local code = AC({ I(HALT) })
    expect(code.constants).to_equal({})
    expect(code.names).to_equal({})
end)

test("assemble_code/defaults-everything-when-nil", function()
    local code = AC()
    expect(code.instructions).to_equal({})
    expect(code.constants).to_equal({})
    expect(code.names).to_equal({})
end)

-- =========================================================================
-- HELPER FUNCTIONS
-- =========================================================================

test("is_falsy/nil-is-falsy", function()
    expect(vm_mod.is_falsy(nil)).to_be(true)
end)

test("is_falsy/0-is-falsy", function()
    expect(vm_mod.is_falsy(0)).to_be(true)
end)

test("is_falsy/empty-string-is-falsy", function()
    expect(vm_mod.is_falsy("")).to_be(true)
end)

test("is_falsy/1-is-truthy", function()
    expect(vm_mod.is_falsy(1)).to_be(false)
end)

test("is_falsy/-1-is-truthy", function()
    expect(vm_mod.is_falsy(-1)).to_be(false)
end)

test("is_falsy/non-empty-string-is-truthy", function()
    expect(vm_mod.is_falsy("hello")).to_be(false)
end)

test("is_falsy/table-is-truthy", function()
    expect(vm_mod.is_falsy({})).to_be(false)
end)

test("vm_add/adds-two-numbers", function()
    expect(vm_mod.vm_add(3, 4)).to_be(7)
end)

test("vm_add/concatenates-two-strings", function()
    expect(vm_mod.vm_add("foo", "bar")).to_be("foobar")
end)

test("vm_add/errors-on-mixed-types", function()
    expect(function() vm_mod.vm_add(1, "bar") end).to_throw("TypeError: Cannot add number and string")
end)

test("copy_array/returns-shallow-copy", function()
    local orig = {1, 2, 3}
    local c = vm_mod.copy_array(orig)
    expect(c).to_equal(orig)
    c[1] = 99
    expect(orig[1]).to_be(1)
end)

test("copy_array/copies-empty-array", function()
    expect(vm_mod.copy_array({})).to_equal({})
end)

test("copy_map/returns-shallow-copy", function()
    local orig = { a = 1, b = 2 }
    local c = vm_mod.copy_map(orig)
    expect(c).to_equal(orig)
    c.a = 99
    expect(orig.a).to_be(1)
end)

-- =========================================================================
-- VIRTUAL MACHINE -- Opcode Tests
-- =========================================================================

test("VirtualMachine/LOAD_CONST/pushes-constant", function()
    local vm = VM.new()
    local code = AC({ I(LOAD_CONST, 1), I(HALT) }, { 42 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(42)
end)

test("VirtualMachine/LOAD_CONST/errors-out-of-bounds", function()
    local vm = VM.new()
    local code = AC({ I(LOAD_CONST, 5), I(HALT) }, { 42 })
    expect(function() vm:execute(code) end).to_throw("InvalidOperandError: LOAD_CONST 5 out of bounds")
end)

test("VirtualMachine/LOAD_CONST/errors-index-0", function()
    local vm = VM.new()
    local code = AC({ I(LOAD_CONST, 0), I(HALT) }, { 42 })
    expect(function() vm:execute(code) end).to_throw("InvalidOperandError: LOAD_CONST 0 out of bounds")
end)

test("VirtualMachine/POP/discards-top", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(POP),
        I(HALT),
    }, { 10, 20 })
    vm:execute(code)
    expect(#vm.stack).to_be(1)
    expect(vm.stack[1]).to_be(10)
end)

test("VirtualMachine/POP/errors-empty-stack", function()
    local vm = VM.new()
    local code = AC({ I(POP), I(HALT) })
    expect(function() vm:execute(code) end).to_throw("StackUnderflowError")
end)

test("VirtualMachine/DUP/duplicates-top", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(DUP),
        I(HALT),
    }, { 7 })
    vm:execute(code)
    expect(#vm.stack).to_be(2)
    expect(vm.stack[1]).to_be(7)
    expect(vm.stack[2]).to_be(7)
end)

test("VirtualMachine/DUP/errors-empty-stack", function()
    local vm = VM.new()
    local code = AC({ I(DUP), I(HALT) })
    expect(function() vm:execute(code) end).to_throw("StackUnderflowError: DUP empty stack")
end)

test("VirtualMachine/STORE_NAME-LOAD_NAME/stores-and-loads", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(STORE_NAME, 1),
        I(LOAD_NAME, 1),
        I(HALT),
    }, { 99 }, { "x" })
    vm:execute(code)
    expect(vm.stack[1]).to_be(99)
    expect(vm.variables["x"]).to_be(99)
end)

test("VirtualMachine/STORE_NAME-LOAD_NAME/errors-undefined-variable", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_NAME, 1),
        I(HALT),
    }, {}, { "undefined_var" })
    expect(function() vm:execute(code) end).to_throw("UndefinedNameError: Variable 'undefined_var' is not defined")
end)

test("VirtualMachine/STORE_LOCAL-LOAD_LOCAL/stores-and-loads", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(STORE_LOCAL, 1),
        I(LOAD_LOCAL, 1),
        I(HALT),
    }, { 55 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(55)
end)

test("VirtualMachine/STORE_LOCAL-LOAD_LOCAL/extends-locals-array", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(STORE_LOCAL, 3),
        I(HALT),
    }, { 77 })
    vm:execute(code)
    expect(vm.locals[3]).to_be(77)
end)

test("VirtualMachine/STORE_LOCAL-LOAD_LOCAL/errors-uninitialized", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_LOCAL, 5),
        I(HALT),
    })
    expect(function() vm:execute(code) end).to_throw("InvalidOperandError: LOAD_LOCAL 5 uninitialized")
end)

test("VirtualMachine/STORE_LOCAL-LOAD_LOCAL/errors-index-0", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_LOCAL, 0),
        I(HALT),
    })
    expect(function() vm:execute(code) end).to_throw("InvalidOperandError: LOAD_LOCAL 0 uninitialized")
end)

test("VirtualMachine/ADD/adds-two-numbers", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(ADD),
        I(HALT),
    }, { 3, 4 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(7)
end)

test("VirtualMachine/ADD/concatenates-strings", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(ADD),
        I(HALT),
    }, { "hello", " world" })
    vm:execute(code)
    expect(vm.stack[1]).to_be("hello world")
end)

test("VirtualMachine/ADD/errors-mixed-types", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(ADD),
        I(HALT),
    }, { 1, "two" })
    expect(function() vm:execute(code) end).to_throw()
end)

test("VirtualMachine/SUB/subtracts-two-numbers", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(SUB),
        I(HALT),
    }, { 10, 3 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(7)
end)

test("VirtualMachine/MUL/multiplies-two-numbers", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(MUL),
        I(HALT),
    }, { 6, 7 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(42)
end)

test("VirtualMachine/DIV/integer-division", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(DIV),
        I(HALT),
    }, { 10, 3 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(3)
end)

test("VirtualMachine/DIV/errors-division-by-zero", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(DIV),
        I(HALT),
    }, { 10, 0 })
    expect(function() vm:execute(code) end).to_throw("DivisionByZeroError: Division by zero")
end)

test("VirtualMachine/CMP_EQ/pushes-1-when-equal", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(CMP_EQ),
        I(HALT),
    }, { 5, 5 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(1)
end)

test("VirtualMachine/CMP_EQ/pushes-0-when-not-equal", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(CMP_EQ),
        I(HALT),
    }, { 5, 6 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(0)
end)

test("VirtualMachine/CMP_LT/pushes-1-when-lt", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(CMP_LT),
        I(HALT),
    }, { 3, 5 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(1)
end)

test("VirtualMachine/CMP_LT/pushes-0-when-ge", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(CMP_LT),
        I(HALT),
    }, { 5, 3 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(0)
end)

test("VirtualMachine/CMP_GT/pushes-1-when-gt", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(CMP_GT),
        I(HALT),
    }, { 5, 3 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(1)
end)

test("VirtualMachine/CMP_GT/pushes-0-when-le", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(CMP_GT),
        I(HALT),
    }, { 3, 5 })
    vm:execute(code)
    expect(vm.stack[1]).to_be(0)
end)

test("VirtualMachine/JUMP/jumps-to-target", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(JUMP, 4),
        I(LOAD_CONST, 2),
        I(HALT),
    }, { 10, 20 })
    vm:execute(code)
    expect(#vm.stack).to_be(1)
    expect(vm.stack[1]).to_be(10)
end)

test("VirtualMachine/JUMP_IF_FALSE/jumps-when-0", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(JUMP_IF_FALSE, 4),
        I(LOAD_CONST, 2),
        I(HALT),
    }, { 0, 99 })
    vm:execute(code)
    expect(#vm.stack).to_be(0)
end)

test("VirtualMachine/JUMP_IF_FALSE/falls-through-when-truthy", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(JUMP_IF_FALSE, 4),
        I(LOAD_CONST, 2),
        I(HALT),
    }, { 1, 99 })
    vm:execute(code)
    expect(#vm.stack).to_be(1)
    expect(vm.stack[1]).to_be(99)
end)

test("VirtualMachine/JUMP_IF_TRUE/jumps-when-truthy", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(JUMP_IF_TRUE, 4),
        I(LOAD_CONST, 2),
        I(HALT),
    }, { 1, 99 })
    vm:execute(code)
    expect(#vm.stack).to_be(0)
end)

test("VirtualMachine/JUMP_IF_TRUE/falls-through-when-falsy", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(JUMP_IF_TRUE, 4),
        I(LOAD_CONST, 2),
        I(HALT),
    }, { 0, 99 })
    vm:execute(code)
    expect(#vm.stack).to_be(1)
    expect(vm.stack[1]).to_be(99)
end)

test("VirtualMachine/CALL-RETURN/calls-function-and-returns", function()
    local vm = VM.new()
    local func_code = AC({
        I(LOAD_CONST, 1),
        I(RETURN),
    }, { 42 })

    local main_code = AC({
        I(LOAD_CONST, 1),
        I(STORE_NAME, 1),
        I(CALL, 1),
        I(HALT),
    }, { func_code }, { "my_func" })

    vm:execute(main_code)
    expect(vm.stack[1]).to_be(42)
end)

test("VirtualMachine/CALL-RETURN/errors-undefined-function", function()
    local vm = VM.new()
    local code = AC({
        I(CALL, 1),
        I(HALT),
    }, {}, { "nonexistent" })
    expect(function() vm:execute(code) end).to_throw("UndefinedNameError: Function 'nonexistent' is not defined")
end)

test("VirtualMachine/CALL-RETURN/errors-non-callable", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(STORE_NAME, 1),
        I(CALL, 1),
        I(HALT),
    }, { 42 }, { "not_a_func" })
    expect(function() vm:execute(code) end).to_throw("VMError: Object is not callable")
end)

test("VirtualMachine/CALL-RETURN/return-at-top-level-halts", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(RETURN),
        I(LOAD_CONST, 2),
        I(HALT),
    }, { 10, 20 })
    vm:execute(code)
    expect(vm.halted).to_be(true)
    expect(#vm.stack).to_be(1)
    expect(vm.stack[1]).to_be(10)
end)

test("VirtualMachine/PRINT/pops-and-appends-output", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(PRINT),
        I(HALT),
    }, { 42 })
    vm:execute(code)
    expect(#vm.stack).to_be(0)
    expect(vm.output[1]).to_be("42")
end)

test("VirtualMachine/PRINT/prints-strings", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(PRINT),
        I(HALT),
    }, { "hello" })
    vm:execute(code)
    expect(vm.output[1]).to_be("hello")
end)

test("VirtualMachine/HALT/sets-halted-flag", function()
    local vm = VM.new()
    local code = AC({ I(HALT) })
    vm:execute(code)
    expect(vm.halted).to_be(true)
end)

test("VirtualMachine/unknown-opcode/errors", function()
    local vm = VM.new()
    local code = AC({ I(0xEE), I(HALT) })
    expect(function() vm:execute(code) end).to_throw("InvalidOpcodeError: Unknown opcode 0xee")
end)

test("VirtualMachine/traces/one-per-instruction", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(PRINT),
        I(HALT),
    }, { 42 })
    local traces = vm:execute(code)
    expect(#traces).to_be(3)
end)

test("VirtualMachine/traces/record-pc-stacks-variables", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(STORE_NAME, 1),
        I(HALT),
    }, { 99 }, { "x" })
    local traces = vm:execute(code)

    expect(traces[1].pc).to_be(1)
    expect(traces[1].stack_before).to_equal({})
    expect(traces[1].stack_after).to_equal({99})

    expect(traces[2].pc).to_be(2)
    expect(traces[2].stack_before).to_equal({99})
    expect(traces[2].stack_after).to_equal({})
    expect(traces[2].variables["x"]).to_be(99)
end)

test("VirtualMachine/traces/output-set-for-print", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(PRINT),
        I(HALT),
    }, { 42 })
    local traces = vm:execute(code)
    expect(traces[1].output).to_be_nil()
    expect(traces[2].output).to_be("42")
    expect(traces[3].output).to_be_nil()
end)

test("VirtualMachine/traces/description-is-set", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(HALT),
    }, { 42 })
    local traces = vm:execute(code)
    expect(traces[1].description).is_not.to_be_nil()
    expect(traces[2].description).is_not.to_be_nil()
end)

test("VirtualMachine/create_stepper/yields-one-trace-per-step", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(ADD),
        I(HALT),
    }, { 3, 4 })
    local stepper = vm:create_stepper(code)
    local traces = {}
    while true do
        local ok, trace = coroutine.resume(stepper)
        if not ok or trace == nil then break end
        traces[#traces + 1] = trace
    end
    expect(#traces).to_be(4)
    expect(traces[1].pc).to_be(1)
    expect(traces[4].pc).to_be(4)
end)

test("VirtualMachine/create_stepper/pause-and-resume", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(ADD),
        I(HALT),
    }, { 10, 20 })
    local stepper = vm:create_stepper(code)

    local ok, trace = coroutine.resume(stepper)
    expect(ok).to_be(true)
    expect(trace.pc).to_be(1)
    expect(vm.stack).to_equal({10})

    ok, trace = coroutine.resume(stepper)
    expect(ok).to_be(true)
    expect(trace.pc).to_be(2)
    expect(vm.stack).to_equal({10, 20})

    ok, trace = coroutine.resume(stepper)
    expect(ok).to_be(true)
    expect(trace.pc).to_be(3)
    expect(vm.stack).to_equal({30})
end)

test("VirtualMachine/integration/factorial-5-loop", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(STORE_NAME, 1),
        I(LOAD_CONST, 2),
        I(STORE_NAME, 2),
        I(LOAD_NAME, 2),
        I(LOAD_CONST, 1),
        I(CMP_GT),
        I(JUMP_IF_FALSE, 18),
        I(LOAD_NAME, 1),
        I(LOAD_NAME, 2),
        I(MUL),
        I(STORE_NAME, 1),
        I(LOAD_NAME, 2),
        I(LOAD_CONST, 1),
        I(SUB),
        I(STORE_NAME, 2),
        I(JUMP, 5),
        I(LOAD_NAME, 1),
        I(PRINT),
        I(HALT),
    }, { 1, 5 }, { "result", "n" })

    vm:execute(code)
    expect(vm.output[1]).to_be("120")
end)

test("VirtualMachine/integration/falls-off-end", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(PRINT),
    }, { "done" })
    vm:execute(code)
    expect(vm.output[1]).to_be("done")
    expect(vm.halted).to_be(false)
end)

test("VirtualMachine/integration/multiple-prints", function()
    local vm = VM.new()
    local code = AC({
        I(LOAD_CONST, 1),
        I(PRINT),
        I(LOAD_CONST, 2),
        I(PRINT),
        I(HALT),
    }, { "hello", "world" })
    vm:execute(code)
    expect(#vm.output).to_be(2)
    expect(vm.output[1]).to_be("hello")
    expect(vm.output[2]).to_be("world")
end)

-- =========================================================================
-- GENERIC VM
-- =========================================================================

test("GenericVM/constructor/initializes-empty-state", function()
    local gvm = GVM.new()
    expect(gvm.stack).to_equal({})
    expect(gvm.variables).to_equal({})
    expect(gvm.locals).to_equal({})
    expect(gvm.pc).to_be(1)
    expect(gvm.halted).to_be(false)
    expect(gvm.output).to_equal({})
    expect(gvm.call_stack).to_equal({})
end)

test("GenericVM/push-pop-peek/push-and-pop", function()
    local gvm = GVM.new()
    gvm:push(10)
    gvm:push(20)
    expect(gvm:pop()).to_be(20)
    expect(gvm:pop()).to_be(10)
end)

test("GenericVM/push-pop-peek/pop-errors-empty-stack", function()
    local gvm = GVM.new()
    expect(function() gvm:pop() end).to_throw("StackUnderflowError")
end)

test("GenericVM/push-pop-peek/peek-without-removing", function()
    local gvm = GVM.new()
    gvm:push(42)
    expect(gvm:peek()).to_be(42)
    expect(gvm:peek()).to_be(42)
    expect(#gvm.stack).to_be(1)
end)

test("GenericVM/push-pop-peek/peek-errors-empty-stack", function()
    local gvm = GVM.new()
    expect(function() gvm:peek() end).to_throw("StackUnderflowError")
end)

test("GenericVM/call-stack/push-and-pop-frames", function()
    local gvm = GVM.new()
    local frame = { return_addr = 5 }
    gvm:push_frame(frame)
    expect(#gvm.call_stack).to_be(1)
    local popped = gvm:pop_frame()
    expect(popped.return_addr).to_be(5)
    expect(#gvm.call_stack).to_be(0)
end)

test("GenericVM/call-stack/pop_frame-errors-empty", function()
    local gvm = GVM.new()
    expect(function() gvm:pop_frame() end).to_throw("CallStackUnderflowError")
end)

test("GenericVM/call-stack/respects-max-recursion-depth", function()
    local gvm = GVM.new()
    gvm:set_max_recursion_depth(2)
    gvm:push_frame({ a = 1 })
    gvm:push_frame({ a = 2 })
    expect(function() gvm:push_frame({ a = 3 }) end).to_throw("MaxRecursionError")
end)

test("GenericVM/call-stack/max-depth-0-disallows-all", function()
    local gvm = GVM.new()
    gvm:set_max_recursion_depth(0)
    expect(function() gvm:push_frame({}) end).to_throw("MaxRecursionError")
end)

test("GenericVM/call-stack/nil-max-depth-unlimited", function()
    local gvm = GVM.new()
    gvm:set_max_recursion_depth(nil)
    for i = 1, 50 do
        gvm:push_frame({ i = i })
    end
    expect(#gvm.call_stack).to_be(50)
end)

test("GenericVM/pc/advance_pc-increments-by-1", function()
    local gvm = GVM.new()
    expect(gvm.pc).to_be(1)
    gvm:advance_pc()
    expect(gvm.pc).to_be(2)
end)

test("GenericVM/pc/jump_to-sets-pc", function()
    local gvm = GVM.new()
    gvm:jump_to(10)
    expect(gvm.pc).to_be(10)
end)

test("GenericVM/configuration/get-set-max-recursion-depth", function()
    local gvm = GVM.new()
    expect(gvm:get_max_recursion_depth()).to_be_nil()
    gvm:set_max_recursion_depth(100)
    expect(gvm:get_max_recursion_depth()).to_be(100)
    gvm:set_max_recursion_depth(nil)
    expect(gvm:get_max_recursion_depth()).to_be_nil()
end)

test("GenericVM/configuration/freeze-prevents-registration", function()
    local gvm = GVM.new()
    gvm:set_frozen(true)
    expect(gvm:is_frozen()).to_be(true)
    expect(function()
        gvm:register_opcode(0x01, function() end)
    end).to_throw("FrozenVMError: cannot register opcodes on a frozen VM")
    expect(function()
        gvm:register_builtin("len", function() end)
    end).to_throw("FrozenVMError: cannot register builtins on a frozen VM")
end)

test("GenericVM/configuration/unfreeze-reenables-registration", function()
    local gvm = GVM.new()
    gvm:set_frozen(true)
    gvm:set_frozen(false)
    expect(gvm:is_frozen()).to_be(false)
    gvm:register_opcode(0x01, function() end)
end)

test("GenericVM/builtins/registers-and-retrieves", function()
    local gvm = GVM.new()
    gvm:register_builtin("len", function(...)
        local args = {...}
        return #args[1]
    end)
    local b = gvm:get_builtin("len")
    expect(b).is_not.to_be_nil()
    expect(b.name).to_be("len")
    expect(b.implementation("hello")).to_be(5)
end)

test("GenericVM/builtins/returns-nil-unregistered", function()
    local gvm = GVM.new()
    expect(gvm:get_builtin("nonexistent")).to_be_nil()
end)

test("GenericVM/execution/dispatches-to-registered-handler", function()
    local gvm = GVM.new()
    gvm:register_opcode(LOAD_CONST, function(vm, instr, code)
        local val = code.constants[instr.operand]
        vm:push(val)
        vm:advance_pc()
        return nil
    end)
    gvm:register_opcode(HALT, function(vm)
        vm.halted = true
        return nil
    end)

    local code = AC({ I(LOAD_CONST, 1), I(HALT) }, { 42 })
    gvm:execute(code)
    expect(gvm.stack[1]).to_be(42)
    expect(gvm.halted).to_be(true)
end)

test("GenericVM/execution/errors-on-unregistered-opcode", function()
    local gvm = GVM.new()
    local code = AC({ I(0xAB) })
    expect(function() gvm:execute(code) end).to_throw("InvalidOpcodeError: no handler registered for opcode 0xab")
end)

test("GenericVM/execution/handler-can-produce-output", function()
    local gvm = GVM.new()
    gvm:register_opcode(PRINT, function(vm)
        local val = vm:pop()
        vm:advance_pc()
        return tostring(val)
    end)
    gvm:register_opcode(LOAD_CONST, function(vm, instr, code)
        vm:push(code.constants[instr.operand])
        vm:advance_pc()
        return nil
    end)
    gvm:register_opcode(HALT, function(vm)
        vm.halted = true
        return nil
    end)

    local code = AC({ I(LOAD_CONST, 1), I(PRINT), I(HALT) }, { 99 })
    local traces = gvm:execute(code)
    expect(gvm.output[1]).to_be("99")
    expect(traces[2].output).to_be("99")
end)

test("GenericVM/traces/correct-format", function()
    local gvm = GVM.new()
    gvm:register_opcode(LOAD_CONST, function(vm, instr, code)
        vm:push(code.constants[instr.operand])
        vm:advance_pc()
        return nil
    end)
    gvm:register_opcode(HALT, function(vm)
        vm.halted = true
        return nil
    end)

    local code = AC({ I(LOAD_CONST, 1), I(HALT) }, { 77 })
    local traces = gvm:execute(code)
    expect(#traces).to_be(2)

    expect(traces[1].pc).to_be(1)
    expect(traces[1].stack_before).to_equal({})
    expect(traces[1].stack_after).to_equal({77})
    expect(traces[1].description).to_be("Executed opcode 0x01")
    expect(traces[1].output).to_be_nil()

    expect(traces[2].pc).to_be(2)
    expect(traces[2].description).to_be("Executed opcode 0xff")
end)

test("GenericVM/reset/clears-state-preserves-handlers-and-config", function()
    local gvm = GVM.new()
    gvm:register_opcode(LOAD_CONST, function(vm, instr, code)
        vm:push(code.constants[instr.operand])
        vm:advance_pc()
        return nil
    end)
    gvm:register_opcode(HALT, function(vm)
        vm.halted = true
        return nil
    end)
    gvm:set_max_recursion_depth(50)
    gvm:set_frozen(true)

    local code = AC({ I(LOAD_CONST, 1), I(HALT) }, { 42 })
    gvm:set_frozen(false)
    gvm:execute(code)
    expect(gvm.stack[1]).to_be(42)
    expect(gvm.halted).to_be(true)

    gvm:reset()

    expect(gvm.stack).to_equal({})
    expect(gvm.variables).to_equal({})
    expect(gvm.locals).to_equal({})
    expect(gvm.pc).to_be(1)
    expect(gvm.halted).to_be(false)
    expect(gvm.output).to_equal({})
    expect(gvm.call_stack).to_equal({})

    expect(gvm:get_max_recursion_depth()).to_be(50)

    gvm:execute(code)
    expect(gvm.stack[1]).to_be(42)
end)

test("GenericVM/create_stepper/yields-one-trace-per-step", function()
    local gvm = GVM.new()
    gvm:register_opcode(LOAD_CONST, function(vm, instr, code)
        vm:push(code.constants[instr.operand])
        vm:advance_pc()
        return nil
    end)
    gvm:register_opcode(ADD, function(vm)
        local b = vm:pop()
        local a = vm:pop()
        vm:push(a + b)
        vm:advance_pc()
        return nil
    end)
    gvm:register_opcode(HALT, function(vm)
        vm.halted = true
        return nil
    end)

    local code = AC({
        I(LOAD_CONST, 1),
        I(LOAD_CONST, 2),
        I(ADD),
        I(HALT),
    }, { 10, 20 })

    local stepper = gvm:create_stepper(code)
    local traces = {}
    while true do
        local ok, trace = coroutine.resume(stepper)
        if not ok or trace == nil then break end
        traces[#traces + 1] = trace
    end
    expect(#traces).to_be(4)
    expect(gvm.stack[1]).to_be(30)
end)

local function register_standard_handlers(vm)
    vm:register_opcode(LOAD_CONST, function(v, instr, code)
        v:push(code.constants[instr.operand])
        v:advance_pc()
        return nil
    end)
    vm:register_opcode(POP, function(v)
        v:pop()
        v:advance_pc()
        return nil
    end)
    vm:register_opcode(DUP, function(v)
        v:push(v:peek())
        v:advance_pc()
        return nil
    end)
    vm:register_opcode(STORE_NAME, function(v, instr, code)
        local name = code.names[instr.operand]
        v.variables[name] = v:pop()
        v:advance_pc()
        return nil
    end)
    vm:register_opcode(LOAD_NAME, function(v, instr, code)
        local name = code.names[instr.operand]
        v:push(v.variables[name])
        v:advance_pc()
        return nil
    end)
    vm:register_opcode(ADD, function(v)
        local b = v:pop()
        local a = v:pop()
        v:push(a + b)
        v:advance_pc()
        return nil
    end)
    vm:register_opcode(SUB, function(v)
        local b = v:pop()
        local a = v:pop()
        v:push(a - b)
        v:advance_pc()
        return nil
    end)
    vm:register_opcode(MUL, function(v)
        local b = v:pop()
        local a = v:pop()
        v:push(a * b)
        v:advance_pc()
        return nil
    end)
    vm:register_opcode(CMP_GT, function(v)
        local b = v:pop()
        local a = v:pop()
        v:push((a > b) and 1 or 0)
        v:advance_pc()
        return nil
    end)
    vm:register_opcode(JUMP, function(v, instr)
        v:jump_to(instr.operand)
        return nil
    end)
    vm:register_opcode(JUMP_IF_FALSE, function(v, instr)
        local val = v:pop()
        if val == 0 or val == nil or val == "" then
            v:jump_to(instr.operand)
        else
            v:advance_pc()
        end
        return nil
    end)
    vm:register_opcode(PRINT, function(v)
        local val = v:pop()
        v:advance_pc()
        return tostring(val)
    end)
    vm:register_opcode(HALT, function(v)
        v.halted = true
        return nil
    end)
end

test("GenericVM/integration/computes-sum-1-to-5", function()
    local gvm = GVM.new()
    register_standard_handlers(gvm)

    local code = AC({
        I(LOAD_CONST, 1),
        I(STORE_NAME, 1),
        I(LOAD_CONST, 2),
        I(STORE_NAME, 2),
        I(LOAD_CONST, 3),
        I(LOAD_NAME, 2),
        I(CMP_GT),
        I(JUMP_IF_FALSE, 18),
        I(LOAD_NAME, 1),
        I(LOAD_NAME, 2),
        I(ADD),
        I(STORE_NAME, 1),
        I(LOAD_NAME, 2),
        I(LOAD_CONST, 2),
        I(ADD),
        I(STORE_NAME, 2),
        I(JUMP, 5),
        I(LOAD_NAME, 1),
        I(PRINT),
        I(HALT),
    }, { 0, 1, 6 }, { "sum", "i" })

    gvm:execute(code)
    expect(gvm.output[1]).to_be("15")
end)

test("GenericVM/integration/can-reset-and-rerun", function()
    local gvm = GVM.new()
    register_standard_handlers(gvm)
    local code = AC({
        I(LOAD_CONST, 1), I(PRINT), I(HALT),
    }, { "first" })
    gvm:execute(code)
    expect(gvm.output[1]).to_be("first")

    gvm:reset()
    code = AC({
        I(LOAD_CONST, 1), I(PRINT), I(HALT),
    }, { "second" })
    gvm:execute(code)
    expect(gvm.output[1]).to_be("second")
    expect(#gvm.output).to_be(1)
end)

-- =========================================================================
-- EDGE CASES AND ERROR PATHS
-- =========================================================================

test("edge-cases/vm-step-direct", function()
    local vm = VM.new()
    local code = AC({ I(LOAD_CONST, 1), I(HALT) }, { 10 })
    local trace = vm:step(code)
    expect(trace.pc).to_be(1)
    expect(vm.stack).to_equal({10})
end)

test("edge-cases/gvm-step-direct", function()
    local gvm = GVM.new()
    gvm:register_opcode(LOAD_CONST, function(v, instr, code)
        v:push(code.constants[instr.operand])
        v:advance_pc()
        return nil
    end)
    local code = AC({ I(LOAD_CONST, 1) }, { 10 })
    local trace = gvm:step(code)
    expect(trace.pc).to_be(1)
    expect(gvm.stack).to_equal({10})
end)

test("edge-cases/overwriting-handler-replaces-old-one", function()
    local gvm = GVM.new()
    gvm:register_opcode(HALT, function(vm) vm.halted = true; return nil end)
    gvm:register_opcode(HALT, function(vm)
        vm:push(999)
        vm.halted = true
        return nil
    end)
    local code = AC({ I(HALT) })
    gvm:execute(code)
    expect(gvm.stack[1]).to_be(999)
end)

test("edge-cases/gvm-builtin-used-from-handler", function()
    local gvm = GVM.new()
    gvm:register_builtin("double", function(...)
        local args = {...}
        return args[1] * 2
    end)
    gvm:register_opcode(LOAD_CONST, function(vm, instr, code)
        local val = code.constants[instr.operand]
        local dbl = vm:get_builtin("double")
        vm:push(dbl.implementation(val))
        vm:advance_pc()
        return nil
    end)
    gvm:register_opcode(HALT, function(vm) vm.halted = true; return nil end)

    local code = AC({ I(LOAD_CONST, 1), I(HALT) }, { 21 })
    gvm:execute(code)
    expect(gvm.stack[1]).to_be(42)
end)

test("edge-cases/vm-function-modifies-variables", function()
    local vm = VM.new()
    local func_code = AC({
        I(LOAD_CONST, 1),
        I(STORE_NAME, 1),
        I(RETURN),
    }, { 100 }, { "result" })

    local main_code = AC({
        I(LOAD_CONST, 1),
        I(STORE_NAME, 1),
        I(CALL, 1),
        I(LOAD_NAME, 2),
        I(PRINT),
        I(HALT),
    }, { func_code }, { "my_func", "result" })

    vm:execute(main_code)
    expect(vm.output[1]).to_be("100")
end)

os.exit(Harness.run_main(suite), true)
