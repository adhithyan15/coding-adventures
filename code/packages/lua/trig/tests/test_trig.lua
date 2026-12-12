-- ============================================================================
-- Tests for trig -- Trigonometric functions from first principles
-- ============================================================================

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local trig = require("coding_adventures.trig")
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

local function approx_equal(a, b, tol)
    tol = tol or 1e-10
    return math.abs(a - b) < tol
end

-- ============================================================================
-- Constants
-- ============================================================================

test("constants/pi-double-precision", function()
    expect(approx_equal(trig.PI, math.pi)).to_be(true)
end)

test("constants/two-pi", function()
    expect(trig.TWO_PI).to_be(2 * trig.PI)
end)

test("constants/version", function()
    expect(trig.VERSION).to_be("0.3.0")
end)

-- ============================================================================
-- Sine Tests
-- ============================================================================

test("sin/0", function()
    expect(approx_equal(trig.sin(0), 0)).to_be(true)
end)

test("sin/pi-over-6", function()
    expect(approx_equal(trig.sin(trig.PI / 6), 0.5)).to_be(true)
end)

test("sin/pi-over-4", function()
    expect(approx_equal(trig.sin(trig.PI / 4), math.sqrt(2) / 2)).to_be(true)
end)

test("sin/pi-over-3", function()
    expect(approx_equal(trig.sin(trig.PI / 3), math.sqrt(3) / 2)).to_be(true)
end)

test("sin/pi-over-2", function()
    expect(approx_equal(trig.sin(trig.PI / 2), 1.0)).to_be(true)
end)

test("sin/pi", function()
    expect(approx_equal(trig.sin(trig.PI), 0.0)).to_be(true)
end)

test("sin/3pi-over-2", function()
    expect(approx_equal(trig.sin(3 * trig.PI / 2), -1.0)).to_be(true)
end)

test("sin/2pi", function()
    expect(approx_equal(trig.sin(trig.TWO_PI), 0.0)).to_be(true)
end)

test("sin/odd-symmetry", function()
    local test_values = {0.5, 1.0, trig.PI / 4, trig.PI / 3, trig.PI / 2, 2.0, 3.0}
    for _, x in ipairs(test_values) do
        expect(approx_equal(trig.sin(-x), -trig.sin(x))).to_be(true)
    end
end)

test("sin/large-positive-range-reduction", function()
    expect(approx_equal(trig.sin(1000 * trig.PI), 0.0)).to_be(true)
end)

test("sin/large-negative-range-reduction", function()
    expect(approx_equal(trig.sin(-1000 * trig.PI), 0.0)).to_be(true)
end)

test("sin/moderately-large-input", function()
    expect(approx_equal(trig.sin(100), math.sin(100), 1e-6)).to_be(true)
end)

test("sin/negative-pi-over-2", function()
    expect(approx_equal(trig.sin(-trig.PI / 2), -1.0)).to_be(true)
end)

test("sin/negative-pi", function()
    expect(approx_equal(trig.sin(-trig.PI), 0.0)).to_be(true)
end)

-- ============================================================================
-- Cosine Tests
-- ============================================================================

test("cos/0", function()
    expect(approx_equal(trig.cos(0), 1.0)).to_be(true)
end)

test("cos/pi-over-6", function()
    expect(approx_equal(trig.cos(trig.PI / 6), math.sqrt(3) / 2)).to_be(true)
end)

test("cos/pi-over-4", function()
    expect(approx_equal(trig.cos(trig.PI / 4), math.sqrt(2) / 2)).to_be(true)
end)

test("cos/pi-over-3", function()
    expect(approx_equal(trig.cos(trig.PI / 3), 0.5)).to_be(true)
end)

test("cos/pi-over-2", function()
    expect(approx_equal(trig.cos(trig.PI / 2), 0.0)).to_be(true)
end)

test("cos/pi", function()
    expect(approx_equal(trig.cos(trig.PI), -1.0)).to_be(true)
end)

test("cos/3pi-over-2", function()
    expect(approx_equal(trig.cos(3 * trig.PI / 2), 0.0)).to_be(true)
end)

test("cos/2pi", function()
    expect(approx_equal(trig.cos(trig.TWO_PI), 1.0)).to_be(true)
end)

test("cos/even-symmetry", function()
    local test_values = {0.5, 1.0, trig.PI / 4, trig.PI / 3, trig.PI / 2, 2.0, 3.0}
    for _, x in ipairs(test_values) do
        expect(approx_equal(trig.cos(-x), trig.cos(x))).to_be(true)
    end
end)

