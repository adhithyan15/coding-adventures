-- Tests for branch_predictor — comprehensive coverage of all predictor types
--
-- Target: 95%+ coverage of all predictor modules.
-- Tests verify correctness against the spec examples and edge cases.
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local tb = require("coding_adventures.test_bootstrap")
local expect = tb.Expect.expect
local Harness = tb.Harness
local Verdict = tb.Verdict

local bp = require("coding_adventures.branch_predictor")

local suite = Harness.Suite.new()

-- =========================================================================
-- Stats tests
-- =========================================================================

suite:add("stats/starts-with-all-zeros", function()
    local s = bp.Stats.new()
    expect(s.predictions).to_be(0)
    expect(s.correct).to_be(0)
    expect(s.incorrect).to_be(0)
    return Verdict.pass()
end)

suite:add("stats/returns-0.0-accuracy-with-no-predictions", function()
    local s = bp.Stats.new()
    expect(s:accuracy()).to_be(0.0)
    expect(s:misprediction_rate()).to_be(0.0)
    return Verdict.pass()
end)

suite:add("stats/records-correct-prediction", function()
    local s = bp.Stats.new()
    s = s:record(true)
    expect(s.predictions).to_be(1)
    expect(s.correct).to_be(1)
    expect(s.incorrect).to_be(0)
    return Verdict.pass()
end)

suite:add("stats/records-incorrect-prediction", function()
    local s = bp.Stats.new()
    s = s:record(false)
    expect(s.predictions).to_be(1)
    expect(s.correct).to_be(0)
    expect(s.incorrect).to_be(1)
    return Verdict.pass()
end)

suite:add("stats/computes-accuracy-correctly", function()
    local s = bp.Stats.new()
    s = s:record(true)
    s = s:record(true)
    s = s:record(false)
    expect(s.predictions).to_be(3)
    expect(s:accuracy()).to_be_close_to(66.6667, 2)
    expect(s:misprediction_rate()).to_be_close_to(33.3333, 2)
    return Verdict.pass()
end)

suite:add("stats/resets-to-zero", function()
    local s = bp.Stats.new()
    s = s:record(true)
    s = s:record(false)
    s = s:reset()
    expect(s.predictions).to_be(0)
    expect(s:accuracy()).to_be(0.0)
    return Verdict.pass()
end)

suite:add("stats/computes-100-percent-accuracy", function()
    local s = bp.Stats.new()
    for _ = 1, 10 do s = s:record(true) end
    expect(s:accuracy()).to_be(100.0)
    expect(s:misprediction_rate()).to_be(0.0)
    return Verdict.pass()
end)

-- =========================================================================
-- Prediction type tests
-- =========================================================================

suite:add("prediction/creates-with-defaults", function()
    local p = bp.Prediction.new(true)
    expect(p.predicted_taken).to_be(true)
    expect(p.confidence).to_be(0.5)
    expect(p.address).to_be_nil()
    return Verdict.pass()
end)

suite:add("prediction/creates-with-all-fields", function()
    local p = bp.Prediction.new(false, 1.0, 0x200)
    expect(p.predicted_taken).to_be(false)
    expect(p.confidence).to_be(1.0)
    expect(p.address).to_be(0x200)
    return Verdict.pass()
end)

-- =========================================================================
-- AlwaysTaken tests
-- =========================================================================

suite:add("always-taken/always-predicts-taken-regardless-of-pc", function()
    local p = bp.AlwaysTaken.new()
    for _, pc in ipairs({0, 0x100, 0x200, 0xFFF}) do
        local pred, _ = p:predict(pc)
        expect(pred.predicted_taken).to_be(true)
    end
    return Verdict.pass()
end)

suite:add("always-taken/starts-with-zero-accuracy", function()
    local p = bp.AlwaysTaken.new()
    expect(p:get_stats().predictions).to_be(0)
    return Verdict.pass()
end)

