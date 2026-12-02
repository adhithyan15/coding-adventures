-- ============================================================================
-- Tests for loss_functions — MSE, MAE, BCE, CCE and their derivatives
-- ============================================================================
--
-- These tests verify correctness of all eight loss functions and their
-- numerical derivatives.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local lf = require("coding_adventures.loss_functions")
local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

local suite = Harness.Suite.new()

local function test(id, fn)
    suite:add(id, function(ctx)
        fn(ctx)
        return Verdict.pass()
    end)
end

-- ============================================================================
-- Helpers
-- ============================================================================

local function near(a, b, tol)
    tol = tol or 1e-6
    return math.abs(a - b) < tol
end

local function near_table(a, b, tol)
    if #a ~= #b then return false end
    for i = 1, #a do
        if not near(a[i], b[i], tol) then return false end
    end
    return true
end

local function numerical_gradient(loss_fn, y_true, y_pred)
    local h   = 1e-5
    local n   = #y_pred
    local num = {}

    for i = 1, n do
        local y_plus  = {}
        local y_minus = {}
        for j = 1, n do
            y_plus[j]  = y_pred[j]
            y_minus[j] = y_pred[j]
        end
        y_plus[i]  = y_pred[i] + h
        y_minus[i] = y_pred[i] - h

        local l_plus,  _ = loss_fn(y_true, y_plus)
        local l_minus, _ = loss_fn(y_true, y_minus)

        num[i] = (l_plus - l_minus) / (2.0 * h)
    end

    return num
end

-- ============================================================================
-- Version
-- ============================================================================

test("module/has-version", function()
    expect(lf.VERSION).to_be("0.1.0")
end)

-- ============================================================================
-- MSE Tests
-- ============================================================================

test("mse/computes-known-inputs", function()
    local y_true = {1.0, 2.0, 3.0}
    local y_pred = {1.1, 1.9, 3.2}
    local loss, err = lf.mse(y_true, y_pred)
    expect(err).to_be_nil()
    expect(near(loss, 0.02)).to_be(true)
end)

test("mse/returns-0-on-exact-match", function()
    local y_true = {1.0, 2.0, 3.0}
    local y_pred = {1.0, 2.0, 3.0}
    local loss, err = lf.mse(y_true, y_pred)
    expect(err).to_be_nil()
    expect(near(loss, 0.0)).to_be(true)
end)

test("mse/single-element", function()
    local loss, err = lf.mse({3.0}, {5.0})
    expect(err).to_be_nil()
    expect(near(loss, 4.0)).to_be(true)
end)

test("mse/symmetric", function()
    local y_true = {1.0, 2.0}
    local y_pred = {3.0, 4.0}
    local loss1, _ = lf.mse(y_true, y_pred)
    local loss2, _ = lf.mse(y_pred, y_true)
    expect(near(loss1, loss2)).to_be(true)
end)

test("mse/non-negative", function()
    local y_true = {-2.0, 0.5, 10.0}
    local y_pred = { 1.0, 2.0,  8.0}
    local loss, err = lf.mse(y_true, y_pred)
    expect(err).to_be_nil()
    expect(loss).to_be_greater_than_or_equal(0.0)
end)

test("mse/error-mismatched-lengths", function()
    local _, err = lf.mse({1.0, 2.0}, {1.0})
    expect(err).to_be_defined()
    expect(type(err)).to_be("string")
end)

test("mse/error-empty-arrays", function()
    local _, err = lf.mse({}, {})
    expect(err).to_be_defined()
end)

test("mse/error-y-true-not-table", function()
    local _, err = lf.mse(42, {1.0})
    expect(err).to_be_defined()
end)

test("mse/error-y-pred-not-table", function()
    local _, err = lf.mse({1.0}, "oops")
    expect(err).to_be_defined()
end)

-- ============================================================================
-- MAE Tests
-- ============================================================================