test("cos/negative-pi-over-2", function()
    expect(approx_equal(trig.cos(-trig.PI / 2), 0.0)).to_be(true)
end)

test("cos/negative-pi", function()
    expect(approx_equal(trig.cos(-trig.PI), -1.0)).to_be(true)
end)

-- ============================================================================
-- Pythagorean Identity
-- ============================================================================

test("pythagorean-identity/standard-angles", function()
    local angles = {
        0, trig.PI / 6, trig.PI / 4, trig.PI / 3, trig.PI / 2,
        trig.PI, 3 * trig.PI / 2, trig.TWO_PI,
        -trig.PI / 4, -trig.PI / 2, -trig.PI,
    }
    for _, x in ipairs(angles) do
        local s = trig.sin(x)
        local c = trig.cos(x)
        expect(approx_equal(s * s + c * c, 1.0)).to_be(true)
    end
end)

test("pythagorean-identity/arbitrary-angles", function()
    local angles = {0.1, 0.7, 1.5, 2.5, 5.0, 10.0, 42.0, -7.3}
    for _, x in ipairs(angles) do
        local s = trig.sin(x)
        local c = trig.cos(x)
        expect(approx_equal(s * s + c * c, 1.0)).to_be(true)
    end
end)

-- ============================================================================
-- Tangent Tests
-- ============================================================================

test("tan/0", function()
    expect(approx_equal(trig.tan(0), 0.0)).to_be(true)
end)

test("tan/pi-over-4", function()
    expect(approx_equal(trig.tan(trig.PI / 4), 1.0)).to_be(true)
end)

test("tan/pi", function()
    expect(approx_equal(trig.tan(trig.PI), 0.0)).to_be(true)
end)

test("tan/negative-pi-over-4", function()
    expect(approx_equal(trig.tan(-trig.PI / 4), -1.0)).to_be(true)
end)

test("tan/pi-over-6", function()
    expect(approx_equal(trig.tan(trig.PI / 6), 1.0 / math.sqrt(3))).to_be(true)
end)

test("tan/pi-over-3", function()
    expect(approx_equal(trig.tan(trig.PI / 3), math.sqrt(3))).to_be(true)
end)

test("tan/odd-symmetry", function()
    local test_values = {0.5, 1.0, trig.PI / 6, trig.PI / 4, trig.PI / 3}
    for _, x in ipairs(test_values) do
        expect(approx_equal(trig.tan(-x), -trig.tan(x))).to_be(true)
    end
end)

test("tan/large-near-pi-over-2", function()
    local val = math.abs(trig.tan(trig.PI / 2 - 1e-10))
    expect(val > 1e9).to_be(true)
end)

test("tan/equals-sin-over-cos", function()
    local angles = {0.1, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, -0.5, -1.0, -2.0}
    for _, x in ipairs(angles) do
        local expected = trig.sin(x) / trig.cos(x)
        expect(approx_equal(trig.tan(x), expected)).to_be(true)
    end
end)

-- ============================================================================
-- Angle Conversion Tests
-- ============================================================================

test("radians/0", function()
    expect(approx_equal(trig.radians(0), 0)).to_be(true)
end)

test("radians/90", function()
    expect(approx_equal(trig.radians(90), trig.PI / 2)).to_be(true)
end)

test("radians/180", function()
    expect(approx_equal(trig.radians(180), trig.PI)).to_be(true)
end)

test("radians/360", function()
    expect(approx_equal(trig.radians(360), trig.TWO_PI)).to_be(true)
end)

test("radians/-180", function()
    expect(approx_equal(trig.radians(-180), -trig.PI)).to_be(true)
end)

test("radians/45", function()
    expect(approx_equal(trig.radians(45), trig.PI / 4)).to_be(true)
end)

test("radians/30", function()
    expect(approx_equal(trig.radians(30), trig.PI / 6)).to_be(true)
end)

test("radians/60", function()
    expect(approx_equal(trig.radians(60), trig.PI / 3)).to_be(true)
end)

test("radians/270", function()
    expect(approx_equal(trig.radians(270), 3 * trig.PI / 2)).to_be(true)
end)

test("degrees/0", function()
    expect(approx_equal(trig.degrees(0), 0)).to_be(true)
end)

test("degrees/pi-over-2", function()
    expect(approx_equal(trig.degrees(trig.PI / 2), 90)).to_be(true)
end)

