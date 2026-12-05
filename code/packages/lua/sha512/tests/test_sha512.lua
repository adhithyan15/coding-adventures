-- Tests for sha512
--
-- Validates the pure-Lua SHA-512 implementation against FIPS 180-4
-- test vectors and other well-known reference values.

package.path = table.concat({
  "../src/?.lua",
  "../src/?/init.lua",
  "../../test_bootstrap/src/?.lua",
  "../../test_bootstrap/src/?/init.lua",
  package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, expect = tb.Harness, tb.Verdict, tb.Expect.expect

local m = require("coding_adventures.sha512")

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

local function fields(line)
  local result, start = {}, 1
  while true do
    local stop = line:find("|", start, true)
    if not stop then result[#result + 1] = line:sub(start); return result end
    result[#result + 1] = line:sub(start, stop - 1)
    start = stop + 1
  end
end

local function lower_hex(value, length)
  return #value == length and value:match("^[0-9a-f]*$") ~= nil
end

local function parse_fixture(raw)
  assert(#raw > 0 and #raw <= 4096, "fixture byte size outside bounds")
  local lines = {}
  for line in raw:gmatch("[^\r\n]+") do
    if line:sub(1, 1) ~= "#" then lines[#lines + 1] = line end
  end
  assert(#lines > 0 and #lines <= 64, "fixture row count outside bounds")
  for _, line in ipairs(lines) do
    local row = fields(line)
    assert(#row == 5 and row[2]:match("^[a-z0-9%-]+$") and not row[2]:match("^%-")
      and not row[2]:match("%-$") and not row[2]:match("%-%-"), "malformed fixture row")
    if row[1] == "V" then
      assert(#row[3] <= 8192 and #row[3] % 2 == 0 and row[3]:match("^[0-9a-f]*$") and lower_hex(row[5], 128), "malformed vector row")
      local byte_count = #row[3] / 2
      assert(byte_count <= 4096 and ((byte_count == 0) == (row[4] == "")), "malformed vector size")
      local count, sum = 0, 0
      if row[4] ~= "" then
        assert(row[4]:match("^[0-9,]+$") and not row[4]:match("^,") and not row[4]:match(",$") and not row[4]:match(",,"), "malformed chunks")
        for raw_size in row[4]:gmatch("[^,]+") do
          assert(raw_size:match("^[1-9][0-9]*$") and #raw_size <= 4, "malformed chunk")
          local size = assert(tonumber(raw_size, 10))
          assert(size <= 4096, "malformed chunk")
          count, sum = count + 1, sum + size
        end
      end
      assert(count <= 64 and sum == byte_count, "malformed chunks")
    elseif row[1] == "L" then
      assert(lower_hex(row[3], 16) and lower_hex(row[4], 16) and (row[5] == "ERROR" or lower_hex(row[5], 32)), "malformed length row")
    else
      error("unknown fixture row tag")
    end
  end
  return lines
end

local function fixture_lines(path)
  local handle = assert(io.open(path or "../../../../specs/fixtures/sha512-v1/cases.txt", "rb"))
  local raw = handle:read(4097) or ""
  handle:close()
  local lines = parse_fixture(raw)
  local vectors, lengths = 0, 0
  for _, line in ipairs(lines) do
    if line:sub(1, 2) == "V|" then vectors = vectors + 1 else lengths = lengths + 1 end
  end
  expect(vectors).to_be(9)
  expect(lengths).to_be(6)
  return lines
end

local function decode_hex(value)
  expect(#value % 2).to_be(0)
  return (value:gsub("..", function(pair) return string.char(tonumber(pair, 16)) end))
end

local function bytes_hex(bytes)
  local parts = {}
  for _, byte in ipairs(bytes) do parts[#parts + 1] = string.format("%02x", byte) end
  return table.concat(parts)
end

test("corpus/rejects_malformed_fixture_rows", function()
  local digest = string.rep("0", 128)
  for _, row in ipairs({
    "X|id|||",
    "V|UPPER|00|1|" .. digest,
    "V|bad|0|1|" .. digest,
    "V|bad|00|2|" .. digest,
    "L|bad|000000000000000G|0000000000000000|ERROR",
    "L|bad|0000000000000000|0000000000000000|ABC",
  }) do
    expect(function() parse_fixture(row) end).to_throw()
  end
end)

test("corpus/rejects_oversized_fixture_through_file_reader", function()
  local path = os.tmpname()
  local handle = assert(io.open(path, "wb"))
  assert(handle:write(string.rep("x", 4097)))
  handle:close()
  local ok = pcall(fixture_lines, path)
  os.remove(path)
  expect(ok).to_be(false)
end)

test("corpus/matches_bounded_hf04_portable_corpus", function()
  for _, line in ipairs(fixture_lines()) do
    if line:sub(1, 2) == "V|" then
      local row = fields(line)
      local input = decode_hex(row[3])
      expect(m.hex(input)).to_be(row[5])
    end
  end
end)

test("corpus/encodes_full_128_bit_length_field", function()
  for _, line in ipairs(fixture_lines()) do
    if line:sub(1, 2) == "L|" then
      local row = fields(line)
      local w3 = assert(tonumber(row[3]:sub(1, 8), 16))
      local w2 = assert(tonumber(row[3]:sub(9, 16), 16))
      local w1 = assert(tonumber(row[4]:sub(1, 8), 16))
      local w0 = assert(tonumber(row[4]:sub(9, 16), 16))
      if row[5] == "ERROR" then
        expect(function() m._encode_bit_length_words(w3, w2, w1, w0) end).to_throw(
          "sha512: message length must be less than 2^128 bits"
        )
      else
        expect(bytes_hex(m._encode_bit_length_words(w3, w2, w1, w0))).to_be(row[5])
      end
    end
  end
end)

-- ---------------------------------------------------------------------------
-- Meta / version
-- ---------------------------------------------------------------------------

test("meta/has_version", function()
  expect(m.VERSION).is_not.to_be_nil()
  expect(m.VERSION).to_be("0.1.0")
end)

test("meta/exposes_hex_function", function()
  expect(type(m.hex)).to_be("function")
end)

test("meta/exposes_digest_function", function()
  expect(type(m.digest)).to_be("function")
end)

-- ---------------------------------------------------------------------------
-- FIPS 180-4 / well-known test vectors
-- ---------------------------------------------------------------------------

test("vectors/empty_string", function()
  expect(m.hex("")).to_be(
    "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce"
    .. "47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"
  )
end)

test("vectors/abc", function()
  expect(m.hex("abc")).to_be(
    "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a"
    .. "2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
  )
end)

test("vectors/hello", function()
  expect(m.hex("hello")).to_be(
    "9b71d224bd62f3785d96d46ad3ea3d73319bfbc2890caadae2dff72519673ca7"
    .. "2323c3d99ba5c11d7c7acc6e14b8c5da0c4663475c2e5c3adef46f73bcdec043"
  )
end)

test("vectors/pangram", function()
  expect(m.hex("The quick brown fox jumps over the lazy dog")).to_be(
    "07e547d9586f6a73f73fbac0435ed76951218fb7d0c8d788a309d785436bbb64"
    .. "2e93a252a954f23912547d1e8a3b5ed6e1bfd7097821233fa0538f3db854fee6"
  )
end)

test("vectors/fips_two_block", function()
  expect(m.hex("abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu")).to_be(
    "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018"
    .. "501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909"
  )
end)

test("vectors/output_128_hex_chars", function()
  local h = m.hex("SHA512 test")
  expect(#h).to_be(128)
end)

test("vectors/single_a", function()
  expect(m.hex("a")).to_be(
    "1f40fc92da241694750979ee6cf582f2d5d7d28e18335de05abc54d0560e0f53"
    .. "02860c652bf08d560252aa5e74210546f369fbbbce8c12cfc7957b2652fe9a75"
  )
end)

-- ---------------------------------------------------------------------------
-- digest() function -- raw byte array
-- ---------------------------------------------------------------------------

test("digest/returns_64_integers", function()
  local raw = m.digest("hello")
  expect(#raw).to_be(64)
end)

test("digest/bytes_in_0_to_255", function()
  local raw = m.digest("abc")
  for _, b in ipairs(raw) do
    expect(b >= 0 and b <= 255).to_be(true)
  end
end)

test("digest/empty_string_first_4_bytes", function()
  local raw = m.digest("")
  expect(raw[1]).to_be(0xcf)
  expect(raw[2]).to_be(0x83)
  expect(raw[3]).to_be(0xe1)
  expect(raw[4]).to_be(0x35)
end)

-- ---------------------------------------------------------------------------
-- Multi-block and block boundary edge cases
-- ---------------------------------------------------------------------------

test("boundaries/longer_than_128_bytes", function()
  local s = string.rep("a", 200)
  local h = m.hex(s)
  expect(#h).to_be(128)
  expect(h:match("^[0-9a-f]+$")).to_be_truthy()
end)

test("boundaries/111_bytes_fits_same_block", function()
  local s = string.rep("x", 111)
  local h = m.hex(s)
  expect(#h).to_be(128)
end)

test("boundaries/112_bytes_spills_next_block", function()
  local s = string.rep("x", 112)
  local h = m.hex(s)
  expect(#h).to_be(128)
end)

test("boundaries/128_bytes_exact_block", function()
  local s = string.rep("x", 128)
  local h = m.hex(s)
  expect(#h).to_be(128)
end)

-- ---------------------------------------------------------------------------
-- Error handling, consistency, determinism, avalanche
-- ---------------------------------------------------------------------------

test("errors/non_string_to_hex", function()
  expect(function() m.hex(42) end).to_throw()
end)

test("errors/non_string_to_digest", function()
  expect(function() m.digest(nil) end).to_throw()
end)

test("properties/hex_and_digest_consistent", function()
  local msg = "sha512 consistency test"
  local raw = m.digest(msg)
  local hex = m.hex(msg)
  local rebuilt = ""
  for _, b in ipairs(raw) do
    rebuilt = rebuilt .. string.format("%02x", b)
  end
  expect(rebuilt).to_be(hex)
end)

test("properties/deterministic", function()
  local h1 = m.hex("determinism test")
  local h2 = m.hex("determinism test")
  expect(h2).to_be(h1)
end)

test("properties/one_bit_difference_changes_output", function()
  local h1 = m.hex("a")
  local h2 = m.hex("b")
  expect(h2).is_not.to_be(h1)
end)

os.exit(Harness.run_main(suite), true)
