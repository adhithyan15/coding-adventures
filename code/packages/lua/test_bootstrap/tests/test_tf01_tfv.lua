-- Unit tests for TFV v1 typed AST, strict parser, canonical encoder,
-- IEEE-754 float64 bit equality, and deep equality (TF01 §§2, 3.1, 8.1).
package.path = "../src/?.lua;../src/?/init.lua;" .. package.path
local H = require("helper")
local tb = H.tb
local Tfv, Int = tb.Tfv, tb.Int
local Value = Tfv.Value

local function one_value(token_text)
  local records, err = Tfv.parse_file("tfv 1\nr R1 Kv " .. token_text .. "\n")
  if not records then
    return nil, err
  end
  return Tfv.record_field(records[1], "v")
end

describe("TFV v1 typed AST, parser, and canonical encoder", function()
  it("round-trips every value kind byte-for-byte through parse_file and encode", function()
    local samples = {
      "N",
      "T",
      "F",
      "I0",
      "I-12",
      "I123456789012345678901234567890",
      "D0000000000000000",
      "D8000000000000000",
      "D3ff0000000000000",
      "D7ff8000000000000",
      "Dfff8000000000000",
      "X",
      "X00ff",
      "S",
      "S6869",
      "S68c3a96c6c6f",
      "L0",
      "L2 I1 L1 N",
      "M2 S61 T I1 X00",
    }
    for _, text in ipairs(samples) do
      local val, err = one_value(text)
      assert.is_nil(err, tostring(err))
      assert.are.equal(text, Tfv.encode(val))
    end
  end)

  it("round-trips full TFV documents including field order via encode_file", function()
    local doc = table.concat({
      "tfv 1",
      "rec/1 R3 Ka N Kb I42 Kc L2 S6869 X00ff",
      "rec/2 R1 Kz M2 I1 T D8000000000000000 F",
    }, "\n") .. "\n"
    local records, err = Tfv.parse_file(doc)
    assert.is_nil(err, tostring(err))
    assert.are.equal(2, #records)
    assert.are.equal(doc, Tfv.encode_file(records))
  end)

  it("handles comments (even with CR), blank lines, header-only, and optional trailing newline", function()
    local empty_ok, err0 = Tfv.parse_file("tfv 1")
    assert.is_nil(err0)
    assert.are.same({}, empty_ok)

    local records, err = Tfv.parse_file("tfv 1\n# note with cr\r\n\na R0\nb R1 Kx T")
    assert.is_nil(err, tostring(err))
    assert.are.equal(2, #records)
    assert.are.equal("a", records[1].id)
    assert.is_not_nil(Tfv.record_field(records[2], "x"))
    assert.is_nil(Tfv.record_field(records[2], "y"))
    assert.is_nil(Tfv.record_field(nil, "x"))
  end)

  it("enforces exact 64-level nesting and 1,000-digit integer limits", function()
    local at_depth = string.rep("L1 ", Tfv.MAX_DEPTH) .. "N"
    local past_depth = string.rep("L1 ", Tfv.MAX_DEPTH + 1) .. "N"
    assert.is_truthy(one_value(at_depth))
    local past_res, past_err = one_value(past_depth)
    assert.is_nil(past_res)
    assert.are.equal(2, past_err.line)

    local at_digits_pos = "I9" .. string.rep("0", Tfv.MAX_INT_DIGITS - 1)
    local at_digits_neg = "I-9" .. string.rep("0", Tfv.MAX_INT_DIGITS - 1)
    local over_digits_pos = "I9" .. string.rep("0", Tfv.MAX_INT_DIGITS)
    local over_digits_neg = "I-9" .. string.rep("0", Tfv.MAX_INT_DIGITS)
    assert.is_truthy(one_value(at_digits_pos))
    assert.is_truthy(one_value(at_digits_neg))
    assert.is_nil((one_value(over_digits_pos)))
    assert.is_nil((one_value(over_digits_neg)))
  end)

  it("rejects all malformed TFV inputs without pre-allocating from counts", function()
    local bad = {
      "",
      "\n",
      "\239\187\191tfv 1\n",
      "tfv 1\r\n",
      "tfv 1\nr R1 Kv I-\n",
      "tfv 1\nr R1 Kv I-0\n",
      "tfv 1\nr R1 Kv I007\n",
      "tfv 1\nr R1 Kv L01 N\n",
      "tfv 1\nr R99999999999999999999999 Kv N\n",
      "tfv 1\nr R1 Kv L999999999 N\n",
      "tfv 1\nr R1 Kv M999999999 N\n",
      "tfv 1\nr R1 Kv L1\n",
      "tfv 1\nr R1 Kv M1 N\n",
      "tfv 1\nr R1 Kv NN\n",
      "tfv 1\nr\n",
      "tfv 1\nr Q0\n",
      "tfv 1\nr R1 Kv Dfffffffffffffffff\n",
      "tfv 1\nr R1 Kv D3ff\n",
      "tfv 1\nr R1 Kv D3FF0000000000000\n",
      "tfv 1\nr R1 Kv XFF\n",
      "tfv 1\nr R1 Kv X0\n",
      "tfv 1\nr R1 Kv Sff\n",
      "tfv 1\nr R1 Kv Sc080\n",
      "tfv 1\nr R1 Kv Seda080\n",
      "tfv 1\nr R1 Kv Sf4908080\n",
      "tfv 1\nr R1 Kv T\r\n",
      "tfv 1\nr  R0\n",
      "tfv 1\nr R0 \n",
      "tfv 1\nr! R0\n",
      "tfv 1\nr R1 KA N\n",
      "tfv 1\nr R1 Ka N Kb\n",
      "tfv 1\nr R2 Ka N Ka T\n",
      "tfv 1\nr R1 Ka N N\n",
      "tfv 1\nr R0\nr R0\n",
      "tfv 1\nr R1 Ka M2 D7ff8000000000000 I1 D7ff0000000000001 I2\n",
      "tfv 1\nr R1 Ka T \255\n",
      nil,
      123,
    }
    for _, doc in ipairs(bad) do
      local ok, err = Tfv.parse_file(doc)
      assert.is_nil(ok, "expected rejection for " .. tostring(doc))
      assert.is_truthy(tostring(err):find("^line %d+: "))
    end
  end)

  it("checks float64 bit conversions, canonical NaN, and deep equality", function()
    assert.are.equal(0x3ff0000000000000, Tfv.float_to_bits(1.0))
    assert.are.equal(0x0000000000000000, Tfv.float_to_bits(0.0))
    assert.are.equal(0x8000000000000000, Tfv.float_to_bits(-0.0))
    assert.are.equal(1.0, Tfv.bits_to_float(0x3ff0000000000000))
    assert.are.equal(Tfv.CANONICAL_NAN, Tfv.canonical_f64(0x7ff0000000000001))
    assert.are.equal(Tfv.CANONICAL_NAN, Tfv.canonical_f64(0xfff8000000000000))
    assert.are.equal(0x7ff0000000000000, Tfv.canonical_f64(0x7ff0000000000000))

    assert.is_true(Tfv.values_equal(Value.from_float(0 / 0), Value.f64(0x7ff0000000000001)))
    assert.is_false(Tfv.values_equal(Value.from_float(-0.0), Value.from_float(0.0)))
    assert.is_false(Tfv.values_equal(Value.f64(0x7ff0000000000000), Value.f64(Tfv.CANONICAL_NAN)))
    assert.is_false(Tfv.values_equal(Value.int(1), Value.from_float(1.0)))
    assert.is_false(Tfv.values_equal(Value.bytes("a"), Value.text("a")))

    local m1 = Value.map({
      { Value.text("a"), Value.int(1) },
      { Value.f64(0x8000000000000000), Value.bool(true) },
    })
    local m2 = Value.map({
      { Value.f64(0x8000000000000000), Value.bool(true) },
      { Value.text("a"), Value.int(1) },
    })
    assert.is_true(Tfv.values_equal(m1, m2))
    assert.is_false(Tfv.values_equal(m1, Value.map({ { Value.text("a"), Value.int(2) } })))
  end)

  it("provides value constructors, accessors, and rejects invalid arguments", function()
    local big = Int.sub(Int.pow2(64), 1)
    local v_u64 = Value.int(big)
    assert.is_true(Int.eq(big, Tfv.as_u64(v_u64)))
    assert.is_nil(Tfv.as_u64(Value.int("-1")))
    assert.is_nil(Tfv.as_u64(Value.int("18446744073709551616")))
    assert.is_nil(Tfv.as_u64(Value.null()))

    assert.are.equal("hi", Tfv.as_text(Value.text("hi")))
    assert.is_nil(Tfv.as_text(Value.bytes("hi")))
    assert.are.equal("\0\1", Tfv.as_bytes(Value.bytes("\0\1")))
    assert.is_nil(Tfv.as_bytes(Value.text("hi")))
    assert.are.equal(1, #Tfv.as_list(Value.list({ Value.null() })))
    assert.is_nil(Tfv.as_list(Value.null()))

    assert.has_error(function() Tfv.float_to_bits("1.0") end)
    assert.has_error(function() Tfv.bits_to_float(1.0) end)
    assert.has_error(function() Value.bool(1) end)
    assert.has_error(function() Value.int("-0") end)
    assert.has_error(function() Value.int(1.5) end)
    assert.has_error(function() Value.f64(1.0) end)
    assert.has_error(function() Value.bytes(1) end)
    assert.has_error(function() Value.text("\255") end)
    assert.has_error(function() Value.list("no") end)
    assert.has_error(function() Value.map({ { Value.int(1), Value.null() }, { Value.int(1), Value.bool(true) } }) end)
    assert.has_error(function() Tfv.encode({ kind = "bogus" }) end)
    assert.has_error(function() Tfv.encode_record("bad id", {}) end)
    assert.has_error(function() Tfv.encode_record("ok", { { "BAD", Value.null() } }) end)
    assert.has_error(function() Tfv.encode_record("ok", { { "a", Value.null() }, { "a", Value.null() } }) end)
    assert.has_error(function()
      Tfv.encode_file({
        { id = "dup", fields = {} },
        { id = "dup", fields = {} },
      })
    end)
  end)
end)