suite:add("always-taken/records-correct-when-branch-actually-taken", function()
    local p = bp.AlwaysTaken.new()
    p = p:update(0x100, true)   -- correct: predicted taken, was taken
    p = p:update(0x100, false)  -- wrong: predicted taken, was not-taken
    expect(p:get_stats().predictions).to_be(2)
    expect(p:get_stats().correct).to_be(1)
    expect(p:get_stats().incorrect).to_be(1)
    return Verdict.pass()
end)

suite:add("always-taken/resets-cleanly", function()
    local p = bp.AlwaysTaken.new()
    p = p:update(0x100, true)
    p = p:reset()
    expect(p:get_stats().predictions).to_be(0)
    return Verdict.pass()
end)

suite:add("always-taken/achieves-99-percent-accuracy-on-100-iteration-loop", function()
    local p = bp.AlwaysTaken.new()
    -- 99 taken + 1 not-taken
    for _ = 1, 99 do p = p:update(0x100, true) end
    p = p:update(0x100, false)
    local acc = p:get_stats():accuracy()
    expect(acc).to_be_greater_than_or_equal(99.0 - 0.01)
    return Verdict.pass()
end)

-- =========================================================================
-- AlwaysNotTaken tests
-- =========================================================================

suite:add("always-not-taken/always-predicts-not-taken", function()
    local p = bp.AlwaysNotTaken.new()
    for _, pc in ipairs({0, 0x100, 0xFF}) do
        local pred, _ = p:predict(pc)
        expect(pred.predicted_taken).to_be(false)
    end
    return Verdict.pass()
end)

suite:add("always-not-taken/records-correct-when-not-taken", function()
    local p = bp.AlwaysNotTaken.new()
    p = p:update(0x100, false)  -- correct: predicted not-taken, was not-taken
    p = p:update(0x100, true)   -- wrong: predicted not-taken, was taken
    expect(p:get_stats().predictions).to_be(2)
    expect(p:get_stats().correct).to_be(1)
    return Verdict.pass()
end)

suite:add("always-not-taken/resets-cleanly", function()
    local p = bp.AlwaysNotTaken.new()
    p = p:update(0x100, false)
    p = p:reset()
    expect(p:get_stats().predictions).to_be(0)
    return Verdict.pass()
end)

-- =========================================================================
-- BTFNT tests
-- =========================================================================

suite:add("btfnt/defaults-to-not-taken-on-cold-start", function()
    local p = bp.BTFNT.new()
    local pred, _ = p:predict(0x108)
    expect(pred.predicted_taken).to_be(false)
    return Verdict.pass()
end)

suite:add("btfnt/predicts-taken-for-backward-branch", function()
    local p = bp.BTFNT.new()
    -- Branch at 0x108 going backward to 0x100 (target < pc)
    p = p:update(0x108, true, 0x100)
    local pred, _ = p:predict(0x108)
    expect(pred.predicted_taken).to_be(true)
    return Verdict.pass()
end)

suite:add("btfnt/predicts-not-taken-for-forward-branch", function()
    local p = bp.BTFNT.new()
    -- Branch at 0x100 going forward to 0x200 (target > pc)
    p = p:update(0x100, true, 0x200)
    local pred, _ = p:predict(0x100)
    expect(pred.predicted_taken).to_be(false)
    return Verdict.pass()
end)

suite:add("btfnt/handles-equal-target-as-taken", function()
    local p = bp.BTFNT.new()
    -- target == pc -> infinite loop -> predict taken
    p = p:update(0x100, true, 0x100)
    local pred, _ = p:predict(0x100)
    expect(pred.predicted_taken).to_be(true)
    return Verdict.pass()
end)

suite:add("btfnt/resets-cleanly", function()
    local p = bp.BTFNT.new()
    p = p:update(0x100, true, 0x50)
    p = p:reset()
    local pred, _ = p:predict(0x100)
    expect(pred.predicted_taken).to_be(false)
    return Verdict.pass()
end)

