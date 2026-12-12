-- tests/test_b_tree.lua — Comprehensive tests for the B-Tree (DT11)
-- =================================================================
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local BTree = require("coding_adventures.b_tree")
local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

-- ============================================================================
-- Helpers
-- ============================================================================

--- Assert that tree:is_valid() returns true.
local function check(tree, label)
    if not tree:is_valid() then
        error("is_valid failed: " .. (label or ""), 2)
    end
end

--- Assert that inorder returns a sorted array of keys.
local function assert_sorted(pairs_list, label)
    for i = 2, #pairs_list do
        if not (pairs_list[i][1] > pairs_list[i - 1][1]) then
            error("out of order at index " .. i .. ": " .. (label or ""), 2)
        end
    end
end

local function make_basic_t2()
    local t = BTree.new({ t = 2 })
    local pairs_list = {{10, "ten"}, {20, "twenty"}, {5, "five"}, {15, "fifteen"}, {25, "twenty-five"}}
    for _, p in ipairs(pairs_list) do t:insert(p[1], p[2]) end
    return t
end

local function make_range_tree()
    local t = BTree.new()
    for i = 1, 20 do t:insert(i, "v" .. i) end
    return t
end

local suite = Harness.Suite.new()

-- ============================================================================
-- 1. Empty tree
-- ============================================================================

suite:add("empty-tree/size-is-0", function()
    local t = BTree.new()
    expect(t:size()).to_be(0)
    return Verdict.pass()
end)

suite:add("empty-tree/height-is-0", function()
    local t = BTree.new()
    expect(t:height()).to_be(0)
    return Verdict.pass()
end)

suite:add("empty-tree/search-returns-nil", function()
    local t = BTree.new()
    expect(t:search("x")).to_be_nil()
    return Verdict.pass()
end)

suite:add("empty-tree/min-key-returns-nil", function()
    local t = BTree.new()
    expect(t:min_key()).to_be_nil()
    return Verdict.pass()
end)

suite:add("empty-tree/max-key-returns-nil", function()
    local t = BTree.new()
    expect(t:max_key()).to_be_nil()
    return Verdict.pass()
end)

suite:add("empty-tree/inorder-returns-empty-list", function()
    local t = BTree.new()
    expect(t:inorder()).to_equal({})
    return Verdict.pass()
end)

suite:add("empty-tree/delete-returns-false", function()
    local t = BTree.new()
    expect(t:delete(42)).to_be(false)
    return Verdict.pass()
end)

suite:add("empty-tree/is-valid", function()
    local t = BTree.new()
    check(t, "empty")
    return Verdict.pass()
end)

-- ============================================================================
-- 2. Basic insert / search (t=2)
-- ============================================================================

suite:add("basic-t2/size-is-5", function()
    local t = make_basic_t2()
    expect(t:size()).to_be(5)
    return Verdict.pass()
end)

suite:add("basic-t2/finds-each-inserted-key", function()
    local t = make_basic_t2()
    expect(t:search(10)).to_be("ten")
    expect(t:search(20)).to_be("twenty")
    expect(t:search(5)).to_be("five")
    expect(t:search(15)).to_be("fifteen")
    expect(t:search(25)).to_be("twenty-five")
    return Verdict.pass()
end)

suite:add("basic-t2/absent-key-returns-nil", function()
    local t = make_basic_t2()
    expect(t:search(99)).to_be_nil()
    return Verdict.pass()
end)

suite:add("basic-t2/min-key-is-5", function()
    local t = make_basic_t2()
    expect(t:min_key()).to_be(5)
    return Verdict.pass()
end)

suite:add("basic-t2/max-key-is-25", function()
    local t = make_basic_t2()
    expect(t:max_key()).to_be(25)
    return Verdict.pass()
end)

suite:add("basic-t2/is-valid", function()
    local t = make_basic_t2()
    check(t, "after inserts")
    return Verdict.pass()
end)

-- ============================================================================
-- 3. Upsert
-- ============================================================================

