-- Tests for coding_adventures.avl_tree
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local module = require("coding_adventures.avl_tree")
local AVLNode = module.AVLNode
local AVLTree = module.AVLTree

local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

local suite = Harness.Suite.new()

suite:add("balancing/left-and-right-rotations", function()
    local right_heavy = AVLTree.from_values({10, 20, 30})
    local left_heavy = AVLTree.from_values({30, 20, 10})

    expect(right_heavy.root.value).to_be(20)
    expect(left_heavy.root.value).to_be(20)
    expect(right_heavy:to_sorted_array()).to_equal({10, 20, 30})
    expect(right_heavy:is_valid_bst()).to_be(true)
    expect(right_heavy:is_valid_avl()).to_be(true)
    expect(right_heavy:height()).to_be(1)
    expect(right_heavy:size()).to_be(3)
    expect(right_heavy:balance_factor(right_heavy.root)).to_be(0)
    return Verdict.pass()
end)

suite:add("balancing/double-rotations", function()
    local left_right = AVLTree.from_values({30, 10, 20})
    local right_left = AVLTree.from_values({10, 30, 20})

    expect(left_right.root.value).to_be(20)
    expect(right_left.root.value).to_be(20)
    expect(left_right:is_valid_avl()).to_be(true)
    expect(right_left:is_valid_avl()).to_be(true)
    return Verdict.pass()
end)

suite:add("persistence/searches-and-order-statistics", function()
    local tree = AVLTree.from_values({40, 20, 60, 10, 30, 50, 70})

    expect(tree:search(20).value).to_be(20)
    expect(tree:contains(50)).to_be(true)
    expect(tree:min_value()).to_be(10)
    expect(tree:max_value()).to_be(70)
    expect(tree:predecessor(40)).to_be(30)
    expect(tree:successor(40)).to_be(50)
    expect(tree:kth_smallest(4)).to_be(40)
    expect(tree:rank(35)).to_be(3)

    local deleted = tree:delete(20)
    expect(deleted:contains(20)).to_be(false)
    expect(deleted:is_valid_avl()).to_be(true)
    expect(tree:contains(20)).to_be(true)
    return Verdict.pass()
end)

suite:add("persistence/empty-trees-duplicates-and-absent-values", function()
    local empty = AVLTree.empty()
    expect(empty:search(1)).to_be_nil()
    expect(empty:min_value()).to_be_nil()
    expect(empty:max_value()).to_be_nil()
    expect(empty:predecessor(1)).to_be_nil()
    expect(empty:successor(1)).to_be_nil()
    expect(empty:kth_smallest(0)).to_be_nil()
    expect(empty:rank(1)).to_be(0)
    expect(empty:balance_factor(nil)).to_be(0)
    expect(empty:height()).to_be(-1)
    expect(empty:size()).to_be(0)
    expect(empty:is_valid_avl()).to_be(true)
    expect(tostring(empty)).to_be("AVLTree(root=nil, height=-1, size=0)")

    local tree = AVLTree.from_values({30, 20, 40, 10, 25, 35, 50})
    expect(tree:insert(25):to_sorted_array()).to_equal(tree:to_sorted_array())
    expect(tree:delete(999):to_sorted_array()).to_equal(tree:to_sorted_array())
    return Verdict.pass()
end)

suite:add("persistence/deletes-root-with-nested-successor", function()
    local tree = AVLTree.from_values({5, 3, 8, 7, 9, 6})
    local deleted = tree:delete(5)

    expect(deleted:to_sorted_array()).to_equal({3, 6, 7, 8, 9})
    expect(deleted:is_valid_avl()).to_be(true)
    expect(tree:kth_smallest(1)).to_be(3)
    expect(tree:kth_smallest(6)).to_be(9)
    expect(tree:rank(5)).to_be(1)
    expect(AVLTree.from_values({1, 2}):delete(1):to_sorted_array()).to_equal({2})
    expect(AVLTree.from_values({2, 1}):delete(2):to_sorted_array()).to_equal({1})
    return Verdict.pass()
end)

suite:add("persistence/maintains-invariants-across-larger-updates", function()
    local tree = AVLTree.empty()
    for index = 1, 100 do
        tree = tree:insert((index * 37) % 101)
        expect(tree:is_valid_avl()).to_be(true)
    end
    expect(tree:size()).to_be(100)

    local updated = tree
    for value = 1, 99, 2 do
        updated = updated:delete(value)
        expect(updated:is_valid_avl()).to_be(true)
    end

    local expected = {}
    for value = 2, 100, 2 do
        expected[#expected + 1] = value
    end
    expect(updated:to_sorted_array()).to_equal(expected)
    expect(tree:size()).to_be(100)
    return Verdict.pass()
end)

suite:add("validation/detects-ordering-metadata-and-balance-corruption", function()
    local bad_order = AVLTree.new(AVLNode.new(5, AVLNode.new(6), nil, 1, 2))
    local bad_right_order = AVLTree.new(AVLNode.new(5, nil, AVLNode.new(4), 1, 2))
    local bad_height = AVLTree.new(AVLNode.new(5, AVLNode.new(3), nil, 99, 2))
    local bad_size = AVLTree.new(AVLNode.new(5, AVLNode.new(3), nil, 1, 99))
    local unbalanced_left = AVLNode.new(2, AVLNode.new(1), nil)
    local unbalanced = AVLTree.new(AVLNode.new(3, unbalanced_left, nil))

    expect(bad_order:is_valid_bst()).to_be(false)
    expect(bad_order:is_valid_avl()).to_be(false)
    expect(bad_right_order:is_valid_bst()).to_be(false)
    expect(bad_right_order:is_valid_avl()).to_be(false)
    expect(bad_height:is_valid_avl()).to_be(false)
    expect(bad_size:is_valid_avl()).to_be(false)
    expect(unbalanced:is_valid_avl()).to_be(false)
    return Verdict.pass()
end)

suite:add("validation/supports-custom-comparators", function()
    local function by_length(left, right)
        return #left - #right
    end
    local tree = AVLTree.from_values({"bbb", "a", "cc"}, by_length)

    expect(tree:to_sorted_array()).to_equal({"a", "cc", "bbb"})
    expect(tree:contains("zz")).to_be(true)
    expect(tree:predecessor("zz")).to_be("a")
    expect(tree:successor("zz")).to_be("bbb")
    expect(tree:is_valid_avl()).to_be(true)
    return Verdict.pass()
end)

suite:add("validation/validates-construction-inputs", function()
    expect(function() AVLNode.new(nil) end).to_throw("node value must not be nil")
    expect(function() AVLNode.new(1, "left") end).to_throw("left must be an AVLNode or nil")
    expect(function() AVLNode.new(1, nil, nil, -1) end).to_throw("height must be a non-negative integer")
    expect(function() AVLNode.new(1, nil, nil, nil, -1) end).to_throw("size must be a non-negative integer")
    expect(function() AVLTree.new("root") end).to_throw("root must be an AVLNode or nil")
    expect(function() AVLTree.new(nil, "compare") end).to_throw("compare must be a function")
    expect(function() AVLTree.from_values("values") end).to_throw("values must be a table")
    expect(function() AVLTree.empty():insert(nil) end).to_throw("value must not be nil")
    expect(function() AVLTree.empty():delete(nil) end).to_throw("value must not be nil")
    expect(function() AVLTree.empty():balance_factor("node") end).to_throw("node must be an AVLNode or nil")
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
