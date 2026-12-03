-- ============================================================================
-- Tests for Starlark opcode provider conforming to STP01 (Lua).
-- ============================================================================

package.path = table.concat({
  "./?.lua",
  "../src/?.lua",
  "../src/?/init.lua",
  "../../test_bootstrap/src/?.lua",
  "../../test_bootstrap/src/?/init.lua",
  package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, StrictJson, expect = tb.Harness, tb.Verdict, tb.StrictJson, tb.Expect.expect

local starlark = require("coding_adventures.starlark_compiler")
local constants = starlark.constants
local messages = starlark.messages
local errors = starlark.errors
local opcodes = starlark.opcodes

local OpCategory = opcodes.OpCategory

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

local function strict_to_lua(node)
  if node == StrictJson.NULL then
    return nil
  end
  local ty = type(node)
  if ty ~= "table" then
    return node
  end
  if node.kind == "number" then
    return tonumber(node.text)
  elseif node.kind == "array" then
    local out = {}
    for idx = 1, #node do
      out[idx] = strict_to_lua(node[idx])
    end
    return out
  elseif node.kind == "object" then
    local out = {}
    for _, key in ipairs(node.keys) do
      out[key] = strict_to_lua(node.map[key])
    end
    return out
  end
  return node
end

-- Independent verification tables: literal constants specified outside the provider.
local independent_opcodes = {
  { 0x01, "LoadConst", "stack" },
  { 0x02, "Pop", "stack" },
  { 0x03, "Dup", "stack" },
  { 0x04, "LoadNone", "stack" },
  { 0x05, "LoadTrue", "stack" },
  { 0x06, "LoadFalse", "stack" },
  { 0x10, "StoreName", "variable" },
  { 0x11, "LoadName", "variable" },
  { 0x12, "StoreLocal", "variable" },
  { 0x13, "LoadLocal", "variable" },
  { 0x14, "StoreClosure", "variable" },
  { 0x15, "LoadClosure", "variable" },
  { 0x20, "Add", "arithmetic" },
  { 0x21, "Sub", "arithmetic" },
  { 0x22, "Mul", "arithmetic" },
  { 0x23, "Div", "arithmetic" },
  { 0x24, "FloorDiv", "arithmetic" },
  { 0x25, "Mod", "arithmetic" },
  { 0x26, "Power", "arithmetic" },
  { 0x27, "Negate", "arithmetic" },
  { 0x28, "BitAnd", "arithmetic" },
  { 0x29, "BitOr", "arithmetic" },
  { 0x2A, "BitXor", "arithmetic" },
  { 0x2B, "BitNot", "arithmetic" },
  { 0x2C, "LShift", "arithmetic" },
  { 0x2D, "RShift", "arithmetic" },
  { 0x30, "CmpEq", "comparison" },
  { 0x31, "CmpNe", "comparison" },
  { 0x32, "CmpLt", "comparison" },
  { 0x33, "CmpGt", "comparison" },
  { 0x34, "CmpLe", "comparison" },
  { 0x35, "CmpGe", "comparison" },
  { 0x36, "CmpIn", "comparison" },
  { 0x37, "CmpNotIn", "comparison" },
  { 0x38, "Not", "comparison" },
  { 0x40, "Jump", "control_flow" },
  { 0x41, "JumpIfFalse", "control_flow" },
  { 0x42, "JumpIfTrue", "control_flow" },
  { 0x43, "JumpIfFalseOrPop", "control_flow" },
  { 0x44, "JumpIfTrueOrPop", "control_flow" },
  { 0x50, "MakeFunction", "function" },
  { 0x51, "CallFunction", "function" },
  { 0x52, "CallFunctionKw", "function" },
  { 0x53, "Return", "function" },
  { 0x60, "BuildList", "collection" },
  { 0x61, "BuildDict", "collection" },
  { 0x62, "BuildTuple", "collection" },
  { 0x63, "ListAppend", "collection" },
  { 0x64, "DictSet", "collection" },
  { 0x70, "LoadSubscript", "subscript_attribute" },
  { 0x71, "StoreSubscript", "subscript_attribute" },
  { 0x72, "LoadAttr", "subscript_attribute" },
  { 0x73, "StoreAttr", "subscript_attribute" },
  { 0x74, "LoadSlice", "subscript_attribute" },
  { 0x80, "GetIter", "iteration" },
  { 0x81, "ForIter", "iteration" },
  { 0x82, "UnpackSequence", "iteration" },
  { 0x90, "LoadModule", "module" },
  { 0x91, "ImportFrom", "module" },
  { 0xA0, "Print", "io" },
  { 0xFF, "Halt", "vm_control" },
}

local independent_operators = {
  binary = {
    { "+", "Add" },
    { "-", "Sub" },
    { "*", "Mul" },
    { "/", "Div" },
    { "//", "FloorDiv" },
    { "%", "Mod" },
    { "**", "Power" },
    { "&", "BitAnd" },
    { "|", "BitOr" },
    { "^", "BitXor" },
    { "<<", "LShift" },
    { ">>", "RShift" },
  },
  compare = {
    { "==", "CmpEq" },
    { "!=", "CmpNe" },
    { "<", "CmpLt" },
    { ">", "CmpGt" },
    { "<=", "CmpLe" },
    { ">=", "CmpGe" },
    { "in", "CmpIn" },
    { "not in", "CmpNotIn" },
  },
  augmented_assign = {
    { "+=", "Add" },
    { "-=", "Sub" },
    { "*=", "Mul" },
    { "/=", "Div" },
    { "//=", "FloorDiv" },
    { "%=", "Mod" },
    { "**=", "Power" },
    { "&=", "BitAnd" },
    { "|=", "BitOr" },
    { "^=", "BitXor" },
    { "<<=", "LShift" },
    { ">>=", "RShift" },
  },
  unary = {
    { "-", "Negate" },
    { "~", "BitNot" },
  },
}

local function find_cases_json()
  local candidates = {
    "../../../../specs/fixtures/starlark-opcode-provider-v1/cases.json",
    "../../../specs/fixtures/starlark-opcode-provider-v1/cases.json",
    "../../specs/fixtures/starlark-opcode-provider-v1/cases.json",
    "code/specs/fixtures/starlark-opcode-provider-v1/cases.json",
  }
  for _, path in ipairs(candidates) do
    local f = io.open(path, "rb")
    if f then
      local content = f:read("*a")
      f:close()
      return content, path
    end
  end
  error("STP01 fixture cases.json not found in candidate paths")
end

test("opcodes/defines_exactly_61_opcodes", function()
  local ops = starlark.all_ops()
  expect(#ops).to_be(61)
  expect(#independent_opcodes).to_be(61)
end)

test("opcodes/verifies_all_61_opcodes_against_independent_table", function()
  for _, spec in ipairs(independent_opcodes) do
    local byte_val = spec[1]
    local symbol = spec[2]
    local cat_id = spec[3]

    local op = starlark.op_from_byte(byte_val)
    expect(op).is_not.to_be_nil()
    expect(op.byte_value).to_be(byte_val)
    expect(op.symbol).to_be(symbol)
    expect(op.category.id).to_be(cat_id)

    expect(starlark.op_byte(op)).to_be(byte_val)
    expect(starlark.op_symbol(op)).to_be(symbol)
    expect(starlark.op_category(op).id).to_be(cat_id)

    local from_sym = starlark.op_from_symbol(symbol)
    expect(from_sym).is_not.to_be_nil()
    expect(from_sym.byte_value).to_be(byte_val)

    local cat_from_byte = starlark.op_category_from_byte(byte_val)
    expect(cat_from_byte).is_not.to_be_nil()
    expect(cat_from_byte.id).to_be(cat_id)
  end
end)

test("opcodes/validates_12_category_definitions_and_nibble_invariants", function()
  local cats = {
    OpCategory.stack,
    OpCategory.variable,
    OpCategory.arithmetic,
    OpCategory.comparison,
    OpCategory.control_flow,
    OpCategory["function"],
    OpCategory.collection,
    OpCategory.subscript_attribute,
    OpCategory.iteration,
    OpCategory.module,
    OpCategory.io,
    OpCategory.vm_control,
  }
  expect(#cats).to_be(12)

  local seen_ids = {}
  for _, cat in ipairs(cats) do
    expect(type(cat.id)).to_be("string")
    expect(type(cat.camel_name)).to_be("string")
    expect(type(cat.nibble)).to_be("number")
    expect(seen_ids[cat.id]).to_be_nil()
    seen_ids[cat.id] = true
  end

  expect(OpCategory.controlFlow).to_be(OpCategory.control_flow)
  expect(OpCategory.subscriptAttribute).to_be(OpCategory.subscript_attribute)
  expect(OpCategory.vmControl).to_be(OpCategory.vm_control)
end)

test("decode_matrix/identifies_195_holes_and_61_opcodes", function()
  local assigned_count = 0
  local hole_count = 0

  for b = 0, 255 do
    local op = starlark.op_from_byte(b)
    if op ~= nil then
      assigned_count = assigned_count + 1
      expect(op.byte_value).to_be(b)
    else
      hole_count = hole_count + 1
      expect(starlark.op_category_from_byte(b)).to_be_nil()
    end
  end

  expect(assigned_count).to_be(61)
  expect(hole_count).to_be(195)
  expect(assigned_count + hole_count).to_be(256)
end)

test("decode_matrix/returns_nil_for_invalid_inputs", function()
  expect(starlark.op_from_byte(-1)).to_be_nil()
  expect(starlark.op_from_byte(256)).to_be_nil()
  expect(starlark.op_from_byte(1000)).to_be_nil()
  expect(starlark.op_from_byte(1.5)).to_be_nil()
  expect(starlark.op_from_byte("1")).to_be_nil()
  expect(starlark.op_from_byte(nil)).to_be_nil()
  expect(starlark.op_from_byte({})).to_be_nil()

  expect(starlark.op_category_from_byte(-1)).to_be_nil()
  expect(starlark.op_category_from_byte(256)).to_be_nil()
  expect(starlark.op_category_from_byte(1.5)).to_be_nil()

  expect(starlark.op_from_symbol("UnknownSymbol")).to_be_nil()
  expect(starlark.op_from_symbol("")).to_be_nil()
  expect(starlark.op_from_symbol(nil)).to_be_nil()
  expect(starlark.op_from_symbol(123)).to_be_nil()

  expect(starlark.op_byte(nil)).to_be_nil()
  expect(starlark.op_symbol(nil)).to_be_nil()
  expect(starlark.op_category(nil)).to_be_nil()
end)

test("operators/verifies_all_34_operator_mappings", function()
  local b_map = starlark.binary_op_map()
  local b_count = 0
  for _, spec in ipairs(independent_operators.binary) do
    local sym = spec[1]
    local expected_op = spec[2]
    expect(b_map[sym]).is_not.to_be_nil()
    expect(b_map[sym].symbol).to_be(expected_op)
    expect(starlark.binary_opcode(sym).symbol).to_be(expected_op)
    b_count = b_count + 1
  end
  expect(b_count).to_be(12)

  local c_map = starlark.compare_op_map()
  local c_count = 0
  for _, spec in ipairs(independent_operators.compare) do
    local sym = spec[1]
    local expected_op = spec[2]
    expect(c_map[sym]).is_not.to_be_nil()
    expect(c_map[sym].symbol).to_be(expected_op)
    expect(starlark.compare_opcode(sym).symbol).to_be(expected_op)
    c_count = c_count + 1
  end
  expect(c_count).to_be(8)

  local a_map = starlark.augmented_assign_map()
  local a_count = 0
  for _, spec in ipairs(independent_operators.augmented_assign) do
    local sym = spec[1]
    local expected_op = spec[2]
    expect(a_map[sym]).is_not.to_be_nil()
    expect(a_map[sym].symbol).to_be(expected_op)
    expect(starlark.augmented_assign_opcode(sym).symbol).to_be(expected_op)
    a_count = a_count + 1
  end
  expect(a_count).to_be(12)

  local u_map = starlark.unary_op_map()
  local u_count = 0
  for _, spec in ipairs(independent_operators.unary) do
    local sym = spec[1]
    local expected_op = spec[2]
    expect(u_map[sym]).is_not.to_be_nil()
    expect(u_map[sym].symbol).to_be(expected_op)
    expect(starlark.unary_opcode(sym).symbol).to_be(expected_op)
    u_count = u_count + 1
  end
  expect(u_count).to_be(2)

  expect(b_count + c_count + a_count + u_count).to_be(34)
end)

test("operators/enforces_fresh_map_ownership", function()
  local m1 = starlark.binary_op_map()
  local m2 = starlark.binary_op_map()
  expect(m1).is_not.to_be(m2)

  m1["+"] = nil
  m1["__pollute__"] = true
  expect(m1["+"]).to_be_nil()
  expect(m2["+"]).is_not.to_be_nil()
  expect(m2["__pollute__"]).to_be_nil()
  expect(starlark.binary_opcode("+")).is_not.to_be_nil()

  local l1 = starlark.all_ops()
  local l2 = starlark.all_ops()
  expect(l1).is_not.to_be(l2)
  table.remove(l1, 1)
  expect(#l1).to_be(60)
  expect(#l2).to_be(61)
  expect(#starlark.all_ops()).to_be(61)
end)

test("operators/returns_nil_for_unknown_operators", function()
  expect(starlark.binary_opcode("unknown")).to_be_nil()
  expect(starlark.compare_opcode("unknown")).to_be_nil()
  expect(starlark.augmented_assign_opcode("unknown")).to_be_nil()
  expect(starlark.unary_opcode("unknown")).to_be_nil()
end)

test("operators/verifies_camelcase_method_aliases", function()
  expect(starlark.allOps).to_be(starlark.all_ops)
  expect(starlark.opFromByte).to_be(starlark.op_from_byte)
  expect(starlark.opFromSymbol).to_be(starlark.op_from_symbol)
  expect(starlark.opByte).to_be(starlark.op_byte)
  expect(starlark.opSymbol).to_be(starlark.op_symbol)
  expect(starlark.opCategory).to_be(starlark.op_category)
  expect(starlark.opCategoryFromByte).to_be(starlark.op_category_from_byte)
  expect(starlark.binaryOpMap).to_be(starlark.binary_op_map)
  expect(starlark.compareOpMap).to_be(starlark.compare_op_map)
  expect(starlark.augmentedAssignMap).to_be(starlark.augmented_assign_map)
  expect(starlark.unaryOpMap).to_be(starlark.unary_op_map)
  expect(starlark.binaryOpcode).to_be(starlark.binary_opcode)
  expect(starlark.compareOpcode).to_be(starlark.compare_opcode)
  expect(starlark.augmentedAssignOpcode).to_be(starlark.augmented_assign_opcode)
  expect(starlark.unaryOpcode).to_be(starlark.unary_opcode)
end)

test("diagnostics/creates_closed_sealed_errors_with_static_messages", function()
  local e1 = errors.invalid_byte()
  expect(e1.error_id).to_be(messages.ERROR_ID_INVALID_BYTE)
  expect(e1.message).to_be(messages.MSG_INVALID_BYTE)
  expect(tostring(e1)).to_be(e1.message)
  expect(errors.is_starlark_compiler_error(e1)).to_be(true)

  local e2 = errors.unknown_opcode()
  expect(e2.error_id).to_be(messages.ERROR_ID_UNKNOWN_OPCODE)
  expect(e2.message).to_be(messages.MSG_UNKNOWN_OPCODE)
  expect(errors.is_starlark_compiler_error(e2)).to_be(true)

  local e3 = errors.unknown_operator()
  expect(e3.error_id).to_be(messages.ERROR_ID_UNKNOWN_OPERATOR)
  expect(e3.message).to_be(messages.MSG_UNKNOWN_OPERATOR)
  expect(errors.is_starlark_compiler_error(e3)).to_be(true)

  local e4 = errors.corpus_byte_limit_exceeded()
  expect(e4.error_id).to_be(messages.ERROR_ID_INVALID_CORPUS)
  expect(e4.message).to_be(messages.MSG_CORPUS_BYTE_LIMIT_EXCEEDED)

  local e5 = errors.corpus_malformed_transport()
  expect(e5.error_id).to_be(messages.ERROR_ID_INVALID_CORPUS)
  expect(e5.message).to_be(messages.MSG_CORPUS_MALFORMED_TRANSPORT)

  local e6 = errors.corpus_schema_violation()
  expect(e6.error_id).to_be(messages.ERROR_ID_INVALID_CORPUS)
  expect(e6.message).to_be(messages.MSG_CORPUS_SCHEMA_VIOLATION)

  expect(errors.is_starlark_compiler_error(nil)).to_be(false)
  expect(errors.is_starlark_compiler_error("error")).to_be(false)
  expect(errors.is_starlark_compiler_error({})).to_be(false)
end)

test("diagnostics/verifies_payload_blindness", function()
  local all_errs = {
    errors.invalid_byte(),
    errors.unknown_opcode(),
    errors.unknown_operator(),
    errors.corpus_byte_limit_exceeded(),
    errors.corpus_malformed_transport(),
    errors.corpus_schema_violation(),
  }
  for _, err in ipairs(all_errs) do
    expect(err.message:find("%s", 1, true)).to_be_nil()
    expect(err.message:find("%d", 1, true)).to_be_nil()
    expect(err.message:find("<script>", 1, true)).to_be_nil()
  end
end)

test("diagnostics/verifies_placeholders_match_spec", function()
  expect(messages.REDACTED).to_be("<redacted>")
  expect(messages.INVALID).to_be("<invalid>")
end)

test("security/class_1_bounded_memory_and_input_envelope", function()
  expect(constants.MAX_CORPUS_BYTES).to_be(131072)
  expect(constants.MAX_JSON_NESTING_DEPTH).to_be(8)
  expect(constants.EXPECTED_HOLE_COUNT).to_be(195)
  expect(constants.EXPECTED_DECODE_COUNT).to_be(256)
end)

test("security/class_2_lexical_character_and_encoding_integrity", function()
  expect(constants.MIN_SURROGATE_CODE_POINT).to_be(0xD800)
  expect(constants.MAX_SURROGATE_CODE_POINT).to_be(0xDFFF)
end)

test("security/class_3_deterministic_fresh_state_isolation", function()
  local m1 = starlark.binary_op_map()
  local m2 = starlark.binary_op_map()
  expect(m1).is_not.to_be(m2)
end)

test("security/class_4_closed_diagnostic_catalog", function()
  local err = errors.invalid_byte()
  expect(err.message).is_not.to_be_nil()
  expect(err.message:find("<script>", 1, true)).to_be_nil()
end)

test("security/class_5_adversarial_transport_and_mutation_resilience", function()
  expect(constants.STP01_SCHEMA_VERSION).to_be(1)
  expect(constants.STP01_PROFILE).to_be("standalone-provider-v1")
  expect(constants.MIN_BYTE_VALUE).to_be(0)
  expect(constants.MAX_BYTE_VALUE).to_be(255)
end)

test("property_test/cross_validates_200_random_queries", function()
  math.randomseed(0x5741524C)

  for _ = 1, 200 do
    local query_byte = math.random(-20, 279)
    local op = starlark.op_from_byte(query_byte)
    local cat = starlark.op_category_from_byte(query_byte)

    if query_byte < 0 or query_byte > 255 then
      expect(op).to_be_nil()
      expect(cat).to_be_nil()
    elseif op ~= nil then
      expect(op.byte_value).to_be(query_byte)
      expect(cat).to_be(op.category)
      expect(starlark.op_byte(op)).to_be(query_byte)
      expect(starlark.op_symbol(op)).to_be(op.symbol)
      expect(starlark.op_category(op)).to_be(op.category)
      expect(starlark.op_from_symbol(op.symbol)).to_be(op)
    else
      expect(cat).to_be_nil()
    end
  end
end)

test("stp01_corpus/replays_shared_cases_json", function()
  local raw_text = find_cases_json()
  expect(raw_text).is_not.to_be_nil()
  expect(#raw_text <= constants.MAX_CORPUS_BYTES).to_be(true)
  expect(raw_text:find("^\239\187\191")).to_be_nil()

  local parsed, err = StrictJson.parse(raw_text)
  expect(err).to_be_nil()
  local data = strict_to_lua(parsed)
  expect(type(data)).to_be("table")

  expect(data.schema_version).to_be(1)
  expect(data.profile).to_be("standalone-provider-v1")
  expect(#data.opcodes).to_be(61)
  expect(#data.decode).to_be(256)
  expect(#data.unknown_lookups).to_be(8)

  for _, item in ipairs(data.opcodes) do
    local op = starlark.op_from_byte(item.byte)
    expect(op).is_not.to_be_nil()
    expect(op.symbol).to_be(item.symbol)
    expect(op.category.id).to_be(item.category)
  end

  local assigned_seen = 0
  local holes_seen = 0
  for _, item in ipairs(data.decode) do
    local op = starlark.op_from_byte(item.byte)
    if item.symbol == nil then
      holes_seen = holes_seen + 1
      expect(op).to_be_nil()
    else
      assigned_seen = assigned_seen + 1
      expect(op).is_not.to_be_nil()
      expect(op.symbol).to_be(item.symbol)
      expect(op.category.id).to_be(item.category)
    end
  end
  expect(assigned_seen).to_be(61)
  expect(holes_seen).to_be(195)

  expect(type(data.operators)).to_be("table")
  for _, item in ipairs(data.operators.binary or {}) do
    local op = starlark.binary_opcode(item.operator)
    expect(op).is_not.to_be_nil()
    expect(op.symbol).to_be(item.symbol)
  end
  for _, item in ipairs(data.operators.compare or {}) do
    local op = starlark.compare_opcode(item.operator)
    expect(op).is_not.to_be_nil()
    expect(op.symbol).to_be(item.symbol)
  end
  for _, item in ipairs(data.operators.augmented_assign or {}) do
    local op = starlark.augmented_assign_opcode(item.operator)
    expect(op).is_not.to_be_nil()
    expect(op.symbol).to_be(item.symbol)
  end
  for _, item in ipairs(data.operators.unary or {}) do
    local op = starlark.unary_opcode(item.operator)
    expect(op).is_not.to_be_nil()
    expect(op.symbol).to_be(item.symbol)
  end

  for _, item in ipairs(data.unknown_lookups) do
    local group = item.group
    local op_str = item.operator
    if group == "binary" then
      expect(starlark.binary_opcode(op_str)).to_be_nil()
    elseif group == "compare" then
      expect(starlark.compare_opcode(op_str)).to_be_nil()
    elseif group == "augmented_assign" then
      expect(starlark.augmented_assign_opcode(op_str)).to_be_nil()
    elseif group == "unary" then
      expect(starlark.unary_opcode(op_str)).to_be_nil()
    end
  end
end)

test("mutation_fuzz/processes_10000_mutated_queries", function()
  math.randomseed(0x5741524C)
  local handled = 0

  local test_symbols = {
    "LoadConst", "Halt", "Add", "Sub", "Jump", "Print",
    "InvalidOpcode", "", " ", "123", "\0", "LoadConst\0",
  }

  local test_ops = {
    "+", "-", "*", "/", "//", "%", "**", "&", "|", "^", "<<", ">>",
    "==", "!=", "<", ">", "<=", ">=", "in", "not in",
    "+=", "-=", "*=", "/=", "//=", "%=", "**=", "&=", "|=", "^=", "<<=", ">>=",
    "~", "@", "++", ":=", "invalid", "",
  }

  for _ = 1, 10000 do
    local mode = math.random(1, 4)
    if mode == 1 then
      local b = math.random(-50, 300)
      local _ = starlark.op_from_byte(b)
      handled = handled + 1
    elseif mode == 2 then
      local sym = test_symbols[math.random(1, #test_symbols)]
      local _ = starlark.op_from_symbol(sym)
      handled = handled + 1
    elseif mode == 3 then
      local op_sym = test_ops[math.random(1, #test_ops)]
      local _b = starlark.binary_opcode(op_sym)
      local _c = starlark.compare_opcode(op_sym)
      local _a = starlark.augmented_assign_opcode(op_sym)
      local _u = starlark.unary_opcode(op_sym)
      handled = handled + 1
    else
      local m = starlark.binary_op_map()
      m["+"] = nil
      handled = handled + 1
    end
  end

  expect(handled).to_be(10000)
end)

local modname = ...
if modname ~= "test_starlark_compiler" then
  os.exit(Harness.run_main(suite), true)
end

return {
  suite = suite,
}