suite:add("upsert/updates-value-for-existing-key", function()
    local t = BTree.new()
    t:insert(1, "one")
    t:insert(1, "ONE")
    expect(t:size()).to_be(1)
    expect(t:search(1)).to_be("ONE")
    check(t, "upsert")
    return Verdict.pass()
end)

-- ============================================================================
-- 4. Inorder traversal is sorted
-- ============================================================================

suite:add("inorder/returns-pairs-in-ascending-order", function()
    local t = BTree.new({ t = 3 })
    for _, k in ipairs({50, 10, 80, 30, 60, 5, 25, 55, 75, 90}) do
        t:insert(k, k * 2)
    end
    local pairs_list = t:inorder()
    assert_sorted(pairs_list, "inorder")
    for _, p in ipairs(pairs_list) do
        expect(p[2]).to_be(p[1] * 2)
    end
    check(t, "inorder")
    return Verdict.pass()
end)

-- ============================================================================
-- 5. Range query
-- ============================================================================

suite:add("range-query/range-5-to-10", function()
    local t = make_range_tree()
    local r = t:range_query(5, 10)
    expect(r).to_have_length(6)
    for i, p in ipairs(r) do
        expect(p[1]).to_be(4 + i)
    end
    return Verdict.pass()
end)

suite:add("range-query/empty-range-returns-empty-list", function()
    local t = make_range_tree()
    expect(t:range_query(100, 200)).to_equal({})
    return Verdict.pass()
end)

suite:add("range-query/single-element-range", function()
    local t = make_range_tree()
    local r = t:range_query(7, 7)
    expect(r).to_have_length(1)
    expect(r[1][1]).to_be(7)
    return Verdict.pass()
end)

suite:add("range-query/is-valid", function()
    local t = make_range_tree()
    check(t, "range_query")
    return Verdict.pass()
end)

-- ============================================================================
-- 6. Delete — leaf (Case A)
-- ============================================================================

suite:add("delete-leaf/removes-key-and-returns-true", function()
    local t = BTree.new()
    for _, k in ipairs({10, 20, 5, 15, 25}) do t:insert(k, k) end
    expect(t:delete(5)).to_be(true)
    expect(t:size()).to_be(4)
    expect(t:search(5)).to_be_nil()
    expect(t:delete(99)).to_be(false)
    check(t, "delete leaf")
    return Verdict.pass()
end)

-- ============================================================================
-- 7. Delete — internal node (Cases B1/B2/B3)
-- ============================================================================

suite:add("delete-internal/removes-internal-key-correctly", function()
    local t = BTree.new({ t = 2 })
    for k = 1, 15 do t:insert(k, k) end
    check(t, "before internal delete")
    expect(t:delete(8)).to_be(true)
    expect(t:search(8)).to_be_nil()
    expect(t:size()).to_be(14)
    check(t, "after internal delete")
    t:delete(4)
    t:delete(12)
    check(t, "after more deletes")
    return Verdict.pass()
end)

-- ============================================================================
-- 8. Delete all cases (1..30 then specific order)
-- ============================================================================

suite:add("delete-all-cases/handles-all-clrs-deletion-sub-cases", function()
    local t = BTree.new({ t = 2 })
    for k = 1, 30 do t:insert(k, k) end
    check(t, "after 30 inserts")

    local order = {15, 1, 30, 10, 20, 5, 25, 8, 22, 3, 17, 28}
    for _, k in ipairs(order) do
        expect(t:delete(k)).to_be(true)
        expect(t:search(k)).to_be_nil()
        check(t, "after delete " .. k)
    end
    expect(t:size()).to_be(30 - 12)
    return Verdict.pass()
end)

-- ============================================================================
-- 9. Delete until empty
-- ============================================================================

suite:add("delete-until-empty/maintains-validity-at-every-step", function()
    local t = BTree.new()
    for k = 1, 10 do t:insert(k, k) end
    for k = 1, 10 do
        t:delete(k)
        check(t, "after delete " .. k)
    end
    expect(t:size()).to_be(0)
    expect(t:min_key()).to_be_nil()
    expect(t:max_key()).to_be_nil()
    return Verdict.pass()
end)

