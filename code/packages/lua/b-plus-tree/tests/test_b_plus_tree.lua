-- tests/test_b_plus_tree.lua — Comprehensive tests for the B+ Tree (DT12)
-- =========================================================================
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local BPlusTree = require("coding_adventures.b_plus_tree")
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

--- Assert that full_scan() returns a sorted list with the right count.
local function check_list(tree, label)
    local all  = tree:full_scan()
    local size = tree:size()
    expect(#all).to_be(size)
    for i = 2, #all do
        if not (all[i][1] > all[i - 1][1]) then
            error("linked list out of order at index " .. i .. ": " .. (label or ""), 2)
        end
    end
end

local function make_basic_t2()
    local t = BPlusTree.new({ t = 2 })
    local pairs_list = {{10, "ten"}, {20, "twenty"}, {5, "five"}, {15, "fifteen"}, {25, "twenty-five"}}
    for _, p in ipairs(pairs_list) do t:insert(p[1], p[2]) end
    return t
end

local function make_range_tree()
    local t = BPlusTree.new()
    for i = 1, 20 do t:insert(i, "v" .. i) end
    return t
end

local suite = Harness.Suite.new()

-- ============================================================================
-- 1. Empty tree
-- ============================================================================

suite:add("empty-tree/size-is-0", function()
    local t = BPlusTree.new()
    expect(t:size()).to_be(0)
    return Verdict.pass()
end)

suite:add("empty-tree/height-is-0", function()
    local t = BPlusTree.new()
    expect(t:height()).to_be(0)
    return Verdict.pass()
end)

suite:add("empty-tree/search-returns-nil", function()
    local t = BPlusTree.new()
    expect(t:search(42)).to_be_nil()
    return Verdict.pass()
end)

suite:add("empty-tree/min-key-returns-nil", function()
    local t = BPlusTree.new()
    expect(t:min_key()).to_be_nil()
    return Verdict.pass()
end)

suite:add("empty-tree/max-key-returns-nil", function()
    local t = BPlusTree.new()
    expect(t:max_key()).to_be_nil()
    return Verdict.pass()
end)

suite:add("empty-tree/full-scan-returns-empty-list", function()
    local t = BPlusTree.new()
    expect(t:full_scan()).to_equal({})
    return Verdict.pass()
end)

suite:add("empty-tree/range-scan-returns-empty-list", function()
    local t = BPlusTree.new()
    expect(t:range_scan(1, 10)).to_equal({})
    return Verdict.pass()
end)

suite:add("empty-tree/delete-returns-false", function()
    local t = BPlusTree.new()
    expect(t:delete(1)).to_be(false)
    return Verdict.pass()
end)

suite:add("empty-tree/is-valid", function()
    local t = BPlusTree.new()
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

suite:add("basic-t2/linked-list-intact", function()
    local t = make_basic_t2()
    check_list(t, "after inserts")
    return Verdict.pass()
end)

-- ============================================================================
-- 3. Upsert — inserting an existing key updates the value
-- ============================================================================

suite:add("upsert/updates-value-without-changing-size", function()
    local t = BPlusTree.new()
    t:insert(1, "one")
    t:insert(1, "ONE")
    expect(t:size()).to_be(1)
    expect(t:search(1)).to_be("ONE")
    check(t, "upsert")
    return Verdict.pass()
end)

-- ============================================================================
-- 4. Full scan is sorted
-- ============================================================================

suite:add("full-scan/returns-all-pairs-in-ascending-order", function()
    local t = BPlusTree.new({ t = 3 })
    for _, k in ipairs({50, 10, 80, 30, 60, 5, 25, 55, 75, 90}) do
        t:insert(k, k * 2)
    end
    local pairs_list = t:full_scan()
    expect(pairs_list).to_have_length(10)
    for i = 2, #pairs_list do
        expect(pairs_list[i][1] > pairs_list[i - 1][1]).to_be(true)
    end
    for _, p in ipairs(pairs_list) do
        expect(p[2]).to_be(p[1] * 2)
    end
    check(t,      "full_scan")
    check_list(t, "full_scan")
    return Verdict.pass()
end)

-- ============================================================================
-- 5. Range scan — uses the leaf linked list
-- ============================================================================

suite:add("range-scan/range-5-to-10", function()
    local t = make_range_tree()
    local r = t:range_scan(5, 10)
    expect(r).to_have_length(6)
    for j, p in ipairs(r) do
        expect(p[1]).to_be(4 + j)
        expect(p[2]).to_be("v" .. p[1])
    end
    return Verdict.pass()
end)

suite:add("range-scan/empty-range-returns-empty-list", function()
    local t = make_range_tree()
    expect(t:range_scan(100, 200)).to_equal({})
    return Verdict.pass()
end)

suite:add("range-scan/single-element-range", function()
    local t = make_range_tree()
    local r = t:range_scan(7, 7)
    expect(r).to_have_length(1)
    expect(r[1][1]).to_be(7)
    return Verdict.pass()
end)

suite:add("range-scan/is-valid", function()
    local t = make_range_tree()
    check(t, "range_scan")
    return Verdict.pass()
end)

suite:add("range-scan/linked-list-intact", function()
    local t = make_range_tree()
    check_list(t, "range_scan")
    return Verdict.pass()
end)

-- ============================================================================
-- 6. Linked list integrity after inserts
-- ============================================================================

suite:add("linked-list/maintains-list-at-every-insert-step", function()
    local t = BPlusTree.new({ t = 2 })
    for _, k in ipairs({30, 10, 50, 5, 20, 40, 60, 15, 25, 35, 45, 55}) do
        t:insert(k, k)
        check(t,      "insert " .. k)
        check_list(t, "insert " .. k)
    end
    return Verdict.pass()
end)

-- ============================================================================
-- 7. Delete — leaf deletion
-- ============================================================================

suite:add("delete-leaf/removes-key-and-updates-size", function()
    local t = BPlusTree.new()
    for _, k in ipairs({10, 20, 5, 15, 25}) do t:insert(k, k) end
    expect(t:delete(5)).to_be(true)
    expect(t:size()).to_be(4)
    expect(t:search(5)).to_be_nil()
    expect(t:delete(99)).to_be(false)
    check(t,      "delete leaf")
    check_list(t, "delete leaf")
    return Verdict.pass()
end)

-- ============================================================================
-- 8. Delete until empty
-- ============================================================================

suite:add("delete-until-empty/maintains-validity-at-every-step", function()
    local t = BPlusTree.new()
    for k = 1, 10 do t:insert(k, k) end
    for k = 1, 10 do
        t:delete(k)
        check(t,      "after delete " .. k)
        check_list(t, "after delete " .. k)
    end
    expect(t:size()).to_be(0)
    expect(t:min_key()).to_be_nil()
    expect(t:max_key()).to_be_nil()
    return Verdict.pass()
end)

-- ============================================================================
-- 9. Delete all cases (1..30 then specific order)
-- ============================================================================

suite:add("delete-all-cases/handles-all-deletion-sub-cases", function()
    local t = BPlusTree.new({ t = 2 })
    for k = 1, 30 do t:insert(k, k) end
    check(t, "after 30 inserts")

    local order = {15, 1, 30, 10, 20, 5, 25, 8, 22, 3, 17, 28}
    for _, k in ipairs(order) do
        expect(t:delete(k)).to_be(true)
        expect(t:search(k)).to_be_nil()
        check(t,      "after delete " .. k)
        check_list(t, "after delete " .. k)
    end
    expect(t:size()).to_be(30 - 12)
    return Verdict.pass()
end)

-- ============================================================================
-- 10. Large-scale — 500 keys, t=2
-- ============================================================================

suite:add("large-scale/t2-500-keys-insert-search-delete", function()
    local t = BPlusTree.new({ t = 2 })
    local keys = {}
    for i = 1, 500 do keys[i] = i end
    for i = 500, 2, -1 do
        local j = math.random(i)
        keys[i], keys[j] = keys[j], keys[i]
    end
    for _, k in ipairs(keys) do t:insert(k, k * 3) end
    expect(t:size()).to_be(500)
    check(t,      "500 inserts")
    check_list(t, "500 inserts")
    expect(t:min_key()).to_be(1)
    expect(t:max_key()).to_be(500)
    for k = 1, 500 do
        expect(t:search(k)).to_be(k * 3)
    end
    for k = 1, 500, 2 do t:delete(k) end
    expect(t:size()).to_be(250)
    check(t,      "after deleting 250 keys")
    check_list(t, "after deleting 250 keys")
    return Verdict.pass()
end)

-- ============================================================================
-- 11. Large-scale — 600 keys, t=3
-- ============================================================================

suite:add("large-scale/t3-600-keys-full-scan-and-range-scan", function()
    local t = BPlusTree.new({ t = 3 })
    for k = 1, 600 do t:insert(k, k) end
    expect(t:size()).to_be(600)
    check(t, "600 inserts")

    local all = t:full_scan()
    expect(all).to_have_length(600)
    for i, p in ipairs(all) do expect(p[1]).to_be(i) end

    local r = t:range_scan(200, 400)
    expect(r).to_have_length(201)
    expect(r[1][1]).to_be(200)
    expect(r[#r][1]).to_be(400)

    for k = 2, 600, 2 do t:delete(k) end
    expect(t:size()).to_be(300)
    check(t,      "after halving")
    check_list(t, "after halving")
    return Verdict.pass()
end)

-- ============================================================================
-- 12. Large-scale — 750 keys, t=5
-- ============================================================================

suite:add("large-scale/t5-750-keys-range-scan", function()
    local t = BPlusTree.new({ t = 5 })
    for k = 1, 750 do t:insert(k, "key" .. k) end
    expect(t:size()).to_be(750)
    check(t,      "750 inserts")
    check_list(t, "750 inserts")

    local r = t:range_scan(100, 200)
    expect(r).to_have_length(101)
    expect(r[1][1]).to_be(100)
    expect(r[#r][1]).to_be(200)
    return Verdict.pass()
end)

-- ============================================================================
-- 13. Min / max after deletions
-- ============================================================================

suite:add("min-max/updates-after-deletions", function()
    local t = BPlusTree.new()
    for _, k in ipairs({7, 3, 11, 1, 5, 9, 13}) do t:insert(k, k) end
    expect(t:min_key()).to_be(1)
    expect(t:max_key()).to_be(13)
    t:delete(1)
    expect(t:min_key()).to_be(3)
    t:delete(13)
    expect(t:max_key()).to_be(11)
    check(t,      "min max")
    check_list(t, "min max")
    return Verdict.pass()
end)

-- ============================================================================
-- 14. Reverse-order insert
-- ============================================================================

suite:add("reverse-order/t3-produces-sorted-full-scan", function()
    local t = BPlusTree.new({ t = 3 })
    for k = 300, 1, -1 do t:insert(k, k) end
    expect(t:size()).to_be(300)
    check(t,      "reverse inserts")
    check_list(t, "reverse inserts")
    local pairs_list = t:full_scan()
    expect(pairs_list).to_have_length(300)
    for i, p in ipairs(pairs_list) do expect(p[1]).to_be(i) end
    return Verdict.pass()
end)

-- ============================================================================
-- 15. Insert -> delete all -> re-insert
-- ============================================================================

suite:add("reinsert/recovers-after-full-deletion", function()
    local t = BPlusTree.new()
    for k = 1, 50 do t:insert(k, k) end
    for k = 1, 50 do t:delete(k) end
    expect(t:size()).to_be(0)
    check(t,      "after all deletions")
    check_list(t, "after all deletions")

    for k = 51, 100 do t:insert(k, k) end
    expect(t:size()).to_be(50)
    check(t,      "after reinsert")
    check_list(t, "after reinsert")
    expect(t:min_key()).to_be(51)
    expect(t:max_key()).to_be(100)
    return Verdict.pass()
end)

-- ============================================================================
-- 16. Cross-leaf range scan
-- ============================================================================

suite:add("cross-leaf-range-scan/spans-multiple-leaf-nodes", function()
    local t = BPlusTree.new({ t = 2 })
    for i = 1, 20 do t:insert(i * 10, i * 10) end
    local r = t:range_scan(30, 150)
    expect(r).to_have_length(13)   -- 30,40,50,60,70,80,90,100,110,120,130,140,150
    expect(r[1][1]).to_be(30)
    expect(r[#r][1]).to_be(150)
    check(t, "cross-leaf range")
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
