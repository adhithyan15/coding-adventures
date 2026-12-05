-- ============================================================================
-- Tests for perceptron — single-layer neural network
-- ============================================================================
--
-- ## Testing Strategy
--
-- 1. predict() — forward pass with known weights produces correct output.
-- 2. train_step() — single update moves weights in correct direction.
-- 3. train() — AND gate and OR gate both converge to correct classifiers.
-- 4. Bias — shifts the decision boundary independently of inputs.
-- 5. Sigmoid activation — produces values in (0, 1).
-- 6. Error handling — wrong input size.
--
-- ## Why Logic Gates?
--
-- AND and OR are the canonical linearly separable problems:
--
--   AND:   (0,0)->0  (0,1)->0  (1,0)->0  (1,1)->1
--   OR:    (0,0)->0  (0,1)->1  (1,0)->1  (1,1)->1
--   XOR:   (0,0)->0  (0,1)->1  (1,0)->1  (1,1)->0  <- NOT linearly separable

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local pm = require("coding_adventures.perceptron")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Expect = tb.Expect
local Verdict = tb.Verdict
local expect = Expect.expect

-- ============================================================================
-- Test data: logic gate truth tables
-- ============================================================================

local AND_INPUTS  = {{0,0}, {0,1}, {1,0}, {1,1}}
local AND_TARGETS = {0,     0,     0,     1    }

local OR_INPUTS   = {{0,0}, {0,1}, {1,0}, {1,1}}
local OR_TARGETS  = {0,     1,     1,     1    }

-- ============================================================================
-- Helpers
-- ============================================================================

--- accuracy returns the fraction of examples classified correctly.
local function accuracy(p, inputs, targets)
    local correct = 0
    for i = 1, #inputs do
        local out = p:predict(inputs[i])
        -- Round to nearest integer for step activation
        if math.floor(out + 0.5) == targets[i] then
            correct = correct + 1
        end
    end
    return correct / #inputs
end

local function near(a, b, tol)
    tol = tol or 1e-6
    return math.abs(a - b) < tol
end

-- ============================================================================
-- Test suite
-- ============================================================================

local suite = Harness.Suite.new()

local function add_test(id, fn)
    suite:add(id, function(ctx)
        local ok, err = pcall(fn, ctx)
        if ok then
            return Verdict.pass()
        end
        if type(err) == "table" and getmetatable(err) == Expect.AssertionError then
            return Verdict.fail("not-deep-equal", tostring(err))
        end
        error(err, 0)
    end)
end

-- ---------------------------------------------------------------------------
-- new()
-- ---------------------------------------------------------------------------