test("mae/computes-known-inputs", function()
    local y_true = {1.0, 2.0, 3.0}
    local y_pred = {1.1, 1.9, 3.2}
    local loss, err = lf.mae(y_true, y_pred)
    expect(err).to_be_nil()
    expect(near(loss, 0.4 / 3.0)).to_be(true)
end)

test("mae/returns-0-on-exact-match", function()
    local loss, err = lf.mae({1.0, 2.0}, {1.0, 2.0})
    expect(err).to_be_nil()
    expect(near(loss, 0.0)).to_be(true)
end)

test("mae/single-element", function()
    local loss, err = lf.mae({3.0}, {5.0})
    expect(err).to_be_nil()
    expect(near(loss, 2.0)).to_be(true)
end)

test("mae/symmetric", function()
    local y_true = {1.0, 2.0}
    local y_pred = {3.0, 4.0}
    local l1, _ = lf.mae(y_true, y_pred)
    local l2, _ = lf.mae(y_pred, y_true)
    expect(near(l1, l2)).to_be(true)
end)

test("mae/non-negative", function()
    local y_true = {-2.0, 0.5, 10.0}
    local y_pred = { 1.0, 2.0,  8.0}
    local loss, err = lf.mae(y_true, y_pred)
    expect(err).to_be_nil()
    expect(loss).to_be_greater_than_or_equal(0.0)
end)

test("mae/error-mismatched-lengths", function()
    local _, err = lf.mae({1.0, 2.0}, {1.0})
    expect(err).to_be_defined()
end)

test("mae/error-empty-arrays", function()
    local _, err = lf.mae({}, {})
    expect(err).to_be_defined()
end)

-- ============================================================================
-- BCE Tests
-- ============================================================================

test("bce/computes-known-inputs", function()
    local y_true = {1.0, 0.0, 1.0}
    local y_pred = {0.9, 0.1, 0.8}
    local expected = -(math.log(0.9) + math.log(0.9) + math.log(0.8)) / 3.0
    local loss, err = lf.bce(y_true, y_pred)
    expect(err).to_be_nil()
    expect(near(loss, expected)).to_be(true)
end)

test("bce/non-negative", function()
    local y_true = {1.0, 0.0, 1.0}
    local y_pred = {0.9, 0.1, 0.8}
    local loss, _ = lf.bce(y_true, y_pred)
    expect(loss).to_be_greater_than_or_equal(0.0)
end)

test("bce/near-0-when-confident-and-correct", function()
    local y_true = {1.0, 0.0}
    local y_pred = {0.9999, 0.0001}
    local loss, err = lf.bce(y_true, y_pred)
    expect(err).to_be_nil()
    expect(loss).to_be_less_than(0.01)
end)

test("bce/large-when-confidently-wrong", function()
    local y_true = {1.0, 0.0}
    local y_pred = {0.0001, 0.9999}
    local loss, err = lf.bce(y_true, y_pred)
    expect(err).to_be_nil()
    expect(loss).to_be_greater_than(5.0)
end)

test("bce/clamps-0-and-1-without-nan", function()
    local y_true = {1.0, 0.0}
    local y_pred = {0.0, 1.0}
    local loss, err = lf.bce(y_true, y_pred)
    expect(err).to_be_nil()
    expect(loss).is_not.to_be_nan()
    expect(loss).to_be_less_than(math.huge)
end)

test("bce/error-mismatched-lengths", function()
    local _, err = lf.bce({1.0, 0.0}, {0.9})
    expect(err).to_be_defined()
end)

test("bce/error-empty-arrays", function()
    local _, err = lf.bce({}, {})
    expect(err).to_be_defined()
end)

-- ============================================================================
-- CCE Tests
-- ============================================================================