test("degrees/pi", function()
    expect(approx_equal(trig.degrees(trig.PI), 180)).to_be(true)
end)

test("degrees/2pi", function()
    expect(approx_equal(trig.degrees(trig.TWO_PI), 360)).to_be(true)
end)

test("degrees/negative-pi", function()
    expect(approx_equal(trig.degrees(-trig.PI), -180)).to_be(true)
end)

test("degrees/pi-over-4", function()
    expect(approx_equal(trig.degrees(trig.PI / 4), 45)).to_be(true)
end)

test("degrees/pi-over-6", function()
    expect(approx_equal(trig.degrees(trig.PI / 6), 30)).to_be(true)
end)

-- ============================================================================
-- Round-Trip Conversion Tests
-- ============================================================================

test("round-trip/degrees-radians-degrees", function()
    local test_values = {0, 30, 45, 60, 90, 120, 180, 270, 360, -45, -90}
    for _, deg in ipairs(test_values) do
        local got = trig.degrees(trig.radians(deg))
        expect(approx_equal(got, deg)).to_be(true)
    end
end)

test("round-trip/radians-degrees-radians", function()
    local test_values = {0, trig.PI / 6, trig.PI / 4, trig.PI / 3, trig.PI / 2, trig.PI, -trig.PI / 4}
    for _, rad in ipairs(test_values) do
        local got = trig.radians(trig.degrees(rad))
        expect(approx_equal(got, rad)).to_be(true)
    end
end)

-- ============================================================================
-- Cross-Validation Against math Library
-- ============================================================================

test("cross-validation/sin-matches-math-sin", function()
    for i = -31, 31 do
        local x = i * 0.1 * trig.PI
        expect(approx_equal(trig.sin(x), math.sin(x), 1e-8)).to_be(true)
    end
end)

test("cross-validation/cos-matches-math-cos", function()
    for i = -31, 31 do
        local x = i * 0.1 * trig.PI
        expect(approx_equal(trig.cos(x), math.cos(x), 1e-8)).to_be(true)
    end
end)

test("cross-validation/tan-matches-math-tan", function()
    local safe_angles = {0, 0.1, 0.5, 1.0, -0.5, -1.0, 2.0, 2.5, 3.0, -2.0}
    for _, x in ipairs(safe_angles) do
        expect(approx_equal(trig.tan(x), math.tan(x), 1e-8)).to_be(true)
    end
end)

-- ============================================================================
-- Complementary Angle Identity
-- ============================================================================

test("complementary/sin-equals-cos-complement", function()
    local angles = {0, 0.3, 0.7, 1.0, trig.PI / 6, trig.PI / 4, trig.PI / 3}
    for _, x in ipairs(angles) do
        expect(approx_equal(trig.sin(x), trig.cos(trig.PI / 2 - x))).to_be(true)
    end
end)

test("complementary/cos-equals-sin-complement", function()
    local angles = {0, 0.3, 0.7, 1.0, trig.PI / 6, trig.PI / 4, trig.PI / 3}
    for _, x in ipairs(angles) do
        expect(approx_equal(trig.cos(x), trig.sin(trig.PI / 2 - x))).to_be(true)
    end
end)

-- ============================================================================
-- Double Angle Identities
-- ============================================================================

test("double-angle/sin-2x", function()
    local angles = {0.1, 0.5, 1.0, trig.PI / 6, trig.PI / 4, trig.PI / 3, -0.7, 2.0}
    for _, x in ipairs(angles) do
        local lhs = trig.sin(2 * x)
        local rhs = 2 * trig.sin(x) * trig.cos(x)
        expect(approx_equal(lhs, rhs)).to_be(true)
    end
end)

test("double-angle/cos-2x", function()
    local angles = {0.1, 0.5, 1.0, trig.PI / 6, trig.PI / 4, trig.PI / 3, -0.7, 2.0}
    for _, x in ipairs(angles) do
        local lhs = trig.cos(2 * x)
        local rhs = trig.cos(x)^2 - trig.sin(x)^2
        expect(approx_equal(lhs, rhs)).to_be(true)
    end
end)

-- ============================================================================
-- sqrt tests
-- ============================================================================

test("sqrt/0", function()
    expect(trig.sqrt(0)).to_be(0.0)
end)

test("sqrt/1", function()
    expect(approx_equal(trig.sqrt(1), 1.0)).to_be(true)
end)

test("sqrt/4", function()
    expect(approx_equal(trig.sqrt(4), 2.0)).to_be(true)
end)

