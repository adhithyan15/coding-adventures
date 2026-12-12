package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local norm = require("coding_adventures.feature_normalization")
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

local function near(a, b, tol)
    tol = tol or 1e-9
    return math.abs(a - b) <= tol
end

local function sample_rows()
    return {
        {1000.0, 3.0, 1.0},
        {1500.0, 4.0, 0.0},
        {2000.0, 5.0, 1.0},
    }
end

test("standard/standardizes-columns", function()
    local rows = sample_rows()
    local scaler = norm.fit_standard_scaler(rows)
    expect(near(scaler.means[1], 1500.0)).to_be(true)
    expect(near(scaler.means[2], 4.0)).to_be(true)

    local transformed = norm.transform_standard(rows, scaler)
    expect(near(transformed[1][1], -1.224744871391589)).to_be(true)
    expect(near(transformed[2][1], 0.0)).to_be(true)
    expect(near(transformed[3][1], 1.224744871391589)).to_be(true)
end)

test("min-max/scales-columns", function()
    local rows = sample_rows()
    local transformed = norm.transform_min_max(rows, norm.fit_min_max_scaler(rows))
    expect(transformed[1][1]).to_be(0.0)
    expect(transformed[2][1]).to_be(0.5)
    expect(transformed[3][1]).to_be(1.0)
    expect(transformed[2][3]).to_be(0.0)
end)

test("constant/maps-constant-columns-to-zero", function()
    local constant = {{1.0, 7.0}, {2.0, 7.0}}
    expect(norm.transform_standard(constant, norm.fit_standard_scaler(constant))[1][2]).to_be(0.0)
    expect(norm.transform_min_max(constant, norm.fit_min_max_scaler(constant))[1][2]).to_be(0.0)
end)

os.exit(Harness.run_main(suite), true)