test("cce/computes-one-hot-example", function()
    local y_true = {0.0, 1.0, 0.0}
    local y_pred = {0.2, 0.7, 0.1}
    local expected = -math.log(0.7) / 3.0
    local loss, err = lf.cce(y_true, y_pred)
    expect(err).to_be_nil()
    expect(near(loss, expected)).to_be(true)
end)

test("cce/non-negative", function()
    local y_true = {0.0, 1.0, 0.0}
    local y_pred = {0.1, 0.8, 0.1}
    local loss, _ = lf.cce(y_true, y_pred)
    expect(loss).to_be_greater_than_or_equal(0.0)
end)

test("cce/near-0-when-true-class-near-1", function()
    local y_true = {0.0, 1.0, 0.0}
    local y_pred = {0.001, 0.998, 0.001}
    local loss, err = lf.cce(y_true, y_pred)
    expect(err).to_be_nil()
    expect(loss).to_be_less_than(0.01)
end)

test("cce/clamps-zero-predictions-without-nan", function()
    local y_true = {0.0, 1.0, 0.0}
    local y_pred = {0.0, 0.0, 1.0}
    local loss, err = lf.cce(y_true, y_pred)
    expect(err).to_be_nil()
    expect(loss).is_not.to_be_nan()
    expect(loss).to_be_less_than(math.huge)
end)

test("cce/error-mismatched-lengths", function()
    local _, err = lf.cce({0.0, 1.0}, {0.3, 0.3, 0.4})
    expect(err).to_be_defined()
end)

test("cce/error-empty-arrays", function()
    local _, err = lf.cce({}, {})
    expect(err).to_be_defined()
end)

-- ============================================================================
-- MSE Derivative Tests
-- ============================================================================

test("mse-derivative/computes-known-inputs", function()
    local y_true = {1.0, 2.0}
    local y_pred = {3.0, 4.0}
    local grad, err = lf.mse_derivative(y_true, y_pred)
    expect(err).to_be_nil()
    expect(near(grad[1], 2.0)).to_be(true)
    expect(near(grad[2], 2.0)).to_be(true)
end)

test("mse-derivative/zero-when-predictions-equal-targets", function()
    local y_true = {1.0, 2.0, 3.0}
    local y_pred = {1.0, 2.0, 3.0}
    local grad, _ = lf.mse_derivative(y_true, y_pred)
    for _, g in ipairs(grad) do
        expect(near(g, 0.0)).to_be(true)
    end
end)

test("mse-derivative/positive-when-over-predicted", function()
    local y_true = {0.0}
    local y_pred = {1.0}
    local grad, _ = lf.mse_derivative(y_true, y_pred)
    expect(grad[1]).to_be_greater_than(0)
end)

test("mse-derivative/negative-when-under-predicted", function()
    local y_true = {1.0}
    local y_pred = {0.0}
    local grad, _ = lf.mse_derivative(y_true, y_pred)
    expect(grad[1]).to_be_less_than(0)
end)

test("mse-derivative/matches-numerical-gradient", function()
    local y_true = {1.0, 2.0, 3.0}
    local y_pred = {1.5, 2.5, 2.0}
    local analytic, _ = lf.mse_derivative(y_true, y_pred)
    local numeric     = numerical_gradient(lf.mse, y_true, y_pred)
    expect(near_table(analytic, numeric, 1e-5)).to_be(true)
end)

test("mse-derivative/error-mismatched-lengths", function()
    local _, err = lf.mse_derivative({1.0}, {1.0, 2.0})
    expect(err).to_be_defined()
end)

-- ============================================================================
-- MAE Derivative Tests
-- ============================================================================

test("mae-derivative/positive-when-over-predicted", function()
    local y_true = {0.0, 0.0}
    local y_pred = {1.0, 2.0}
    local grad, err = lf.mae_derivative(y_true, y_pred)
    expect(err).to_be_nil()
    expect(near(grad[1],  0.5)).to_be(true)
    expect(near(grad[2],  0.5)).to_be(true)
end)

