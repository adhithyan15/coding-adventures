-- ============================================================================
-- Tests for event_loop — event emitter and tick scheduler
-- ============================================================================
--
-- ## Testing Strategy
--
-- 1. on / emit — basic register-and-fire.
-- 2. once — fires exactly once.
-- 3. off — removes handlers correctly.
-- 4. Multiple handlers for same event all fire.
-- 5. on_tick / tick — fires tick handlers with correct delta_time.
-- 6. run — fires the right number of ticks.
-- 7. step — convenience alias for one tick.
-- 8. elapsed_time and tick_count are updated correctly.
-- 9. Handlers registered during emit do not fire for the current emit.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local EventLoop = require("coding_adventures.event_loop")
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

-- ---------------------------------------------------------------------------
-- new()
-- ---------------------------------------------------------------------------

test("new/zero-initial-state", function()
    local loop = EventLoop.new()
    expect(loop.elapsed_time).to_be(0.0)
    expect(loop.tick_count).to_be(0)
end)

-- ---------------------------------------------------------------------------
-- on / emit
-- ---------------------------------------------------------------------------

test("on-emit/fires-registered-handler", function()
    local loop = EventLoop.new()
    local fired = false
    loop:on("test", function(_data) fired = true end)
    loop:emit("test", {})
    expect(fired).to_be(true)
end)

test("on-emit/passes-data-to-handler", function()
    local loop = EventLoop.new()
    local received = nil
    loop:on("msg", function(data) received = data.value end)
    loop:emit("msg", { value = 42 })
    expect(received).to_be(42)
end)

test("on-emit/noop-when-no-handlers", function()
    local loop = EventLoop.new()
    expect(function()
        loop:emit("nonexistent", {})
    end).is_not.to_throw()
end)

test("on-emit/multiple-handlers-fire-in-order", function()
    local loop = EventLoop.new()
    local calls = {}
    loop:on("ev", function(_) table.insert(calls, "first")  end)
    loop:on("ev", function(_) table.insert(calls, "second") end)
    loop:on("ev", function(_) table.insert(calls, "third")  end)
    loop:emit("ev", nil)
    expect(calls).to_equal({"first", "second", "third"})
end)

test("on-emit/different-events-independent", function()
    local loop = EventLoop.new()
    local a_count, b_count = 0, 0
    loop:on("a", function(_) a_count = a_count + 1 end)
    loop:on("b", function(_) b_count = b_count + 1 end)
    loop:emit("a", nil)
    loop:emit("a", nil)
    loop:emit("b", nil)
    expect(a_count).to_be(2)
    expect(b_count).to_be(1)
end)

test("on-emit/same-event-fires-each-time", function()
    local loop = EventLoop.new()
    local count = 0
    loop:on("tick", function(_) count = count + 1 end)
    loop:emit("tick", nil)
    loop:emit("tick", nil)
    loop:emit("tick", nil)
    expect(count).to_be(3)
end)

-- ---------------------------------------------------------------------------
-- once
-- ---------------------------------------------------------------------------

test("once/fires-exactly-once", function()
    local loop = EventLoop.new()
    local count = 0
    loop:once("ev", function(_) count = count + 1 end)
    loop:emit("ev", nil)
    loop:emit("ev", nil)
    loop:emit("ev", nil)
    expect(count).to_be(1)
end)

test("once/passes-data", function()
    local loop = EventLoop.new()
    local received = nil
    loop:once("init", function(data) received = data.version end)
    loop:emit("init", { version = "1.0" })
    expect(received).to_be("1.0")
end)

test("once/does-not-affect-persistent-handlers", function()
    local loop = EventLoop.new()
    local once_count = 0
    local always_count = 0
    loop:once("ev", function(_) once_count   = once_count   + 1 end)
    loop:on("ev",   function(_) always_count = always_count + 1 end)
    loop:emit("ev", nil)
    loop:emit("ev", nil)
    expect(once_count).to_be(1)
    expect(always_count).to_be(2)
end)

-- ---------------------------------------------------------------------------
-- off
-- ---------------------------------------------------------------------------

test("off/removes-all-handlers-when-nil", function()
    local loop = EventLoop.new()
    local count = 0
    loop:on("ev", function(_) count = count + 1 end)
    loop:on("ev", function(_) count = count + 1 end)
    loop:off("ev")
    loop:emit("ev", nil)
    expect(count).to_be(0)
end)

