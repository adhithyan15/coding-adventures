-- Tests for the clock package.
--
-- These tests verify the fundamental clock behavior: signal toggling,
-- edge detection, cycle counting, listener notification, frequency
-- division, and multi-phase generation.
--
-- Every test mirrors (and extends) the Go test suite to ensure the Lua
-- port is behavior-identical.
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local tb = require("coding_adventures.test_bootstrap")
local expect = tb.Expect.expect
local Harness = tb.Harness
local Verdict = tb.Verdict

local clock_mod = require("coding_adventures.clock")
local Clock = clock_mod.Clock
local ClockEdge = clock_mod.ClockEdge
local ClockDivider = clock_mod.ClockDivider
local MultiPhaseClock = clock_mod.MultiPhaseClock

local suite = Harness.Suite.new()

-- ===========================================================================
-- ClockEdge
-- ===========================================================================

suite:add("clock-edge/stores-fields-correctly", function()
    local edge = ClockEdge.new(3, 1, true, false)
    expect(edge.cycle).to_be(3)
    expect(edge.value).to_be(1)
    expect(edge.is_rising).to_be(true)
    expect(edge.is_falling).to_be(false)
    return Verdict.pass()
end)

suite:add("clock-edge/accepts-cycle-0", function()
    local edge = ClockEdge.new(0, 0, false, false)
    expect(edge.cycle).to_be(0)
    return Verdict.pass()
end)

