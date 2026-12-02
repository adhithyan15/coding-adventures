-- Tests for coding_adventures.immutable_list
--
-- Covers: empty, cons, is_empty, head, tail, length, to_array, from_array,
--         append, reverse, map, filter, foldl, nth
--
-- Lua 5.4 test_bootstrap suite.

package.path = table.concat({
    "../src/?.lua",
    "../src/?/init.lua",
    "../../test_bootstrap/src/?.lua",
    "../../test_bootstrap/src/?/init.lua",
    package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local List = require("coding_adventures.immutable_list")

local suite = Harness.Suite.new()

local function test(id, fn)
    suite:add(id, function(ctx)
        local ok, err = pcall(fn, ctx)
        if not ok then
            if getmetatable(err) == tb.Expect.AssertionError then
                return Verdict.fail("not-deep-equal", err.message)
            end
            error(err, 0)
        end
        return Verdict.pass()
    end)
end

-- ---------------------------------------------------------------------------
-- Version
-- ---------------------------------------------------------------------------

test("version/has_version", function()
    expect(List.VERSION).to_be_defined()
    expect(List.VERSION).to_be("0.1.0")
end)

-- ---------------------------------------------------------------------------
-- empty / is_empty
-- ---------------------------------------------------------------------------

test("empty/returns_empty_list", function()
    local e = List.empty()
    expect(List.is_empty(e)).to_be(true)
end)

test("empty/always_returns_same_sentinel", function()
    expect(List.empty()).to_be(List.empty())
end)

test("empty/is_empty_false_for_non_empty", function()
    local l = List.cons(1, List.empty())
    expect(List.is_empty(l)).to_be(false)
end)

-- ---------------------------------------------------------------------------
-- cons / head / tail
-- ---------------------------------------------------------------------------

test("cons/creates_list_with_head", function()
    local l = List.cons(42, List.empty())
    expect(List.head(l)).to_be(42)
end)

test("cons/creates_list_with_tail", function()
    local e = List.empty()
    local l = List.cons(42, e)
    expect(List.tail(l)).to_be(e)
end)

test("cons/head_of_single_element", function()
    local l = List.cons("hello", List.empty())
    expect(List.head(l)).to_be("hello")
end)

test("cons/tail_of_single_element_is_empty", function()
    local l = List.cons(1, List.empty())
    expect(List.is_empty(List.tail(l))).to_be(true)
end)

test("cons/chains_correctly", function()
    local l = List.cons(3, List.cons(2, List.cons(1, List.empty())))
    expect(List.head(l)).to_be(3)
    expect(List.head(List.tail(l))).to_be(2)
    expect(List.head(List.tail(List.tail(l)))).to_be(1)
    expect(List.is_empty(List.tail(List.tail(List.tail(l))))).to_be(true)
end)

test("cons/head_raises_on_empty", function()
    expect(function()
        List.head(List.empty())
    end).to_throw()
end)

test("cons/tail_raises_on_empty", function()
    expect(function()
        List.tail(List.empty())
    end).to_throw()
end)

-- ---------------------------------------------------------------------------
-- length
-- ---------------------------------------------------------------------------

test("length/empty_is_0", function()
    expect(List.length(List.empty())).to_be(0)
end)

test("length/single_is_1", function()
    local l = List.cons(99, List.empty())
    expect(List.length(l)).to_be(1)
end)

test("length/three_is_3", function()
    local l = List.cons(3, List.cons(2, List.cons(1, List.empty())))
    expect(List.length(l)).to_be(3)
end)

-- ---------------------------------------------------------------------------
-- to_array / from_array
-- ---------------------------------------------------------------------------

test("array/to_array_empty", function()
    local arr = List.to_array(List.empty())
    expect(#arr).to_be(0)
end)

test("array/to_array_preserves_order", function()
    local l = List.cons(3, List.cons(2, List.cons(1, List.empty())))
    local arr = List.to_array(l)
    expect(#arr).to_be(3)
    expect(arr[1]).to_be(3)
    expect(arr[2]).to_be(2)
    expect(arr[3]).to_be(1)
end)

test("array/from_array_empty", function()
    local l = List.from_array({})
    expect(List.is_empty(l)).to_be(true)
end)

test("array/from_array_head", function()
    local l = List.from_array({1, 2, 3})
    expect(List.head(l)).to_be(1)
end)

test("array/from_array_to_array_round_trip", function()
    local orig = {10, 20, 30, 40}
    local arr  = List.to_array(List.from_array(orig))
    expect(#arr).to_be(#orig)
    for i = 1, #orig do
        expect(arr[i]).to_be(orig[i])
    end
end)

test("array/from_array_length", function()
    local l = List.from_array({5, 6, 7, 8, 9})
    expect(List.length(l)).to_be(5)
end)

-- ---------------------------------------------------------------------------
-- append
-- ---------------------------------------------------------------------------

test("append/two_empty_lists", function()
    local result = List.append(List.empty(), List.empty())
    expect(List.is_empty(result)).to_be(true)
end)

test("append/empty_to_list", function()
    local l = List.from_array({1, 2, 3})
    local result = List.append(List.empty(), l)
    expect(List.length(result)).to_be(3)
    expect(List.head(result)).to_be(1)
end)

test("append/list_to_empty", function()
    local l = List.from_array({1, 2, 3})
    local result = List.append(l, List.empty())
    expect(List.length(result)).to_be(3)
    expect(List.head(result)).to_be(1)
end)

test("append/concatenates_two_lists", function()
    local a = List.from_array({1, 2})
    local b = List.from_array({3, 4})
    local result = List.to_array(List.append(a, b))
    expect(#result).to_be(4)
    expect(result[1]).to_be(1)
    expect(result[2]).to_be(2)
    expect(result[3]).to_be(3)
    expect(result[4]).to_be(4)
end)

-- ---------------------------------------------------------------------------
-- reverse
-- ---------------------------------------------------------------------------

test("reverse/empty_list", function()
    expect(List.is_empty(List.reverse(List.empty()))).to_be(true)
end)

test("reverse/single_element", function()
    local l = List.cons(42, List.empty())
    local r = List.reverse(l)
    expect(List.head(r)).to_be(42)
    expect(List.is_empty(List.tail(r))).to_be(true)
end)

test("reverse/reverses_order", function()
    local l = List.from_array({1, 2, 3})
    local r = List.to_array(List.reverse(l))
    expect(r[1]).to_be(3)
    expect(r[2]).to_be(2)
    expect(r[3]).to_be(1)
end)

test("reverse/double_reverse_round_trip", function()
    local orig = {10, 20, 30, 40, 50}
    local l    = List.from_array(orig)
    local arr  = List.to_array(List.reverse(List.reverse(l)))
    for i = 1, #orig do
        expect(arr[i]).to_be(orig[i])
    end
end)

-- ---------------------------------------------------------------------------
-- map
-- ---------------------------------------------------------------------------

test("map/empty_list", function()
    local result = List.map(List.empty(), function(x) return x * 2 end)
    expect(List.is_empty(result)).to_be(true)
end)

test("map/preserves_order", function()
    local l   = List.from_array({1, 2, 3})
    local res = List.to_array(List.map(l, function(x) return x * 2 end))
    expect(res[1]).to_be(2)
    expect(res[2]).to_be(4)
    expect(res[3]).to_be(6)
end)

test("map/does_not_mutate_original", function()
    local l = List.from_array({1, 2, 3})
    List.map(l, function(x) return x + 100 end)
    expect(List.head(l)).to_be(1)
end)

-- ---------------------------------------------------------------------------
-- filter
-- ---------------------------------------------------------------------------

test("filter/empty_list", function()
    local result = List.filter(List.empty(), function() return true end)
    expect(List.is_empty(result)).to_be(true)
end)

test("filter/keeps_matching_elements", function()
    local l   = List.from_array({1, 2, 3, 4, 5})
    local res = List.to_array(List.filter(l, function(x) return x % 2 == 0 end))
    expect(#res).to_be(2)
    expect(res[1]).to_be(2)
    expect(res[2]).to_be(4)
end)

test("filter/always_false_empty", function()
    local l   = List.from_array({1, 2, 3})
    local res = List.filter(l, function() return false end)
    expect(List.is_empty(res)).to_be(true)
end)

test("filter/always_true_all_elements", function()
    local l   = List.from_array({1, 2, 3})
    local res = List.filter(l, function() return true end)
    expect(List.length(res)).to_be(3)
end)

-- ---------------------------------------------------------------------------
-- foldl
-- ---------------------------------------------------------------------------

test("foldl/empty_returns_initial", function()
    local result = List.foldl(List.empty(), 99, function(acc, _) return acc end)
    expect(result).to_be(99)
end)

test("foldl/sums_numbers", function()
    local l = List.from_array({1, 2, 3, 4, 5})
    local sum = List.foldl(l, 0, function(acc, x) return acc + x end)
    expect(sum).to_be(15)
end)

test("foldl/builds_string_left_to_right", function()
    local l   = List.from_array({"a", "b", "c"})
    local str = List.foldl(l, "", function(acc, x) return acc .. x end)
    expect(str).to_be("abc")
end)

-- ---------------------------------------------------------------------------
-- nth
-- ---------------------------------------------------------------------------

test("nth/first_element", function()
    local l = List.from_array({10, 20, 30})
    expect(List.nth(l, 1)).to_be(10)
end)

test("nth/second_element", function()
    local l = List.from_array({10, 20, 30})
    expect(List.nth(l, 2)).to_be(20)
end)

test("nth/third_element", function()
    local l = List.from_array({10, 20, 30})
    expect(List.nth(l, 3)).to_be(30)
end)

test("nth/out_of_range_raises_error", function()
    local l = List.from_array({1, 2, 3})
    expect(function()
        List.nth(l, 4)
    end).to_throw()
end)

-- ---------------------------------------------------------------------------
-- Structural sharing
-- ---------------------------------------------------------------------------

test("sharing/cons_shares_tail", function()
    -- l1 and l2 share the same tail nodes (structural sharing)
    local shared = List.cons(1, List.empty())
    local l1 = List.cons(2, shared)
    local l2 = List.cons(3, shared)
    -- Both l1 and l2 point to the same `shared` node
    expect(List.tail(l1)).to_be(List.tail(l2))
end)

os.exit(Harness.run_main(suite), true)