add_test("new/uses_default_hyperparameters", function()
    local p = pm.new({ n_inputs = 2 })
    expect(p.n_inputs).to_be(2)
    expect(p.learning_rate).to_be(0.1)
    expect(p.bias).to_be(0.0)
    expect(#p.weights).to_be(2)
    expect(p.weights[1]).to_be(0.0)
    expect(p.weights[2]).to_be(0.0)
end)

add_test("new/accepts_custom_weights_and_bias", function()
    local p = pm.new({ n_inputs = 2, weights = {0.5, -0.3}, bias = 0.1 })
    expect(near(p.weights[1], 0.5)).to_be(true)
    expect(near(p.weights[2], -0.3)).to_be(true)
    expect(near(p.bias, 0.1)).to_be(true)
end)

add_test("new/errors_when_n_inputs_is_missing", function()
    expect(function()
        pm.new({})
    end).to_throw()
end)

add_test("new/errors_when_weights_length_mismatches_n_inputs", function()
    expect(function()
        pm.new({ n_inputs = 2, weights = {0.1} })
    end).to_throw()
end)

-- ---------------------------------------------------------------------------
-- step() and sigmoid() activation functions
-- ---------------------------------------------------------------------------

add_test("activation/step_returns_0_for_z_le_0", function()
    expect(pm.step(0.0)).to_be(0)
    expect(pm.step(-1.0)).to_be(0)
    expect(pm.step(-100.0)).to_be(0)
end)

add_test("activation/step_returns_1_for_z_gt_0", function()
    expect(pm.step(0.001)).to_be(1)
    expect(pm.step(1.0)).to_be(1)
    expect(pm.step(100.0)).to_be(1)
end)

add_test("activation/sigmoid_0_equals_0_5", function()
    expect(near(pm.sigmoid(0), 0.5)).to_be(true)
end)

add_test("activation/sigmoid_is_bounded_in_0_1", function()
    expect(pm.sigmoid(-1000)).to_be_greater_than_or_equal(0.0)
    expect(pm.sigmoid( 1000)).to_be_less_than_or_equal(1.0)
    expect(pm.sigmoid(   0 )).to_be_greater_than(0.0)
    expect(pm.sigmoid(   0 )).to_be_less_than(1.0)
end)

add_test("activation/sigmoid_derivative_at_0_equals_0_25", function()
    -- sigmoid'(0) = 0.5 * (1 - 0.5) = 0.25
    expect(near(pm.sigmoid_derivative(0), 0.25)).to_be(true)
end)

-- ---------------------------------------------------------------------------
-- predict()
-- ---------------------------------------------------------------------------

add_test("predict/returns_0_for_all_zero_inputs_with_zero_weights_and_bias", function()
    local p = pm.new({ n_inputs = 2 })
    local out = p:predict({0, 0})
    expect(out).to_be(0)
end)

add_test("predict/with_known_weights_correctly_classifies_and", function()
    -- Decision boundary: x1 + x2 - 1.5 = 0
    -- (0,0): -1.5 -> 0 correct
    -- (0,1): -0.5 -> 0 correct
    -- (1,0): -0.5 -> 0 correct
    -- (1,1):  0.5 -> 1 correct
    local p = pm.new({ n_inputs = 2, weights = {1.0, 1.0}, bias = -1.5 })
    expect(p:predict({0, 0})).to_be(0)
    expect(p:predict({0, 1})).to_be(0)
    expect(p:predict({1, 0})).to_be(0)
    expect(p:predict({1, 1})).to_be(1)
end)

add_test("predict/returns_pre_activation_z_value_as_second_return", function()
    local p = pm.new({ n_inputs = 1, weights = {2.0}, bias = 1.0 })
    local _, z = p:predict({3.0})
    -- z = 2.0 * 3.0 + 1.0 = 7.0
    expect(near(z, 7.0)).to_be(true)
end)

add_test("predict/errors_when_input_length_mismatches_n_inputs", function()
    local p = pm.new({ n_inputs = 2 })
    expect(function()
        p:predict({1, 2, 3})
    end).to_throw()
end)

add_test("predict/sigmoid_activation_produces_values_in_0_1", function()
    local p = pm.new({
        n_inputs      = 2,
        weights       = {1.0, 1.0},
        bias          = 0.0,
        activation_fn = pm.sigmoid,
    })
    local out = p:predict({0.5, 0.5})
    expect(out).to_be_greater_than(0.0)
    expect(out).to_be_less_than(1.0)
end)

-- ---------------------------------------------------------------------------
-- train_step()
-- ---------------------------------------------------------------------------

add_test("train_step/returns_zero_error_when_prediction_is_already_correct", function()
    -- With w={1,1}, b=-1.5, prediction for (1,1) is 1 = target
    local p = pm.new({ n_inputs = 2, weights = {1.0, 1.0}, bias = -1.5 })
    local _, err = p:train_step({1, 1}, 1)
    expect(err).to_be(0)
end)

add_test("train_step/updates_weights_when_prediction_is_wrong", function()
    -- w={0,0}, b=0 -> predict(1,1) = step(0) = 0; target = 1; error = 1
    local p = pm.new({ n_inputs = 2, learning_rate = 0.5 })
    local w_before = { p.weights[1], p.weights[2] }
    local _, err = p:train_step({1, 1}, 1)
    expect(err).to_be(1)
    -- Weights should have increased (error=1, input positive)
    expect(p.weights[1]).to_be_greater_than(w_before[1])
    expect(p.weights[2]).to_be_greater_than(w_before[2])
end)

add_test("train_step/does_not_update_weights_on_correct_prediction", function()
    local p = pm.new({ n_inputs = 2, weights = {1.0, 1.0}, bias = -1.5 })
    local w1_before = p.weights[1]
    local w2_before = p.weights[2]
    local b_before  = p.bias
    p:train_step({0, 0}, 0)
    expect(p.weights[1]).to_be(w1_before)
    expect(p.weights[2]).to_be(w2_before)
    expect(p.bias).to_be(b_before)
end)

-- ---------------------------------------------------------------------------
-- train() — logic gate convergence
-- ---------------------------------------------------------------------------

add_test("train/achieves_100_percent_accuracy_on_and", function()
    local p = pm.new({ n_inputs = 2, learning_rate = 0.1 })
    p:train(AND_INPUTS, AND_TARGETS, 200)
    expect(accuracy(p, AND_INPUTS, AND_TARGETS)).to_be(1.0)
end)

add_test("train/returns_self", function()
    local p = pm.new({ n_inputs = 2 })
    local result = p:train(AND_INPUTS, AND_TARGETS, 50)
    expect(result).to_be(p)
end)

add_test("train/achieves_100_percent_accuracy_on_or", function()
    local p = pm.new({ n_inputs = 2, learning_rate = 0.1 })
    p:train(OR_INPUTS, OR_TARGETS, 200)
    expect(accuracy(p, OR_INPUTS, OR_TARGETS)).to_be(1.0)
end)

add_test("train/negative_bias_converges_on_and", function()
    local p = pm.new({ n_inputs = 2, learning_rate = 0.1, bias = -0.5 })
    p:train(AND_INPUTS, AND_TARGETS, 500)
    -- Even with non-zero initial bias, training should converge.
    expect(accuracy(p, AND_INPUTS, AND_TARGETS)).to_be(1.0)
end)

os.exit(Harness.run_main(suite), true)
