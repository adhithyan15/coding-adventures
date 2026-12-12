-- Tests for md5
--
-- Validates the pure-Lua MD5 implementation against well-known test vectors
-- from RFC 1321 and other trusted sources.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local m = require("coding_adventures.md5")
local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

local suite = Harness.Suite.new()

local function test(id, fn)
    suite:add(id, function(ctx)
        fn(ctx)
        return Verdict.pass()
    end)
end

-- -----------------------------------------------------------------------
-- Meta / version
-- -----------------------------------------------------------------------

test("module/has-version", function()
    expect(m.VERSION).to_be_defined()
    expect(m.VERSION).to_be("0.1.0")
end)

test("module/exposes-hex-function", function()
    expect(type(m.hex)).to_be("function")
end)

test("module/exposes-digest-function", function()
    expect(type(m.digest)).to_be("function")
end)

-- -----------------------------------------------------------------------
-- RFC 1321 test vectors (Section A.5)
-- -----------------------------------------------------------------------

test("rfc1321/empty-string", function()
    expect(m.hex("")).to_be("d41d8cd98f00b204e9800998ecf8427e")
end)

test("rfc1321/a", function()
    expect(m.hex("a")).to_be("0cc175b9c0f1b6a831c399e269772661")
end)

test("rfc1321/abc", function()
    expect(m.hex("abc")).to_be("900150983cd24fb0d6963f7d28e17f72")
end)

test("rfc1321/message-digest", function()
    expect(m.hex("message digest")).to_be("f96b697d7cb7938d525a2f31aaf161d0")
end)

test("rfc1321/hello", function()
    expect(m.hex("hello")).to_be("5d41402abc4b2a76b9719d911017c592")
end)

test("rfc1321/lowercase-alphabet", function()
    expect(m.hex("abcdefghijklmnopqrstuvwxyz")).to_be("c3fcd3d76192e4007dfb496cca67e13b")
end)

test("rfc1321/alphanumeric", function()
    expect(m.hex("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789")).to_be("d174ab98d277d9f5a5611c2c9f419d9f")
end)

test("rfc1321/quick-brown-fox", function()
    expect(m.hex("The quick brown fox jumps over the lazy dog")).to_be("9e107d9d372bb6826bd81d3542a419d6")
end)

test("rfc1321/quick-brown-fox-with-dot", function()
    expect(m.hex("The quick brown fox jumps over the lazy dog.")).to_be("e4d909c290d0fb1ca068ffaddf22cbd0")
end)

-- -----------------------------------------------------------------------
-- digest() function — raw byte array output
-- -----------------------------------------------------------------------

test("digest/returns-16-integers", function()
    local raw = m.digest("hello")
    expect(#raw).to_be(16)
end)

test("digest/bytes-in-0-255-range", function()
    local raw = m.digest("abc")
    for _, b in ipairs(raw) do
        expect(b >= 0 and b <= 255).to_be(true)
    end
end)

test("digest/empty-string-first-4-bytes", function()
    local raw = m.digest("")
    expect(raw[1]).to_be(0xd4)
    expect(raw[2]).to_be(0x1d)
    expect(raw[3]).to_be(0x8c)
    expect(raw[4]).to_be(0xd9)
end)

-- -----------------------------------------------------------------------
-- Long message (crosses multiple 512-bit blocks)
-- -----------------------------------------------------------------------

test("blocks/handles-message-longer-than-64-bytes", function()
    local s = string.rep("a", 80)
    expect(m.hex(s)).to_be("b15af9cdabbaea0516866a33d8fd0f98")
end)

-- -----------------------------------------------------------------------
-- Error handling
-- -----------------------------------------------------------------------

test("errors/hex-rejects-non-string", function()
    expect(function() m.hex(42) end).to_throw()
end)

test("errors/digest-rejects-non-string", function()
    expect(function() m.digest(nil) end).to_throw()
end)

-- -----------------------------------------------------------------------
-- Consistency: hex and digest agree
-- -----------------------------------------------------------------------

test("consistency/hex-and-digest-agree", function()
    local msg = "consistency check"
    local raw = m.digest(msg)
    local hex = m.hex(msg)
    local rebuilt = ""
    for _, b in ipairs(raw) do
        rebuilt = rebuilt .. string.format("%02x", b)
    end
    expect(rebuilt).to_be(hex)
end)

os.exit(Harness.run_main(suite), true)
