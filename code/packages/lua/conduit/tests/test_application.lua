-- test_application.lua — Tests for conduit.application (Application class)
--
-- Covers: route registration (get/post/put/delete/patch), before/after filters,
-- not_found, error_handler, settings (set/get), app:routes() introspection.
--
-- Note: these tests verify the Lua-side DSL layer only. They do not start a
-- real server. Integration with the Rust dispatch layer is tested in test_server.lua.

package.path  = "../?.lua;../?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path
package.cpath = "../?.so;../?.dll;" .. package.cpath

local app_mod = require("conduit.application")
local Application = app_mod.Application

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

-- ---------------------------------------------------------------------------
-- Constructor
-- ---------------------------------------------------------------------------

suite:add("new/no_routes", function()
    local app = Application.new()
    expect(app).to_be_defined()
    expect(app:routes()).to_equal({})
    return Verdict.pass()
end)

suite:add("new/independent_applications", function()
    local a = Application.new()
    local b = Application.new()
    a:get("/foo", function() end)
    expect(#a:routes()).to_be(1)
    expect(#b:routes()).to_be(0)
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Route registration
-- ---------------------------------------------------------------------------

suite:add("routes/registers_get", function()
    local app = Application.new()
    app:get("/hello", function(ctx) return ctx:html("hi") end)
    local routes = app:routes()
    expect(#routes).to_be(1)
    expect(routes[1].method).to_be("GET")
    expect(routes[1].pattern).to_be("/hello")
    return Verdict.pass()
end)

suite:add("routes/registers_multiple_get", function()
    local app = Application.new()
    app:get("/a", function() end)
    app:get("/b", function() end)
    expect(#app:routes()).to_be(2)
    return Verdict.pass()
end)

suite:add("routes/registers_post", function()
    local app = Application.new()
    app:post("/echo", function(ctx) return ctx:html("") end)
    local r = app:routes()
    expect(r[1].method).to_be("POST")
    expect(r[1].pattern).to_be("/echo")
    return Verdict.pass()
end)

suite:add("routes/registers_put", function()
    local app = Application.new()
    app:put("/item/:id", function() end)
    local r = app:routes()
    expect(r[1].method).to_be("PUT")
    expect(r[1].pattern).to_be("/item/:id")
    return Verdict.pass()
end)

suite:add("routes/registers_delete", function()
    local app = Application.new()
    app:delete("/item/:id", function() end)
    local r = app:routes()
    expect(r[1].method).to_be("DELETE")
    expect(r[1].pattern).to_be("/item/:id")
    return Verdict.pass()
end)

suite:add("routes/registers_patch", function()
    local app = Application.new()
    app:patch("/item/:id", function() end)
    local r = app:routes()
    expect(r[1].method).to_be("PATCH")
    expect(r[1].pattern).to_be("/item/:id")
    return Verdict.pass()
end)

suite:add("routes/multiple_methods_same_pattern", function()
    local app = Application.new()
    app:get("/form",  function() end)
    app:post("/form", function() end)
    local routes = app:routes()
    expect(#routes).to_be(2)
    expect(routes[1].method).to_be("GET")
    expect(routes[2].method).to_be("POST")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Before/after filters
-- ---------------------------------------------------------------------------

suite:add("before/accepts_filter", function()
    local app = Application.new()
    expect(function()
        app:before(function(ctx)
            if ctx:path() == "/down" then
                ctx:halt(503, "Down")
            end
        end)
    end).is_not.to_throw()
    return Verdict.pass()
end)

suite:add("before/accepts_multiple", function()
    local app = Application.new()
    expect(function()
        app:before(function() end)
        app:before(function() end)
    end).is_not.to_throw()
    return Verdict.pass()
end)

suite:add("after/accepts_filter", function()
    local app = Application.new()
    expect(function()
        app:after(function(_ctx) end)
    end).is_not.to_throw()
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Special handlers
-- ---------------------------------------------------------------------------

suite:add("not_found/registers_handler", function()
    local app = Application.new()
    expect(function()
        app:not_found(function(ctx)
            return ctx:html("404", 404)
        end)
    end).is_not.to_throw()
    return Verdict.pass()
end)

suite:add("not_found/replaces_previous", function()
    local app = Application.new()
    expect(function()
        app:not_found(function(ctx) return ctx:html("first") end)
        app:not_found(function(ctx) return ctx:html("second") end)
    end).is_not.to_throw()
    return Verdict.pass()
end)

suite:add("error_handler/registers_handler", function()
    local app = Application.new()
    expect(function()
        app:error_handler(function(ctx, err)
            return ctx:json({ error = err }, 500)
        end)
    end).is_not.to_throw()
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- Settings
-- ---------------------------------------------------------------------------

suite:add("settings/stores_string", function()
    local app = Application.new()
    app:set("app_name", "Test App")
    expect(app:get("app_name")).to_be("Test App")
    return Verdict.pass()
end)

suite:add("settings/converts_numbers_to_strings", function()
    local app = Application.new()
    app:set("max_connections", 100)
    expect(app:get("max_connections")).to_be("100")
    return Verdict.pass()
end)

suite:add("settings/get_unknown_nil", function()
    local app = Application.new()
    expect(app:get("nonexistent_key")).to_be_nil()
    return Verdict.pass()
end)

suite:add("settings/overwrites_existing", function()
    local app = Application.new()
    app:set("version", "1.0")
    app:set("version", "2.0")
    expect(app:get("version")).to_be("2.0")
    return Verdict.pass()
end)

suite:add("settings/independent_per_app", function()
    local a = Application.new()
    local b = Application.new()
    a:set("name", "App A")
    b:set("name", "App B")
    expect(a:get("name")).to_be("App A")
    expect(b:get("name")).to_be("App B")
    return Verdict.pass()
end)

-- ---------------------------------------------------------------------------
-- routes() introspection
-- ---------------------------------------------------------------------------

suite:add("introspection/empty_initially", function()
    expect(Application.new():routes()).to_equal({})
    return Verdict.pass()
end)

suite:add("introspection/returns_routes_in_order", function()
    local app = Application.new()
    app:get("/a",  function() end)
    app:post("/b", function() end)
    app:put("/c",  function() end)
    local r = app:routes()
    expect(#r).to_be(3)
    expect(r[1].pattern).to_be("/a")
    expect(r[2].pattern).to_be("/b")
    expect(r[3].pattern).to_be("/c")
    return Verdict.pass()
end)

local code = Harness.run_main(suite)
os.exit(code, true)