suite:add("clock-edge/rejects-non-integer-cycle", function()
    expect(function() ClockEdge.new(1.5, 0, false, false) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-edge/rejects-negative-cycle", function()
    expect(function() ClockEdge.new(-1, 0, false, false) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-edge/rejects-invalid-value", function()
    expect(function() ClockEdge.new(1, 2, true, false) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-edge/rejects-non-boolean-is-rising", function()
    expect(function() ClockEdge.new(1, 0, 1, false) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-edge/rejects-non-boolean-is-falling", function()
    expect(function() ClockEdge.new(1, 0, false, "no") end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-edge/rejects-string-cycle", function()
    expect(function() ClockEdge.new("abc", 0, false, false) end).to_throw()
    return Verdict.pass()
end)

-- ===========================================================================
-- Clock -- constructor
-- ===========================================================================

suite:add("clock-constructor/starts-at-value-0", function()
    local clk = Clock.new(1000000)
    expect(clk.value).to_be(0)
    return Verdict.pass()
end)

suite:add("clock-constructor/starts-at-cycle-0", function()
    local clk = Clock.new(1000000)
    expect(clk.cycle).to_be(0)
    return Verdict.pass()
end)

suite:add("clock-constructor/starts-with-zero-ticks", function()
    local clk = Clock.new(1000000)
    expect(clk:total_ticks()).to_be(0)
    return Verdict.pass()
end)

suite:add("clock-constructor/stores-custom-frequency", function()
    local clk = Clock.new(3000000000)
    expect(clk.frequency_hz).to_be(3000000000)
    return Verdict.pass()
end)

suite:add("clock-constructor/rejects-zero-frequency", function()
    expect(function() Clock.new(0) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-constructor/rejects-negative-frequency", function()
    expect(function() Clock.new(-100) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-constructor/rejects-non-integer-frequency", function()
    expect(function() Clock.new(1.5) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-constructor/rejects-string-frequency", function()
    expect(function() Clock.new("fast") end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-constructor/rejects-nil-frequency", function()
    expect(function() Clock.new(nil) end).to_throw()
    return Verdict.pass()
end)

-- ===========================================================================
-- Clock -- tick
-- ===========================================================================

suite:add("clock-tick/first-tick-is-rising-edge", function()
    local clk = Clock.new(1000000)
    local edge = clk:tick()
    expect(edge.is_rising).to_be(true)
    expect(edge.is_falling).to_be(false)
    expect(edge.value).to_be(1)
    expect(clk.value).to_be(1)
    return Verdict.pass()
end)

suite:add("clock-tick/second-tick-is-falling-edge", function()
    local clk = Clock.new(1000000)
    clk:tick()
    local edge = clk:tick()
    expect(edge.is_rising).to_be(false)
    expect(edge.is_falling).to_be(true)
    expect(edge.value).to_be(0)
    return Verdict.pass()
end)

suite:add("clock-tick/alternates-over-10-ticks", function()
    local clk = Clock.new(1000000)
    for i = 1, 10 do
        local edge = clk:tick()
        if i % 2 == 1 then
            expect(edge.is_rising).to_be(true)
        else
            expect(edge.is_falling).to_be(true)
        end
    end
    return Verdict.pass()
end)

suite:add("clock-tick/increments-cycle-on-rising-edges", function()
    local clk = Clock.new(1000000)

    local edge1 = clk:tick()
    expect(edge1.cycle).to_be(1)
    expect(clk.cycle).to_be(1)

    local edge2 = clk:tick()
    expect(edge2.cycle).to_be(1)
    expect(clk.cycle).to_be(1)

    local edge3 = clk:tick()
    expect(edge3.cycle).to_be(2)
    expect(clk.cycle).to_be(2)
    return Verdict.pass()
end)

suite:add("clock-tick/increments-tick-count-on-every-tick", function()
    local clk = Clock.new(1000000)
    clk:tick()
    expect(clk:total_ticks()).to_be(1)
    clk:tick()
    expect(clk:total_ticks()).to_be(2)
    clk:tick()
    expect(clk:total_ticks()).to_be(3)
    return Verdict.pass()
end)

-- ===========================================================================
-- Clock -- full_cycle
-- ===========================================================================

suite:add("clock-full-cycle/returns-rising-then-falling", function()
    local clk = Clock.new(1000000)
    local rising, falling = clk:full_cycle()
    expect(rising.is_rising).to_be(true)
    expect(falling.is_falling).to_be(true)
    return Verdict.pass()
end)

suite:add("clock-full-cycle/ends-at-value-0", function()
    local clk = Clock.new(1000000)
    clk:full_cycle()
    expect(clk.value).to_be(0)
    return Verdict.pass()
end)

suite:add("clock-full-cycle/increments-cycle-count-to-1", function()
    local clk = Clock.new(1000000)
    clk:full_cycle()
    expect(clk.cycle).to_be(1)
    return Verdict.pass()
end)

suite:add("clock-full-cycle/produces-two-ticks", function()
    local clk = Clock.new(1000000)
    clk:full_cycle()
    expect(clk:total_ticks()).to_be(2)
    return Verdict.pass()
end)

-- ===========================================================================
-- Clock -- run
-- ===========================================================================

suite:add("clock-run/produces-correct-edge-count", function()
    local clk = Clock.new(1000000)
    local edges = clk:run(5)
    expect(#edges).to_be(10)
    return Verdict.pass()
end)

suite:add("clock-run/edges-alternate-rising-falling", function()
    local clk = Clock.new(1000000)
    local edges = clk:run(3)
    for i, edge in ipairs(edges) do
        if i % 2 == 1 then
            expect(edge.is_rising).to_be(true)
        else
            expect(edge.is_falling).to_be(true)
        end
    end
    return Verdict.pass()
end)

suite:add("clock-run/sets-final-cycle-count-correctly", function()
    local clk = Clock.new(1000000)
    clk:run(7)
    expect(clk.cycle).to_be(7)
    return Verdict.pass()
end)

suite:add("clock-run/rejects-zero-cycles", function()
    local clk = Clock.new(1000000)
    expect(function() clk:run(0) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-run/rejects-negative-cycles", function()
    local clk = Clock.new(1000000)
    expect(function() clk:run(-1) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-run/rejects-non-integer-cycles", function()
    local clk = Clock.new(1000000)
    expect(function() clk:run(2.5) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-run/produces-14-ticks-for-7-cycles", function()
    local clk = Clock.new(1000000)
    clk:run(7)
    expect(clk:total_ticks()).to_be(14)
    return Verdict.pass()
end)

-- ===========================================================================
-- Clock -- listeners
-- ===========================================================================

suite:add("clock-listeners/listener-called-on-tick", function()
    local clk = Clock.new(1000000)
    local received = {}
    clk:register_listener(function(edge)
        received[#received + 1] = edge
    end)
    clk:tick()
    expect(#received).to_be(1)
    expect(received[1].is_rising).to_be(true)
    return Verdict.pass()
end)

suite:add("clock-listeners/listener-sees-all-edges", function()
    local clk = Clock.new(1000000)
    local received = {}
    clk:register_listener(function(edge)
        received[#received + 1] = edge
    end)
    clk:run(3)
    expect(#received).to_be(6)
    return Verdict.pass()
end)

suite:add("clock-listeners/multiple-listeners-all-receive-edges", function()
    local clk = Clock.new(1000000)
    local a, b = {}, {}
    clk:register_listener(function(edge) a[#a + 1] = edge end)
    clk:register_listener(function(edge) b[#b + 1] = edge end)
    clk:tick()
    expect(#a).to_be(1)
    expect(#b).to_be(1)
    return Verdict.pass()
end)

suite:add("clock-listeners/unregister-stops-notification", function()
    local clk = Clock.new(1000000)
    local received = {}
    clk:register_listener(function(edge)
        received[#received + 1] = edge
    end)
    clk:tick()
    clk:unregister_listener(1)
    clk:tick()
    expect(#received).to_be(1)
    return Verdict.pass()
end)

suite:add("clock-listeners/unregister-out-of-range-errors", function()
    local clk = Clock.new(1000000)
    expect(function() clk:unregister_listener(1) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-listeners/unregister-zero-index-errors", function()
    local clk = Clock.new(1000000)
    expect(function() clk:unregister_listener(0) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-listeners/unregister-negative-index-errors", function()
    local clk = Clock.new(1000000)
    expect(function() clk:unregister_listener(-1) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-listeners/listener-count-tracks-correctly", function()
    local clk = Clock.new(1000000)
    expect(clk:listener_count()).to_be(0)
    clk:register_listener(function() end)
    expect(clk:listener_count()).to_be(1)
    clk:register_listener(function() end)
    expect(clk:listener_count()).to_be(2)
    return Verdict.pass()
end)

suite:add("clock-listeners/rejects-non-function-listener", function()
    local clk = Clock.new(1000000)
    expect(function() clk:register_listener("not a function") end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-listeners/rejects-nil-listener", function()
    local clk = Clock.new(1000000)
    expect(function() clk:register_listener(nil) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-listeners/unregister-with-non-integer-errors", function()
    local clk = Clock.new(1000000)
    clk:register_listener(function() end)
    expect(function() clk:unregister_listener(1.5) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-listeners/listener-count-decrements-after-unregister", function()
    local clk = Clock.new(1000000)
    clk:register_listener(function() end)
    clk:register_listener(function() end)
    expect(clk:listener_count()).to_be(2)
    clk:unregister_listener(1)
    expect(clk:listener_count()).to_be(1)
    return Verdict.pass()
end)

-- ===========================================================================
-- Clock -- reset
-- ===========================================================================

suite:add("clock-reset/resets-value-to-0", function()
    local clk = Clock.new(1000000)
    clk:tick()
    clk:reset()
    expect(clk.value).to_be(0)
    return Verdict.pass()
end)

suite:add("clock-reset/resets-cycle-to-0", function()
    local clk = Clock.new(1000000)
    clk:run(5)
    clk:reset()
    expect(clk.cycle).to_be(0)
    return Verdict.pass()
end)

suite:add("clock-reset/resets-ticks-to-0", function()
    local clk = Clock.new(1000000)
    clk:run(5)
    clk:reset()
    expect(clk:total_ticks()).to_be(0)
    return Verdict.pass()
end)

suite:add("clock-reset/preserves-listeners", function()
    local clk = Clock.new(1000000)
    local received = {}
    clk:register_listener(function(edge)
        received[#received + 1] = edge
    end)
    clk:run(3)
    clk:reset()
    clk:tick()
    expect(#received).to_be(7)
    return Verdict.pass()
end)

suite:add("clock-reset/preserves-frequency", function()
    local clk = Clock.new(5000000)
    clk:run(10)
    clk:reset()
    expect(clk.frequency_hz).to_be(5000000)
    return Verdict.pass()
end)

suite:add("clock-reset/allows-normal-operation-after-reset", function()
    local clk = Clock.new(1000000)
    clk:run(5)
    clk:reset()
    local edge = clk:tick()
    expect(edge.is_rising).to_be(true)
    expect(edge.cycle).to_be(1)
    return Verdict.pass()
end)

-- ===========================================================================
-- Clock -- period_ns
-- ===========================================================================

suite:add("clock-period/1-mhz-is-1000-ns", function()
    local clk = Clock.new(1000000)
    expect(clk:period_ns()).to_be(1000.0)
    return Verdict.pass()
end)

suite:add("clock-period/1-ghz-is-1-ns", function()
    local clk = Clock.new(1000000000)
    expect(clk:period_ns()).to_be(1.0)
    return Verdict.pass()
end)

suite:add("clock-period/3-ghz-approx-0.333-ns", function()
    local clk = Clock.new(3000000000)
    local expected = 1e9 / 3000000000
    expect(clk:period_ns()).to_be_close_to(expected, 10)
    return Verdict.pass()
end)

suite:add("clock-period/100-hz-is-10000000-ns", function()
    local clk = Clock.new(100)
    expect(clk:period_ns()).to_be(10000000.0)
    return Verdict.pass()
end)

-- ===========================================================================
-- ClockDivider
-- ===========================================================================

suite:add("clock-divider/divides-by-2", function()
    local master = Clock.new(1000000)
    local divider = ClockDivider.new(master, 2)
    master:run(4)
    expect(divider.output.cycle).to_be(2)
    return Verdict.pass()
end)

suite:add("clock-divider/divides-by-4", function()
    local master = Clock.new(1000000000)
    local divider = ClockDivider.new(master, 4)
    master:run(8)
    expect(divider.output.cycle).to_be(2)
    return Verdict.pass()
end)

suite:add("clock-divider/sets-output-frequency-correctly", function()
    local master = Clock.new(1000000000)
    local divider = ClockDivider.new(master, 4)
    expect(divider.output.frequency_hz).to_be(250000000)
    return Verdict.pass()
end)

suite:add("clock-divider/output-value-returns-to-0-after-full-cycle", function()
    local master = Clock.new(1000000)
    local divider = ClockDivider.new(master, 2)
    master:run(2)
    expect(divider.output.value).to_be(0)
    return Verdict.pass()
end)

suite:add("clock-divider/rejects-divisor-of-1", function()
    local master = Clock.new(1000000)
    expect(function() ClockDivider.new(master, 1) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-divider/rejects-divisor-of-0", function()
    local master = Clock.new(1000000)
    expect(function() ClockDivider.new(master, 0) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-divider/rejects-negative-divisor", function()
    local master = Clock.new(1000000)
    expect(function() ClockDivider.new(master, -1) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-divider/rejects-non-integer-divisor", function()
    local master = Clock.new(1000000)
    expect(function() ClockDivider.new(master, 2.5) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-divider/rejects-nil-source", function()
    expect(function() ClockDivider.new(nil, 2) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-divider/rejects-non-clock-source", function()
    expect(function() ClockDivider.new("not a clock", 2) end).to_throw()
    return Verdict.pass()
end)

suite:add("clock-divider/output-has-correct-tick-count", function()
    local master = Clock.new(1000000)
    local divider = ClockDivider.new(master, 3)
    master:run(6)
    expect(divider.output:total_ticks()).to_be(4)
    return Verdict.pass()
end)

suite:add("clock-divider/output-can-have-own-listeners", function()
    local master = Clock.new(1000000)
    local divider = ClockDivider.new(master, 2)
    local received = {}
    divider.output:register_listener(function(edge)
        received[#received + 1] = edge
    end)
    master:run(4)
    expect(#received).to_be(4)
    return Verdict.pass()
end)

suite:add("clock-divider/handles-non-exact-division-floor", function()
    local master = Clock.new(1000)
    local divider = ClockDivider.new(master, 3)
    expect(divider.output.frequency_hz).to_be(333)
    return Verdict.pass()
end)

suite:add("clock-divider/divides-by-large-divisor", function()
    local master = Clock.new(1000000)
    local divider = ClockDivider.new(master, 100)
    master:run(300)
    expect(divider.output.cycle).to_be(3)
    return Verdict.pass()
end)

-- ===========================================================================
-- MultiPhaseClock
-- ===========================================================================

suite:add("multi-phase/all-phases-start-at-0", function()
    local master = Clock.new(1000000)
    local mpc = MultiPhaseClock.new(master, 4)
    for i = 0, 3 do
        expect(mpc:get_phase(i)).to_be(0)
    end
    return Verdict.pass()
end)

suite:add("multi-phase/first-rising-edge-activates-phase-0", function()
    local master = Clock.new(1000000)
    local mpc = MultiPhaseClock.new(master, 4)
    master:tick()
    expect(mpc:get_phase(0)).to_be(1)
    for i = 1, 3 do
        expect(mpc:get_phase(i)).to_be(0)
    end
    return Verdict.pass()
end)

suite:add("multi-phase/phases-rotate-on-rising-edges", function()
    local master = Clock.new(1000000)
    local mpc = MultiPhaseClock.new(master, 4)

    for expected_phase = 0, 3 do
        master:tick()
        for p = 0, 3 do
            local expected = (p == expected_phase) and 1 or 0
            expect(mpc:get_phase(p)).to_be(expected)
        end
        master:tick()
    end
    return Verdict.pass()
end)

suite:add("multi-phase/phases-wrap-around", function()
    local master = Clock.new(1000000)
    local mpc = MultiPhaseClock.new(master, 3)

    for _ = 1, 3 do
        master:full_cycle()
    end

    master:tick()
    expect(mpc:get_phase(0)).to_be(1)
    expect(mpc:get_phase(1)).to_be(0)
    expect(mpc:get_phase(2)).to_be(0)
    return Verdict.pass()
end)

suite:add("multi-phase/at-most-one-phase-active", function()
    local master = Clock.new(1000000)
    local mpc = MultiPhaseClock.new(master, 4)

    for _ = 1, 20 do
        master:tick()
        local active_count = 0
        for i = 0, 3 do
            if mpc:get_phase(i) == 1 then
                active_count = active_count + 1
            end
        end
        expect(active_count).to_be_less_than_or_equal(1)
    end
    return Verdict.pass()
end)

suite:add("multi-phase/rejects-phases-lt-2", function()
    local master = Clock.new(1000000)
    expect(function() MultiPhaseClock.new(master, 1) end).to_throw()
    return Verdict.pass()
end)

suite:add("multi-phase/rejects-phases-0", function()
    local master = Clock.new(1000000)
    expect(function() MultiPhaseClock.new(master, 0) end).to_throw()
    return Verdict.pass()
end)

suite:add("multi-phase/rejects-negative-phases", function()
    local master = Clock.new(1000000)
    expect(function() MultiPhaseClock.new(master, -2) end).to_throw()
    return Verdict.pass()
end)

suite:add("multi-phase/rejects-non-integer-phases", function()
    local master = Clock.new(1000000)
    expect(function() MultiPhaseClock.new(master, 3.5) end).to_throw()
    return Verdict.pass()
end)

suite:add("multi-phase/two-phase-clock-works", function()
    local master = Clock.new(1000000)
    local mpc = MultiPhaseClock.new(master, 2)

    master:tick()
    expect(mpc:get_phase(0)).to_be(1)
    expect(mpc:get_phase(1)).to_be(0)

    master:tick()
    master:tick()
    expect(mpc:get_phase(0)).to_be(0)
    expect(mpc:get_phase(1)).to_be(1)
    return Verdict.pass()
end)

suite:add("multi-phase/rejects-nil-source", function()
    expect(function() MultiPhaseClock.new(nil, 4) end).to_throw()
    return Verdict.pass()
end)

suite:add("multi-phase/rejects-non-clock-source", function()
    expect(function() MultiPhaseClock.new({}, 4) end).to_throw()
    return Verdict.pass()
end)

suite:add("multi-phase/get-phase-rejects-out-of-range-index", function()
    local master = Clock.new(1000000)
    local mpc = MultiPhaseClock.new(master, 4)
    expect(function() mpc:get_phase(4) end).to_throw()
    expect(function() mpc:get_phase(-1) end).to_throw()
    return Verdict.pass()
end)

suite:add("multi-phase/get-phase-rejects-non-integer-index", function()
    local master = Clock.new(1000000)
    local mpc = MultiPhaseClock.new(master, 4)
    expect(function() mpc:get_phase(1.5) end).to_throw()
    return Verdict.pass()
end)

suite:add("multi-phase/active-phase-tracks-correctly", function()
    local master = Clock.new(1000000)
    local mpc = MultiPhaseClock.new(master, 3)
    expect(mpc.active_phase).to_be(0)
    master:tick()
    expect(mpc.active_phase).to_be(1)
    master:tick()
    expect(mpc.active_phase).to_be(1)
    master:tick()
    expect(mpc.active_phase).to_be(2)
    return Verdict.pass()
end)

-- ===========================================================================
-- Module-level tests
-- ===========================================================================

suite:add("module/has-a-version", function()
    expect(clock_mod.VERSION).to_be("0.1.0")
    return Verdict.pass()
end)

suite:add("module/exports-clock", function()
    expect(clock_mod.Clock).to_be_defined()
    return Verdict.pass()
end)

suite:add("module/exports-clock-edge", function()
    expect(clock_mod.ClockEdge).to_be_defined()
    return Verdict.pass()
end)

suite:add("module/exports-clock-divider", function()
    expect(clock_mod.ClockDivider).to_be_defined()
    return Verdict.pass()
end)

suite:add("module/exports-multi-phase-clock", function()
    expect(clock_mod.MultiPhaseClock).to_be_defined()
    return Verdict.pass()
end)

-- ===========================================================================
-- Integration tests
-- ===========================================================================

suite:add("integration/divider-with-multi-phase-on-output", function()
    local master = Clock.new(4000000000)
    local divider = ClockDivider.new(master, 4)
    local mpc = MultiPhaseClock.new(divider.output, 4)

    master:run(16)

    expect(mpc.active_phase).to_be(0)
    expect(divider.output.cycle).to_be(4)
    return Verdict.pass()
end)

suite:add("integration/listener-on-source-and-divider-both-fire", function()
    local master = Clock.new(1000000)
    local master_edges = {}
    master:register_listener(function(edge) master_edges[#master_edges + 1] = edge end)

    local divider = ClockDivider.new(master, 2)
    local output_edges = {}
    divider.output:register_listener(function(edge)
        output_edges[#output_edges + 1] = edge
    end)

    master:run(4)
    expect(#master_edges).to_be(8)
    expect(#output_edges).to_be(4)
    return Verdict.pass()
end)

suite:add("integration/chained-dividers", function()
    local master = Clock.new(8000000000)
    local div1 = ClockDivider.new(master, 2)
    local div2 = ClockDivider.new(div1.output, 2)

    master:run(8)
    expect(div1.output.cycle).to_be(4)
    expect(div2.output.cycle).to_be(2)
    expect(div2.output.frequency_hz).to_be(2000000000)
    return Verdict.pass()
end)

suite:add("integration/reset-does-not-affect-divider-listeners", function()
    local master = Clock.new(1000000)
    local divider = ClockDivider.new(master, 2)
    master:run(4)
    master:reset()
    master:run(4)
    expect(divider.output.cycle).to_be(4)
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
