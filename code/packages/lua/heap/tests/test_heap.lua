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

local heap_module = require("coding_adventures.heap")
local MinHeap = heap_module.MinHeap
local MaxHeap = heap_module.MaxHeap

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

test("heap_module/exposes_version_and_classes", function()
    expect(heap_module.VERSION).to_be("0.1.0")
    expect(type(MinHeap)).to_be("table")
    expect(type(MaxHeap)).to_be("table")
end)

test("MinHeap/pops_ascending", function()
    local heap = MinHeap.new()
    for _, value in ipairs({5, 3, 8, 1, 4}) do
        heap:push(value)
    end

    expect(heap:peek()).to_be(1)
    expect(heap:pop()).to_be(1)
    expect(heap:pop()).to_be(3)
    expect(heap:pop()).to_be(4)
    expect(heap:pop()).to_be(5)
    expect(heap:pop()).to_be(8)
    expect(heap:pop()).to_be_nil()
end)

test("MinHeap/from_iterable", function()
    local heap = MinHeap.from_iterable({9, 2, 7, 1, 5})
    local popped = {}
    while not heap:is_empty() do
        popped[#popped + 1] = heap:pop()
    end

    expect(popped).to_equal({1, 2, 5, 7, 9})
end)

test("MinHeap/custom_comparators", function()
    local heap = MinHeap.new(function(left, right)
        if left[1] ~= right[1] then
            return left[1] < right[1] and -1 or 1
        end
        if left[2] ~= right[2] then
            return left[2] < right[2] and -1 or 1
        end
        return 0
    end)

    heap:push({1, "b"})
    heap:push({1, "a"})
    heap:push({0, "z"})

    expect(heap:pop()).to_equal({0, "z"})
    expect(heap:pop()).to_equal({1, "a"})
    expect(heap:pop()).to_equal({1, "b"})
end)

test("MaxHeap/pops_descending", function()
    local heap = MaxHeap.new()
    for _, value in ipairs({5, 3, 8, 1, 4}) do
        heap:push(value)
    end

    expect(heap:peek()).to_be(8)
    expect(heap:pop()).to_be(8)
    expect(heap:pop()).to_be(5)
    expect(heap:pop()).to_be(4)
    expect(heap:pop()).to_be(3)
    expect(heap:pop()).to_be(1)
    expect(heap:pop()).to_be_nil()
end)

test("empty_heap/reports_empty_state", function()
    local heap = MinHeap.new()
    expect(heap:is_empty()).to_be(true)
    expect(heap:len()).to_be(0)
    expect(heap:size()).to_be(0)
    expect(heap:peek()).to_be_nil()
    heap:push(42)
    expect(heap:is_empty()).to_be(false)
    expect(heap:len()).to_be(1)
    expect(heap:to_array()).to_equal({42})
end)

os.exit(Harness.run_main(suite), true)
