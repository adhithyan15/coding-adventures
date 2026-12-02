-- ============================================================================
-- Tests for activation_functions — sigmoid, relu, tanh, elu, softmax
-- ============================================================================
--
-- ## Testing Strategy
--
-- For each activation function we verify:
--
--   1. A golden value computed by hand or against a trusted reference
--      (Python's scipy/numpy, Wolfram Alpha, etc.).
--   2. Edge cases: zero input, very large positive, very large negative.
--   3. Monotonicity / sign checks where applicable.
--   4. Consistency between the function and its derivative:
--      finite-difference numerical gradient should match the analytical
--      gradient to within 1e-5.
--
-- ## Finite Difference Check
--
-- For any function f, the central-difference formula approximates f'(x):
--
--     f'(x) ≈ (f(x + h) − f(x − h)) / (2h)    with h = 1e-5
--
-- We compare this to the analytical derivative. A match within 1e-5 confirms
-- the derivative implementation is correct.
--
-- ## Tolerance
--
-- All floating-point comparisons use a tolerance of 1e-9 unless otherwise
-- noted. This is well within the precision of IEEE 754 double arithmetic.
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local af = require("coding_adventures.activation_functions")
local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

-- ============================================================================
-- Helpers
-- ============================================================================

--- near(a, b, tol) — true if |a - b| < tol
local function near(a, b, tol)
    tol = tol or 1e-9
    return math.abs(a - b) < tol
end

--- near_table(a, b, tol) — true if two tables are element-wise near
local function near_table(a, b, tol)
    if #a ~= #b then return false end
    for i = 1, #a do
        if not near(a[i], b[i], tol) then return false end
    end
    return true
end

--- sum(t) — sum of all elements in table t
local function sum(t)
    local s = 0.0
    for _, v in ipairs(t) do s = s + v end
    return s
end

--- fd_derivative(f, x, h) — finite-difference derivative of f at x
-- Uses the central difference formula for better accuracy than one-sided.
local function fd_derivative(f, x, h)
    h = h or 1e-5
    return (f(x + h) - f(x - h)) / (2.0 * h)
end

local suite = Harness.Suite.new()

-- ============================================================================
-- LINEAR
-- ============================================================================

suite:add("linear/returns-input-unchanged", function()
    expect(near(af.linear(-3), -3.0)).to_be(true)
    expect(near(af.linear(0), 0.0)).to_be(true)
    expect(near(af.linear(5), 5.0)).to_be(true)
    return Verdict.pass()
end)

suite:add("linear-derivative/returns-1-everywhere", function()
    for _, x in ipairs({-3, 0, 5}) do
        expect(near(af.linear_derivative(x), 1.0)).to_be(true)
    end
    return Verdict.pass()
end)

-- ============================================================================
-- SIGMOID
-- ============================================================================

suite:add("sigmoid/returns-0.5-at-zero", function()
    expect(near(af.sigmoid(0), 0.5)).to_be(true)
    return Verdict.pass()
end)

suite:add("sigmoid/approaches-1-for-large-positive-x", function()
    expect(near(af.sigmoid(100), 1.0, 1e-6)).to_be(true)
    return Verdict.pass()
end)

suite:add("sigmoid/approaches-0-for-large-negative-x", function()
    expect(near(af.sigmoid(-100), 0.0, 1e-6)).to_be(true)
    return Verdict.pass()
end)

suite:add("sigmoid/clamps-below-neg-709-to-zero", function()
    expect(af.sigmoid(-710)).to_be(0.0)
    return Verdict.pass()
end)

suite:add("sigmoid/clamps-above-709-to-one", function()
    expect(af.sigmoid(710)).to_be(1.0)
    return Verdict.pass()
end)

suite:add("sigmoid/golden-value-at-x-1", function()
    expect(near(af.sigmoid(1), 0.7310585786, 1e-9)).to_be(true)
    return Verdict.pass()
end)

suite:add("sigmoid/golden-value-at-x-neg-1", function()
    expect(near(af.sigmoid(-1), 0.2689414214, 1e-9)).to_be(true)
    return Verdict.pass()
end)

suite:add("sigmoid/monotonically-increasing", function()
    local xs = {-10, -5, -1, 0, 1, 5, 10}
    for i = 1, #xs - 1 do
        expect(af.sigmoid(xs[i]) < af.sigmoid(xs[i + 1])).to_be(true)
    end
    return Verdict.pass()
end)

-- ============================================================================
-- SIGMOID DERIVATIVE
-- ============================================================================

suite:add("sigmoid-derivative/max-0.25-at-zero", function()
    expect(near(af.sigmoid_derivative(0), 0.25)).to_be(true)
    return Verdict.pass()
end)

suite:add("sigmoid-derivative/positive-everywhere", function()
    for _, x in ipairs({-10, -3, -1, 0, 1, 3, 10}) do
        expect(af.sigmoid_derivative(x)).to_be_greater_than(0)
    end
    return Verdict.pass()
end)

suite:add("sigmoid-derivative/matches-finite-difference-at-1", function()
    local analytical = af.sigmoid_derivative(1)
    local numerical  = fd_derivative(af.sigmoid, 1)
    expect(near(analytical, numerical, 1e-5)).to_be(true)
    return Verdict.pass()
end)

suite:add("sigmoid-derivative/matches-finite-difference-at-neg-2", function()
    local analytical = af.sigmoid_derivative(-2)
    local numerical  = fd_derivative(af.sigmoid, -2)
    expect(near(analytical, numerical, 1e-5)).to_be(true)
    return Verdict.pass()
end)

suite:add("sigmoid-derivative/vanishes-for-large-abs-x", function()
    expect(af.sigmoid_derivative(20)).to_be_less_than(1e-7)
    expect(af.sigmoid_derivative(-20)).to_be_less_than(1e-7)
    return Verdict.pass()
end)

-- ============================================================================
-- RELU
-- ============================================================================

suite:add("relu/returns-0-for-negative-input", function()
    expect(af.relu(-5)).to_be(0.0)
    expect(af.relu(-0.001)).to_be(0.0)
    return Verdict.pass()
end)

suite:add("relu/returns-0-at-zero", function()
    expect(af.relu(0)).to_be(0.0)
    return Verdict.pass()
end)

suite:add("relu/returns-identity-for-positive-input", function()
    expect(near(af.relu(3.5), 3.5)).to_be(true)
    expect(near(af.relu(100), 100)).to_be(true)
    return Verdict.pass()
end)

suite:add("relu/correct-for-fractional-values", function()
    expect(near(af.relu(0.001), 0.001)).to_be(true)
    return Verdict.pass()
end)

suite:add("relu-derivative/returns-0-for-negative-input", function()
    expect(af.relu_derivative(-5)).to_be(0)
    expect(af.relu_derivative(-0.001)).to_be(0)
    return Verdict.pass()
end)

suite:add("relu-derivative/returns-0-at-zero", function()
    expect(af.relu_derivative(0)).to_be(0)
    return Verdict.pass()
end)

suite:add("relu-derivative/returns-1-for-positive-input", function()
    expect(af.relu_derivative(5)).to_be(1)
    expect(af.relu_derivative(0.001)).to_be(1)
    return Verdict.pass()
end)

suite:add("relu-derivative/matches-finite-difference-away-from-kink", function()
    local analytical = af.relu_derivative(1)
    local numerical  = fd_derivative(af.relu, 1)
    expect(near(analytical, numerical, 1e-4)).to_be(true)
    return Verdict.pass()
end)

-- ============================================================================
-- TANH
-- ============================================================================

suite:add("tanh/returns-0-at-zero", function()
    expect(near(af.tanh_activation(0), 0.0)).to_be(true)
    return Verdict.pass()
end)

suite:add("tanh/approaches-1-for-large-positive-x", function()
    expect(near(af.tanh_activation(100), 1.0, 1e-6)).to_be(true)
    return Verdict.pass()
end)

suite:add("tanh/approaches-neg-1-for-large-negative-x", function()
    expect(near(af.tanh_activation(-100), -1.0, 1e-6)).to_be(true)
    return Verdict.pass()
end)

suite:add("tanh/golden-value-at-x-1", function()
    expect(near(af.tanh_activation(1), 0.7615941559557649, 1e-9)).to_be(true)
    return Verdict.pass()
end)

suite:add("tanh/anti-symmetric", function()
    for _, x in ipairs({0.5, 1, 2, 3}) do
        expect(near(af.tanh_activation(-x), -af.tanh_activation(x))).to_be(true)
    end
    return Verdict.pass()
end)

suite:add("tanh-derivative/returns-1-at-zero", function()
    expect(near(af.tanh_derivative(0), 1.0)).to_be(true)
    return Verdict.pass()
end)

suite:add("tanh-derivative/non-negative-everywhere", function()
    for _, x in ipairs({-10, -3, -1, 0, 1, 3, 10}) do
        expect(af.tanh_derivative(x)).to_be_greater_than_or_equal(0)
    end
    return Verdict.pass()
end)

suite:add("tanh-derivative/matches-finite-difference-at-1", function()
    local analytical = af.tanh_derivative(1)
    local numerical  = fd_derivative(af.tanh_activation, 1)
    expect(near(analytical, numerical, 1e-5)).to_be(true)
    return Verdict.pass()
end)

suite:add("tanh-derivative/vanishes-for-large-abs-x", function()
    expect(af.tanh_derivative(10)).to_be_less_than(1e-8)
    expect(af.tanh_derivative(-10)).to_be_less_than(1e-8)
    return Verdict.pass()
end)

-- ============================================================================
-- LEAKY RELU
-- ============================================================================

suite:add("leaky-relu/returns-identity-for-positive-x", function()
    expect(near(af.leaky_relu(5), 5)).to_be(true)
    return Verdict.pass()
end)

suite:add("leaky-relu/returns-alpha-x-for-negative-x", function()
    expect(near(af.leaky_relu(-10), -0.1, 1e-9)).to_be(true)
    return Verdict.pass()
end)

suite:add("leaky-relu/returns-0-at-zero", function()
    expect(near(af.leaky_relu(0), 0.0)).to_be(true)
    return Verdict.pass()
end)

suite:add("leaky-relu/uses-custom-alpha", function()
    expect(near(af.leaky_relu(-5, 0.2), -1.0, 1e-9)).to_be(true)
    return Verdict.pass()
end)

suite:add("leaky-relu/never-positive-for-negative-x", function()
    expect(af.leaky_relu(-100)).to_be_less_than(0)
    return Verdict.pass()
end)

suite:add("leaky-relu-derivative/returns-1-for-positive-x", function()
    expect(af.leaky_relu_derivative(5)).to_be(1)
    return Verdict.pass()
end)

suite:add("leaky-relu-derivative/returns-alpha-for-negative-x", function()
    expect(near(af.leaky_relu_derivative(-5), 0.01)).to_be(true)
    return Verdict.pass()
end)

suite:add("leaky-relu-derivative/returns-alpha-at-zero", function()
    expect(near(af.leaky_relu_derivative(0), 0.01)).to_be(true)
    return Verdict.pass()
end)

suite:add("leaky-relu-derivative/uses-custom-alpha", function()
    expect(near(af.leaky_relu_derivative(-1, 0.1), 0.1)).to_be(true)
    return Verdict.pass()
end)

suite:add("leaky-relu-derivative/matches-finite-difference-away-from-kink", function()
    local f = function(x) return af.leaky_relu(x) end
    local analytical = af.leaky_relu_derivative(2)
    local numerical  = fd_derivative(f, 2)
    expect(near(analytical, numerical, 1e-4)).to_be(true)
    return Verdict.pass()
end)

-- ============================================================================
-- SOFTPLUS
-- ============================================================================

suite:add("softplus/returns-log-2-at-zero", function()
    expect(near(af.softplus(0), math.log(2.0))).to_be(true)
    return Verdict.pass()
end)

suite:add("softplus/matches-golden-values", function()
    expect(near(af.softplus(1), 1.3132616875182228, 1e-9)).to_be(true)
    expect(near(af.softplus(-1), 0.31326168751822286, 1e-9)).to_be(true)
    return Verdict.pass()
end)

suite:add("softplus/stable-for-large-positive-values", function()
    expect(af.softplus(1000)).to_be_greater_than(999.0)
    return Verdict.pass()
end)

suite:add("softplus-derivative/equals-sigmoid", function()
    for _, x in ipairs({-1, 0, 1}) do
        expect(near(af.softplus_derivative(x), af.sigmoid(x))).to_be(true)
    end
    return Verdict.pass()
end)

suite:add("softplus-derivative/matches-finite-difference-at-1", function()
    local analytical = af.softplus_derivative(1)
    local numerical = fd_derivative(af.softplus, 1)
    expect(near(analytical, numerical, 1e-5)).to_be(true)
    return Verdict.pass()
end)

-- ============================================================================
-- ELU
-- ============================================================================

suite:add("elu/returns-identity-for-non-negative-x", function()
    expect(near(af.elu(0), 0.0)).to_be(true)
    expect(near(af.elu(3), 3.0)).to_be(true)
    return Verdict.pass()
end)

suite:add("elu/returns-alpha-exp-minus-1-for-negative-x", function()
    local expected = math.exp(-1) - 1
    expect(near(af.elu(-1), expected, 1e-9)).to_be(true)
    return Verdict.pass()
end)

suite:add("elu/saturates-at-neg-alpha-for-large-negative-x", function()
    expect(near(af.elu(-100), -1.0, 1e-6)).to_be(true)
    return Verdict.pass()
end)

suite:add("elu/uses-custom-alpha", function()
    local expected = 2.0 * (math.exp(-1) - 1)
    expect(near(af.elu(-1, 2.0), expected, 1e-9)).to_be(true)
    return Verdict.pass()
end)

suite:add("elu/continuous-at-zero", function()
    expect(near(af.elu(-1e-10), 0.0, 1e-9)).to_be(true)
    expect(near(af.elu(0), 0.0)).to_be(true)
    return Verdict.pass()
end)

suite:add("elu-derivative/returns-1-for-non-negative-x", function()
    expect(af.elu_derivative(0)).to_be(1)
    expect(af.elu_derivative(5)).to_be(1)
    return Verdict.pass()
end)

suite:add("elu-derivative/returns-alpha-exp-x-for-negative-x", function()
    expect(near(af.elu_derivative(-1), math.exp(-1), 1e-9)).to_be(true)
    return Verdict.pass()
end)

suite:add("elu-derivative/uses-custom-alpha", function()
    local expected = 2.0 * math.exp(-1)
    expect(near(af.elu_derivative(-1, 2.0), expected, 1e-9)).to_be(true)
    return Verdict.pass()
end)

suite:add("elu-derivative/approaches-0-for-very-negative-x", function()
    expect(af.elu_derivative(-100)).to_be_less_than(1e-10)
    return Verdict.pass()
end)

suite:add("elu-derivative/matches-finite-difference-at-neg-1", function()
    local f = function(x) return af.elu(x) end
    local analytical = af.elu_derivative(-1)
    local numerical  = fd_derivative(f, -1)
    expect(near(analytical, numerical, 1e-5)).to_be(true)
    return Verdict.pass()
end)

-- ============================================================================
-- SOFTMAX
-- ============================================================================

suite:add("softmax/probabilities-sum-to-1", function()
    local result = af.softmax({1, 2, 3})
    expect(near(sum(result), 1.0, 1e-12)).to_be(true)
    return Verdict.pass()
end)

suite:add("softmax/all-outputs-positive", function()
    local result = af.softmax({-5, 0, 5, 100})
    for _, v in ipairs(result) do
        expect(v).to_be_greater_than(0)
    end
    return Verdict.pass()
end)

suite:add("softmax/shift-invariant", function()
    local r1 = af.softmax({1, 2, 3})
    local r2 = af.softmax({1001, 1002, 1003})
    expect(near_table(r1, r2, 1e-10)).to_be(true)
    return Verdict.pass()
end)

suite:add("softmax/handles-large-values-without-overflow", function()
    local result = af.softmax({1000, 1001, 1002})
    expect(near(sum(result), 1.0, 1e-12)).to_be(true)
    return Verdict.pass()
end)

suite:add("softmax/golden-values-for-1-2-3", function()
    local result = af.softmax({1, 2, 3})
    expect(near(result[1], 0.09003057, 1e-6)).to_be(true)
    expect(near(result[2], 0.24472847, 1e-6)).to_be(true)
    expect(near(result[3], 0.66524096, 1e-6)).to_be(true)
    return Verdict.pass()
end)

suite:add("softmax/single-element-array", function()
    local result = af.softmax({42})
    expect(near(result[1], 1.0)).to_be(true)
    return Verdict.pass()
end)

suite:add("softmax/uniform-for-equal-inputs", function()
    local result = af.softmax({5, 5, 5})
    for _, v in ipairs(result) do
        expect(near(v, 1.0 / 3.0, 1e-10)).to_be(true)
    end
    return Verdict.pass()
end)

suite:add("softmax/errors-on-empty-table", function()
    expect(function() af.softmax({}) end).to_throw()
    return Verdict.pass()
end)

suite:add("softmax-derivative/all-entries-positive", function()
    local result = af.softmax_derivative({1, 2, 3})
    for _, v in ipairs(result) do
        expect(v).to_be_greater_than(0)
    end
    return Verdict.pass()
end)

suite:add("softmax-derivative/all-entries-at-most-0.25", function()
    local result = af.softmax_derivative({1, 2, 3})
    for _, v in ipairs(result) do
        expect(v).to_be_less_than_or_equal(0.25 + 1e-12)
    end
    return Verdict.pass()
end)

suite:add("softmax-derivative/same-length-as-input", function()
    local result = af.softmax_derivative({1, 2, 3, 4, 5})
    expect(result).to_have_length(5)
    return Verdict.pass()
end)

suite:add("softmax-derivative/matches-s-times-1-minus-s", function()
    local s = af.softmax({1, 2, 3})
    local d = af.softmax_derivative({1, 2, 3})
    for i = 1, 3 do
        local expected = s[i] * (1 - s[i])
        expect(near(d[i], expected, 1e-12)).to_be(true)
    end
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
