package.path = table.concat({
  "../src/?.lua",
  "../src/?/init.lua",
  "../../test_bootstrap/src/?.lua",
  "../../test_bootstrap/src/?/init.lua",
  package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, expect = tb.Harness, tb.Verdict, tb.Expect.expect

local resp = require("coding_adventures.resp_protocol")
local Value = resp.Value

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

local function assert_round_trip(value)
  local wire = resp.encode(value)
  local decoded, next_offset = resp.decode(wire)
  expect(next_offset).to_be(#wire + 1)
  expect(resp.equal(value, decoded)).to_be(true)
end

test("values/constructs_and_validates_every_wire_kind", function()
  expect(Value.simple_string("OK").value).to_be("OK")
  local err = Value.error("WRONGTYPE bad value")
  expect(err.error_type).to_be("WRONGTYPE")
  expect(err.detail).to_be("bad value")
  expect(Value.integer(42).value).to_be(42)
  expect(Value.null_bulk_string().is_null).to_be(true)
  expect(Value.null_array().is_null).to_be(true)
  expect(tostring(Value.array({})):match("0 values")).to_be_truthy()

  expect(function() Value.new("unknown") end).to_throw("invalid RESP kind: unknown")
  expect(function() Value.simple_string("bad\rline") end).to_throw("simple_string value must not contain CR or LF")
  expect(function() Value.integer(1.5) end).to_throw("integer value must be an integer")
  expect(function() Value.array({ "not-a-value" }) end).to_throw("array value[1] must be a RESP Value")
end)

test("encoding/encodes_scalar_and_null_values_exactly", function()
  expect(resp.encode(Value.simple_string("OK"))).to_be("+OK\r\n")
  expect(resp.encode(Value.error("ERR boom"))).to_be("-ERR boom\r\n")
  expect(resp.encode(Value.integer(-42))).to_be(":-42\r\n")
  expect(resp.encode(Value.bulk_string("hello"))).to_be("$5\r\nhello\r\n")
  expect(resp.encode(Value.bulk_string(""))).to_be("$0\r\n\r\n")
  expect(resp.encode(Value.null_bulk_string())).to_be("$-1\r\n")
  expect(resp.encode(Value.null_array())).to_be("*-1\r\n")
end)

test("encoding/encodes_binary_and_nested_arrays", function()
  local binary = "\0foo\r\nbar\255"
  expect(resp.encode_bulk_string(binary)).to_be("$10\r\n" .. binary .. "\r\n")
  local command = Value.array({
    Value.bulk_string("SET"),
    Value.bulk_string("key"),
    Value.array({ Value.integer(1), Value.null_bulk_string() }),
  })
  expect(resp.encode(command)).to_be("*3\r\n$3\r\nSET\r\n$3\r\nkey\r\n*2\r\n:1\r\n$-1\r\n")
  expect(resp.encode_many({ true, false, "x" })).to_be(":1\r\n:0\r\n$1\r\nx\r\n")
end)

test("decoding/decodes_all_typed_values_and_offsets", function()
  local wire = "+OK\r\n-ERR boom\r\n:42\r\n$3\r\nfoo\r\n$-1\r\n*-1\r\n"
  local values, next_offset = resp.decode_all(wire)
  expect(#values).to_be(6)
  expect(next_offset).to_be(#wire + 1)
  expect(values[1].kind).to_be("simple_string")
  expect(values[2].kind).to_be("error")
  expect(values[3].value).to_be(42)
  expect(values[4].value).to_be("foo")
  expect(values[5].is_null).to_be(true)
  expect(values[6].is_null).to_be(true)
  expect(values[6].kind).to_be("array")
end)

test("decoding/returns_no_value_and_consumes_nothing_for_incomplete_prefixes", function()
  local full = "*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n"
  for length = 0, #full - 1 do
    local value, next_offset = resp.decode(full:sub(1, length))
    expect(value).to_be_nil()
    expect(next_offset).to_be(1)
  end
  local value, next_offset = resp.decode(full)
  expect(next_offset).to_be(#full + 1)
  expect(#value.value).to_be(3)
end)

test("decoding/rejects_malformed_integers_lengths_and_terminators", function()
  expect(function() resp.decode(":abc\r\n") end).to_throw("invalid RESP integer: abc")
  expect(function() resp.decode("$-2\r\n") end).to_throw("invalid negative bulk length: -2")
  expect(function() resp.decode("*-2\r\n") end).to_throw("invalid negative array length: -2")
  expect(function() resp.decode("$3\r\nfooXX") end).to_throw("bulk string missing trailing CRLF")
  expect(function() resp.decode("+OK\r\n", 0) end).to_throw("offset is outside data")
end)

test("decoding/decodes_inline_commands_and_preserves_incomplete_tails", function()
  local inline, next_offset = resp.decode("SET key value\r\n")
  expect(#inline.value).to_be(3)
  expect(inline.value[1].value).to_be("SET")
  expect(next_offset).to_be(16)

  local values, tail_offset = resp.decode_all("+OK\r\n:1\r\n$5\r\nhel")
  expect(#values).to_be(2)
  expect(tail_offset).to_be(10)
end)

test("round_trips/nested_and_all_byte_bulk_values", function()
  local bytes = {}
  for value = 0, 255 do
    bytes[#bytes + 1] = string.char(value)
  end
  assert_round_trip(Value.bulk_string(table.concat(bytes)))
  assert_round_trip(Value.array({
    Value.simple_string("OK"),
    Value.error("ERR boom"),
    Value.integer(-1),
    Value.bulk_string("payload\0"),
    Value.null_bulk_string(),
    Value.array({ Value.integer(2) }),
    Value.null_array(),
  }))
end)

test("round_trips/byte_by_byte_fragmentation_and_multiple_messages", function()
  local expected = {
    Value.array({ Value.bulk_string("PING") }),
    Value.integer(42),
    Value.error("ERR bad"),
  }
  local wire = resp.encode_many(expected)
  local decoder = resp.Decoder.new()
  for index = 1, #wire do
    decoder:feed(wire:sub(index, index))
  end
  expect(decoder:pending_bytes()).to_be(0)
  for _, value in ipairs(expected) do
    expect(decoder:has_message()).to_be(true)
    expect(resp.equal(value, decoder:get_message())).to_be(true)
  end
  expect(decoder:has_message()).to_be(false)
  expect(function() decoder:get_message() end).to_throw("no decoded message is available")
end)

os.exit(Harness.run_main(suite), true)
