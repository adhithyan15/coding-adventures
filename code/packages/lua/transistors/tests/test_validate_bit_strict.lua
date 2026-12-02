-- Strict bit validation for transistors.types.validate_bit (LGE-ID-lua).
--
-- In Lua 5.3+ `1.0 == 1`, so an `==`-based validator silently accepts floats.
-- The cross-lane contract (LG02) rejects them; validate_bit must too.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local T = require("coding_adventures.transistors.types")
local cmos = require("coding_adventures.transistors.cmos_gates")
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

local hostile = setmetatable({}, {
    __eq = function() return true end,
    __tostring = function() error("__tostring must not be called") end,
    __index = function() error("__index must not be called") end,
})

local bad = {
    { "float-1.0", 1.0 }, { "float-0.0", 0.0 }, { "float--0.0", -0.0 },
    { "nan", 0 / 0 }, { "inf", math.huge }, { "-inf", -math.huge },
    { "string-1", "1" }, { "string-0", "0" }, { "true", true }, { "false", false },
    { "table", {} }, { "function", print }, { "coroutine", coroutine.create(print) },
    { "hostile-table", hostile }, { "2", 2 }, { "-1", -1 },
    { "mininteger", math.mininteger }, { "maxinteger", math.maxinteger },
}

test("validate_bit/accepts-integer-0-and-1", function()
    expect(T.validate_bit(0, "x")).to_be_nil()
    expect(T.validate_bit(1, "x")).to_be_nil()
end)

for _, case in ipairs(bad) do
    test("validate_bit/rejects-" .. case[1], function()
        local err = T.validate_bit(case[2], "x")
        expect(type(err)).to_be("string")
        expect(err:find("x must be 0 or 1", 1, true)).to_be_truthy()
    end)
end

test("validate_bit/rejects-nil", function()
    expect(type(T.validate_bit(nil, "x"))).to_be("string")
end)

test("validate_bit/cmos-gates-reject-1.0-and-0.0", function()
    local r, err = cmos.CMOSNand():evaluate_digital(1.0, 1)
    expect(r).to_be_nil()
    expect(type(err)).to_be("string")
    r, err = cmos.CMOSInverter():evaluate_digital(0.0)
    expect(r).to_be_nil()
    expect(type(err)).to_be("string")
end)

os.exit(Harness.run_main(suite), true)
