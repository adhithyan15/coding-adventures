package.path = table.concat({
  "../src/?.lua",
  "../src/?/init.lua",
  "../../test_bootstrap/src/?.lua",
  "../../test_bootstrap/src/?/init.lua",
  package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, expect = tb.Harness, tb.Verdict, tb.Expect.expect

local module = require("coding_adventures.skip_list")
local SkipList = module.SkipList

local suite = Harness.Suite.new()

local function test(id, fn)
  suite:add(id, function(ctx)
    local ok, err = pcall(fn, ctx)
    if ok then
      return Verdict.pass()
    end
    if type(err) == "table" and err.name == "AssertionError" then
      return Verdict.fail("not-deep-equal", tostring(err))
    end
    error(err, 0)
  end)
end

test("basics/inserts_updates_searches_and_tracks_membership", function()
  local list = SkipList.new()
  expect(list:insert(5, "five")).to_be(true)
  expect(list:insert(2, "two")).to_be(true)
  expect(list:insert(8, "eight")).to_be(true)
  expect(list:insert(5, "FIVE")).to_be(false)

  expect(list:search(5)).to_be("FIVE")
  expect(list:get(2)).to_be("two")
  expect(list:search(99)).to_be_nil()
  expect(list:contains(8)).to_be(true)
  expect(list:has(2)).to_be(true)
  expect(list:contains(7)).to_be(false)
  expect(list:size()).to_be(3)
  expect(list:length()).to_be(3)
  expect(#list).to_be(3)
  expect(list:is_valid_skip_list()).to_be(true)
end)

test("basics/distinguishes_nil_values_from_missing_keys", function()
  local list = SkipList.new()
  list:insert(7, nil)
  expect(list:contains(7)).to_be(true)
  expect(list:search(7)).to_be_nil()
  expect(list:contains(8)).to_be(false)
  expect(list:is_valid_skip_list()).to_be(true)
end)

test("basics/deletes_existing_keys_and_preserves_absent_keys", function()
  local list = module.from_entries({{1, "one"}, {2, "two"}, {3, "three"}})
  expect(list:delete(2)).to_be(true)
  expect(list:remove(2)).to_be(false)
  expect(list:delete(nil)).to_be(false)
  expect(list:to_list()).to_equal({1, 3})
  expect(list:size()).to_be(2)
  expect(list:is_valid_skip_list()).to_be(true)
end)

test("order_queries/iterates_in_sorted_order_and_returns_defensive_snapshots", function()
  local list = SkipList.from_entries({{5, "e"}, {1, "a"}, {3, "c"}, {9, "i"}})
  expect(list:to_sorted_array()).to_equal({1, 3, 5, 9})
  expect(list:entries()).to_equal({{1, "a"}, {3, "c"}, {5, "e"}, {9, "i"}})

  local iterated = {}
  for key, value in list:iterator() do
    iterated[#iterated + 1] = key .. value
  end
  expect(iterated).to_equal({"1a", "3c", "5e", "9i"})

  local snapshot = list:to_list()
  snapshot[1] = 999
  expect(list:to_list()).to_equal({1, 3, 5, 9})
  expect(tostring(list)).to_be("SkipList([1, 3, 5, 9])")
end)

test("order_queries/supports_boundaries_zero_based_rank_and_selection", function()
  local list = SkipList.from_entries({{10, 1}, {20, 2}, {30, 3}, {40, 4}})
  expect(list:min()).to_be(10)
  expect(list:max()).to_be(40)
  expect(list:rank(10)).to_be(0)
  expect(list:rank(30)).to_be(2)
  expect(list:rank(25)).to_be_nil()
  expect(list:by_rank(0)).to_be(10)
  expect(list:by_rank(3)).to_be(40)
  expect(list:by_rank(-1)).to_be_nil()
  expect(list:by_rank(4)).to_be_nil()
  expect(list:kth_smallest(3)).to_be(30)
  expect(list:kth_smallest(0)).to_be_nil()
end)

test("order_queries/returns_inclusive_and_exclusive_entry_ranges", function()
  local list = SkipList.from_entries({{5, 50}, {12, 120}, {20, 200}, {37, 370}, {42, 420}})
  expect(list:range_query(12, 37)).to_equal({{12, 120}, {20, 200}, {37, 370}})
  expect(list:range(12, 37, false)).to_equal({{20, 200}})
  expect(list:range(50, 10)).to_equal({})
  expect(list:range(100, 200)).to_equal({})
end)

test("order_queries/handles_empty_state", function()
  local list = SkipList.new()
  expect(list:is_empty()).to_be(true)
  expect(list:min()).to_be_nil()
  expect(list:max()).to_be_nil()
  expect(list:by_rank(0)).to_be_nil()
  expect(list:entries()).to_equal({})
  expect(tostring(list)).to_be("SkipList([])")
  expect(list:is_valid_skip_list()).to_be(true)
end)

test("configuration/supports_custom_comparators", function()
  local function by_length(left, right)
    if #left ~= #right then
      return #left - #right
    end
    return module.default_compare(left, right)
  end
  local list = SkipList.new(8, 0.5, by_length, 9)
  list:insert("banana", 6)
  list:insert("fig", 3)
  list:insert("apple", 5)

  expect(list:to_list()).to_equal({"fig", "apple", "banana"})
  expect(list:by_rank(1)).to_be("apple")
  expect(list:is_valid_skip_list()).to_be(true)
end)

test("configuration/stores_deterministic_parameters", function()
  local list = SkipList.new(8, 0.75, nil, 42)
  expect(list:max_level()).to_be(8)
  expect(list:probability()).to_be(0.75)
  for value = 1, 50 do
    list:insert(value, value * 2)
  end
  expect(list:current_level() >= 1).to_be(true)
  expect(list:current_level() <= 8).to_be(true)
  expect(list:is_valid_skip_list()).to_be(true)
end)

test("configuration/preserves_spans_through_mutation_sequence", function()
  local list = SkipList.new(16, 0.5, nil, 7)
  local expected = {}
  for index = 1, 200 do
    local key = (index * 73) % 211
    list:insert(key, index)
    expected[key] = true
    expect(list:is_valid_skip_list()).to_be(true)
  end
  for key = 1, 209, 3 do
    list:delete(key)
    expected[key] = nil
    expect(list:is_valid_skip_list()).to_be(true)
  end

  local sorted = {}
  for key in pairs(expected) do
    sorted[#sorted + 1] = key
  end
  table.sort(sorted)
  expect(list:to_list()).to_equal(sorted)
  for rank, key in ipairs(sorted) do
    expect(list:rank(key)).to_be(rank - 1)
    expect(list:by_rank(rank - 1)).to_be(key)
  end
end)

test("configuration/validates_public_inputs", function()
  expect(function() SkipList.new(0) end).to_throw("max_level must be a positive integer")
  expect(function() SkipList.new(4, 1) end).to_throw("probability must be between 0 and 1")
  expect(function() SkipList.new(4, 0.5, "compare") end).to_throw("compare must be a function")
  expect(function() SkipList.new(4, 0.5, nil, 1.5) end).to_throw("seed must be an integer")
  expect(function() SkipList.new():insert(nil) end).to_throw("key must not be nil")
  expect(function() SkipList.from_entries("entries") end).to_throw("entries must be a table")
  expect(function() SkipList.new():range(nil, 1) end).to_throw("minimum must not be nil")
  expect(function() SkipList.new():range(1, nil) end).to_throw("maximum must not be nil")
  expect(function() SkipList.new():range(1, 2, "yes") end).to_throw("inclusive must be a boolean")
end)

os.exit(Harness.run_main(suite), true)