-- ============================================================================
-- 10. Large-scale — 500 keys, t=2
-- ============================================================================

suite:add("large-scale/t2-500-keys-insert-search-delete", function()
    local t = BTree.new({ t = 2 })
    -- Fisher-Yates shuffle.
    local keys = {}
    for i = 1, 500 do keys[i] = i end
    for i = 500, 2, -1 do
        local j = math.random(i)
        keys[i], keys[j] = keys[j], keys[i]
    end
    for _, k in ipairs(keys) do t:insert(k, k * 3) end
    expect(t:size()).to_be(500)
    check(t, "500 inserts")
    expect(t:min_key()).to_be(1)
    expect(t:max_key()).to_be(500)
    for k = 1, 500 do
        expect(t:search(k)).to_be(k * 3)
    end
    -- Delete odd keys.
    for k = 1, 500, 2 do t:delete(k) end
    expect(t:size()).to_be(250)
    check(t, "after deleting 250 keys")
    return Verdict.pass()
end)

-- ============================================================================
-- 11. Large-scale — 600 keys, t=3
-- ============================================================================

suite:add("large-scale/t3-600-keys-inorder-and-delete", function()
    local t = BTree.new({ t = 3 })
    for k = 1, 600 do t:insert(k, k) end
    expect(t:size()).to_be(600)
    check(t, "600 inserts")

    local pairs_list = t:inorder()
    expect(pairs_list).to_have_length(600)
    for i, p in ipairs(pairs_list) do
        expect(p[1]).to_be(i)
    end

    -- Delete even keys.
    for k = 2, 600, 2 do t:delete(k) end
    expect(t:size()).to_be(300)
    check(t, "after halving")
    return Verdict.pass()
end)

-- ============================================================================
-- 12. Large-scale — 750 keys, t=5
-- ============================================================================

suite:add("large-scale/t5-750-keys-range-query", function()
    local t = BTree.new({ t = 5 })
    for k = 1, 750 do t:insert(k, "key" .. k) end
    expect(t:size()).to_be(750)
    check(t, "750 inserts")

    local r = t:range_query(100, 200)
    expect(r).to_have_length(101)
    expect(r[1][1]).to_be(100)
    expect(r[#r][1]).to_be(200)
    return Verdict.pass()
end)

-- ============================================================================
-- 13. Min / max after deletions
-- ============================================================================

suite:add("min-max/updates-after-deletions", function()
    local t = BTree.new()
    for _, k in ipairs({7, 3, 11, 1, 5, 9, 13}) do t:insert(k, k) end
    expect(t:min_key()).to_be(1)
    expect(t:max_key()).to_be(13)
    t:delete(1)
    expect(t:min_key()).to_be(3)
    t:delete(13)
    expect(t:max_key()).to_be(11)
    check(t, "min max")
    return Verdict.pass()
end)

-- ============================================================================
-- 14. Reverse-order insert
-- ============================================================================

suite:add("reverse-order/t3-produces-sorted-inorder", function()
    local t = BTree.new({ t = 3 })
    for k = 300, 1, -1 do t:insert(k, k) end
    expect(t:size()).to_be(300)
    check(t, "reverse inserts")
    local pairs_list = t:inorder()
    expect(pairs_list).to_have_length(300)
    for i, p in ipairs(pairs_list) do
        expect(p[1]).to_be(i)
    end
    return Verdict.pass()
end)

-- ============================================================================
-- 15. Insert -> delete all -> re-insert
-- ============================================================================

suite:add("reinsert/recovers-after-full-deletion", function()
    local t = BTree.new()
    for k = 1, 50 do t:insert(k, k) end
    for k = 1, 50 do t:delete(k) end
    expect(t:size()).to_be(0)
    check(t, "after all deletions")
    for k = 51, 100 do t:insert(k, k) end
    expect(t:size()).to_be(50)
    check(t, "after reinsert")
    expect(t:min_key()).to_be(51)
    expect(t:max_key()).to_be(100)
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