suite:add("btfnt/tracks-multiple-branches-independently", function()
    local p = bp.BTFNT.new()
    p = p:update(0x200, true, 0x100)  -- backward
    p = p:update(0x300, true, 0x400)  -- forward
    local p1, _ = p:predict(0x200)
    local p2, _ = p:predict(0x300)
    expect(p1.predicted_taken).to_be(true)
    expect(p2.predicted_taken).to_be(false)
    return Verdict.pass()
end)

-- =========================================================================
-- OneBit tests
-- =========================================================================

suite:add("one-bit/defaults-to-not-taken-on-cold-start", function()
    local p = bp.OneBit.new()
    local pred, _ = p:predict(0x100)
    expect(pred.predicted_taken).to_be(false)
    return Verdict.pass()
end)

suite:add("one-bit/learns-from-taken-branch", function()
    local p = bp.OneBit.new()
    p = p:update(0x100, true)
    local pred, _ = p:predict(0x100)
    expect(pred.predicted_taken).to_be(true)
    return Verdict.pass()
end)

suite:add("one-bit/flips-on-not-taken", function()
    local p = bp.OneBit.new()
    p = p:update(0x100, true)   -- bit = true
    p = p:update(0x100, false)  -- bit = false
    local pred, _ = p:predict(0x100)
    expect(pred.predicted_taken).to_be(false)
    return Verdict.pass()
end)

suite:add("one-bit/tracks-different-pcs-independently", function()
    local p = bp.OneBit.new()
    p = p:update(0x100, true)
    p = p:update(0x200, false)
    local p1, _ = p:predict(0x100)
    local p2, _ = p:predict(0x200)
    expect(p1.predicted_taken).to_be(true)
    expect(p2.predicted_taken).to_be(false)
    return Verdict.pass()
end)

suite:add("one-bit/exhibits-aliasing", function()
    local p = bp.OneBit.new(4)   -- only 4 entries -> lots of aliasing
    p = p:update(0x0, true)     -- index 0 -> taken
    -- 0x4 also maps to index 0 (0x4 % 4 = 0)
    local pred, _ = p:predict(0x4)
    expect(pred.predicted_taken).to_be(true)
    return Verdict.pass()
end)

suite:add("one-bit/simulates-loop-mispredictions", function()
    local p = bp.OneBit.new()
    -- Loop of 5 iterations, run twice
    local outcomes = {true, true, true, true, false,
                      true, true, true, true, false}
    local total_misses = 0
    for _, taken in ipairs(outcomes) do
        local pred, _ = p:predict(0x100)
        if pred.predicted_taken ~= taken then total_misses = total_misses + 1 end
        p = p:update(0x100, taken)
    end
    expect(total_misses).to_be_greater_than_or_equal(2)
    return Verdict.pass()
end)

suite:add("one-bit/resets-table-and-stats", function()
    local p = bp.OneBit.new()
    p = p:update(0x100, true)
    p = p:reset()
    local pred, _ = p:predict(0x100)
    expect(pred.predicted_taken).to_be(false)
    expect(p:get_stats().predictions).to_be(0)
    return Verdict.pass()
end)

-- =========================================================================
-- TwoBit tests
-- =========================================================================

suite:add("two-bit/starts-in-wnt-state", function()
    local p = bp.TwoBit.new()
    local pred, _ = p:predict(0x100)
    expect(pred.predicted_taken).to_be(false)
    expect(p:get_state_for_pc(0x100)).to_be(bp.WNT)
    return Verdict.pass()
end)

suite:add("two-bit/transitions-wnt-to-wt", function()
    local p = bp.TwoBit.new()
    p = p:update(0x100, true)
    expect(p:get_state_for_pc(0x100)).to_be(bp.WT)
    local pred, _ = p:predict(0x100)
    expect(pred.predicted_taken).to_be(true)
    return Verdict.pass()
end)

suite:add("two-bit/transitions-wnt-to-snt", function()
    local p = bp.TwoBit.new()
    p = p:update(0x100, false)
    expect(p:get_state_for_pc(0x100)).to_be(bp.SNT)
    return Verdict.pass()
end)

