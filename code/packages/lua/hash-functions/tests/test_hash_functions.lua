package.path = table.concat({
    "../src/?.lua",
    "../src/?/init.lua",
    "../../test_bootstrap/src/?.lua",
    "../../test_bootstrap/src/?/init.lua",
    package.path,
}, ";")

local hashes = require("coding_adventures.hash_functions")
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

test("fnv1a-32/vectors-and-arbitrary-bytes", function()
    expect(hashes.fnv1a_32("")).to_be(2166136261)
    expect(hashes.fnv1a_32("a")).to_be(3826002220)
    expect(hashes.fnv1a_32("abc")).to_be(440920331)
    expect(hashes.fnv1a_32("hello")).to_be(1335831723)
    expect(hashes.fnv1a_32("foobar")).to_be(3214735720)

    local all_bytes = {}
    for byte = 0, 255 do
        all_bytes[#all_bytes + 1] = string.char(byte)
    end
    local payload = table.concat(all_bytes)
    expect(hashes.fnv1a_32(payload)).to_be(hashes.fnv1a_32(payload))
    expect(hashes.fnv1a_32("a\0b")).is_not.to_be(hashes.fnv1a_32("ab"))
end)

test("fnv1a-64/exact-words", function()
    expect(hashes.uint64_hex(hashes.fnv1a_64(""))).to_be("cbf29ce484222325")
    expect(hashes.uint64_hex(hashes.fnv1a_64("a"))).to_be("af63dc4c8601ec8c")
    expect(hashes.uint64_hex(hashes.fnv1a_64("abc"))).to_be("e71fa2190541574b")
    expect(hashes.uint64_hex(hashes.fnv1a_64("hello"))).to_be("a430d84680aabd0b")
end)

test("djb2/vectors-and-64-bit-wrapping", function()
    expect(hashes.djb2("")).to_be(5381)
    expect(hashes.djb2("a")).to_be(177670)
    expect(hashes.djb2("abc")).to_be(193485963)
    expect(hashes.djb2("hello")).to_be(210714636441)
    expect(hashes.uint64_hex(hashes.djb2(string.rep("a", 1000)))).to_be("cb2c236ad13cc66d")
end)

test("polynomial-rolling/hashes-without-overflow", function()
    expect(hashes.polynomial_rolling("")).to_be(0)
    expect(hashes.polynomial_rolling("a")).to_be(97)
    expect(hashes.polynomial_rolling("ab")).to_be(3105)
    expect(hashes.polynomial_rolling("abc")).to_be(96354)
    expect(hashes.polynomial_rolling("hello", 31)).is_not.to_be(
        hashes.polynomial_rolling("hello", 37)
    )
    expect(hashes.polynomial_rolling("hello world", 31, 100) < 100).to_be(true)

    local long = string.rep("hash me", 500)
    local default_modulus = (1 << 61) - 1
    expect(hashes.polynomial_rolling(long) < default_modulus).to_be(true)
    expect(function()
        hashes.polynomial_rolling("x", 31, 0)
    end).to_throw("modulus must be positive")
end)

test("murmur3-32/vectors-and-tail-paths", function()
    expect(hashes.murmur3_32("", 0)).to_be(0)
    expect(hashes.murmur3_32("", 1)).to_be(0x514e28b7)
    expect(hashes.murmur3_32("a", 0)).to_be(0x3c2569b2)
    expect(hashes.murmur3_32("abc", 0)).to_be(0xb3dd93fa)
    expect(hashes.murmur3_32("abcd")).is_not.to_be(hashes.murmur3_32("abce"))
    expect(hashes.murmur3_32("abcde") >= 0).to_be(true)
    expect(hashes.murmur3_32("abcdef") >= 0).to_be(true)
    expect(hashes.murmur3_32("abcdefg") >= 0).to_be(true)
    expect(hashes.murmur3_32("hello", 0)).is_not.to_be(hashes.murmur3_32("hello", 1))
end)

test("metrics/deterministic-avalanche-and-distribution", function()
    local fnv_score = hashes.avalanche_score(hashes.fnv1a_32, 32, 8)
    local murmur_score = hashes.avalanche_score(hashes.murmur3_32, 32, 8)
    expect(fnv_score >= 0 and fnv_score <= 1).to_be(true)
    expect(murmur_score >= 0 and murmur_score <= 1).to_be(true)
    expect(fnv_score).to_be(hashes.avalanche_score(hashes.fnv1a_32, 32, 8))

    local chi_squared = hashes.distribution_test(function()
        return 0
    end, { "a", "b", "c", "d" }, 4)
    expect(chi_squared).to_be(12.0)

    local signed_word_chi = hashes.distribution_test(
        hashes.fnv1a_64,
        { "a", "b", "c", "d", "e" },
        7
    )
    expect(signed_word_chi >= 0).to_be(true)
end)

test("validation/validates-public-inputs", function()
    expect(function()
        hashes.fnv1a_32({})
    end).to_throw("data must be a string")
    expect(function()
        hashes.murmur3_32("x", 1.5)
    end).to_throw("seed must be an integer")
    expect(function()
        hashes.avalanche_score(hashes.fnv1a_32, 0, 1)
    end).to_throw("output_bits must be in 1..64")
    expect(function()
        hashes.avalanche_score(hashes.fnv1a_32, 32, 0)
    end).to_throw("sample_size must be positive")
    expect(function()
        hashes.distribution_test(hashes.fnv1a_32, {}, 10)
    end).to_throw("inputs must be a non-empty array")
    expect(function()
        hashes.distribution_test(hashes.fnv1a_32, { "x" }, 0)
    end).to_throw("num_buckets must be positive")
end)

os.exit(Harness.run_main(suite), true)
