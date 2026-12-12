-- Tests for wasm_leb128
--
-- Comprehensive test suite for LEB128 encoding/decoding, covering the
-- WebAssembly spec examples, edge cases, round-trips, and error conditions.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path
local m = require("coding_adventures.wasm_leb128")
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

-- Helper: compare two byte arrays for equality
local function bytes_equal(a, b)
    if #a ~= #b then return false end
    for i = 1, #a do
        if a[i] ~= b[i] then return false end
    end
    return true
end

-- -----------------------------------------------------------------------
-- Meta / version
-- -----------------------------------------------------------------------

test("wasm_leb128/has-version", function()
    expect(m.VERSION).is_not.to_be_nil()
    expect(m.VERSION).to_be("0.1.0")
end)

test("wasm_leb128/exposes-encode_unsigned", function()
    expect(type(m.encode_unsigned)).to_be("function")
end)

test("wasm_leb128/exposes-encode_signed", function()
    expect(type(m.encode_signed)).to_be("function")
end)

test("wasm_leb128/exposes-decode_unsigned", function()
    expect(type(m.decode_unsigned)).to_be("function")
end)

test("wasm_leb128/exposes-decode_signed", function()
    expect(type(m.decode_signed)).to_be("function")
end)

-- -----------------------------------------------------------------------
-- encode_unsigned — basic values
-- -----------------------------------------------------------------------

test("wasm_leb128/encode_unsigned/0", function()
    expect(bytes_equal({0x00}, m.encode_unsigned(0))).to_be(true)
end)

test("wasm_leb128/encode_unsigned/1", function()
    expect(bytes_equal({0x01}, m.encode_unsigned(1))).to_be(true)
end)

test("wasm_leb128/encode_unsigned/63", function()
    -- 63 = 0b0111111, fits in 7 bits, no continuation
    expect(bytes_equal({0x3F}, m.encode_unsigned(63))).to_be(true)
end)

test("wasm_leb128/encode_unsigned/127", function()
    -- 127 = 0b1111111, max single-byte unsigned
    expect(bytes_equal({0x7F}, m.encode_unsigned(127))).to_be(true)
end)

test("wasm_leb128/encode_unsigned/128", function()
    -- 128 requires 2 bytes
    expect(bytes_equal({0x80, 0x01}, m.encode_unsigned(128))).to_be(true)
end)

test("wasm_leb128/encode_unsigned/255", function()
    expect(bytes_equal({0xFF, 0x01}, m.encode_unsigned(255))).to_be(true)
end)

test("wasm_leb128/encode_unsigned/300", function()
    -- 300 = 0b100101100
    -- byte 1: 300 & 0x7F = 44 = 0x2C, set continuation -> 0xAC
    -- byte 2: 300 >> 7 = 2, no continuation -> 0x02
    expect(bytes_equal({0xAC, 0x02}, m.encode_unsigned(300))).to_be(true)
end)

test("wasm_leb128/encode_unsigned/624485", function()
    -- WebAssembly spec example
    expect(bytes_equal({0xE5, 0x8E, 0x26}, m.encode_unsigned(624485))).to_be(true)
end)

-- -----------------------------------------------------------------------
-- encode_signed — basic values
-- -----------------------------------------------------------------------

test("wasm_leb128/encode_signed/0", function()
    expect(bytes_equal({0x00}, m.encode_signed(0))).to_be(true)
end)

test("wasm_leb128/encode_signed/1", function()
    expect(bytes_equal({0x01}, m.encode_signed(1))).to_be(true)
end)

test("wasm_leb128/encode_signed/-1", function()
    -- -1 in signed LEB128 is a single byte with all 7 bits set
    expect(bytes_equal({0x7F}, m.encode_signed(-1))).to_be(true)
end)

test("wasm_leb128/encode_signed/-2", function()
    -- WebAssembly spec example
    expect(bytes_equal({0x7E}, m.encode_signed(-2))).to_be(true)
end)

test("wasm_leb128/encode_signed/63", function()
    -- 63 fits in 6 payload bits with sign bit 0 -> single byte
    expect(bytes_equal({0x3F}, m.encode_signed(63))).to_be(true)
end)

test("wasm_leb128/encode_signed/64", function()
    -- 64 = 0b1000000: bit 6 would be 0 but bit 7 is set -> needs two bytes
    expect(bytes_equal({0xC0, 0x00}, m.encode_signed(64))).to_be(true)
end)

test("wasm_leb128/encode_signed/-64", function()
    -- -64 in 7 bits: 0b1000000 = 64 in two's complement of 7 bits
    expect(bytes_equal({0x40}, m.encode_signed(-64))).to_be(true)
end)

test("wasm_leb128/encode_signed/-128", function()
    expect(bytes_equal({0x80, 0x7F}, m.encode_signed(-128))).to_be(true)
end)

