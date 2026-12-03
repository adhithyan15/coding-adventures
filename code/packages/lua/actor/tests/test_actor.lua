-- Tests for coding_adventures.actor
--
-- Covers: ActorResult, ActorSystem, spawn, send, run, get_state,
--         is_stopped, dead letters, cascading messages, actor creation
--         from behavior, and stop semantics.
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local Actor = require("coding_adventures.actor")
local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

-- Convenience shorthand
local Result = Actor.ActorResult
local System = Actor.ActorSystem

local suite = Harness.Suite.new()

-- ---------------------------------------------------------------------------
-- Version
-- ---------------------------------------------------------------------------

suite:add("actor/has-version", function()
    expect(Actor.VERSION).to_be_defined()
    expect(Actor.VERSION).to_be("0.1.0")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- ActorResult
-- ---------------------------------------------------------------------------

suite:add("actor-result/stores-new-state", function()
    local r = Result.new({ new_state = 42 })
    expect(r.new_state).to_be(42)
    return Verdict.pass()
end)

suite:add("actor-result/defaults-messages-to-send-empty", function()
    local r = Result.new({ new_state = 0 })
    expect(r.messages_to_send).to_be_defined()
    expect(r.messages_to_send).to_have_length(0)
    return Verdict.pass()
end)

suite:add("actor-result/defaults-actors-to-create-empty", function()
    local r = Result.new({ new_state = 0 })
    expect(r.actors_to_create).to_be_defined()
    expect(r.actors_to_create).to_have_length(0)
    return Verdict.pass()
end)

suite:add("actor-result/defaults-stop-false", function()
    local r = Result.new({ new_state = 0 })
    expect(r.stop).to_be(false)
    return Verdict.pass()
end)

suite:add("actor-result/respects-explicit-stop-true", function()
    local r = Result.new({ new_state = 0, stop = true })
    expect(r.stop).to_be(true)
    return Verdict.pass()
end)

suite:add("actor-result/stores-messages-to-send", function()
    local r = Result.new({
        new_state = 0,
        messages_to_send = {{"other", {type="hi"}}}
    })
    expect(r.messages_to_send).to_have_length(1)
    expect(r.messages_to_send[1][1]).to_be("other")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- ActorSystem construction
-- ---------------------------------------------------------------------------

suite:add("actor-system/new-creates-empty-system", function()
    local sys = System.new()
    expect(sys.actors).to_be_defined()
    expect(sys.queue).to_be_defined()
    expect(sys.dead_letters).to_be_defined()
    expect(sys.dead_letters).to_have_length(0)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- spawn
-- ---------------------------------------------------------------------------

suite:add("spawn/registers-actor-and-returns-id", function()
    local sys = System.new()
    local id = sys:spawn("myactor", 0, function(s, _) return Result.new({new_state=s}) end)
    expect(id).to_be("myactor")
    return Verdict.pass()
end)

suite:add("spawn/sets-initial-state", function()
    local sys = System.new()
    sys:spawn("a", 99, function(s, _) return Result.new({new_state=s}) end)
    expect(sys:get_state("a")).to_be(99)
    return Verdict.pass()
end)

suite:add("spawn/raises-if-id-already-taken", function()
    local sys = System.new()
    sys:spawn("dup", 0, function(s, _) return Result.new({new_state=s}) end)
    expect(function()
        sys:spawn("dup", 0, function(s, _) return Result.new({new_state=s}) end)
    end).to_throw()
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- send / run / get_state
-- ---------------------------------------------------------------------------

suite:add("send-run/delivers-message-to-actor", function()
    local sys = System.new()
    sys:spawn("counter", 0, function(state, msg)
        if msg.type == "inc" then
            return Result.new({ new_state = state + 1 })
        end
    end)
    sys:send("counter", {type="inc"})
    sys:run()
    expect(sys:get_state("counter")).to_be(1)
    return Verdict.pass()
end)

suite:add("send-run/multiple-sends-accumulate-state", function()
    local sys = System.new()
    sys:spawn("counter", 0, function(state, msg)
        if msg.type == "inc" then
            return Result.new({ new_state = state + 1 })
        end
    end)
    sys:send("counter", {type="inc"})
    sys:send("counter", {type="inc"})
    sys:send("counter", {type="inc"})
    sys:run()
    expect(sys:get_state("counter")).to_be(3)
    return Verdict.pass()
end)

suite:add("send-run/stores-complex-table-state", function()
    local sys = System.new()
    sys:spawn("store", {items={}}, function(state, msg)
        if msg.type == "add" then
            local new_items = {}
            for _, v in ipairs(state.items) do new_items[#new_items+1] = v end
            new_items[#new_items+1] = msg.value
            return Result.new({ new_state = {items=new_items} })
        end
    end)
    sys:send("store", {type="add", value="apple"})
    sys:send("store", {type="add", value="banana"})
    sys:run()
    local s = sys:get_state("store")
    expect(s.items).to_have_length(2)
    expect(s.items[1]).to_be("apple")
    expect(s.items[2]).to_be("banana")
    return Verdict.pass()
end)

suite:add("get-state/raises-for-unknown-actor", function()
    local sys = System.new()
    expect(function()
        sys:get_state("ghost")
    end).to_throw()
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Messages between actors
-- ---------------------------------------------------------------------------

suite:add("messaging/actor-sends-to-another-actor", function()
    local sys = System.new()
    -- Relay actor: forwards value to accumulator
    sys:spawn("relay", nil, function(_, msg)
        return Result.new({
            new_state = nil,
            messages_to_send = {{"accum", {type="add", val=msg.val}}}
        })
    end)
    sys:spawn("accum", 0, function(state, msg)
        if msg.type == "add" then
            return Result.new({ new_state = state + msg.val })
        end
    end)
    sys:send("relay", {val=7})
    sys:run()
    expect(sys:get_state("accum")).to_be(7)
    return Verdict.pass()
end)

suite:add("messaging/cascaded-messages-processed-in-one-run", function()
    local sys = System.new()
    -- Chain: a -> b -> c
    sys:spawn("c", 0, function(state, msg)
        return Result.new({ new_state = state + msg.n })
    end)
    sys:spawn("b", nil, function(_, msg)
        return Result.new({
            new_state = nil,
            messages_to_send = {{"c", {n = msg.n * 2}}}
        })
    end)
    sys:spawn("a", nil, function(_, msg)
        return Result.new({
            new_state = nil,
            messages_to_send = {{"b", {n = msg.n + 1}}}
        })
    end)
    sys:send("a", {n = 3})   -- a -> b with n=4, b -> c with n=8
    sys:run()
    expect(sys:get_state("c")).to_be(8)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Actor creation from behavior
-- ---------------------------------------------------------------------------

suite:add("behavior/spawns-new-actors-via-actors-to-create", function()
    local sys = System.new()
    -- "factory" spawns a worker when it receives a message
    sys:spawn("factory", nil, function(_, msg)
        return Result.new({
            new_state = nil,
            actors_to_create = {
                {
                    actor_id      = msg.worker_id,
                    initial_state = 0,
                    behavior      = function(state, m)
                        if m.type == "inc" then
                            return Result.new({ new_state = state + 1 })
                        end
                    end
                }
            }
        })
    end)
    sys:send("factory", {worker_id = "w1"})
    sys:run()
    -- w1 should now exist
    expect(sys:get_state("w1")).to_be(0)
    sys:send("w1", {type="inc"})
    sys:run()
    expect(sys:get_state("w1")).to_be(1)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Stop semantics
-- ---------------------------------------------------------------------------

suite:add("stop/marks-actor-stopped-after-run", function()
    local sys = System.new()
    sys:spawn("mortal", 0, function(state, msg)
        if msg.type == "die" then
            return Result.new({ new_state = state, stop = true })
        end
    end)
    sys:send("mortal", {type="die"})
    sys:run()
    expect(sys:is_stopped("mortal")).to_be(true)
    return Verdict.pass()
end)

suite:add("stop/messages-to-stopped-actor-go-to-dead-letters", function()
    local sys = System.new()
    sys:spawn("mortal", 0, function(state, msg)
        if msg.type == "die" then
            return Result.new({ new_state = state, stop = true })
        end
    end)
    sys:send("mortal", {type="die"})
    sys:run()
    -- Now send to the stopped actor
    sys:send("mortal", {type="ping"})
    sys:run()
    expect(sys.dead_letters).to_have_length(1)
    expect(sys.dead_letters[1][1]).to_be("mortal")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Dead letters
-- ---------------------------------------------------------------------------

suite:add("dead-letters/message-to-unknown-actor", function()
    local sys = System.new()
    sys:send("nobody", {type="hello"})
    sys:run()
    expect(sys.dead_letters).to_have_length(1)
    expect(sys.dead_letters[1][1]).to_be("nobody")
    return Verdict.pass()
end)

suite:add("dead-letters/multiple-dead-letters-accumulate", function()
    local sys = System.new()
    sys:send("ghost1", {})
    sys:send("ghost2", {})
    sys:run()
    expect(sys.dead_letters).to_have_length(2)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Queue drains completely
-- ---------------------------------------------------------------------------

suite:add("queue/run-with-no-queued-messages-is-noop", function()
    local sys = System.new()
    sys:spawn("idle", 0, function(s, _) return Result.new({new_state=s}) end)
    sys:run()   -- should not error
    expect(sys:get_state("idle")).to_be(0)
    return Verdict.pass()
end)

suite:add("queue/second-run-after-empty-is-noop", function()
    local sys = System.new()
    sys:spawn("c", 0, function(state, msg)
        return Result.new({ new_state = state + (msg.n or 0) })
    end)
    sys:send("c", {n=5})
    sys:run()
    sys:run()   -- second run on empty queue
    expect(sys:get_state("c")).to_be(5)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- is_stopped
-- ---------------------------------------------------------------------------

suite:add("is-stopped/returns-false-for-running-actor", function()
    local sys = System.new()
    sys:spawn("alive", 0, function(s, _) return Result.new({new_state=s}) end)
    expect(sys:is_stopped("alive")).to_be(false)
    return Verdict.pass()
end)

suite:add("is-stopped/raises-for-unknown-actor", function()
    local sys = System.new()
    expect(function()
        sys:is_stopped("unknown")
    end).to_throw()
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