test("off/removes-only-specified-handler", function()
    local loop = EventLoop.new()
    local a_count, b_count = 0, 0
    local function handler_a(_) a_count = a_count + 1 end
    local function handler_b(_) b_count = b_count + 1 end
    loop:on("ev", handler_a)
    loop:on("ev", handler_b)
    loop:off("ev", handler_a)
    loop:emit("ev", nil)
    expect(a_count).to_be(0)
    expect(b_count).to_be(1)
end)

test("off/nonexistent-event-no-error", function()
    local loop = EventLoop.new()
    expect(function()
        loop:off("no_such_event")
    end).is_not.to_throw()
end)

test("off/specific-handler-nonexistent-event-no-error", function()
    local loop = EventLoop.new()
    expect(function()
        loop:off("no_such_event", function() end)
    end).is_not.to_throw()
end)

test("off/removes-only-first-occurrence", function()
    local loop = EventLoop.new()
    local count = 0
    local function handler(_) count = count + 1 end
    loop:on("ev", handler)
    loop:on("ev", handler)
    loop:off("ev", handler)
    loop:emit("ev", nil)
    -- One handler remains after removing the first occurrence.
    expect(count).to_be(1)
end)

-- ---------------------------------------------------------------------------
-- on_tick / tick
-- ---------------------------------------------------------------------------

test("tick/fires-tick-handler-each-call", function()
    local loop = EventLoop.new()
    local count = 0
    loop:on_tick(function(_dt) count = count + 1 end)
    loop:tick()
    loop:tick()
    loop:tick()
    expect(count).to_be(3)
end)

test("tick/passes-delta-time", function()
    local loop = EventLoop.new()
    local received_dts = {}
    loop:on_tick(function(dt) table.insert(received_dts, dt) end)
    loop:tick(0.5)
    loop:tick(1.0)
    loop:tick(0.25)
    expect(received_dts).to_equal({0.5, 1.0, 0.25})
end)

test("tick/default-delta-time-1.0", function()
    local loop = EventLoop.new()
    local received = nil
    loop:on_tick(function(dt) received = dt end)
    loop:tick()
    expect(received).to_be(1.0)
end)

test("tick/multiple-handlers-in-order", function()
    local loop = EventLoop.new()
    local order = {}
    loop:on_tick(function(_) table.insert(order, "A") end)
    loop:on_tick(function(_) table.insert(order, "B") end)
    loop:tick()
    expect(order).to_equal({"A", "B"})
end)

test("tick/updates-elapsed-time", function()
    local loop = EventLoop.new()
    loop:tick(0.5)
    loop:tick(0.25)
    loop:tick(1.0)
    expect(loop.elapsed_time).to_be(1.75)
end)

test("tick/increments-tick-count", function()
    local loop = EventLoop.new()
    loop:tick()
    loop:tick()
    loop:tick()
    expect(loop.tick_count).to_be(3)
end)

-- ---------------------------------------------------------------------------
-- run
-- ---------------------------------------------------------------------------

test("run/specified-tick-count", function()
    local loop = EventLoop.new()
    local count = 0
    loop:on_tick(function(_) count = count + 1 end)
    loop:run(7)
    expect(count).to_be(7)
end)

test("run/uses-provided-delta-time", function()
    local loop = EventLoop.new()
    loop:run(4, 0.25)
    expect(loop.elapsed_time).to_be(1.0)
    expect(loop.tick_count).to_be(4)
end)

test("run/defaults-to-1-tick-and-dt-1.0", function()
    local loop = EventLoop.new()
    loop:run()
    expect(loop.elapsed_time).to_be(1.0)
    expect(loop.tick_count).to_be(1)
end)

-- ---------------------------------------------------------------------------
-- step
-- ---------------------------------------------------------------------------

test("step/runs-one-tick", function()
    local loop = EventLoop.new()
    local count = 0
    loop:on_tick(function(_) count = count + 1 end)
    loop:step()
    expect(count).to_be(1)
end)

test("step/passes-delta-time", function()
    local loop = EventLoop.new()
    local received = nil
    loop:on_tick(function(dt) received = dt end)
    loop:step(0.016)
    expect(received).to_be(0.016)
end)

-- ---------------------------------------------------------------------------
-- Interaction between emit and tick
-- ---------------------------------------------------------------------------

test("interaction/emit-and-tick-coexist", function()
    local loop = EventLoop.new()
    local tick_count  = 0
    local event_count = 0
    loop:on_tick(function(_) tick_count  = tick_count  + 1 end)
    loop:on("hit",  function(_) event_count = event_count + 1 end)
    loop:run(3)
    loop:emit("hit", nil)
    loop:emit("hit", nil)
    expect(tick_count).to_be(3)
    expect(event_count).to_be(2)
end)

os.exit(Harness.run_main(suite), true)
