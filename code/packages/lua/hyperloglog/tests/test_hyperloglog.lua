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

local module = require("coding_adventures.hyperloglog")
local HyperLogLog = module.HyperLogLog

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

local function assert_within(actual, expected, tolerance)
    expect(math.abs(actual - expected) <= tolerance).to_be(true)
end

test("HyperLogLog/counts_empty_and_repeated", function()
    local sketch = HyperLogLog.new()
    expect(sketch:count()).to_be(0)
    expect(sketch:is_empty()).to_be(true)

    for _ = 1, 1000 do
        sketch:add("same-value")
    end
    expect(sketch:count()).to_be(1)
    expect(sketch:is_empty()).to_be(false)
end)

test("HyperLogLog/estimates_distinct_cardinality", function()
    local sketch = HyperLogLog.new(10)
    for value = 1, 10000 do
        sketch:add("user-" .. value)
    end
    assert_within(sketch:count(), 10000, 1000)
end)

test("HyperLogLog/merges_disjoint_and_overlapping", function()
    local left = HyperLogLog.new(10)
    local right = HyperLogLog.new(10)
    for value = 1, 1000 do
        left:add("left-" .. value)
        right:add("right-" .. value)
    end

    local left_count = left:count()
    local merged = left:merge(right)
    expect(left:count()).to_be(left_count)
    assert_within(merged:count(), 2000, 300)

    local overlap = HyperLogLog.new(10)
    for value = 1, 1000 do
        overlap:add("left-" .. value)
    end
    assert_within(left:merge(overlap):count(), 1000, 150)
end)

test("HyperLogLog/reports_metadata_and_defensive_registers", function()
    local sketch = module.new(10)
    expect(sketch:precision()).to_be(10)
    expect(sketch:num_registers()).to_be(1024)
    expect(sketch:memory_bytes()).to_be(768)
    expect(math.abs(sketch:error_rate() - 0.0325) < 0.0001).to_be(true)

    local registers = sketch:registers()
    registers[1] = 99
    expect(sketch:registers()[1]).to_be(0)
    expect(tostring(sketch)).to_contain("precision=10")
end)

test("HyperLogLog/clears_state_and_validates_inputs", function()
    local sketch = HyperLogLog.new(4)
    sketch:add("value"):clear()
    expect(sketch:is_empty()).to_be(true)
    expect(#sketch).to_be(0)

    expect(function()
        HyperLogLog.new(3)
    end).to_throw("precision must be an integer between 4 and 16")
    expect(function()
        HyperLogLog.new(17)
    end).to_throw("precision must be an integer between 4 and 16")
    expect(function()
        HyperLogLog.new(4.5)
    end).to_throw("precision must be an integer between 4 and 16")
    expect(function()
        sketch:merge(HyperLogLog.new(5))
    end).to_throw("cannot merge HyperLogLog sketches with different precisions")
    expect(function()
        sketch:merge({})
    end).to_throw("other must be a HyperLogLog")
end)

test("HyperLogLog/hashes_deterministically", function()
    local left = HyperLogLog.new(8)
    local right = HyperLogLog.new(8)
    for value = 1, 100 do
        left:add("item-" .. value)
        right:add("item-" .. value)
    end
    expect(left:registers()).to_equal(right:registers())
end)

os.exit(Harness.run_main(suite), true)
