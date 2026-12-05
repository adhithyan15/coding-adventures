-- Tests for coding_adventures.binary_search_tree
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local module = require("coding_adventures.binary_search_tree")
local BSTNode = module.BSTNode
local BinarySearchTree = module.BinarySearchTree

local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

local function populated()
    local tree = BinarySearchTree.empty()
    for _, value in ipairs({5, 1, 8, 3, 7}) do
        tree = tree:insert(value)
    end
    return tree
end

local suite = Harness.Suite.new()

suite:add("persistence/inserts-searches-ranks-and-deletes", function()
    local tree = populated()
    expect(tree:to_sorted_array()).to_equal({1, 3, 5, 7, 8})
    expect(tree:size()).to_be(5)
    expect(tree:contains(7)).to_be(true)
    expect(tree:search(7).value).to_be(7)
    expect(tree:min_value()).to_be(1)
    expect(tree:max_value()).to_be(8)
    expect(tree:predecessor(5)).to_be(3)
    expect(tree:successor(5)).to_be(7)
    expect(tree:rank(4)).to_be(2)
    expect(tree:kth_smallest(4)).to_be(7)

    local deleted = tree:delete(5)
    expect(deleted:contains(5)).to_be(false)
    expect(deleted:is_valid()).to_be(true)
    expect(tree:contains(5)).to_be(true)
    return Verdict.pass()
end)

suite:add("persistence/ignores-duplicate-comparator-keys", function()
    local tree = populated()
    local duplicate = tree:insert(3)
    expect(duplicate:to_sorted_array()).to_equal(tree:to_sorted_array())
    expect(duplicate:search(3)).to_be(tree:search(3))
    return Verdict.pass()
end)

suite:add("construction/builds-balanced-tree-from-sorted-array", function()
    local values = {1, 2, 3, 4, 5, 6, 7}
    local tree = BinarySearchTree.from_sorted_array(values)
    expect(tree:to_sorted_array()).to_equal(values)
    expect(tree.root.value).to_be(4)
    expect(tree:height()).to_be(2)
    expect(tree:size()).to_be(7)
    expect(tree:is_valid()).to_be(true)
    return Verdict.pass()
end)

suite:add("construction/handles-empty-trees-and-edge-queries", function()
    local tree = BinarySearchTree.empty()
    expect(tree:search(1)).to_be_nil()
    expect(tree:min_value()).to_be_nil()
    expect(tree:max_value()).to_be_nil()
    expect(tree:predecessor(1)).to_be_nil()
    expect(tree:successor(1)).to_be_nil()
    expect(tree:kth_smallest(0)).to_be_nil()
    expect(tree:kth_smallest(1)).to_be_nil()
    expect(tree:rank(1)).to_be(0)
    expect(tree:height()).to_be(-1)
    expect(tree:size()).to_be(0)
    expect(tree:is_valid()).to_be(true)
    expect(tostring(tree)).to_be("BinarySearchTree(root=nil, size=0)")
    return Verdict.pass()
end)

suite:add("construction/validates-constructor-inputs", function()
    expect(function() BSTNode.new(nil) end).to_throw("node value must not be nil")
    expect(function() BSTNode.new(1, "left") end).to_throw("left must be a BSTNode or nil")
    expect(function() BSTNode.new(1, nil, nil, -1) end).to_throw("size must be a non-negative integer")
    expect(function() BinarySearchTree.new("root") end).to_throw("root must be a BSTNode or nil")
    expect(function() BinarySearchTree.new(nil, "compare") end).to_throw("compare must be a function")
    expect(function() BinarySearchTree.from_sorted_array("values") end).to_throw("values must be a table")
    expect(function()
        local tree = BinarySearchTree.empty()
        tree:insert(nil)
    end).to_throw("value must not be nil")
    return Verdict.pass()
end)

suite:add("deletion/deletes-leaves-one-child-and-absent-values", function()
    local tree = BinarySearchTree.from_sorted_array({2, 4, 6, 8})
    expect(tree.root.value).to_be(6)
    expect(tree:delete(2):to_sorted_array()).to_equal({4, 6, 8})
    expect(tree:delete(8):to_sorted_array()).to_equal({2, 4, 6})
    expect(tree:delete(99):to_sorted_array()).to_equal({2, 4, 6, 8})
    return Verdict.pass()
end)

suite:add("validation/catches-ordering-and-size-corruption", function()
    local bad_order = BinarySearchTree.new(BSTNode.new(5, BSTNode.new(6)))
    local bad_size = BinarySearchTree.new(BSTNode.new(5, BSTNode.new(3), nil, 99))
    expect(bad_order:is_valid()).to_be(false)
    expect(bad_size:is_valid()).to_be(false)
    return Verdict.pass()
end)

suite:add("validation/supports-custom-comparators", function()
    local function by_length(left, right)
        return #left - #right
    end
    local tree = BinarySearchTree.empty(by_length):insert("bbb"):insert("a"):insert("cc")
    expect(tree:to_sorted_array()).to_equal({"a", "cc", "bbb"})
    expect(tree:contains("zz")).to_be(true)
    expect(tree:predecessor("zz")).to_be("a")
    expect(tree:successor("zz")).to_be("bbb")
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
