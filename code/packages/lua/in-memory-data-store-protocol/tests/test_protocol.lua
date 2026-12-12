package.path = table.concat({
    "../src/?.lua",
    "../src/?/init.lua",
    "../../test_bootstrap/src/?.lua",
    "../../test_bootstrap/src/?/init.lua",
    package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local protocol = require("coding_adventures.in_memory_data_store_protocol")
local CommandFrame = protocol.CommandFrame
local EngineResponse = protocol.EngineResponse

local suite = Harness.Suite.new()

local function test(id, fn)
    suite:add(id, function(ctx)
        local ok, err = pcall(fn, ctx)
        if not ok then
            if getmetatable(err) == tb.Expect.AssertionError then
                return Verdict.fail("not-deep-equal", err.message)
            end
            error(err, 0)
        end
        return Verdict.pass()
    end)
end

test("ascii_upper/uppercases_ascii_bytes", function()
    expect(protocol.ascii_upper("get")).to_be("GET")
    expect(protocol.ascii_upper("mSeT")).to_be("MSET")
    expect(protocol.ascii_upper("ping-2")).to_be("PING-2")
end)

test("ascii_upper/rejects_non_string_and_non_ascii", function()
    expect(function() protocol.ascii_upper(1) end).to_throw("data must be a string")
    expect(function() protocol.ascii_upper("\255") end).to_throw("data must contain only ASCII bytes")
end)

test("CommandFrame/builds_normalized_frames", function()
    local frame = CommandFrame.from_parts({"set", "key", "value"})
    expect(frame.command).to_be("SET")
    expect(frame.args).to_equal({"key", "value"})
    expect(frame:to_parts()).to_equal({"SET", "key", "value"})
    expect(CommandFrame.from_parts({})).to_be_nil()
end)

test("CommandFrame/defensively_copies_arrays", function()
    local args = {"key"}
    local frame = CommandFrame.new("GET", args)
    args[1] = "changed"
    expect(frame.args).to_equal({"key"})

    local parts = frame:to_parts()
    parts[2] = "changed"
    expect(frame:to_parts()).to_equal({"GET", "key"})
end)

test("CommandFrame/validates_inputs", function()
    expect(function() CommandFrame.new(1) end).to_throw("command must be a string")
    expect(function() CommandFrame.new("GET", "key") end).to_throw("args must be a table")
    expect(function() CommandFrame.new("GET", {1}) end).to_throw("args[1] must be a string")
    expect(function() CommandFrame.from_parts("GET") end).to_throw("parts must be a table")
    expect(function() CommandFrame.from_parts({"GET", 1}) end).to_throw("parts[2] must be a string")
end)

test("EngineResponse/constructs_scalar_and_convenience", function()
    expect(EngineResponse.simple_string("PONG")).to_equal({kind = "simple_string", value = "PONG"})
    expect(EngineResponse.error("ERR")).to_equal({kind = "error", value = "ERR"})
    expect(EngineResponse.integer(42)).to_equal({kind = "integer", value = 42})
    expect(EngineResponse.bulk_string("value")).to_equal({kind = "bulk_string", value = "value"})
    expect(EngineResponse.ok()).to_equal({kind = "simple_string", value = "OK"})
    expect(EngineResponse.null().kind).to_be("bulk_string")
    expect(EngineResponse.null().value).to_be_nil()
    expect(EngineResponse.zero()).to_equal({kind = "integer", value = 0})
    expect(EngineResponse.one()).to_equal({kind = "integer", value = 1})
end)

test("EngineResponse/constructs_defensive_arrays_and_null", function()
    local values = {EngineResponse.ok(), EngineResponse.integer(3)}
    local response = EngineResponse.array(values)
    values[1] = EngineResponse.error("changed")
    expect(response.kind).to_be("array")
    expect(response.value[1].kind).to_be("simple_string")
    expect(response.value[2].value).to_be(3)
    expect(EngineResponse.array(nil).kind).to_be("array")
    expect(EngineResponse.array(nil).value).to_be_nil()
end)

test("EngineResponse/validates_kinds_and_payloads", function()
    expect(function() EngineResponse.new("unknown", nil) end).to_throw("invalid response kind: unknown")
    expect(function() EngineResponse.simple_string(1) end).to_throw("simple_string value must be a string")
    expect(function() EngineResponse.integer(1.5) end).to_throw("integer value must be an integer")
    expect(function() EngineResponse.bulk_string(1) end).to_throw("bulk_string value must be a string or nil")
    expect(function() EngineResponse.array({"not a response"}) end).to_throw("array response value[1] must be an EngineResponse")
end)

os.exit(Harness.run_main(suite), true)