test("wasm_leb128/encode_signed/-129", function()
    expect(bytes_equal({0xFF, 0x7E}, m.encode_signed(-129))).to_be(true)
end)

-- -----------------------------------------------------------------------
-- decode_unsigned — basic values
-- -----------------------------------------------------------------------

test("wasm_leb128/decode_unsigned/0", function()
    local v, c = m.decode_unsigned({0x00})
    expect(v).to_be(0)
    expect(c).to_be(1)
end)

test("wasm_leb128/decode_unsigned/127", function()
    local v, c = m.decode_unsigned({0x7F})
    expect(v).to_be(127)
    expect(c).to_be(1)
end)

test("wasm_leb128/decode_unsigned/128", function()
    local v, c = m.decode_unsigned({0x80, 0x01})
    expect(v).to_be(128)
    expect(c).to_be(2)
end)

test("wasm_leb128/decode_unsigned/624485", function()
    local v, c = m.decode_unsigned({0xE5, 0x8E, 0x26})
    expect(v).to_be(624485)
    expect(c).to_be(3)
end)

-- -----------------------------------------------------------------------
-- decode_signed — basic values
-- -----------------------------------------------------------------------

test("wasm_leb128/decode_signed/0", function()
    local v, c = m.decode_signed({0x00})
    expect(v).to_be(0)
    expect(c).to_be(1)
end)

test("wasm_leb128/decode_signed/-1", function()
    local v, c = m.decode_signed({0x7F})
    expect(v).to_be(-1)
    expect(c).to_be(1)
end)

test("wasm_leb128/decode_signed/-2", function()
    local v, c = m.decode_signed({0x7E})
    expect(v).to_be(-2)
    expect(c).to_be(1)
end)

test("wasm_leb128/decode_signed/63", function()
    local v, c = m.decode_signed({0x3F})
    expect(v).to_be(63)
    expect(c).to_be(1)
end)

test("wasm_leb128/decode_signed/-64", function()
    local v, c = m.decode_signed({0x40})
    expect(v).to_be(-64)
    expect(c).to_be(1)
end)

test("wasm_leb128/decode_signed/-128", function()
    local v, c = m.decode_signed({0x80, 0x7F})
    expect(v).to_be(-128)
    expect(c).to_be(2)
end)

-- -----------------------------------------------------------------------
-- Offset parameter (1-based)
-- -----------------------------------------------------------------------

test("wasm_leb128/decode_unsigned-with-offset-2", function()
    -- {0x00, 0xE5, 0x8E, 0x26}: start at index 2
    local v, c = m.decode_unsigned({0x00, 0xE5, 0x8E, 0x26}, 2)
    expect(v).to_be(624485)
    expect(c).to_be(3)
end)

test("wasm_leb128/decode_signed-with-offset-3", function()
    -- {0x01, 0x02, 0x7E}: decode signed from index 3
    local v, c = m.decode_signed({0x01, 0x02, 0x7E}, 3)
    expect(v).to_be(-2)
    expect(c).to_be(1)
end)

-- -----------------------------------------------------------------------
-- Round-trip tests
-- -----------------------------------------------------------------------

test("wasm_leb128/unsigned-round-trips", function()
    local values = {0, 1, 63, 64, 127, 128, 255, 300, 624485, 65535, 1000000}
    for _, v in ipairs(values) do
        local encoded = m.encode_unsigned(v)
        local decoded, _ = m.decode_unsigned(encoded)
        expect(decoded).to_be(v)
    end
end)

test("wasm_leb128/signed-round-trips", function()
    local values = {0, 1, 63, 64, 127, -1, -2, -64, -128, -129, -256, -1000}
    for _, v in ipairs(values) do
        local encoded = m.encode_signed(v)
        local decoded, _ = m.decode_signed(encoded)
        expect(decoded).to_be(v)
    end
end)

-- -----------------------------------------------------------------------
-- Error cases
-- -----------------------------------------------------------------------

test("wasm_leb128/encode_unsigned-errors-on-negative", function()
    expect(function() m.encode_unsigned(-1) end).to_throw()
end)

test("wasm_leb128/encode_unsigned-errors-on-non-number", function()
    expect(function() m.encode_unsigned("hello") end).to_throw()
end)

test("wasm_leb128/decode_unsigned-errors-on-unterminated", function()
    -- All bytes have the continuation bit set — never terminates
    expect(function() m.decode_unsigned({0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80}) end).to_throw()
end)

test("wasm_leb128/decode_unsigned-errors-on-empty", function()
    expect(function() m.decode_unsigned({}) end).to_throw()
end)

test("wasm_leb128/decode_signed-errors-on-unterminated", function()
    expect(function() m.decode_signed({0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80}) end).to_throw()
end)

os.exit(Harness.run_main(suite), true)
