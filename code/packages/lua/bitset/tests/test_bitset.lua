-- Tests for coding_adventures.bitset
--
-- We exercise the full API:
--   new, set, clear, test, size, popcount, set_bits,
--   bitwise_and, bitwise_or, bitwise_xor
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local tb = require("coding_adventures.test_bootstrap")
local expect = tb.Expect.expect
local Harness = tb.Harness
local Verdict = tb.Verdict

local Bitset = require("coding_adventures.bitset")

local suite = Harness.Suite.new()

-- ---------------------------------------------------------------------------
-- Version
-- ---------------------------------------------------------------------------

suite:add("version/has-version", function()
    expect(Bitset.VERSION).to_be_defined()
    expect(Bitset.VERSION).to_be("0.1.0")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Construction
-- ---------------------------------------------------------------------------

suite:add("construction/new-creates-bitset-of-given-logical-size", function()
    local bs = Bitset.new(100)
    expect(Bitset.size(bs)).to_be(100)
    return Verdict.pass()
end)

suite:add("construction/new-creates-bitset-with-all-bits-cleared", function()
    local bs = Bitset.new(64)
    for i = 0, 63 do
        expect(Bitset.test(bs, i)).to_be(false)
    end
    return Verdict.pass()
end)

suite:add("construction/new-accepts-size-0", function()
    local bs = Bitset.new(0)
    expect(Bitset.size(bs)).to_be(0)
    expect(Bitset.popcount(bs)).to_be(0)
    return Verdict.pass()
end)

suite:add("construction/new-works-for-64-bits", function()
    local bs = Bitset.new(64)
    expect(Bitset.size(bs)).to_be(64)
    expect(Bitset.popcount(bs)).to_be(0)
    return Verdict.pass()
end)

suite:add("construction/new-works-for-128-bits", function()
    local bs = Bitset.new(128)
    expect(Bitset.size(bs)).to_be(128)
    expect(Bitset.popcount(bs)).to_be(0)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- set and test
-- ---------------------------------------------------------------------------

suite:add("set-test/set-returns-new-bitset-with-target-bit-set", function()
    local bs = Bitset.new(100)
    local bs2 = Bitset.set(bs, 42)
    expect(Bitset.test(bs2, 42)).to_be(true)
    return Verdict.pass()
end)

suite:add("set-test/set-does-not-modify-original", function()
    local bs = Bitset.new(100)
    local _ = Bitset.set(bs, 42)
    expect(Bitset.test(bs, 42)).to_be(false)
    return Verdict.pass()
end)

suite:add("set-test/set-bit-0-works", function()
    local bs = Bitset.new(64)
    bs = Bitset.set(bs, 0)
    expect(Bitset.test(bs, 0)).to_be(true)
    expect(Bitset.test(bs, 1)).to_be(false)
    return Verdict.pass()
end)

suite:add("set-test/set-bit-63-works", function()
    local bs = Bitset.new(64)
    bs = Bitset.set(bs, 63)
    expect(Bitset.test(bs, 63)).to_be(true)
    expect(Bitset.test(bs, 62)).to_be(false)
    return Verdict.pass()
end)

suite:add("set-test/set-bit-64-works", function()
    local bs = Bitset.new(128)
    bs = Bitset.set(bs, 64)
    expect(Bitset.test(bs, 64)).to_be(true)
    expect(Bitset.test(bs, 63)).to_be(false)
    expect(Bitset.test(bs, 65)).to_be(false)
    return Verdict.pass()
end)

suite:add("set-test/set-bit-beyond-initial-size-grows-bitset", function()
    local bs = Bitset.new(10)
    bs = Bitset.set(bs, 99)
    expect(Bitset.test(bs, 99)).to_be(true)
    expect(Bitset.size(bs)).to_be_greater_than_or_equal(100)
    return Verdict.pass()
end)

suite:add("set-test/test-returns-false-for-unset-bits", function()
    local bs = Bitset.new(100)
    bs = Bitset.set(bs, 42)
    expect(Bitset.test(bs, 0)).to_be(false)
    expect(Bitset.test(bs, 41)).to_be(false)
    expect(Bitset.test(bs, 43)).to_be(false)
    expect(Bitset.test(bs, 99)).to_be(false)
    return Verdict.pass()
end)

suite:add("set-test/test-returns-false-beyond-size", function()
    local bs = Bitset.new(10)
    expect(Bitset.test(bs, 200)).to_be(false)
    return Verdict.pass()
end)

suite:add("set-test/set-multiple-non-adjacent-bits", function()
    local bs = Bitset.new(200)
    bs = Bitset.set(bs, 0)
    bs = Bitset.set(bs, 42)
    bs = Bitset.set(bs, 99)
    bs = Bitset.set(bs, 127)
    bs = Bitset.set(bs, 199)
    expect(Bitset.test(bs, 0)).to_be(true)
    expect(Bitset.test(bs, 42)).to_be(true)
    expect(Bitset.test(bs, 99)).to_be(true)
    expect(Bitset.test(bs, 127)).to_be(true)
    expect(Bitset.test(bs, 199)).to_be(true)
    expect(Bitset.test(bs, 1)).to_be(false)
    expect(Bitset.test(bs, 100)).to_be(false)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- clear
-- ---------------------------------------------------------------------------

suite:add("clear/clears-previously-set-bit", function()
    local bs = Bitset.new(100)
    bs = Bitset.set(bs, 42)
    bs = Bitset.clear(bs, 42)
    expect(Bitset.test(bs, 42)).to_be(false)
    return Verdict.pass()
end)

suite:add("clear/does-not-affect-adjacent-bits", function()
    local bs = Bitset.new(100)
    bs = Bitset.set(bs, 0)
    bs = Bitset.set(bs, 42)
    bs = Bitset.set(bs, 99)
    bs = Bitset.clear(bs, 42)
    expect(Bitset.test(bs, 0)).to_be(true)
    expect(Bitset.test(bs, 42)).to_be(false)
    expect(Bitset.test(bs, 99)).to_be(true)
    return Verdict.pass()
end)

suite:add("clear/already-clear-bit-is-noop", function()
    local bs = Bitset.new(100)
    bs = Bitset.clear(bs, 50)
    expect(Bitset.test(bs, 50)).to_be(false)
    expect(Bitset.popcount(bs)).to_be(0)
    return Verdict.pass()
end)

suite:add("clear/returns-new-bitset-without-modifying-original", function()
    local bs = Bitset.new(100)
    bs = Bitset.set(bs, 10)
    local bs2 = Bitset.clear(bs, 10)
    expect(Bitset.test(bs, 10)).to_be(true)
    expect(Bitset.test(bs2, 10)).to_be(false)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- popcount
-- ---------------------------------------------------------------------------

suite:add("popcount/all-zeros-is-0", function()
    local bs = Bitset.new(100)
    expect(Bitset.popcount(bs)).to_be(0)
    return Verdict.pass()
end)

suite:add("popcount/counts-three-set-bits", function()
    local bs = Bitset.new(200)
    bs = Bitset.set(bs, 0)
    bs = Bitset.set(bs, 42)
    bs = Bitset.set(bs, 99)
    expect(Bitset.popcount(bs)).to_be(3)
    return Verdict.pass()
end)

suite:add("popcount/counts-all-64-bits-in-full-word", function()
    local bs = Bitset.new(64)
    for i = 0, 63 do
        bs = Bitset.set(bs, i)
    end
    expect(Bitset.popcount(bs)).to_be(64)
    return Verdict.pass()
end)

suite:add("popcount/works-across-two-words", function()
    local bs = Bitset.new(128)
    bs = Bitset.set(bs, 5)
    bs = Bitset.set(bs, 70)
    expect(Bitset.popcount(bs)).to_be(2)
    return Verdict.pass()
end)

suite:add("popcount/decreases-after-clear", function()
    local bs = Bitset.new(64)
    bs = Bitset.set(bs, 10)
    bs = Bitset.set(bs, 20)
    expect(Bitset.popcount(bs)).to_be(2)
    bs = Bitset.clear(bs, 10)
    expect(Bitset.popcount(bs)).to_be(1)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- set_bits
-- ---------------------------------------------------------------------------

suite:add("set_bits/returns-empty-list-when-no-bits-set", function()
    local bs = Bitset.new(64)
    local bits = Bitset.set_bits(bs)
    expect(#bits).to_be(0)
    return Verdict.pass()
end)

suite:add("set_bits/returns-indices-in-ascending-order", function()
    local bs = Bitset.new(200)
    bs = Bitset.set(bs, 0)
    bs = Bitset.set(bs, 42)
    bs = Bitset.set(bs, 99)
    local bits = Bitset.set_bits(bs)
    expect(#bits).to_be(3)
    expect(bits[1]).to_be(0)
    expect(bits[2]).to_be(42)
    expect(bits[3]).to_be(99)
    return Verdict.pass()
end)

suite:add("set_bits/returns-single-element-list", function()
    local bs = Bitset.new(64)
    bs = Bitset.set(bs, 63)
    local bits = Bitset.set_bits(bs)
    expect(#bits).to_be(1)
    expect(bits[1]).to_be(63)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- bitwise_and
-- ---------------------------------------------------------------------------

suite:add("bitwise_and/returns-bits-set-in-both", function()
    local a = Bitset.new(64)
    a = Bitset.set(a, 1)
    a = Bitset.set(a, 2)
    a = Bitset.set(a, 3)

    local b = Bitset.new(64)
    b = Bitset.set(b, 2)
    b = Bitset.set(b, 3)
    b = Bitset.set(b, 4)

    local c = Bitset.bitwise_and(a, b)
    expect(Bitset.test(c, 1)).to_be(false)
    expect(Bitset.test(c, 2)).to_be(true)
    expect(Bitset.test(c, 3)).to_be(true)
    expect(Bitset.test(c, 4)).to_be(false)
    expect(Bitset.popcount(c)).to_be(2)
    return Verdict.pass()
end)

suite:add("bitwise_and/disjoint-sets-is-empty", function()
    local a = Bitset.new(64)
    a = Bitset.set(a, 0)
    a = Bitset.set(a, 1)

    local b = Bitset.new(64)
    b = Bitset.set(b, 2)
    b = Bitset.set(b, 3)

    local c = Bitset.bitwise_and(a, b)
    expect(Bitset.popcount(c)).to_be(0)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- bitwise_or
-- ---------------------------------------------------------------------------

suite:add("bitwise_or/returns-union-of-both-bitsets", function()
    local a = Bitset.new(64)
    a = Bitset.set(a, 1)
    a = Bitset.set(a, 2)

    local b = Bitset.new(64)
    b = Bitset.set(b, 2)
    b = Bitset.set(b, 3)

    local c = Bitset.bitwise_or(a, b)
    expect(Bitset.test(c, 1)).to_be(true)
    expect(Bitset.test(c, 2)).to_be(true)
    expect(Bitset.test(c, 3)).to_be(true)
    expect(Bitset.popcount(c)).to_be(3)
    return Verdict.pass()
end)

suite:add("bitwise_or/identical-sets-equals-original", function()
    local a = Bitset.new(64)
    a = Bitset.set(a, 5)
    a = Bitset.set(a, 10)
    local c = Bitset.bitwise_or(a, a)
    expect(Bitset.popcount(c)).to_be(2)
    expect(Bitset.test(c, 5)).to_be(true)
    expect(Bitset.test(c, 10)).to_be(true)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- bitwise_xor
-- ---------------------------------------------------------------------------

suite:add("bitwise_xor/keeps-bits-in-exactly-one-set", function()
    local a = Bitset.new(64)
    a = Bitset.set(a, 1)
    a = Bitset.set(a, 2)

    local b = Bitset.new(64)
    b = Bitset.set(b, 2)
    b = Bitset.set(b, 3)

    local c = Bitset.bitwise_xor(a, b)
    expect(Bitset.test(c, 1)).to_be(true)
    expect(Bitset.test(c, 2)).to_be(false)
    expect(Bitset.test(c, 3)).to_be(true)
    expect(Bitset.popcount(c)).to_be(2)
    return Verdict.pass()
end)

suite:add("bitwise_xor/set-with-itself-yields-zeros", function()
    local a = Bitset.new(64)
    a = Bitset.set(a, 5)
    a = Bitset.set(a, 10)
    local c = Bitset.bitwise_xor(a, a)
    expect(Bitset.popcount(c)).to_be(0)
    return Verdict.pass()
end)

suite:add("bitwise_xor/is-commutative", function()
    local a = Bitset.new(64)
    a = Bitset.set(a, 7)
    local b = Bitset.new(64)
    b = Bitset.set(b, 15)
    local ab = Bitset.bitwise_xor(a, b)
    local ba = Bitset.bitwise_xor(b, a)
    expect(Bitset.popcount(ab)).to_be(Bitset.popcount(ba))
    expect(Bitset.test(ab, 7)).to_be(true)
    expect(Bitset.test(ba, 7)).to_be(true)
    expect(Bitset.test(ab, 15)).to_be(true)
    expect(Bitset.test(ba, 15)).to_be(true)
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
