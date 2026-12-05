-- ============================================================================
-- Tests for the LZ77 compression implementation.
-- ============================================================================
--
-- Test vectors come from the CMP00 specification. Covers: literals,
-- backreferences, overlapping matches, edge cases, and round-trip invariants.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local lz77 = require("coding_adventures.lz77")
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

local function token_eq(t1, t2)
    return t1.offset == t2.offset
        and t1.length == t2.length
        and t1.next_char == t2.next_char
end

local function all_tokens(tokens, pred)
    for _, t in ipairs(tokens) do
        if not pred(t) then return false end
    end
    return true
end

local function str_to_bytes(s)
    return {s:byte(1, #s)}
end

local function rt(str)
    return lz77.decompress(lz77.compress(str))
end

-- ---- Version ----

test("module/has-version", function()
    expect(lz77.VERSION).to_be("0.1.0")
end)

-- ---- Specification Test Vectors ----

test("spec-vectors/empty-input-produces-no-tokens", function()
    local tokens = lz77.encode({})
    expect(#tokens).to_be(0)
    local result = lz77.decode({})
    expect(#result).to_be(0)
end)

test("spec-vectors/no-repetition-all-literals", function()
    local tokens = lz77.encode(str_to_bytes("ABCDE"))
    expect(#tokens).to_be(5)
    expect(all_tokens(tokens, function(t)
        return t.offset == 0 and t.length == 0
    end)).to_be(true)
end)

test("spec-vectors/all-identical-bytes-exploit-overlap", function()
    local tokens = lz77.encode(str_to_bytes("AAAAAAA"))
    expect(#tokens).to_be(2)
    expect(token_eq(tokens[1], lz77.token(0, 0, 65))).to_be(true)
    expect(tokens[2].offset).to_be(1)
    expect(tokens[2].length).to_be(5)
    expect(tokens[2].next_char).to_be(65)
    expect(lz77.decode_to_string(tokens)).to_be("AAAAAAA")
end)

test("spec-vectors/repeated-pair-uses-backreference", function()
    local tokens = lz77.encode(str_to_bytes("ABABABAB"))
    expect(#tokens).to_be(3)
    expect(token_eq(tokens[1], lz77.token(0, 0, 65))).to_be(true)
    expect(token_eq(tokens[2], lz77.token(0, 0, 66))).to_be(true)
    expect(tokens[3].offset).to_be(2)
    expect(tokens[3].length).to_be(5)
    expect(tokens[3].next_char).to_be(66)
    expect(lz77.decode_to_string(tokens)).to_be("ABABABAB")
end)

test("spec-vectors/aabcbbabc-min-match-3-all-literals", function()
    local tokens = lz77.encode(str_to_bytes("AABCBBABC"))
    expect(#tokens).to_be(9)
    expect(all_tokens(tokens, function(t)
        return t.offset == 0 and t.length == 0
    end)).to_be(true)
    expect(lz77.decode_to_string(tokens)).to_be("AABCBBABC")
end)

test("spec-vectors/aabcbbabc-min-match-2-round-trips", function()
    local tokens = lz77.encode(str_to_bytes("AABCBBABC"), 4096, 255, 2)
    expect(lz77.decode_to_string(tokens)).to_be("AABCBBABC")
end)

-- ---- Round-Trip Tests ----

test("round-trip/empty", function()
    expect(rt("")).to_be("")
end)

test("round-trip/single-byte", function()
    expect(rt("A")).to_be("A")
end)

test("round-trip/hello-world", function()
    expect(rt("hello world")).to_be("hello world")
end)

test("round-trip/the-quick-brown-fox", function()
    expect(rt("the quick brown fox")).to_be("the quick brown fox")
end)

test("round-trip/ababababab", function()
    expect(rt("ababababab")).to_be("ababababab")
end)

test("round-trip/aaaaaaaaaa", function()
    expect(rt("aaaaaaaaaa")).to_be("aaaaaaaaaa")
end)

test("round-trip/null-bytes", function()
    local s = "\0\0\0"
    expect(rt(s)).to_be(s)
end)

test("round-trip/all-spec-vectors", function()
    for _, s in ipairs({"", "ABCDE", "AAAAAAA", "ABABABAB", "AABCBBABC"}) do
        expect(rt(s)).to_be(s)
    end
end)

-- ---- Parameter Tests ----

test("parameters/offsets-never-exceed-window-size", function()
    local data = str_to_bytes("X" .. string.rep("Y", 5000) .. "X")
    local tokens = lz77.encode(data, 100)
    expect(all_tokens(tokens, function(t) return t.offset <= 100 end)).to_be(true)
end)

test("parameters/lengths-never-exceed-max-match", function()
    local data = str_to_bytes(string.rep("A", 1000))
    local tokens = lz77.encode(data, 4096, 50)
    expect(all_tokens(tokens, function(t) return t.length <= 50 end)).to_be(true)
end)

test("parameters/min-match-threshold-respected", function()
    local tokens = lz77.encode(str_to_bytes("AABAA"), 4096, 255, 2)
    expect(all_tokens(tokens, function(t)
        return t.length == 0 or t.length >= 2
    end)).to_be(true)
end)

-- ---- Edge Cases ----

test("edge-cases/single-byte-encodes-as-literal", function()
    local tokens = lz77.encode(str_to_bytes("X"))
    expect(#tokens).to_be(1)
    expect(token_eq(tokens[1], lz77.token(0, 0, 88))).to_be(true)
end)

test("edge-cases/exact-window-boundary-match", function()
    local data = str_to_bytes(string.rep("X", 11))
    local tokens = lz77.encode(data, 10)
    local found_match = false
    for _, t in ipairs(tokens) do
        if t.offset > 0 then found_match = true end
    end
    expect(found_match).to_be(true)
    expect(lz77.decode_to_string(tokens)).to_be(string.rep("X", 11))
end)

test("edge-cases/overlapping-match-decoded-byte-by-byte", function()
    local tokens = {
        lz77.token(0, 0, 65),
        lz77.token(0, 0, 66),
        lz77.token(2, 5, 90)
    }
    expect(lz77.decode_to_string(tokens)).to_be("ABABABAZ")
end)

test("edge-cases/binary-with-nulls", function()
    local s = "\0\0\0\255\255"
    expect(rt(s)).to_be(s)
end)

test("edge-cases/long-run-of-identical-bytes-compresses-well", function()
    local data = string.rep("A", 10000)
    local tokens = lz77.encode(str_to_bytes(data))
    expect(#tokens).to_be_less_than(50)
    expect(lz77.decode_to_string(tokens)).to_be(data)
end)

test("edge-cases/very-long-input", function()
    local data = string.rep("Hello, World! ", 100) .. string.rep("X", 500)
    expect(rt(data)).to_be(data)
end)

-- ---- Serialisation Tests ----

test("serialisation/format-is-4-plus-4n-bytes", function()
    local tokens = {lz77.token(0, 0, 65), lz77.token(2, 5, 66)}
    local serialised = lz77.serialise_tokens(tokens)
    expect(#serialised).to_be(4 + 2 * 4)
end)

test("serialisation/round-trip-is-no-op", function()
    local tokens = {
        lz77.token(0, 0, 65),
        lz77.token(1, 3, 66),
        lz77.token(2, 5, 67)
    }
    local serialised = lz77.serialise_tokens(tokens)
    local got = lz77.deserialise_tokens(serialised)
    expect(#got).to_be(#tokens)
    for i = 1, #tokens do
        expect(token_eq(tokens[i], got[i])).to_be(true)
    end
end)

test("serialisation/empty-compress-decompress", function()
    expect(lz77.decompress(lz77.compress(""))).to_be("")
end)

-- ---- Behaviour Tests ----

test("behaviour/incompressible-data-bounded-expansion", function()
    local chars = {}
    for i = 0, 255 do chars[#chars + 1] = string.char(i) end
    local data = table.concat(chars)
    local compressed = lz77.compress(data)
    expect(#compressed).to_be_less_than_or_equal(4 * #data + 10)
end)

test("behaviour/repetitive-data-compresses-significantly", function()
    local data = string.rep("ABC", 100)
    local compressed = lz77.compress(data)
    expect(#compressed).to_be_less_than(#data)
end)

test("behaviour/compression-is-deterministic", function()
    local data = "hello world test"
    expect(lz77.compress(data)).to_be(lz77.compress(data))
end)

os.exit(Harness.run_main(suite), true)
