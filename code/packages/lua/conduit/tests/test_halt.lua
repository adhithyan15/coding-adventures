-- test_halt.lua — Tests for conduit.halt
--
-- Covers: HaltError table construction, raise(), is_halt_error().

package.path  = "../?.lua;../?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path
package.cpath = "../?.so;../?.dll;" .. package.cpath

local halt_mod = require("conduit.halt")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

-- ---------------------------------------------------------------------------
-- halt.new()
-- ---------------------------------------------------------------------------

suite:add("new/returns_conduit_halt_true", function()
    local e = halt_mod.new(503, "Under maintenance")
    expect(e.__conduit_halt).to_be(true)
    return Verdict.pass()
end)

suite:add("new/stores_status_code", function()
    local e = halt_mod.new(403, "Forbidden")
    expect(e.status).to_be(403)
    return Verdict.pass()
end)

suite:add("new/stores_body", function()
    local e = halt_mod.new(503, "Down for maintenance")
    expect(e.body).to_be("Down for maintenance")
    return Verdict.pass()
end)

suite:add("new/defaults_body_empty_when_nil", function()
    local e = halt_mod.new(200)
    expect(e.body).to_be("")
    return Verdict.pass()
end)

suite:add("new/defaults_headers_empty_when_nil", function()
    local e = halt_mod.new(200, "")
    expect(e.headers).to_equal({})
    return Verdict.pass()
end)

suite:add("new/stores_custom_headers", function()
    local hdrs = {{"location", "/"}}
    local e = halt_mod.new(301, "", hdrs)
    expect(e.headers).to_equal({{"location", "/"}})
    return Verdict.pass()
end)

suite:add("new/independent_tables", function()
    local a = halt_mod.new(200, "a")
    local b = halt_mod.new(404, "b")
    expect(a).is_not.to_be(b)
    expect(a.body).to_be("a")
    expect(b.body).to_be("b")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- halt.raise()
-- ---------------------------------------------------------------------------

suite:add("raise/raises_error", function()
    local ok = pcall(halt_mod.raise, 403, "Forbidden")
    expect(ok).to_be(false)
    return Verdict.pass()
end)

suite:add("raise/raised_error_is_halt_table", function()
    local ok, err = pcall(halt_mod.raise, 403, "Forbidden")
    expect(ok).to_be(false)
    expect(type(err)).to_be("table")
    expect(err.__conduit_halt).to_be(true)
    return Verdict.pass()
end)

suite:add("raise/raised_has_status", function()
    local ok, err = pcall(halt_mod.raise, 503, "Maintenance")
    expect(ok).to_be(false)
    expect(err.status).to_be(503)
    return Verdict.pass()
end)

suite:add("raise/raised_has_body", function()
    local ok, err = pcall(halt_mod.raise, 503, "Maintenance")
    expect(ok).to_be(false)
    expect(err.body).to_be("Maintenance")
    return Verdict.pass()
end)

suite:add("raise/raised_has_custom_headers", function()
    local ok, err = pcall(halt_mod.raise, 301, "", {{"location", "/redirect"}})
    expect(ok).to_be(false)
    expect(err.headers).to_equal({{"location", "/redirect"}})
    return Verdict.pass()
end)

suite:add("raise/no_body_defaults_empty", function()
    local ok, err = pcall(halt_mod.raise, 204)
    expect(ok).to_be(false)
    expect(err.body).to_be("")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- halt.is_halt_error()
-- ---------------------------------------------------------------------------

suite:add("is_halt_error/true_for_new", function()
    local e = halt_mod.new(200, "")
    expect(halt_mod.is_halt_error(e)).to_be(true)
    return Verdict.pass()
end)

suite:add("is_halt_error/true_for_raised", function()
    local ok, err = pcall(halt_mod.raise, 400, "Bad")
    expect(ok).to_be(false)
    expect(halt_mod.is_halt_error(err)).to_be(true)
    return Verdict.pass()
end)

suite:add("is_halt_error/false_for_string_error", function()
    local ok, err = pcall(error, "something went wrong")
    expect(ok).to_be(false)
    expect(halt_mod.is_halt_error(err)).to_be(false)
    return Verdict.pass()
end)

suite:add("is_halt_error/false_for_plain_table", function()
    expect(halt_mod.is_halt_error({ status = 200 })).to_be(false)
    return Verdict.pass()
end)

suite:add("is_halt_error/false_for_nil", function()
    expect(halt_mod.is_halt_error(nil)).to_be(false)
    return Verdict.pass()
end)

suite:add("is_halt_error/false_for_number", function()
    expect(halt_mod.is_halt_error(42)).to_be(false)
    return Verdict.pass()
end)

suite:add("is_halt_error/false_for_flag_false", function()
    expect(halt_mod.is_halt_error({ __conduit_halt = false, status = 200 })).to_be(false)
    return Verdict.pass()
end)

local code = Harness.run_main(suite)
os.exit(code, true)
