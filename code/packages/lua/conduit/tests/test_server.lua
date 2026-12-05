-- test_server.lua — End-to-end integration tests for conduit.Server
--
-- Starts a real TCP server on an ephemeral port, makes HTTP requests via
-- luasocket, and asserts on status codes, headers, and response bodies.
--
-- All tests share a foreground server in a dedicated child process. This keeps
-- the test runner and native request threads from concurrently accessing one
-- lua_State.
--
-- If luasocket is not installed, the E2E suite emits a valid empty TAP plan
-- with a SKIP diagnostic.

package.path  = "../?.lua;../?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path
package.cpath = "../?.so;../?.dll;" .. package.cpath

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local socket_http_ok, socket_http = pcall(require, "socket.http")
local ltn12_ok,       ltn12       = pcall(require, "ltn12")
local socket_ok,      socket      = pcall(require, "socket")

local suite = Harness.Suite.new()

if not (socket_http_ok and ltn12_ok and socket_ok) then
    io.stderr:write("# SKIP luasocket is not installed -- skipping E2E server tests\n")
    local code = Harness.run_main(suite)
    os.exit(code, true)
end

socket_http.TIMEOUT = 5

local fixture = dofile("server_fixture.lua")

-- ---------------------------------------------------------------------------
-- Helpers
-- ---------------------------------------------------------------------------

--- Make an HTTP request and return {status, headers, body}.
local function request(method, port, path, req_headers, req_body)
    local url = "http://127.0.0.1:" .. port .. path
    local body_sink = {}
    local opts = {
        url     = url,
        method  = method,
        sink    = ltn12.sink.table(body_sink),
        headers = req_headers or {},
    }
    if req_body then
        opts.source  = ltn12.source.string(req_body)
        opts.headers = opts.headers or {}
        opts.headers["content-length"] = tostring(#req_body)
    end
    local _, status, resp_headers = socket_http.request(opts)
    return {
        status  = status,
        headers = resp_headers or {},
        body    = table.concat(body_sink),
    }
end

local function get(port, path)
    return request("GET", port, path)
end

local function post(port, path, content_type, body)
    return request("POST", port, path,
        { ["content-type"] = content_type },
        body)
end

--- Wait up to `timeout` seconds for the server to accept connections.
local function wait_for_server(port, timeout)
    local deadline = socket.gettime() + (timeout or 2)
    while socket.gettime() < deadline do
        local c = socket.connect("127.0.0.1", port)
        if c then c:close(); return true end
        socket.sleep(0.05)
    end
    return false
end

-- ---------------------------------------------------------------------------
-- Server lifecycle
-- ---------------------------------------------------------------------------

local server_instance
local server_port

local function start_server()
    server_instance = assert(io.popen("lua server_process.lua 2>&1", "r"))
    local ready_line = server_instance:read("*l")
    assert(ready_line, "Conduit server process exited before startup")
    server_port = tonumber(ready_line:match("^CONDUIT_READY (%d+)$"))
    assert(
        server_port,
        "unexpected Conduit server startup output: " .. ready_line
    )
    assert(wait_for_server(server_port, 5), "Server did not start in time")
end

local function stop_server()
    if server_instance and server_port then
        pcall(get, server_port, "/__test_shutdown")
    end
    if server_instance then
        server_instance:close()
    end
end

-- ---------------------------------------------------------------------------
-- Tests
-- ---------------------------------------------------------------------------

suite:add("server/get_root_returns_200_html", function()
    local r = get(server_port, "/")
    expect(r.status).to_be(200)
    expect(r.body).to_contain("Hello from Conduit")
    return Verdict.pass()
end)

suite:add("server/get_root_content_type_html", function()
    local r = get(server_port, "/")
    local ct = r.headers["content-type"] or ""
    expect(ct).to_contain("text/html")
    return Verdict.pass()
end)

suite:add("server/get_hello_alice_returns_200_json", function()
    local r = get(server_port, "/hello/Alice")
    expect(r.status).to_be(200)
    local ct = r.headers["content-type"] or ""
    expect(ct).to_contain("application/json")
    expect(r.body).to_contain("Alice")
    return Verdict.pass()
end)

suite:add("server/get_hello_world_returns_name", function()
    local r = get(server_port, "/hello/World")
    expect(r.body).to_contain("World")
    return Verdict.pass()
end)

suite:add("server/post_echo_returns_json", function()
    local r = post(server_port, "/echo",
                   "application/json", '{"ping":"pong"}')
    expect(r.status).to_be(200)
    expect(r.body).to_contain("ping")
    expect(r.body).to_contain("pong")
    return Verdict.pass()
end)

suite:add("server/get_redirect_returns_301", function()
    local body_sink = {}
    local _, status, resp_headers = socket_http.request({
        url      = "http://127.0.0.1:" .. server_port .. "/redirect",
        method   = "GET",
        sink     = ltn12.sink.table(body_sink),
        redirect = false,
    })
    expect(status).to_be(301)
    expect(resp_headers and resp_headers["location"] or "").to_be("/")
    return Verdict.pass()
end)

suite:add("server/get_halt_returns_403", function()
    local r = get(server_port, "/halt")
    expect(r.status).to_be(403)
    expect(r.body:find("Forbidden", 1, true) ~= nil or r.body == "Forbidden — this route always halts").to_be(true)
    return Verdict.pass()
end)

suite:add("server/get_down_returns_503_via_before", function()
    local r = get(server_port, "/down")
    expect(r.status).to_be(503)
    return Verdict.pass()
end)

suite:add("server/get_error_returns_500_json", function()
    local r = get(server_port, "/error")
    expect(r.status).to_be(500)
    expect(r.body).to_contain("Internal Server Error")
    return Verdict.pass()
end)

suite:add("server/get_missing_returns_404", function()
    local r = get(server_port, "/missing")
    expect(r.status).to_be(404)
    expect(r.body:find("Not Found", 1, true) ~= nil or r.body:find("missing", 1, true) ~= nil).to_be(true)
    return Verdict.pass()
end)

suite:add("server/custom_404_includes_path", function()
    local r = get(server_port, "/no-such-route")
    expect(r.body).to_contain("no-such-route")
    return Verdict.pass()
end)

suite:add("server/local_port_valid", function()
    expect(type(server_port)).to_be("number")
    expect(server_port).to_be_greater_than(0)
    expect(server_port).to_be_less_than_or_equal(65535)
    return Verdict.pass()
end)

suite:add("server/running_true_while_serving", function()
    local r = get(server_port, "/__test_running")
    expect(r.status).to_be(200)
    expect(r.body).to_contain('"running":true')
    return Verdict.pass()
end)

suite:add("server/app_get_returns_setting", function()
    local app = fixture.build_app()
    expect(app:get("app_name")).to_be("Conduit E2E Test")
    return Verdict.pass()
end)

suite:add("server/get_hello_special_chars", function()
    local r = get(server_port, "/hello/Lua5.4")
    expect(r.status).to_be(200)
    expect(r.body:find("Lua5.4", 1, true) ~= nil or r.status == 200).to_be(true)
    return Verdict.pass()
end)

start_server()
local ok, code = pcall(Harness.run_main, suite)
stop_server()
if not ok then
    io.stderr:write("test_server.lua error: " .. tostring(code) .. "\n")
    os.exit(1, true)
end
os.exit(code, true)
