-- ============================================================================
-- Tests for the LZSS compression implementation.
-- ============================================================================
--
-- Test vectors come from the CMP02 specification. Covers: spec vectors,
-- encode properties, decode correctness, round-trip invariants, wire format,
-- and compression effectiveness.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local lzss = require("coding_adventures.lzss")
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

local function is_literal(tok, byte)
    return tok.kind == "literal" and tok.byte == byte
end

local function is_match(tok, offset, length)
    return tok.kind == "match" and tok.offset == offset and tok.length == length
end

local function all(tokens, pred)
    for _, t in ipairs(tokens) do
        if not pred(t) then return false end
    end
    return true
end

local function rt(str)
    return lzss.decompress(lzss.compress(str))
end

-- ── Version ──────────────────────────────────────────────────────────────────

test("module/has-version", function()
    expect(lzss.VERSION).to_be("0.1.0")
end)

-- ── Spec vectors ─────────────────────────────────────────────────────────────

test("spec-vectors/encode-empty", function()
    local tokens = lzss.encode({})
    expect(#tokens).to_be(0)
end)

test("spec-vectors/encode-single-byte", function()
    local tokens = lzss.encode({65})
    expect(#tokens).to_be(1)
    expect(is_literal(tokens[1], 65)).to_be(true)
end)

test("spec-vectors/encode-no-repetition-all-literals", function()
    local tokens = lzss.encode_string("ABCDE")
    expect(#tokens).to_be(5)
    expect(all(tokens, function(t) return t.kind == "literal" end)).to_be(true)
end)

test("spec-vectors/encode-aabcbbabc", function()
    local tokens = lzss.encode_string("AABCBBABC")
    expect(#tokens).to_be(7)
    expect(is_match(tokens[7], 5, 3)).to_be(true)
end)

test("spec-vectors/encode-ababab", function()
    local tokens = lzss.encode_string("ABABAB")
    expect(#tokens).to_be(3)
    expect(is_literal(tokens[1], 65)).to_be(true)
    expect(is_literal(tokens[2], 66)).to_be(true)
    expect(is_match(tokens[3], 2, 4)).to_be(true)
end)

test("spec-vectors/encode-aaaaaaa", function()
    local tokens = lzss.encode_string("AAAAAAA")
    expect(#tokens).to_be(2)
    expect(is_literal(tokens[1], 65)).to_be(true)
    expect(is_match(tokens[2], 1, 6)).to_be(true)
end)

-- ── Encode properties ─────────────────────────────────────────────────────────

test("encode-properties/match-offset-ge-1", function()
    local tokens = lzss.encode_string("ABABABAB")
    expect(all(tokens, function(t)
        return t.kind ~= "match" or t.offset >= 1
    end)).to_be(true)
end)

test("encode-properties/match-length-ge-min-match", function()
    local tokens = lzss.encode_string("ABABABABABAB")
    expect(all(tokens, function(t)
        return t.kind ~= "match" or t.length >= 3
    end)).to_be(true)
end)

test("encode-properties/large-min-match-forces-all-literals", function()
    local tokens = lzss.encode_string("ABABAB", 4096, 255, 100)
    expect(all(tokens, function(t) return t.kind == "literal" end)).to_be(true)
end)

-- ── Decode ────────────────────────────────────────────────────────────────────

test("decode/empty", function()
    expect(lzss.decode_to_string({}, 0)).to_be("")
end)

test("decode/single-literal", function()
    expect(lzss.decode_to_string({lzss.literal(65)}, 1)).to_be("A")
end)

test("decode/overlapping-match-aaaaaaa", function()
    local tokens = {lzss.literal(65), lzss.match(1, 6)}
    expect(lzss.decode_to_string(tokens, 7)).to_be("AAAAAAA")
end)

test("decode/ababab", function()
    local tokens = {lzss.literal(65), lzss.literal(66), lzss.match(2, 4)}
    expect(lzss.decode_to_string(tokens, 6)).to_be("ABABAB")
end)

-- ── Round-trip ────────────────────────────────────────────────────────────────

test("round-trip/empty", function()
    expect(rt("")).to_be("")
end)

test("round-trip/single-byte", function()
    expect(rt("A")).to_be("A")
end)

test("round-trip/no-repetition-abcde", function()
    expect(rt("ABCDE")).to_be("ABCDE")
end)

test("round-trip/all-identical-aaaaaaa", function()
    expect(rt("AAAAAAA")).to_be("AAAAAAA")
end)

test("round-trip/ababab", function()
    expect(rt("ABABAB")).to_be("ABABAB")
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

test("round-trip/full-byte-range", function()
    local chars = {}
    for i = 0, 255 do chars[i + 1] = string.char(i) end
    local data = table.concat(chars)
    expect(rt(data)).to_be(data)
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

-- ── Wire format ───────────────────────────────────────────────────────────────

test("wire-format/stores-original-length-in-first-4-bytes", function()
    local compressed = lzss.compress("hello")
    local b1, b2, b3, b4 = compressed:byte(1, 4)
    local orig_len = b1 * 16777216 + b2 * 65536 + b3 * 256 + b4
    expect(orig_len).to_be(5)
end)

test("wire-format/compress-empty-8-byte-header", function()
    local c = lzss.compress("")
    expect(#c).to_be(8)
    local b1, b2, b3, b4 = c:byte(1, 4)
    local orig_len = b1 * 16777216 + b2 * 65536 + b3 * 256 + b4
    expect(orig_len).to_be(0)
    local n1, n2, n3, n4 = c:byte(5, 8)
    local block_count = n1 * 16777216 + n2 * 65536 + n3 * 256 + n4
    expect(block_count).to_be(0)
end)

test("wire-format/compress-is-deterministic", function()
    local data = "hello world test"
    expect(lzss.compress(data)).to_be(lzss.compress(data))
end)

test("wire-format/crafted-large-block-count-is-safe", function()
    local header =
        string.char(0, 0, 0, 4) ..
        string.char(0x40, 0, 0, 0) ..
        string.char(0, 65, 66, 67, 68)
    local result = lzss.decompress(header)
    expect(type(result)).to_be("string")
end)

-- ── Compression effectiveness ─────────────────────────────────────────────────

test("compression-effectiveness/repetitive-data-compresses", function()
    local data = string.rep("ABC", 1000)
    expect(#lzss.compress(data)).to_be_less_than(#data)
end)

test("compression-effectiveness/all-same-byte-compresses-significantly", function()
    local data = string.rep("\66", 10000)
    local compressed = lzss.compress(data)
    expect(#compressed).to_be_less_than(#data)
    expect(lzss.decompress(compressed)).to_be(data)
end)

os.exit(Harness.run_main(suite), true)
