-- Tests for sha1
--
-- Validates the pure-Lua SHA-1 implementation against NIST FIPS 180-4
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

local m = require("coding_adventures.sha1")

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

test("meta/exposes_hex_function", function()
  expect(type(m.hex)).to_be("function")
end)

test("meta/exposes_digest_function", function()
  expect(type(m.digest)).to_be("function")
end)

-- ---------------------------------------------------------------------------
-- NIST / well-known test vectors
-- ---------------------------------------------------------------------------

test("vectors/empty_string", function()
  expect(m.hex("")).to_be("da39a3ee5e6b4b0d3255bfef95601890afd80709")
end)

test("vectors/abc", function()
  expect(m.hex("abc")).to_be("a9993e364706816aba3e25717850c26c9cd0d89d")
end)

test("vectors/hello", function()
  expect(m.hex("hello")).to_be("aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d")
end)

test("vectors/pangram_dog", function()
  expect(m.hex("The quick brown fox jumps over the lazy dog")).to_be(
    "2fd4e1c67a2d28fced849ee1bb76e7391b93eb12"
  )
end)

test("vectors/pangram_cog", function()
  -- "cog" instead of "dog" — one-bit difference ripples through the whole hash
  expect(m.hex("The quick brown fox jumps over the lazy cog")).to_be(
    "de9f2c7fd25e1b3afad3e85a0bd17d9b100db4b3"
  )
end)

test("vectors/sha1_test_length", function()
  local h = m.hex("SHA1 test")
  expect(#h).to_be(40)
end)

test("vectors/fips_b1", function()
  -- NIST FIPS 180-4 example B.1
  expect(m.hex("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")).to_be(
    "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
  )
end)

test("vectors/single_a", function()
  expect(m.hex("a")).to_be("86f7e437faa5a7fce15d1ddcb9eaeaea377667b8")
end)

-- ---------------------------------------------------------------------------
-- digest() function — raw byte array
-- ---------------------------------------------------------------------------

test("digest/returns_20_integers", function()
  local raw = m.digest("hello")
  expect(#raw).to_be(20)
end)

test("digest/bytes_in_0_to_255", function()
  local raw = m.digest("abc")
  for _, b in ipairs(raw) do
    expect(b >= 0 and b <= 255).to_be(true)
  end
end)

test("digest/empty_string_first_5_bytes", function()
  -- da39a3ee...
  local raw = m.digest("")
  expect(raw[1]).to_be(0xda)
  expect(raw[2]).to_be(0x39)
  expect(raw[3]).to_be(0xa3)
  expect(raw[4]).to_be(0xee)
  expect(raw[5]).to_be(0x5e)
end)

-- ---------------------------------------------------------------------------
-- Multi-block message (> 64 bytes)
-- ---------------------------------------------------------------------------

test("multi_block/message_longer_than_64_bytes", function()
  local s = string.rep("a", 72)
  expect(m.hex(s)).to_be("227c150957bf386497eb4f8eeabbaf9fe5ff5b96")
end)

-- ---------------------------------------------------------------------------
-- Error handling
-- ---------------------------------------------------------------------------

test("errors/non_string_to_hex", function()
  expect(function() m.hex(42) end).to_throw()
end)

test("errors/non_string_to_digest", function()
  expect(function() m.digest(nil) end).to_throw()
end)

-- ---------------------------------------------------------------------------
-- Consistency: hex and digest agree
-- ---------------------------------------------------------------------------

test("consistency/hex_and_digest_agree", function()
  local msg = "sha1 consistency test"
  local raw = m.digest(msg)
  local hex = m.hex(msg)
  local rebuilt = ""
  for _, b in ipairs(raw) do
    rebuilt = rebuilt .. string.format("%02x", b)
  end
  expect(rebuilt).to_be(hex)
end)

os.exit(Harness.run_main(suite), true)