suite:add("two-bit/saturates-at-st", function()
    local p = bp.TwoBit.new()
    for _ = 1, 10 do p = p:update(0x100, true) end
    expect(p:get_state_for_pc(0x100)).to_be(bp.ST)
    return Verdict.pass()
end)

suite:add("two-bit/saturates-at-snt", function()
    local p = bp.TwoBit.new()
    for _ = 1, 10 do p = p:update(0x100, false) end
    expect(p:get_state_for_pc(0x100)).to_be(bp.SNT)
    return Verdict.pass()
end)

suite:add("two-bit/shows-hysteresis", function()
    local p = bp.TwoBit.new()
    p = p:update(0x100, true)  -- WNT -> WT
    p = p:update(0x100, true)  -- WT  -> ST
    p = p:update(0x100, false) -- ST  -> WT (still predicts TAKEN)
    expect(p:get_state_for_pc(0x100)).to_be(bp.WT)
    local pred, _ = p:predict(0x100)
    expect(pred.predicted_taken).to_be(true)
    return Verdict.pass()
end)

suite:add("two-bit/all-4-state-transitions-from-each-state", function()
    local transitions = {
        {bp.SNT, false, bp.SNT},
        {bp.SNT, true,  bp.WNT},
        {bp.WNT, false, bp.SNT},
        {bp.WNT, true,  bp.WT},
        {bp.WT,  false, bp.WNT},
        {bp.WT,  true,  bp.ST},
        {bp.ST,  false, bp.WT},
        {bp.ST,  true,  bp.ST},
    }
    for _, t in ipairs(transitions) do
        local init_state, outcome, expected = t[1], t[2], t[3]
        local p = bp.TwoBit.new(1024, init_state)
        p = p:update(0x100, outcome)
        local got = p:get_state_for_pc(0x100)
        expect(got).to_be(expected)
    end
    return Verdict.pass()
end)

suite:add("two-bit/strong-states-give-1.0-confidence", function()
    local p = bp.TwoBit.new(1024, bp.ST)
    local pred, _ = p:predict(0x100)
    expect(pred.confidence).to_be(1.0)
    return Verdict.pass()
end)

suite:add("two-bit/weak-states-give-0.5-confidence", function()
    local p = bp.TwoBit.new()
    local pred, _ = p:predict(0x100)
    expect(pred.confidence).to_be(0.5)
    return Verdict.pass()
end)

suite:add("two-bit/simulates-10-iteration-loop", function()
    local p = bp.TwoBit.new()
    local outcomes = {}
    for _ = 1, 2 do
        for _ = 1, 9 do table.insert(outcomes, true) end
        table.insert(outcomes, false)
    end

    local misses = 0
    for _, taken in ipairs(outcomes) do
        local pred, _ = p:predict(0x100)
        if pred.predicted_taken ~= taken then misses = misses + 1 end
        p = p:update(0x100, taken)
    end
    expect(misses).to_be_less_than_or_equal(4)
    return Verdict.pass()
end)

suite:add("two-bit/resets-table-and-stats", function()
    local p = bp.TwoBit.new()
    p = p:update(0x100, true)
    p = p:reset()
    expect(p:get_state_for_pc(0x100)).to_be(bp.WNT)
    expect(p:get_stats().predictions).to_be(0)
    return Verdict.pass()
end)

suite:add("two-bit/supports-custom-initial-state-wt", function()
    local p = bp.TwoBit.new(1024, bp.WT)
    local pred, _ = p:predict(0x100)
    expect(pred.predicted_taken).to_be(true)
    return Verdict.pass()
end)

-- =========================================================================
-- BTB tests
-- =========================================================================

suite:add("btb/cold-start-returns-nil-target", function()
    local btb = bp.BTB.new()
    local target, _ = btb:lookup(0x100)
    expect(target).to_be_nil()
    return Verdict.pass()
end)

suite:add("btb/stores-and-retrieves-target", function()
    local btb = bp.BTB.new()
    btb = btb:update(0x100, 0x200)
    local target, _ = btb:lookup(0x100)
    expect(target).to_be(0x200)
    return Verdict.pass()
end)

