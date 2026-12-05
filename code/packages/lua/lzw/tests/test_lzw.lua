-- ============================================================================
-- Tests for the LZW compression implementation.
-- ============================================================================
--
-- Test vectors come from the CMP03 specification. Covers: spec vectors,
-- encode properties, decode correctness, round-trip invariants, wire format,
-- and compression effectiveness.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local lzw = require("coding_adventures.lzw")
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

local function rt(str)
    return lzw.decompress(lzw.compress(str))
end

-- ── Version ──────────────────────────────────────────────────────────────────

test("module/has-version", function()
    expect(lzw.VERSION).to_be("0.1.0")
end)

test("module/exposes-constants", function()
    expect(lzw.CLEAR_CODE).to_be(256)
    expect(lzw.STOP_CODE).to_be(257)
    expect(lzw.INITIAL_NEXT_CODE).to_be(258)
    expect(lzw.INITIAL_CODE_SIZE).to_be(9)
    expect(lzw.MAX_CODE_SIZE).to_be(16)
end)

-- ── Round-trip spec vectors ───────────────────────────────────────────────────

test("spec-vectors/empty-string", function()
    expect(rt("")).to_be("")
end)

test("spec-vectors/single-byte-a", function()
    expect(rt("A")).to_be("A")
end)

test("spec-vectors/ab", function()
    expect(rt("AB")).to_be("AB")
end)

test("spec-vectors/ababab", function()
    expect(rt("ABABAB")).to_be("ABABAB")
end)

test("spec-vectors/aaaaaaa-tricky-token", function()
    expect(rt("AAAAAAA")).to_be("AAAAAAA")
end)

test("spec-vectors/all-256-bytes", function()
    local chars = {}
    for i = 0, 255 do chars[i + 1] = string.char(i) end
    local data = table.concat(chars)
    expect(rt(data)).to_be(data)
end)

test("spec-vectors/repetitive-data-compresses", function()
    local data = string.rep("ABC", 1000)
    local compressed = lzw.compress(data)
    expect(#compressed).to_be_less_than(#data)
end)

-- ── Round-trip extra coverage ─────────────────────────────────────────────────

test("round-trip/no-repetition-abcde", function()
    expect(rt("ABCDE")).to_be("ABCDE")
end)

test("round-trip/aabcbbabc", function()
    expect(rt("AABCBBABC")).to_be("AABCBBABC")
end)

test("round-trip/hello-world", function()
    expect(rt("hello world")).to_be("hello world")
end)

test("round-trip/abc-repeated-100", function()
    local data = string.rep("ABC", 100)
    expect(rt(data)).to_be(data)
end)

test("round-trip/null-bytes", function()
    local s = "\0\0\0\255\255"
    expect(rt(s)).to_be(s)
end)

test("round-trip/repeated-pattern-0-1-2", function()
    local chars = {}
    for i = 0, 299 do chars[i + 1] = string.char(i % 3) end
    local data = table.concat(chars)
    expect(rt(data)).to_be(data)
end)

test("round-trip/long-abcdef-repeated-500", function()
    local data = string.rep("ABCDEF", 500)
    expect(rt(data)).to_be(data)
end)

test("round-trip/all-same-byte-compresses-significantly", function()
    local data = string.rep("\66", 10000)
    local compressed = lzw.compress(data)
    expect(#compressed).to_be_less_than(#data)
    expect(lzw.decompress(compressed)).to_be(data)
end)

test("round-trip/binary-data-all-byte-values", function()
    local chars = {}
    for i = 0, 255 do chars[i + 1] = string.char(i) end
    for i = 255, 0, -1 do chars[#chars + 1] = string.char(i) end
    local data = table.concat(chars)
    expect(rt(data)).to_be(data)
end)

test("round-trip/long-uniform-run-of-zero-bytes", function()
    local data = string.rep("\0", 5000)
    expect(rt(data)).to_be(data)
end)

-- ── Wire format ───────────────────────────────────────────────────────────────

test("wire-format/stores-original-length-big-endian", function()
    local compressed = lzw.compress("hello")
    local b1, b2, b3, b4 = compressed:byte(1, 4)
    local orig_len = b1 * 16777216 + b2 * 65536 + b3 * 256 + b4
    expect(orig_len).to_be(5)
end)

test("wire-format/compress-empty-header-only", function()
    local c = lzw.compress("")
    expect(#c).to_be_greater_than_or_equal(4)
    local b1, b2, b3, b4 = c:byte(1, 4)
    local orig_len = b1 * 16777216 + b2 * 65536 + b3 * 256 + b4
    expect(orig_len).to_be(0)
end)

test("wire-format/compress-is-deterministic", function()
    local data = "hello world test"
    expect(lzw.compress(data)).to_be(lzw.compress(data))
end)

test("wire-format/starts-with-big-endian-length-header", function()
    local data = string.rep("X", 300)
    local c    = lzw.compress(data)
    expect(c:byte(1)).to_be(0)
    expect(c:byte(2)).to_be(0)
    expect(c:byte(3)).to_be(1)
    expect(c:byte(4)).to_be(0x2C)
end)

test("wire-format/decompress-truncated-data-does-not-crash", function()
    local result = lzw.decompress("abc")
    expect(type(result)).to_be("string")
end)

test("wire-format/decompress-empty-string-does-not-crash", function()
    local result = lzw.decompress("")
    expect(type(result)).to_be("string")
end)

test("wire-format/decompress-garbage-does-not-crash", function()
    local junk = string.char(0, 0, 3, 231) ..
                 string.char(0xFF, 0xFE, 0xAB, 0xCD, 0x12, 0x34)
    local result = lzw.decompress(junk)
    expect(type(result)).to_be("string")
end)

-- ── Compression effectiveness ─────────────────────────────────────────────────

test("compression-effectiveness/repetitive-abc-1000", function()
    local data = string.rep("ABC", 1000)
    expect(#lzw.compress(data)).to_be_less_than(#data)
end)

test("compression-effectiveness/repetitive-single-char", function()
    local data = string.rep("Z", 5000)
    expect(#lzw.compress(data)).to_be_less_than(#data)
end)

test("compression-effectiveness/preserves-all-256-distinct-bytes-twice", function()
    local chars = {}
    for i = 0, 255 do chars[#chars + 1] = string.char(i) end
    for i = 0, 255 do chars[#chars + 1] = string.char(i) end
    local data = table.concat(chars)
    expect(rt(data)).to_be(data)
end)

os.exit(Harness.run_main(suite), true)