test("mae-derivative/negative-when-under-predicted", function()
    local y_true = {1.0, 2.0}
    local y_pred = {0.0, 0.0}
    local grad, err = lf.mae_derivative(y_true, y_pred)
    expect(err).to_be_nil()
    expect(near(grad[1], -0.5)).to_be(true)
    expect(near(grad[2], -0.5)).to_be(true)
end)

test("mae-derivative/zero-at-exact-match", function()
    local y_true = {1.0, 2.0}
    local y_pred = {1.0, 2.0}
    local grad, _ = lf.mae_derivative(y_true, y_pred)
    expect(near(grad[1], 0.0)).to_be(true)
    expect(near(grad[2], 0.0)).to_be(true)
end)

test("mae-derivative/mixed-predictions", function()
    local y_true = {0.0, 1.0, 1.0, 0.0}
    local y_pred = {1.0, 0.0, 1.0, 2.0}
    local grad, err = lf.mae_derivative(y_true, y_pred)
    expect(err).to_be_nil()
    expect(near(grad[1],  0.25)).to_be(true)
    expect(near(grad[2], -0.25)).to_be(true)
    expect(near(grad[3],  0.0)).to_be(true)
    expect(near(grad[4],  0.25)).to_be(true)
end)

test("mae-derivative/error-mismatched-lengths", function()
    local _, err = lf.mae_derivative({1.0, 2.0}, {1.0})
    expect(err).to_be_defined()
end)

-- ============================================================================
-- BCE Derivative Tests
-- ============================================================================