suite:add("btb/updates-existing-entry", function()
    local btb = bp.BTB.new()
    btb = btb:update(0x100, 0x200)
    btb = btb:update(0x100, 0x300)
    local target, _ = btb:lookup(0x100)
    expect(target).to_be(0x300)
    return Verdict.pass()
end)

suite:add("btb/tracks-hits-and-misses", function()
    local btb = bp.BTB.new()
    local _, btb2 = btb:lookup(0x100)
    btb2 = btb2:update(0x100, 0x200)
    local _, btb3 = btb2:lookup(0x100)
    expect(btb3.lookups).to_be(2)
    expect(btb3.hits).to_be(1)
    expect(btb3.misses).to_be(1)
    expect(btb3:hit_rate()).to_be(50.0)
    return Verdict.pass()
end)

suite:add("btb/hit-rate-is-0.0-with-no-lookups", function()
    local btb = bp.BTB.new()
    expect(btb:hit_rate()).to_be(0.0)
    return Verdict.pass()
end)

suite:add("btb/evicts-conflicting-entry", function()
    local btb = bp.BTB.new(4)
    btb = btb:update(0x100, 0xA00)
    btb = btb:update(0x104, 0xB00)
    local t1, _ = btb:lookup(0x100)
    local t2, _ = btb:lookup(0x104)
    expect(t1).to_be_nil()
    expect(t2).to_be(0xB00)
    return Verdict.pass()
end)

suite:add("btb/stores-branch-type-metadata", function()
    local btb = bp.BTB.new()
    btb = btb:update(0x100, 0x200, "call")
    local entry = btb:get_entry(0x100)
    expect(entry).to_be_defined()
    expect(entry.branch_type).to_be("call")
    return Verdict.pass()
end)

suite:add("btb/get-entry-returns-nil-for-unknown-pc", function()
    local btb = bp.BTB.new()
    expect(btb:get_entry(0x999)).to_be_nil()
    return Verdict.pass()
end)

suite:add("btb/resets-all-state", function()
    local btb = bp.BTB.new()
    btb = btb:update(0x100, 0x200)
    local _, btb2 = btb:lookup(0x100)
    btb2 = btb2:reset()
    local target, _ = btb2:lookup(0x100)
    expect(target).to_be_nil()
    expect(btb2.lookups).to_be(0)
    return Verdict.pass()
end)

-- =========================================================================
-- Integration tests
-- =========================================================================

suite:add("integration/compares-predictor-accuracy-on-loop", function()
    local outcomes = {}
    for _ = 1, 3 do
        for _ = 1, 9 do table.insert(outcomes, true) end
        table.insert(outcomes, false)
    end

    local predictors = {
        always_taken    = bp.AlwaysTaken.new(),
        always_not      = bp.AlwaysNotTaken.new(),
        one_bit         = bp.OneBit.new(),
        two_bit         = bp.TwoBit.new(),
    }

    for name, p in pairs(predictors) do
        for _, taken in ipairs(outcomes) do
            local pred, _ = p:predict(0x100)
            local _ = pred
            p = p:update(0x100, taken)
        end
        predictors[name] = p
    end

    local acc_2bit = predictors.two_bit:get_stats():accuracy()
    local acc_1bit = predictors.one_bit:get_stats():accuracy()
    local acc_at   = predictors.always_taken:get_stats():accuracy()

    expect(acc_at).to_be_greater_than_or_equal(90.0 - 0.01)
    expect(acc_2bit).to_be_greater_than_or_equal(acc_1bit - 10)
    return Verdict.pass()
end)

suite:add("integration/btb-plus-twobit-combined", function()
    local pred = bp.TwoBit.new()
    local btb  = bp.BTB.new()

    for _ = 1, 5 do
        pred = pred:update(0x100, true)
        btb  = btb:update(0x100, 0x50)
    end

    local prediction, _ = pred:predict(0x100)
    local target, _     = btb:lookup(0x100)

    expect(prediction.predicted_taken).to_be(true)
    expect(target).to_be(0x50)
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
