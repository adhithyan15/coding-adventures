-- test_request.lua — Tests for conduit.request (Request class)
--
-- Covers: all request-inspection methods, json_body() parsing and error.

package.path  = "../?.lua;../?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path
package.cpath = "../?.so;../?.dll;" .. package.cpath

local request_mod = require("conduit.request")
local halt_mod    = require("conduit.halt")
local Request     = request_mod.Request

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

-- Build a synthetic env table (mirrors what the Rust dispatch layer sends).
local function make_env(overrides)
    local base = {
        REQUEST_METHOD         = "GET",
        PATH_INFO              = "/test/path",
        QUERY_STRING           = "q=hello&page=2",
        ["conduit.route_params"]  = { id = "42", name = "Alice" },
        ["conduit.query_params"]  = { q = "hello", page = "2" },
        ["conduit.headers"]       = { ["content-type"] = "application/json",
                                      ["accept"]        = "*/*" },
        ["conduit.body"]          = '{"key":"value"}',
        ["conduit.content_type"]  = "application/json",
        ["conduit.content_length"] = 15,
    }
    for k, v in pairs(overrides or {}) do base[k] = v end
    return base
end

suite:add("constructor/creates_from_env", function()
    local req = Request.new(make_env())
    expect(req).to_be_defined()
    return Verdict.pass()
end)

suite:add("constructor/stores_env", function()
    local env = make_env()
    local req = Request.new(env)
    expect(req._env).to_be(env)
    return Verdict.pass()
end)

suite:add("method/returns_get", function()
    expect(Request.new(make_env()):method()).to_be("GET")
    return Verdict.pass()
end)

suite:add("method/returns_post", function()
    expect(Request.new(make_env({ REQUEST_METHOD = "POST" })):method()).to_be("POST")
    return Verdict.pass()
end)

suite:add("method/returns_delete", function()
    expect(Request.new(make_env({ REQUEST_METHOD = "DELETE" })):method()).to_be("DELETE")
    return Verdict.pass()
end)

suite:add("path/returns_path_info", function()
    expect(Request.new(make_env()):path()).to_be("/test/path")
    return Verdict.pass()
end)

suite:add("path/returns_root", function()
    expect(Request.new(make_env({ PATH_INFO = "/" })):path()).to_be("/")
    return Verdict.pass()
end)

suite:add("params/returns_route_params", function()
    local params = Request.new(make_env()):params()
    expect(params.id).to_be("42")
    expect(params.name).to_be("Alice")
    return Verdict.pass()
end)

suite:add("params/empty_when_absent", function()
    local params = Request.new({ REQUEST_METHOD="GET", PATH_INFO="/" }):params()
    expect(params).to_equal({})
    return Verdict.pass()
end)

suite:add("query/returns_query_params", function()
    local q = Request.new(make_env()):query()
    expect(q.q).to_be("hello")
    expect(q.page).to_be("2")
    return Verdict.pass()
end)

suite:add("query/empty_when_absent", function()
    local q = Request.new({ REQUEST_METHOD="GET", PATH_INFO="/" }):query()
    expect(q).to_equal({})
    return Verdict.pass()
end)

suite:add("headers/returns_headers_table", function()
    local h = Request.new(make_env()):headers()
    expect(h["content-type"]).to_be("application/json")
    expect(h["accept"]).to_be("*/*")
    return Verdict.pass()
end)

suite:add("headers/empty_when_absent", function()
    local h = Request.new({ REQUEST_METHOD="GET", PATH_INFO="/" }):headers()
    expect(h).to_equal({})
    return Verdict.pass()
end)

suite:add("body/returns_raw_body", function()
    expect(Request.new(make_env()):body()).to_be('{"key":"value"}')
    return Verdict.pass()
end)

suite:add("body/empty_when_absent", function()
    expect(Request.new({ REQUEST_METHOD="GET", PATH_INFO="/" }):body()).to_be("")
    return Verdict.pass()
end)

suite:add("content_type/returns_value", function()
    expect(Request.new(make_env()):content_type()).to_be("application/json")
    return Verdict.pass()
end)

suite:add("content_type/nil_when_absent", function()
    expect(Request.new({ REQUEST_METHOD="GET", PATH_INFO="/" }):content_type()).to_be_nil()
    return Verdict.pass()
end)

suite:add("json_body/parses_object", function()
    local result = Request.new(make_env()):json_body()
    expect(result.key).to_be("value")
    return Verdict.pass()
end)

suite:add("json_body/parses_array", function()
    local req = Request.new(make_env({ ["conduit.body"] = "[1,2,3]" }))
    local result = req:json_body()
    expect(result).to_equal({1, 2, 3})
    return Verdict.pass()
end)

suite:add("json_body/parses_nested", function()
    local req = Request.new(make_env({ ["conduit.body"] = '{"a":{"b":1}}' }))
    expect(req:json_body().a.b).to_be(1)
    return Verdict.pass()
end)

suite:add("json_body/raises_400_on_invalid_json", function()
    local req = Request.new(make_env({ ["conduit.body"] = "not json" }))
    local ok, err = pcall(function() req:json_body() end)
    expect(ok).to_be(false)
    expect(halt_mod.is_halt_error(err)).to_be(true)
    expect(err.status).to_be(400)
    return Verdict.pass()
end)

suite:add("json_body/raises_400_on_empty_body", function()
    local req = Request.new(make_env({ ["conduit.body"] = "" }))
    local ok, err = pcall(function() req:json_body() end)
    expect(ok).to_be(false)
    expect(halt_mod.is_halt_error(err)).to_be(true)
    expect(err.status).to_be(400)
    return Verdict.pass()
end)

local code = Harness.run_main(suite)
os.exit(code, true)
