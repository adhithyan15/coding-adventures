-- test_handler_context.lua — Tests for conduit.handler_context
--
-- Covers: all response helpers, request delegation, json_body error handling.

package.path  = "../?.lua;../?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path
package.cpath = "../?.so;../?.dll;" .. package.cpath

local hc_mod   = require("conduit.handler_context")
local halt_mod = require("conduit.halt")
local HandlerContext = hc_mod.HandlerContext

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

-- Build a synthetic env table for test contexts.
local function make_env(overrides)
    local base = {
        REQUEST_METHOD            = "GET",
        PATH_INFO                 = "/test",
        ["conduit.route_params"]  = { id = "7", name = "Bob" },
        ["conduit.query_params"]  = { search = "lua" },
        ["conduit.headers"]       = { ["x-custom"] = "header-value",
                                      ["content-type"] = "application/json" },
        ["conduit.body"]          = '{"msg":"hello"}',
        ["conduit.content_type"]  = "application/json",
    }
    for k, v in pairs(overrides or {}) do base[k] = v end
    return base
end

local function make_ctx(overrides)
    return HandlerContext.new(make_env(overrides))
end

-- ---------------------------------------------------------------------------
-- Request-inspection methods (inherited from Request)
-- ---------------------------------------------------------------------------

suite:add("request/method", function()
    expect(make_ctx():method()).to_be("GET")
    return Verdict.pass()
end)

suite:add("request/path", function()
    expect(make_ctx():path()).to_be("/test")
    return Verdict.pass()
end)

suite:add("request/params", function()
    local p = make_ctx():params()
    expect(p.id).to_be("7")
    expect(p.name).to_be("Bob")
    return Verdict.pass()
end)

suite:add("request/query", function()
    expect(make_ctx():query().search).to_be("lua")
    return Verdict.pass()
end)

suite:add("request/headers", function()
    expect(make_ctx():headers()["x-custom"]).to_be("header-value")
    return Verdict.pass()
end)

suite:add("request/body", function()
    expect(make_ctx():body()).to_be('{"msg":"hello"}')
    return Verdict.pass()
end)

suite:add("request/content_type", function()
    expect(make_ctx():content_type()).to_be("application/json")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- json_body()
-- ---------------------------------------------------------------------------

suite:add("json_body/valid", function()
    local result = make_ctx():json_body()
    expect(result.msg).to_be("hello")
    return Verdict.pass()
end)

suite:add("json_body/invalid_raises_400_halt", function()
    local ctx = make_ctx({ ["conduit.body"] = "}{invalid" })
    local ok, err = pcall(function() ctx:json_body() end)
    expect(ok).to_be(false)
    expect(halt_mod.is_halt_error(err)).to_be(true)
    expect(err.status).to_be(400)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- html()
-- ---------------------------------------------------------------------------

suite:add("html/default_200", function()
    local r = make_ctx():html("<p>Hello</p>")
    expect(r[1]).to_be(200)
    expect(r[2]).to_equal({{"content-type", "text/html"}})
    expect(r[3]).to_be("<p>Hello</p>")
    return Verdict.pass()
end)

suite:add("html/custom_status", function()
    local r = make_ctx():html("<p>Not Found</p>", 404)
    expect(r[1]).to_be(404)
    return Verdict.pass()
end)

suite:add("html/nil_body_defaults_empty", function()
    local r = make_ctx():html(nil, 200)
    expect(r[3]).to_be("")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- json()
-- ---------------------------------------------------------------------------

suite:add("json/default_200_content_type", function()
    local r = make_ctx():json({ a = 1 })
    expect(r[1]).to_be(200)
    expect(r[2]).to_equal({{"content-type", "application/json"}})
    return Verdict.pass()
end)

suite:add("json/serialises_table", function()
    local r = make_ctx():json({ key = "val" })
    expect(r[3]).to_contain('"key"')
    expect(r[3]).to_contain('"val"')
    return Verdict.pass()
end)

suite:add("json/custom_status", function()
    local r = make_ctx():json({ err = "not found" }, 404)
    expect(r[1]).to_be(404)
    return Verdict.pass()
end)

suite:add("json/serialises_arrays", function()
    local r = make_ctx():json({10, 20, 30})
    expect(r[3]).to_be("[10,20,30]")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- text()
-- ---------------------------------------------------------------------------

suite:add("text/default_200", function()
    local r = make_ctx():text("hello world")
    expect(r[1]).to_be(200)
    expect(r[2]).to_equal({{"content-type", "text/plain"}})
    expect(r[3]).to_be("hello world")
    return Verdict.pass()
end)

suite:add("text/custom_status", function()
    local r = make_ctx():text("error", 500)
    expect(r[1]).to_be(500)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- redirect()
-- ---------------------------------------------------------------------------

suite:add("redirect/default_301", function()
    local r = make_ctx():redirect("/home")
    expect(r[1]).to_be(301)
    expect(r[2]).to_equal({{"location", "/home"}})
    expect(r[3]).to_be("")
    return Verdict.pass()
end)

suite:add("redirect/custom_302", function()
    local r = make_ctx():redirect("/home", 302)
    expect(r[1]).to_be(302)
    return Verdict.pass()
end)

suite:add("redirect/stores_location", function()
    local r = make_ctx():redirect("/other/page")
    expect(r[2][1][2]).to_be("/other/page")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- halt()
-- ---------------------------------------------------------------------------

suite:add("halt/raises_halt_error", function()
    local ok, err = pcall(function()
        make_ctx():halt(403, "Forbidden")
    end)
    expect(ok).to_be(false)
    expect(halt_mod.is_halt_error(err)).to_be(true)
    return Verdict.pass()
end)

suite:add("halt/sets_status", function()
    local ok, err = pcall(function()
        make_ctx():halt(503, "Down")
    end)
    expect(ok).to_be(false)
    expect(err.status).to_be(503)
    return Verdict.pass()
end)

suite:add("halt/sets_body", function()
    local ok, err = pcall(function()
        make_ctx():halt(403, "Access denied")
    end)
    expect(ok).to_be(false)
    expect(err.body).to_be("Access denied")
    return Verdict.pass()
end)

suite:add("halt/custom_headers", function()
    local ok, err = pcall(function()
        make_ctx():halt(401, "", {{"www-authenticate", "Basic"}})
    end)
    expect(ok).to_be(false)
    expect(err.headers).to_equal({{"www-authenticate", "Basic"}})
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Module-level helpers
-- ---------------------------------------------------------------------------

suite:add("module/html", function()
    local r = hc_mod.html("<b>test</b>")
    expect(r[1]).to_be(200)
    expect(r[3]).to_be("<b>test</b>")
    return Verdict.pass()
end)

suite:add("module/json", function()
    local r = hc_mod.json({ x = 1 })
    expect(r[1]).to_be(200)
    expect(r[3]).to_contain('"x"')
    return Verdict.pass()
end)

suite:add("module/redirect", function()
    local r = hc_mod.redirect("/foo")
    expect(r[1]).to_be(301)
    expect(r[2][1][2]).to_be("/foo")
    return Verdict.pass()
end)

local code = Harness.run_main(suite)
os.exit(code, true)
