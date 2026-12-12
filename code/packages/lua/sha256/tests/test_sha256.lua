-- Tests for sha256
--
-- Validates the pure-Lua SHA-256 implementation against NIST FIPS 180-4
-- test vectors, boundary conditions, and the streaming hasher API.

package.path = table.concat({
  "../src/?.lua",
  "../src/?/init.lua",
  "../../test_bootstrap/src/?.lua",
  "../../test_bootstrap/src/?/init.lua",
  package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, expect = tb.Harness, tb.Verdict, tb.Expect.expect

local m = require("coding_adventures.sha256")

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

-- ---------------------------------------------------------------------------
-- Meta / version
-- ---------------------------------------------------------------------------

test("meta/has_version", function()
  expect(m.VERSION).is_not.to_be_nil()
  expect(m.VERSION).to_be("0.1.0")
end)

test("meta/exposes_sha256_function", function()
  expect(type(m.sha256)).to_be("function")
end)

test("meta/exposes_sha256_hex_function", function()
  expect(type(m.sha256_hex)).to_be("function")
end)

test("meta/exposes_new_for_streaming", function()
  expect(type(m.new)).to_be("function")
end)

-- ---------------------------------------------------------------------------
-- NIST FIPS 180-4 test vectors
-- ---------------------------------------------------------------------------

test("vectors/empty_string", function()
  expect(m.sha256_hex("")).to_be(
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
  )
end)

test("vectors/abc_fips_b1", function()
  expect(m.sha256_hex("abc")).to_be(
    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
  )
end)

test("vectors/448_bit_vector", function()
  expect(m.sha256_hex("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")).to_be(
    "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
  )
end)

test("vectors/hello", function()
  expect(m.sha256_hex("hello")).to_be(
    "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
  )
end)

test("vectors/single_a", function()
  expect(m.sha256_hex("a")).to_be(
    "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
  )
end)

test("vectors/pangram", function()
  expect(m.sha256_hex("The quick brown fox jumps over the lazy dog")).to_be(
    "d7a8fbb307d7809469ca9abcb0082e4f8d5651e46d3cdb762d02d0bf37c9e592"
  )
end)

-- ---------------------------------------------------------------------------
-- Edge cases: block boundaries
-- ---------------------------------------------------------------------------

test("boundaries/55_bytes_fits_one_block", function()
  local s = string.rep("a", 55)
  local h = m.sha256_hex(s)
  expect(#h).to_be(64)
  expect(h).to_be("9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318")
end)

test("boundaries/56_bytes_overflows_second_block", function()
  local s = string.rep("a", 56)
  local h = m.sha256_hex(s)
  expect(#h).to_be(64)
  expect(h).to_be("b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a")
end)

test("boundaries/64_bytes_exact_one_block", function()
  local s = string.rep("a", 64)
  local h = m.sha256_hex(s)
  expect(#h).to_be(64)
  expect(h).to_be("ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb")
end)

test("boundaries/longer_than_one_block", function()
  local s = string.rep("a", 100)
  local h = m.sha256_hex(s)
  expect(#h).to_be(64)
end)

-- ---------------------------------------------------------------------------
-- Raw digest (byte array)
-- ---------------------------------------------------------------------------

test("digest/returns_32_integers", function()
  local raw = m.sha256("abc")
  expect(#raw).to_be(32)
end)

test("digest/all_bytes_in_range", function()
  local raw = m.sha256("test")
  for _, b in ipairs(raw) do
    expect(b >= 0 and b <= 255).to_be(true)
  end
end)

test("digest/first_bytes_of_abc", function()
  local raw = m.sha256("abc")
  expect(raw[1]).to_be(0xba)
  expect(raw[2]).to_be(0x78)
  expect(raw[3]).to_be(0x16)
  expect(raw[4]).to_be(0xbf)
end)

-- ---------------------------------------------------------------------------
-- Consistency, determinism, format, avalanche, error handling
-- ---------------------------------------------------------------------------

test("properties/sha256_hex_and_sha256_consistent", function()
  local msg = "consistency test"
  local raw = m.sha256(msg)
  local hex = m.sha256_hex(msg)
  local rebuilt = ""
  for _, b in ipairs(raw) do
    rebuilt = rebuilt .. string.format("%02x", b)
  end
  expect(rebuilt).to_be(hex)
end)

test("properties/deterministic", function()
  local h1 = m.sha256_hex("determinism")
  local h2 = m.sha256_hex("determinism")
  expect(h2).to_be(h1)
end)

test("properties/hex_output_64_lowercase_hex", function()
  for _, s in ipairs({
    "", "a", "abc", string.rep("x", 55),
    string.rep("x", 56), string.rep("x", 64), string.rep("x", 100),
  }) do
    local h = m.sha256_hex(s)
    expect(#h).to_be(64)
    expect(h:match("^[0-9a-f]+$")).to_be_truthy()
  end
end)

test("properties/one_char_difference_changes_hash", function()
  local h1 = m.sha256_hex("a")
  local h2 = m.sha256_hex("b")
  expect(h2).is_not.to_be(h1)
end)

test("errors/non_string_to_sha256", function()
  expect(function() m.sha256(42) end).to_throw()
end)

test("errors/non_string_to_sha256_hex", function()
  expect(function() m.sha256_hex(nil) end).to_throw()
end)

-- ---------------------------------------------------------------------------
-- Streaming hasher
-- ---------------------------------------------------------------------------

test("streaming/single_update_equals_one_shot", function()
  local h = m.new()
  h:update("abc")
  expect(h:hex_digest()).to_be(m.sha256_hex("abc"))
end)

test("streaming/split_at_byte_boundary", function()
  local h = m.new()
  h:update("ab")
  h:update("c")
  expect(h:hex_digest()).to_be("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
end)

test("streaming/split_at_block_boundary", function()
  local full = string.rep("a", 128)
  local h = m.new()
  h:update(string.rep("a", 64))
  h:update(string.rep("a", 64))
  expect(h:hex_digest()).to_be(m.sha256_hex(full))
end)

test("streaming/many_tiny_updates", function()
  local msg = "abcdefghijklmnopqrstuvwxyz"
  local h = m.new()
  for i = 1, #msg do
    h:update(msg:sub(i, i))
  end
  expect(h:hex_digest()).to_be(m.sha256_hex(msg))
end)

test("streaming/digest_is_non_destructive", function()
  local h = m.new()
  h:update("abc")
  local d1 = h:hex_digest()
  local d2 = h:hex_digest()
  expect(d2).to_be(d1)
end)

test("streaming/can_continue_after_digest", function()
  local h = m.new()
  h:update("abc")
  local _ = h:hex_digest()
  h:update("def")
  expect(h:hex_digest()).to_be(m.sha256_hex("abcdef"))
end)

test("streaming/empty_matches_empty_one_shot", function()
  local h = m.new()
  expect(h:hex_digest()).to_be(m.sha256_hex(""))
end)

test("streaming/copy_is_independent", function()
  local original = m.new()
  original:update("abc")
  local copied = original:copy()
  copied:update("def")

  expect(original:hex_digest()).to_be(m.sha256_hex("abc"))
  expect(copied:hex_digest()).to_be(m.sha256_hex("abcdef"))
end)

test("streaming/digest_returns_32_bytes", function()
  local h = m.new()
  h:update("test")
  local raw = h:digest()
  expect(#raw).to_be(32)
end)

test("streaming/update_is_chainable", function()
  local h = m.new()
  local ret = h:update("abc")
  expect(ret).to_be(h)
end)

test("streaming/large_input_matches_one_shot", function()
  local data = string.rep("X", 1000)
  local h = m.new()
  for _ = 1, 10 do
    h:update(string.rep("X", 100))
  end
  expect(h:hex_digest()).to_be(m.sha256_hex(data))
end)

os.exit(Harness.run_main(suite), true)