test("sqrt/9", function()
    expect(approx_equal(trig.sqrt(9), 3.0)).to_be(true)
end)

test("sqrt/2", function()
    expect(approx_equal(trig.sqrt(2), 1.41421356237)).to_be(true)
end)

test("sqrt/0.25", function()
    expect(approx_equal(trig.sqrt(0.25), 0.5)).to_be(true)
end)

test("sqrt/1e10", function()
    expect(approx_equal(trig.sqrt(1e10), 1e5, 1e-4)).to_be(true)
end)

test("sqrt/full-binary64-range-and-specials", function()
    local function relative(actual, expected)
        return math.abs(actual - expected) / math.abs(expected) <= 1e-12
    end
    expect(relative(trig.sqrt(1e-100), 1e-50)).to_be(true)
    expect(relative(trig.sqrt(5e-324), 2.2227587494850775e-162)).to_be(true)
    expect(relative(trig.sqrt(1.7976931348623157e308), 1.3407807929942596e154)).to_be(true)
    expect(1 / trig.sqrt(-0.0)).to_be(-math.huge)
    expect(trig.sqrt(math.huge)).to_be(math.huge)
    local nan = trig.sqrt(0 / 0)
    expect(nan).to_be_nan()
end)

test("sqrt/roundtrip", function()
    local s = trig.sqrt(2)
    expect(approx_equal(s * s, 2.0)).to_be(true)
end)

test("sqrt/negative-raises", function()
    expect(function() trig.sqrt(-1) end).to_throw()
end)

-- ============================================================================
-- atan tests
-- ============================================================================

test("atan/0", function()
    expect(trig.atan(0)).to_be(0.0)
    expect(math.type(trig.atan(0))).to_be("float")
end)

test("atan/preserves-tiny-and-negative-zero", function()
    expect(1.0 / trig.atan(-0.0)).to_be(-math.huge)
    expect(trig.atan(2.0 ^ -30)).to_be(2.0 ^ -30)
    expect(trig.atan(5e-324)).to_be(5e-324)
    expect(trig.atan(-5e-324)).to_be(-5e-324)
end)

test("atan/1", function()
    expect(approx_equal(trig.atan(1), trig.PI / 4)).to_be(true)
end)

test("atan/-1", function()
    expect(approx_equal(trig.atan(-1), -trig.PI / 4)).to_be(true)
end)

test("atan/sqrt-3", function()
    expect(approx_equal(trig.atan(trig.sqrt(3)), trig.PI / 3)).to_be(true)
end)

test("atan/1-over-sqrt-3", function()
    expect(approx_equal(trig.atan(1.0 / trig.sqrt(3)), trig.PI / 6)).to_be(true)
end)

test("atan/large-positive", function()
    expect(approx_equal(trig.atan(1e10), trig.PI / 2, 1e-5)).to_be(true)
end)

test("atan/large-negative", function()
    expect(approx_equal(trig.atan(-1e10), -trig.PI / 2, 1e-5)).to_be(true)
end)

test("atan/tan-roundtrip", function()
    expect(approx_equal(trig.atan(trig.tan(trig.PI / 4)), trig.PI / 4)).to_be(true)
end)

-- ============================================================================
-- atan2 tests
-- ============================================================================

test("atan2/positive-x-axis", function()
    expect(approx_equal(trig.atan2(0, 1), 0.0)).to_be(true)
end)

test("atan2/positive-y-axis", function()
    expect(approx_equal(trig.atan2(1, 0), trig.PI / 2)).to_be(true)
end)

test("atan2/negative-x-axis", function()
    expect(approx_equal(trig.atan2(0, -1), trig.PI)).to_be(true)
end)

test("atan2/negative-y-axis", function()
    expect(approx_equal(trig.atan2(-1, 0), -trig.PI / 2)).to_be(true)
end)

test("atan2/q1", function()
    expect(approx_equal(trig.atan2(1, 1), trig.PI / 4)).to_be(true)
end)

test("atan2/q2", function()
    expect(approx_equal(trig.atan2(1, -1), 3 * trig.PI / 4)).to_be(true)
end)

test("atan2/q3", function()
    expect(approx_equal(trig.atan2(-1, -1), -3 * trig.PI / 4)).to_be(true)
end)

test("atan2/q4", function()
    expect(approx_equal(trig.atan2(-1, 1), -trig.PI / 4)).to_be(true)
end)

os.exit(Harness.run_main(suite), true)
