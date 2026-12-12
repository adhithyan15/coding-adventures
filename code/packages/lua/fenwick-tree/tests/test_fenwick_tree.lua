package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local module = require("coding_adventures.fenwick_tree")
local FenwickTree = module.FenwickTree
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

test("construction/version-and-empty-state", function()
    expect(module.VERSION).to_be("0.1.0")
    local tree = FenwickTree.new(0)
    expect(tree:len()).to_be(0)
    expect(tree:size()).to_be(0)
    expect(tree:is_empty()).to_be(true)
    expect(tree:bit_array()).to_equal({})
end)

test("construction/rejects-invalid-sizes-and-inputs", function()
    expect(function() FenwickTree.new(-1) end).to_throw("size must be non-negative")
    expect(function() FenwickTree.new(1.5) end).to_throw("size must be an integer")
    expect(function() FenwickTree.from_list("nope") end).to_throw("values must be a table")
    expect(function() FenwickTree.from_list({1, "x"}) end).to_throw("value at index 2 must be a number")
end)

test("queries/matches-reference-vectors", function()
    local tree = FenwickTree.from_list({3, 2, 1, 7, 4})
    expect(tree:len()).to_be(5)
    expect(tree:is_empty()).to_be(false)
    expect({
        tree:prefix_sum(1),
        tree:prefix_sum(2),
        tree:prefix_sum(3),
        tree:prefix_sum(4),
        tree:prefix_sum(5),
    }).to_equal({3, 5, 6, 13, 17})
    expect(tree:prefix_sum(0)).to_be(0)
    expect(tree:range_sum(2, 4)).to_be(10)
    expect(tree:range_sum(1, 5)).to_be(17)
    expect(tree:point_query(4)).to_be(7)
end)

test("queries/integer-negative-and-float-updates", function()
    local tree = FenwickTree.from_list({5, -2, 7, 1.5, 4.5})
    expect(tree:prefix_sum(5)).to_be(16.0)
    expect(tree:range_sum(2, 4)).to_be(6.5)
    expect(tree:update(2, 4.5)).to_be(tree)
    expect(tree:point_query(2)).to_be(2.5)
    expect(tree:prefix_sum(5)).to_be(20.5)
end)

test("queries/defensive-bit-array-copy-and-tostring", function()
    local tree = FenwickTree.from_list({1, 2, 3})
    local bit = tree:bit_array()
    bit[1] = 99
    expect(tree:point_query(1)).to_be(1)
    expect(tostring(tree):match("FenwickTree")).to_be_truthy()
end)

test("order-statistics/find-kth-prefix", function()
    local tree = FenwickTree.from_list({1, 2, 3, 4, 5})
    expect(tree:find_kth(1)).to_be(1)
    expect(tree:find_kth(2)).to_be(2)
    expect(tree:find_kth(3)).to_be(2)
    expect(tree:find_kth(4)).to_be(3)
    expect(tree:find_kth(10)).to_be(4)
    expect(tree:find_kth(15)).to_be(5)
end)

test("order-statistics/rejects-invalid-targets", function()
    expect(function() FenwickTree.new(0):find_kth(1) end).to_throw("find_kth called on empty tree")
    local tree = FenwickTree.from_list({1, 2, 3})
    expect(function() tree:find_kth(0) end).to_throw("target must be positive")
    expect(function() tree:find_kth(7) end).to_throw("target exceeds total sum")
end)

test("validation/rejects-invalid-indices-and-ranges", function()
    local tree = FenwickTree.from_list({1, 2, 3})
    expect(function() tree:prefix_sum(-1) end).to_throw("prefix index -1 out of range [0, 3]")
    expect(function() tree:prefix_sum(4) end).to_throw("prefix index 4 out of range [0, 3]")
    expect(function() tree:update(0, 1) end).to_throw("index 0 out of range [1, 3]")
    expect(function() tree:update(1, "x") end).to_throw("delta must be a number")
    expect(function() tree:range_sum(3, 1) end).to_throw("left must be <= right")
    expect(function() tree:range_sum(0, 2) end).to_throw("index 0 out of range [1, 3]")
    expect(function() tree:point_query(4) end).to_throw("index 4 out of range [1, 3]")
end)

os.exit(Harness.run_main(suite), true)
