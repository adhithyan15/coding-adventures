-- Tests for coding_adventures.binary_tree
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local tb = require("coding_adventures.test_bootstrap")
local expect = tb.Expect.expect
local Harness = tb.Harness
local Verdict = tb.Verdict

local module = require("coding_adventures.binary_tree")
local BinaryTree = module.BinaryTree
local BinaryTreeNode = module.BinaryTreeNode
local NULL = module.NULL

local suite = Harness.Suite.new()

suite:add("construction/exposes-package-version-and-empty-tree-state", function()
    expect(module.VERSION).to_be("0.1.0")
    local tree = BinaryTree.new()
    expect(tree.root).to_be_nil()
    expect(tree:height()).to_be(-1)
    expect(tree:size()).to_be(0)
    expect(tree:is_full()).to_be(true)
    expect(tree:is_complete()).to_be(true)
    expect(tree:is_perfect()).to_be(true)
    expect(tree:inorder()).to_equal({})
    expect(tree:level_order()).to_equal({})
    expect(tree:to_array()).to_equal({})
    expect(tree:to_ascii()).to_be("")
    expect(tostring(tree)).to_be("BinaryTree(root=nil, size=0)")
    return Verdict.pass()
end)

suite:add("construction/constructs-singleton-and-explicit-root-trees", function()
    local singleton = BinaryTree.singleton("only")
    expect(singleton.root.value).to_be("only")

    local root = BinaryTreeNode.new(
        "root",
        BinaryTreeNode.new("left"),
        BinaryTreeNode.new("right")
    )
    local tree = BinaryTree.with_root(root)
    expect(tree.root).to_be(root)
    expect(tree:left_child("root").value).to_be("left")
    expect(tree:right_child("root").value).to_be("right")
    return Verdict.pass()
end)

suite:add("construction/rejects-invalid-roots-children-and-sentinel-node-values", function()
    expect(function() BinaryTree.new("root") end).to_throw("root must be a BinaryTreeNode or nil")
    expect(function() BinaryTreeNode.new(nil) end).to_throw("node value must not be nil or NULL")
    expect(function() BinaryTreeNode.new(NULL) end).to_throw("node value must not be nil or NULL")
    expect(function() BinaryTreeNode.new(1, "left") end).to_throw("left must be a BinaryTreeNode or nil")
    expect(function() BinaryTree.from_level_order("nope") end).to_throw("values must be a table")
    return Verdict.pass()
end)

suite:add("traversals/matches-shared-traversal-vectors", function()
    local tree = BinaryTree.from_level_order({1, 2, 3, 4, NULL, 5, NULL})
    expect(tree:level_order()).to_equal({1, 2, 3, 4, 5})
    expect(tree:preorder()).to_equal({1, 2, 4, 3, 5})
    expect(tree:inorder()).to_equal({4, 2, 1, 5, 3})
    expect(tree:postorder()).to_equal({4, 2, 5, 3, 1})

    local arr = tree:to_array()
    expect(#arr).to_be(7)
    expect(arr[1]).to_be(1)
    expect(arr[2]).to_be(2)
    expect(arr[3]).to_be(3)
    expect(arr[4]).to_be(4)
    expect(arr[5]).to_be(NULL)
    expect(arr[6]).to_be(5)
    expect(arr[7]).to_be(NULL)

    expect(tree:find(5).value).to_be(5)
    expect(tree:find(999)).to_be_nil()
    return Verdict.pass()
end)

suite:add("traversals/round-trips-perfect-level-order-tree", function()
    local values = {1, 2, 3, 4, 5, 6, 7}
    local tree = BinaryTree.from_level_order(values)
    expect(tree:to_array()).to_equal(values)
    expect(tree:level_order()).to_equal(values)
    return Verdict.pass()
end)

suite:add("traversals/exports-reference-helpers", function()
    local root = BinaryTree.from_level_order({1, 2, 3}).root
    expect(module.find(root, 2).value).to_be(2)
    expect(module.height(root)).to_be(1)
    expect(module.size(root)).to_be(3)
    expect(module.is_full(root)).to_be(true)
    expect(module.is_complete(root)).to_be(true)
    expect(module.is_perfect(root)).to_be(true)
    return Verdict.pass()
end)

suite:add("shape/distinguishes-full-complete-and-perfect-trees", function()
    local tree = BinaryTree.from_level_order({1, 2, NULL})
    expect(tree:is_full()).to_be(false)
    expect(tree:is_complete()).to_be(true)
    expect(tree:is_perfect()).to_be(false)
    expect(tree:height()).to_be(1)
    expect(tree:size()).to_be(2)
    expect(tree:left_child(1).value).to_be(2)
    expect(tree:right_child(1)).to_be_nil()
    return Verdict.pass()
end)

suite:add("shape/detects-incomplete-tree", function()
    local tree = BinaryTree.from_level_order({1, NULL, 3})
    expect(tree:is_complete()).to_be(false)
    expect(tree:is_full()).to_be(false)
    return Verdict.pass()
end)

suite:add("shape/recognizes-perfect-tree", function()
    local tree = BinaryTree.from_level_order({"A", "B", "C", "D", "E", "F", "G"})
    expect(tree:is_full()).to_be(true)
    expect(tree:is_complete()).to_be(true)
    expect(tree:is_perfect()).to_be(true)
    return Verdict.pass()
end)

suite:add("rendering/includes-every-value-and-structural-connector", function()
    local tree = BinaryTree.from_level_order({"root", "left", "right"})
    local rendered = tree:to_ascii()
    expect(rendered:match("`%-%- root") ~= nil).to_be(true)
    expect(rendered:match("left") ~= nil).to_be(true)
    expect(rendered:match("right") ~= nil).to_be(true)
    expect(tostring(tree)).to_be("BinaryTree(root=root, size=3)")
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