test("bce-derivative/has-correct-length", function()
    local y_true = {1.0, 0.0, 1.0}
    local y_pred = {0.8, 0.2, 0.7}
    local grad, err = lf.bce_derivative(y_true, y_pred)
    expect(err).to_be_nil()
    expect(#grad).to_be(3)
end)

test("bce-derivative/negative-when-y-1-and-p-above-y", function()
    local y_true = {1.0}
    local y_pred = {0.9}
    local grad, err = lf.bce_derivative(y_true, y_pred)
    expect(err).to_be_nil()
    expect(grad[1]).to_be_less_than(0)
end)

test("bce-derivative/positive-when-y-0-and-p-positive", function()
    local y_true = {0.0}
    local y_pred = {0.9}
    local grad, err = lf.bce_derivative(y_true, y_pred)
    expect(err).to_be_nil()
    expect(grad[1]).to_be_greater_than(0)
end)

test("bce-derivative/matches-numerical-gradient", function()
    local y_true = {1.0, 0.0, 1.0}
    local y_pred = {0.7, 0.3, 0.6}
    local analytic, _ = lf.bce_derivative(y_true, y_pred)
    local numeric     = numerical_gradient(lf.bce, y_true, y_pred)
    expect(near_table(analytic, numeric, 1e-4)).to_be(true)
end)

test("bce-derivative/clamps-boundary-predictions-without-nan-or-inf", function()
    local y_true = {1.0, 0.0}
    local y_pred = {0.0, 1.0}
    local grad, err = lf.bce_derivative(y_true, y_pred)
    expect(err).to_be_nil()
    for _, g in ipairs(grad) do
        expect(g).is_not.to_be_nan()
        expect(g).to_be_less_than(math.huge)
        expect(g).to_be_greater_than(-math.huge)
    end
end)

test("bce-derivative/error-mismatched-lengths", function()
    local _, err = lf.bce_derivative({1.0}, {0.5, 0.5})
    expect(err).to_be_defined()
end)

-- ============================================================================
-- CCE Derivative Tests
-- ============================================================================

test("cce-derivative/has-correct-length", function()
    local y_true = {0.0, 1.0, 0.0}
    local y_pred = {0.2, 0.7, 0.1}
    local grad, err = lf.cce_derivative(y_true, y_pred)
    expect(err).to_be_nil()
    expect(#grad).to_be(3)
end)

test("cce-derivative/zero-for-non-true-classes", function()
    local y_true = {0.0, 1.0, 0.0}
    local y_pred = {0.2, 0.7, 0.1}
    local grad, err = lf.cce_derivative(y_true, y_pred)
    expect(err).to_be_nil()
    expect(near(grad[1], 0.0)).to_be(true)
    expect(near(grad[3], 0.0)).to_be(true)
end)

test("cce-derivative/negative-for-true-class", function()
    local y_true = {0.0, 1.0, 0.0}
    local y_pred = {0.2, 0.7, 0.1}
    local grad, _ = lf.cce_derivative(y_true, y_pred)
    expect(grad[2]).to_be_less_than(0)
end)

test("cce-derivative/matches-analytic-formula", function()
    local n = 3
    local y_true = {0.0, 1.0, 0.0}
    local y_pred = {0.2, 0.7, 0.1}
    local expected = -(1.0 / n) * (1.0 / 0.7)
    local grad, _ = lf.cce_derivative(y_true, y_pred)
    expect(near(grad[2], expected)).to_be(true)
end)

test("cce-derivative/matches-numerical-gradient", function()
    local y_true = {0.0, 1.0, 0.0}
    local y_pred = {0.2, 0.7, 0.1}
    local analytic, _ = lf.cce_derivative(y_true, y_pred)
    local numeric     = numerical_gradient(lf.cce, y_true, y_pred)
    expect(near_table(analytic, numeric, 1e-4)).to_be(true)
end)

test("cce-derivative/clamps-zero-predictions-without-nan", function()
    local y_true = {0.0, 1.0, 0.0}
    local y_pred = {0.0, 0.0, 1.0}
    local grad, err = lf.cce_derivative(y_true, y_pred)
    expect(err).to_be_nil()
    for _, g in ipairs(grad) do
        expect(g).is_not.to_be_nan()
        expect(g).to_be_less_than(math.huge)
        expect(g).to_be_greater_than(-math.huge)
    end
end)

test("cce-derivative/error-mismatched-lengths", function()
    local _, err = lf.cce_derivative({0.0, 1.0}, {0.3, 0.3, 0.4})
    expect(err).to_be_defined()
end)

-- ============================================================================
-- Cross-function Consistency Tests
-- ============================================================================

local function check_descent(loss_fn, deriv_fn, y_true, y_pred, step)
    step = step or 0.001
    local loss_before, _ = loss_fn(y_true, y_pred)
    local grad, _         = deriv_fn(y_true, y_pred)

    local y_new = {}
    for i = 1, #y_pred do
        y_new[i] = y_pred[i] - step * grad[i]
    end

    local loss_after, _ = loss_fn(y_true, y_new)
    return loss_after <= loss_before + 1e-9
end

test("consistency/mse-enables-gradient-descent", function()
    local y_true = {1.0, 2.0, 3.0}
    local y_pred = {0.5, 2.5, 2.5}
    expect(check_descent(lf.mse, lf.mse_derivative, y_true, y_pred)).to_be(true)
end)

test("consistency/mae-enables-gradient-descent", function()
    local y_true = {1.0, 2.0}
    local y_pred = {0.0, 3.0}
    expect(check_descent(lf.mae, lf.mae_derivative, y_true, y_pred)).to_be(true)
end)

test("consistency/bce-enables-gradient-descent", function()
    local y_true = {1.0, 0.0}
    local y_pred = {0.6, 0.4}
    expect(check_descent(lf.bce, lf.bce_derivative, y_true, y_pred)).to_be(true)
end)

test("consistency/cce-enables-gradient-descent", function()
    local y_true = {0.0, 1.0, 0.0}
    local y_pred = {0.3, 0.5, 0.2}
    expect(check_descent(lf.cce, lf.cce_derivative, y_true, y_pred)).to_be(true)
end)

os.exit(Harness.run_main(suite), true)
