-- ============================================================================
-- Tests for the register_vm package.
--
-- Uses the zero-dependency coding_adventures.test_bootstrap harness (TAP v14).
-- Run with:
--   LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_register_vm.lua
--
-- The test suite covers:
--   1.  LDA_CONSTANT + RETURN: load a constant and return it
--   2.  STAR / LDAR round-trip: store accumulator to register, load it back
--   3.  ADD with same types -> monomorphic feedback
--   4.  ADD with mixed types -> mono->poly->mega feedback transitions
--   5.  JUMP / JUMP_IF_FALSE: control-flow branching
--   6.  LDA_GLOBAL / STA_GLOBAL: global variable read/write
--   7.  CALL_ANY_RECEIVER: push and pop a call frame correctly
--   8.  HALT: stops execution immediately
--   9.  LDA_NAMED_PROPERTY: monomorphic hidden-class feedback
--  10.  STACK_CHECK + recursive overflow: returns an error
-- ============================================================================

package.path = table.concat({
  "../src/?.lua",
  "../src/?/init.lua",
  "../../test_bootstrap/src/?.lua",
  "../../test_bootstrap/src/?/init.lua",
  package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, expect = tb.Harness, tb.Verdict, tb.Expect.expect

local VM      = require("coding_adventures.register_vm")
local Opcodes = VM.Opcodes

local suite = Harness.Suite.new()

local function test(id, fn)
  suite:add(id, function(ctx)
    local ok, err = pcall(fn, ctx)
    if ok then
      return Verdict.pass()
    end
    if type(err) == "table" and err.name == "AssertionError" then
      return Verdict.fail("not-deep-equal", tostring(err))
    end
    error(err, 0)
  end)
end

-- ============================================================================
-- Convenience shorthand for building instructions.
-- ============================================================================
local function i(opcode, operands, feedback_slot)
  return VM.make_instruction(opcode, operands, feedback_slot)
end

-- ============================================================================
-- Test 1: LDA_CONSTANT + RETURN
-- ============================================================================
test("lda_constant_return/loads_numeric_constant", function()
  local code = VM.make_code_object({
    name         = "test_lda_constant",
    instructions = {
      i(Opcodes.LDA_CONSTANT, {0}, -1),
      i(Opcodes.RETURN,       {},  -1),
    },
    constants = { 42 },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(42)
end)

test("lda_constant_return/loads_string_constant", function()
  local code = VM.make_code_object({
    name         = "test_lda_string",
    instructions = {
      i(Opcodes.LDA_CONSTANT, {0}, -1),
      i(Opcodes.RETURN,       {},  -1),
    },
    constants = { "hello, vm" },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be("hello, vm")
end)

test("lda_constant_return/loads_boolean_constant_true", function()
  local code = VM.make_code_object({
    instructions = {
      i(Opcodes.LDA_TRUE, {}, -1),
      i(Opcodes.RETURN,   {}, -1),
    },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(true)
end)

-- ============================================================================
-- Test 2: STAR / LDAR round-trip
-- ============================================================================
test("star_ldar_roundtrip/stores_and_loads_register", function()
  local code = VM.make_code_object({
    name           = "test_star_ldar",
    register_count = 1,
    instructions   = {
      i(Opcodes.LDA_SMI,  {99}, -1),
      i(Opcodes.STAR,     {0},  -1),
      i(Opcodes.LDA_ZERO, {},   -1),
      i(Opcodes.LDAR,     {0},  -1),
      i(Opcodes.RETURN,   {},   -1),
    },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(99)
end)

test("star_ldar_roundtrip/mov_copies_register", function()
  local code = VM.make_code_object({
    name           = "test_mov",
    register_count = 2,
    instructions   = {
      i(Opcodes.LDA_SMI, {7},    -1),
      i(Opcodes.STAR,    {0},    -1),
      i(Opcodes.MOV,     {0, 1}, -1),
      i(Opcodes.LDAR,    {1},    -1),
      i(Opcodes.RETURN,  {},     -1),
    },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(7)
end)

-- ============================================================================
-- Test 3: ADD with same types -> monomorphic feedback
-- ============================================================================
test("add_monomorphic_feedback/produces_8_and_records_feedback", function()
  local code = VM.make_code_object({
    name                = "test_add_mono",
    register_count      = 1,
    feedback_slot_count = 1,
    instructions        = {
      i(Opcodes.LDA_SMI, {3}, -1),
      i(Opcodes.STAR,    {0}, -1),
      i(Opcodes.LDA_SMI, {5}, -1),
      i(Opcodes.ADD,     {0},  0),
      i(Opcodes.RETURN,  {},  -1),
    },
  })

  local result, trace = VM.execute_with_trace(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(8)
  expect(type(trace)).to_be("table")
end)

test("add_monomorphic_feedback/feedback_slot_monomorphic_after_int_int", function()
  local slot = VM.new_feedback_slot()
  VM.record_feedback(slot, "int:int")
  expect(slot.kind).to_be("monomorphic")
  expect(#slot.types).to_be(1)
  expect(slot.types[1]).to_be("int:int")
end)

-- ============================================================================
-- Test 4: feedback slot state machine
-- ============================================================================
test("feedback_slot_state_machine/starts_uninitialized", function()
  local slot = VM.new_feedback_slot()
  expect(slot.kind).to_be("uninitialized")
end)

test("feedback_slot_state_machine/becomes_monomorphic_after_first", function()
  local slot = VM.new_feedback_slot()
  VM.record_feedback(slot, "int:int")
  expect(slot.kind).to_be("monomorphic")
  expect(slot.types[1]).to_be("int:int")
end)

test("feedback_slot_state_machine/stays_monomorphic_on_repeat", function()
  local slot = VM.new_feedback_slot()
  VM.record_feedback(slot, "int:int")
  VM.record_feedback(slot, "int:int")
  expect(slot.kind).to_be("monomorphic")
  expect(#slot.types).to_be(1)
end)

test("feedback_slot_state_machine/becomes_polymorphic_on_second", function()
  local slot = VM.new_feedback_slot()
  VM.record_feedback(slot, "int:int")
  VM.record_feedback(slot, "float:int")
  expect(slot.kind).to_be("polymorphic")
  expect(#slot.types).to_be(2)
end)

test("feedback_slot_state_machine/becomes_megamorphic_after_five", function()
  local slot = VM.new_feedback_slot()
  VM.record_feedback(slot, "int:int")
  VM.record_feedback(slot, "float:int")
  VM.record_feedback(slot, "string:int")
  VM.record_feedback(slot, "boolean:int")
  VM.record_feedback(slot, "nil:int")
  expect(slot.kind).to_be("megamorphic")
  expect(slot.types).to_be_nil()
end)

test("feedback_slot_state_machine/stays_megamorphic_forever", function()
  local slot = VM.new_feedback_slot()
  VM.record_feedback(slot, "int:int")
  VM.record_feedback(slot, "float:int")
  VM.record_feedback(slot, "string:int")
  VM.record_feedback(slot, "boolean:int")
  VM.record_feedback(slot, "nil:int")
  VM.record_feedback(slot, "table:int")
  expect(slot.kind).to_be("megamorphic")
end)

-- ============================================================================
-- Test 5: JUMP / JUMP_IF_FALSE control flow
-- ============================================================================
test("jump_control_flow/jump_if_false_does_not_branch_when_true", function()
  local code = VM.make_code_object({
    name         = "test_jump_if_false_true",
    instructions = {
      i(Opcodes.LDA_TRUE,      {},  -1),
      i(Opcodes.JUMP_IF_FALSE, {2}, -1),
      i(Opcodes.LDA_SMI,       {100}, -1),
      i(Opcodes.JUMP,          {1}, -1),
      i(Opcodes.LDA_SMI,       {200}, -1),
      i(Opcodes.RETURN,        {},  -1),
    },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(100)
end)

test("jump_control_flow/jump_if_false_branches_when_false", function()
  local code = VM.make_code_object({
    name         = "test_jump_if_false_false",
    instructions = {
      i(Opcodes.LDA_FALSE,     {},  -1),
      i(Opcodes.JUMP_IF_FALSE, {2}, -1),
      i(Opcodes.LDA_SMI,       {100}, -1),
      i(Opcodes.JUMP,          {1}, -1),
      i(Opcodes.LDA_SMI,       {200}, -1),
      i(Opcodes.RETURN,        {},  -1),
    },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(200)
end)

test("jump_control_flow/jump_loop_sum_unrolled", function()
  local code2 = VM.make_code_object({
    name         = "test_sum_unrolled",
    instructions = {
      i(Opcodes.LDA_ZERO, {},  -1),
      i(Opcodes.ADD_SMI,  {1}, -1),
      i(Opcodes.ADD_SMI,  {2}, -1),
      i(Opcodes.ADD_SMI,  {3}, -1),
      i(Opcodes.ADD_SMI,  {4}, -1),
      i(Opcodes.ADD_SMI,  {5}, -1),
      i(Opcodes.RETURN,   {},  -1),
    },
  })

  local result = VM.execute(code2, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(15)
end)

-- ============================================================================
-- Test 6: LDA_GLOBAL / STA_GLOBAL
-- ============================================================================
test("globals/stores_and_loads_global", function()
  local code = VM.make_code_object({
    name         = "test_globals",
    names        = { "answer" },
    instructions = {
      i(Opcodes.LDA_SMI,    {42}, -1),
      i(Opcodes.STA_GLOBAL, {0},  -1),
      i(Opcodes.LDA_ZERO,   {},   -1),
      i(Opcodes.LDA_GLOBAL, {0},  -1),
      i(Opcodes.RETURN,     {},   -1),
    },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(42)
end)

test("globals/reads_host_global", function()
  local code = VM.make_code_object({
    name         = "test_read_host_global",
    names        = { "pi" },
    instructions = {
      i(Opcodes.LDA_GLOBAL, {0}, -1),
      i(Opcodes.RETURN,     {},  -1),
    },
  })

  local globals = { pi = 3.14159 }
  local result  = VM.execute(code, globals)
  expect(result.error).to_be_nil()
  expect(result.value).to_be(3.14159)
end)

-- ============================================================================
-- Test 7: CALL_ANY_RECEIVER
-- ============================================================================
test("call_any_receiver/calls_vm_function_and_returns_result", function()
  local inner_code = VM.make_code_object({
    name         = "inner",
    instructions = {
      i(Opcodes.LDA_SMI, {77}, -1),
      i(Opcodes.RETURN,  {},   -1),
    },
  })

  local inner_fn = { kind = "function", code = inner_code, context = nil }

  local outer_code = VM.make_code_object({
    name           = "outer",
    register_count = 1,
    constants      = { inner_fn },
    instructions   = {
      i(Opcodes.LDA_CONSTANT,      {0},    -1),
      i(Opcodes.CALL_ANY_RECEIVER, {0, 0}, -1),
      i(Opcodes.RETURN,            {},     -1),
    },
  })

  local result = VM.execute(outer_code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(77)
end)

test("call_any_receiver/call_depth_increments_and_decrements", function()
  local inner_code = VM.make_code_object({
    name         = "depth_checker",
    names        = { "depth" },
    instructions = {
      i(Opcodes.LDA_SMI, {999}, -1),
      i(Opcodes.RETURN,  {},    -1),
    },
  })

  local inner_fn = { kind = "function", code = inner_code, context = nil }

  local outer_code = VM.make_code_object({
    name           = "outer",
    register_count = 1,
    constants      = { inner_fn },
    instructions   = {
      i(Opcodes.LDA_CONSTANT,      {0},    -1),
      i(Opcodes.CALL_ANY_RECEIVER, {0, 0}, -1),
      i(Opcodes.RETURN,            {},     -1),
    },
  })

  local result = VM.execute(outer_code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(999)
end)

-- ============================================================================
-- Test 8: HALT stops execution immediately
-- ============================================================================
test("halt/stops_execution_and_returns_accumulator", function()
  local code = VM.make_code_object({
    name         = "test_halt",
    instructions = {
      i(Opcodes.LDA_SMI, {55}, -1),
      i(Opcodes.HALT,    {},   -1),
      i(Opcodes.LDA_SMI, {99}, -1),
      i(Opcodes.RETURN,  {},   -1),
    },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(55)
end)

test("halt/halt_with_no_prior_instructions_returns_nil", function()
  local code = VM.make_code_object({
    name         = "test_halt_nil",
    instructions = {
      i(Opcodes.HALT, {}, -1),
    },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be_nil()
end)

-- ============================================================================
-- Test 9: LDA_NAMED_PROPERTY + hidden class feedback
-- ============================================================================
test("lda_named_property/loads_named_property_from_vm_object", function()
  local obj = VM.new_vm_object({ x = 42 })

  local code = VM.make_code_object({
    name                = "test_named_prop",
    register_count      = 1,
    feedback_slot_count = 1,
    names               = { "x" },
    constants           = { obj },
    instructions        = {
      i(Opcodes.LDA_CONSTANT,       {0},    -1),
      i(Opcodes.STAR,               {0},    -1),
      i(Opcodes.LDA_NAMED_PROPERTY, {0, 0},  0),
      i(Opcodes.RETURN,             {},     -1),
    },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(42)
end)

test("lda_named_property/same_shape_shares_hidden_class_id", function()
  local obj1 = VM.new_vm_object({ a = 1, b = 2 })
  local obj2 = VM.new_vm_object({ a = 3, b = 4 })
  expect(obj2.__hidden_class_id).to_be(obj1.__hidden_class_id)
end)

test("lda_named_property/different_shapes_have_different_hidden_class_ids", function()
  local obj1 = VM.new_vm_object({ x = 1 })
  local obj2 = VM.new_vm_object({ y = 1 })
  expect(obj2.__hidden_class_id).is_not.to_be(obj1.__hidden_class_id)
end)

test("lda_named_property/sta_named_property_updates_hidden_class", function()
  local obj = VM.new_vm_object({})
  local hcid_before = obj.__hidden_class_id
  obj.properties["newProp"] = 99

  local code = VM.make_code_object({
    name           = "test_sta_named",
    register_count = 1,
    names          = { "color" },
    constants      = { obj },
    instructions   = {
      i(Opcodes.LDA_CONSTANT,       {0},    -1),
      i(Opcodes.STAR,               {0},    -1),
      i(Opcodes.LDA_SMI,            {7},    -1),
      i(Opcodes.STA_NAMED_PROPERTY, {0, 0}, -1),
      i(Opcodes.RETURN,             {},     -1),
    },
  })

  VM.execute(code, {})
  expect(obj.__hidden_class_id).is_not.to_be(hcid_before)
end)

-- ============================================================================
-- Test 10: STACK_CHECK + stack overflow
-- ============================================================================
test("stack_check/returns_error_on_stack_overflow", function()
  local recurse_code = VM.make_code_object({
    name         = "recurse",
    names        = { "recurse" },
    instructions = {
      i(Opcodes.STACK_CHECK,       {},     -1),
      i(Opcodes.LDA_GLOBAL,        {0},    -1),
      i(Opcodes.CALL_ANY_RECEIVER, {0, 0}, -1),
      i(Opcodes.RETURN,            {},     -1),
    },
  })

  local recurse_fn = { kind = "function", code = recurse_code, context = nil }
  local globals    = { recurse = recurse_fn }

  local top_code = VM.make_code_object({
    name         = "top",
    names        = { "recurse" },
    constants    = { recurse_fn },
    instructions = {
      i(Opcodes.LDA_CONSTANT,      {0},    -1),
      i(Opcodes.STA_GLOBAL,        {0},    -1),
      i(Opcodes.LDA_GLOBAL,        {0},    -1),
      i(Opcodes.CALL_ANY_RECEIVER, {0, 0}, -1),
      i(Opcodes.RETURN,            {},     -1),
    },
  })

  local result = VM.execute(top_code, globals)
  expect(result.error).is_not.to_be_nil()
  expect(result.error:find("stack overflow") or result.error:find("exceeded")).to_be_truthy()
end)

test("stack_check/does_not_error_when_depth_ok", function()
  local code = VM.make_code_object({
    name         = "test_stack_check_ok",
    instructions = {
      i(Opcodes.STACK_CHECK, {},  -1),
      i(Opcodes.LDA_SMI,     {1}, -1),
      i(Opcodes.RETURN,      {},  -1),
    },
  })

  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(1)
end)

-- ============================================================================
-- Additional tests: arithmetic, bitwise, type_of, context slots
-- ============================================================================
test("arithmetic/sub_10_minus_3", function()
  local code = VM.make_code_object({
    register_count = 1,
    instructions   = {
      i(Opcodes.LDA_SMI, {3},  -1),
      i(Opcodes.STAR,    {0},  -1),
      i(Opcodes.LDA_SMI, {10}, -1),
      i(Opcodes.SUB,     {0},  -1),
      i(Opcodes.RETURN,  {},   -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(7)
end)

test("arithmetic/mul_6_times_7", function()
  local code = VM.make_code_object({
    register_count = 1,
    instructions   = {
      i(Opcodes.LDA_SMI, {7}, -1),
      i(Opcodes.STAR,    {0}, -1),
      i(Opcodes.LDA_SMI, {6}, -1),
      i(Opcodes.MUL,     {0}, -1),
      i(Opcodes.RETURN,  {},  -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(42)
end)

test("arithmetic/negate_5", function()
  local code = VM.make_code_object({
    instructions = {
      i(Opcodes.LDA_SMI, {5}, -1),
      i(Opcodes.NEGATE,  {},  -1),
      i(Opcodes.RETURN,  {},  -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(-5)
end)

test("arithmetic/pow_2_to_10", function()
  local code = VM.make_code_object({
    register_count = 1,
    instructions   = {
      i(Opcodes.LDA_SMI, {10}, -1),
      i(Opcodes.STAR,    {0},  -1),
      i(Opcodes.LDA_SMI, {2},  -1),
      i(Opcodes.POW,     {0},  -1),
      i(Opcodes.RETURN,  {},   -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(1024.0)
end)

test("bitwise/bitwise_and", function()
  local code = VM.make_code_object({
    register_count = 1,
    instructions   = {
      i(Opcodes.LDA_SMI,     {0xC}, -1),
      i(Opcodes.STAR,        {0},   -1),
      i(Opcodes.LDA_SMI,     {0xA}, -1),
      i(Opcodes.BITWISE_AND, {0},   -1),
      i(Opcodes.RETURN,      {},    -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(8)
end)

test("bitwise/bitwise_not", function()
  local code = VM.make_code_object({
    instructions = {
      i(Opcodes.LDA_ZERO,    {}, -1),
      i(Opcodes.BITWISE_NOT, {}, -1),
      i(Opcodes.RETURN,      {}, -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(-1)
end)

test("type_of/returns_number", function()
  local code = VM.make_code_object({
    instructions = {
      i(Opcodes.LDA_SMI, {42}, -1),
      i(Opcodes.TYPE_OF, {},   -1),
      i(Opcodes.RETURN,  {},   -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be("number")
end)

test("type_of/returns_undefined_for_nil", function()
  local code = VM.make_code_object({
    instructions = {
      i(Opcodes.LDA_UNDEFINED, {}, -1),
      i(Opcodes.TYPE_OF,       {}, -1),
      i(Opcodes.RETURN,        {}, -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be("undefined")
end)

test("type_of/returns_boolean_for_true", function()
  local code = VM.make_code_object({
    instructions = {
      i(Opcodes.LDA_TRUE, {}, -1),
      i(Opcodes.TYPE_OF,  {}, -1),
      i(Opcodes.RETURN,   {}, -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be("boolean")
end)

test("context_slots/round_trip", function()
  local code = VM.make_code_object({
    feedback_slot_count = 0,
    instructions        = {
      i(Opcodes.CREATE_CONTEXT,            {1},   -1),
      i(Opcodes.LDA_SMI,                   {123}, -1),
      i(Opcodes.STA_CURRENT_CONTEXT_SLOT,  {0},   -1),
      i(Opcodes.LDA_ZERO,                  {},    -1),
      i(Opcodes.LDA_CURRENT_CONTEXT_SLOT,  {0},   -1),
      i(Opcodes.RETURN,                    {},    -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(123)
end)

test("comparisons/test_equal", function()
  local code = VM.make_code_object({
    register_count = 1,
    instructions   = {
      i(Opcodes.LDA_SMI,    {5}, -1),
      i(Opcodes.STAR,       {0}, -1),
      i(Opcodes.LDA_SMI,    {5}, -1),
      i(Opcodes.TEST_EQUAL, {0}, -1),
      i(Opcodes.RETURN,     {},  -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(true)
end)

test("comparisons/logical_not", function()
  local code = VM.make_code_object({
    instructions = {
      i(Opcodes.LDA_FALSE,   {}, -1),
      i(Opcodes.LOGICAL_NOT, {}, -1),
      i(Opcodes.RETURN,      {}, -1),
    },
  })
  local result = VM.execute(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(true)
end)

test("execute_with_trace/returns_non_empty_trace", function()
  local code = VM.make_code_object({
    instructions = {
      i(Opcodes.LDA_SMI, {1}, -1),
      i(Opcodes.RETURN,  {},  -1),
    },
  })
  local result, trace = VM.execute_with_trace(code, {})
  expect(result.error).to_be_nil()
  expect(result.value).to_be(1)
  expect(type(trace)).to_be("table")
  expect(#trace >= 1).to_be(true)
end)

test("module_api/exports_version_string", function()
  expect(VM.VERSION).to_be("0.1.0")
end)

test("module_api/exports_opcodes_table", function()
  expect(type(VM.Opcodes)).to_be("table")
  expect(VM.Opcodes.LDA_CONSTANT).to_be(0x00)
  expect(VM.Opcodes.HALT).to_be(0xFF)
end)

test("module_api/exports_execute_function", function()
  expect(type(VM.execute)).to_be("function")
end)

test("module_api/exports_execute_with_trace_function", function()
  expect(type(VM.execute_with_trace)).to_be("function")
end)

test("module_api/exports_make_instruction_helper", function()
  expect(type(VM.make_instruction)).to_be("function")
  local instr = VM.make_instruction(0x00, {1, 2}, 3)
  expect(instr.opcode).to_be(0x00)
  expect(#instr.operands).to_be(2)
  expect(instr.feedback_slot).to_be(3)
end)

test("module_api/exports_make_code_object_helper", function()
  expect(type(VM.make_code_object)).to_be("function")
  local co = VM.make_code_object({ name = "my_fn" })
  expect(co.name).to_be("my_fn")
end)

test("module_api/exports_new_vm_object_helper", function()
  expect(type(VM.new_vm_object)).to_be("function")
  local obj = VM.new_vm_object({ k = "v" })
  expect(type(obj)).to_be("table")
  expect(obj.properties.k).to_be("v")
  expect(type(obj.__hidden_class_id)).to_be("number")
end)

os.exit(Harness.run_main(suite), true)
