-- test_tcp_client.lua -- tests for coding_adventures.tcp_client
--
-- Run via:
--   cd tests && LUA_PATH="../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;;" lua test_tcp_client.lua
--
-- These tests use real TCP sockets on localhost. Each test that needs a server
-- binds to port 0 (OS-assigned) to avoid conflicts and ensure isolation.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local socket = require("socket")
local tcp_client = require("coding_adventures.tcp_client")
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

-- ============================================================================
-- Helper: create a TCP listener on an OS-assigned port
-- ============================================================================

local function create_listener()
    local server = assert(socket.bind("127.0.0.1", 0))
    local _, port = server:getsockname()
    server:settimeout(5)
    return server, port
end

-- ============================================================================
-- Group 1: Unit tests -- ConnectOptions and TcpError
-- ============================================================================

test("ConnectOptions/defaults", function()
    local opts = tcp_client.ConnectOptions.new()
    expect(opts.connect_timeout).to_be(30)
    expect(opts.read_timeout).to_be(30)
    expect(opts.write_timeout).to_be(30)
    expect(opts.buffer_size).to_be(8192)
end)

test("ConnectOptions/custom-values", function()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 10,
        read_timeout = 60,
        write_timeout = 5,
        buffer_size = 4096,
    })
    expect(opts.connect_timeout).to_be(10)
    expect(opts.read_timeout).to_be(60)
    expect(opts.write_timeout).to_be(5)
    expect(opts.buffer_size).to_be(4096)
end)

test("ConnectOptions/partial-overrides", function()
    local opts = tcp_client.ConnectOptions.new({ read_timeout = 120 })
    expect(opts.connect_timeout).to_be(30)
    expect(opts.read_timeout).to_be(120)
    expect(opts.write_timeout).to_be(30)
    expect(opts.buffer_size).to_be(8192)
end)

test("TcpError/type-and-message", function()
    local err = tcp_client.TcpError.new("timeout", "read timed out")
    expect(err.type).to_be("timeout")
    expect(err.message).to_be("read timed out")
end)

test("TcpError/extra-fields", function()
    local err = tcp_client.TcpError.new("dns_resolution_failed",
        "no such host", { host = "bad.example" })
    expect(err.type).to_be("dns_resolution_failed")
    expect(err.host).to_be("bad.example")
end)

test("TcpError/string-representation", function()
    local err = tcp_client.TcpError.new("broken_pipe",
        "broken pipe (remote closed)")
    local str = tostring(err)
    expect(string.find(str, "broken_pipe")).to_be_truthy()
    expect(string.find(str, "broken pipe")).to_be_truthy()
end)

-- ============================================================================
-- Group 2: Echo server tests
-- ============================================================================

test("echo-server/connect-and-disconnect", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn, err = tcp_client.connect("127.0.0.1", port, opts)
    expect(err).to_be_nil()
    expect(conn).is_not.to_be_nil()

    local client = server:accept()
    expect(client).is_not.to_be_nil()

    conn:close()
    client:close()
    server:close()
end)

test("echo-server/write-and-read-back", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(5)

    conn:write_all("Hello, TCP!")
    conn:flush()

    local data = client:receive(11)
    expect(data).to_be("Hello, TCP!")
    client:send(data)

    local result, read_err = conn:read_exact(11)
    expect(read_err).to_be_nil()
    expect(result).to_be("Hello, TCP!")

    conn:close()
    client:close()
    server:close()
end)

test("echo-server/read_line", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(5)

    conn:write_all("Hello\r\nWorld\r\n")
    conn:flush()

    local raw = client:receive(14)
    client:send(raw)

    local line1 = assert(conn:read_line())
    expect(line1).to_be("Hello\r\n")

    local line2 = assert(conn:read_line())
    expect(line2).to_be("World\r\n")

    conn:close()
    client:close()
    server:close()
end)

test("echo-server/read_exact", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(5)

    local parts = {}
    for i = 0, 99 do
        parts[#parts + 1] = string.char(i % 256)
    end
    local data = table.concat(parts)

    conn:write_all(data)
    conn:flush()

    local raw = client:receive(100)
    client:send(raw)

    local result = assert(conn:read_exact(100))
    expect(#result).to_be(100)
    expect(result).to_be(data)

    conn:close()
    client:close()
    server:close()
end)

test("echo-server/read_until-null-delimiter", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(5)

    local payload = "key:value\0next"
    conn:write_all(payload)
    conn:flush()

    local raw = client:receive(#payload)
    client:send(raw)

    local result = assert(conn:read_until("\0"))
    expect(result).to_be("key:value\0")

    conn:close()
    client:close()
    server:close()
end)

test("echo-server/read_until-numeric-delimiter", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(5)

    local payload = "hello\0world"
    conn:write_all(payload)
    conn:flush()

    local raw = client:receive(#payload)
    client:send(raw)

    local result = assert(conn:read_until(0))
    expect(result).to_be("hello\0")

    conn:close()
    client:close()
    server:close()
end)

test("echo-server/large-data-transfer", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
        buffer_size = 4096,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(10)

    local parts = {}
    for i = 1, 32768 do
        parts[#parts + 1] = string.char((i - 1) % 256)
    end
    local data = table.concat(parts)

    conn:write_all(data)
    conn:flush()

    local total_echoed = 0
    while total_echoed < #data do
        local chunk, err, partial = client:receive(8192)
        local got = chunk or partial
        if got and #got > 0 then
            client:send(got)
            total_echoed = total_echoed + #got
        end
        if err == "closed" then break end
    end

    local result = assert(conn:read_exact(32768))
    expect(#result).to_be(32768)
    expect(result).to_be(data)

    conn:close()
    client:close()
    server:close()
end)

test("echo-server/multiple-exchanges", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(5)

    conn:write_all("ping\n")
    conn:flush()
    local s1 = client:receive("*l")
    client:send(s1 .. "\n")
    local line1 = assert(conn:read_line())
    expect(line1).to_be("ping\n")

    conn:write_all("pong\n")
    conn:flush()
    local s2 = client:receive("*l")
    client:send(s2 .. "\n")
    local line2 = assert(conn:read_line())
    expect(line2).to_be("pong\n")

    conn:close()
    client:close()
    server:close()
end)

-- ============================================================================
-- Group 3: Timeout tests
-- ============================================================================

test("timeouts/connect-timeout-non-routable", function()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 1,
        read_timeout = 1,
        write_timeout = 1,
    })
    local conn, err = tcp_client.connect("10.255.255.1", 1, opts)
    expect(conn).to_be_nil()
    expect(err).is_not.to_be_nil()
    expect(err.type == "timeout" or err.type == "io_error").to_be(true)
end)

test("timeouts/read-timeout-silent-server", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5,
        read_timeout = 0.5,
        write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())

    local data, err = conn:read_line()
    expect(data).to_be_nil()
    expect(err).is_not.to_be_nil()
    expect(err.type).to_be("timeout")

    conn:close()
    client:close()
    server:close()
end)

test("timeouts/read_exact-timeout-silent-server", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5,
        read_timeout = 0.5,
        write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())

    local data, err = conn:read_exact(100)
    expect(data).to_be_nil()
    expect(err).is_not.to_be_nil()
    expect(err.type).to_be("timeout")

    conn:close()
    client:close()
    server:close()
end)

-- ============================================================================
-- Group 4: Error tests
-- ============================================================================

test("errors/connection-refused-closed-port", function()
    local server, port = create_listener()
    server:close()

    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn, err = tcp_client.connect("127.0.0.1", port, opts)
    expect(conn).to_be_nil()
    expect(err).is_not.to_be_nil()
    expect(err.type == "connection_refused" or err.type == "io_error").to_be(true)
end)

test("errors/dns-failure-nonexistent-host", function()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn, err = tcp_client.connect(
        "this.host.does.not.exist.example", 80, opts)
    expect(conn).to_be_nil()
    expect(err).is_not.to_be_nil()
    expect(
        err.type == "dns_resolution_failed"
        or err.type == "connection_refused"
        or err.type == "timeout"
        or err.type == "io_error"
    ).to_be(true)
end)

test("errors/unexpected-eof-short-send", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(2)

    local parts = {}
    for i = 0, 49 do parts[#parts + 1] = string.char(i) end
    client:send(table.concat(parts))
    client:close()

    socket.sleep(0.1)

    local data, err = conn:read_exact(100)
    expect(data).to_be_nil()
    expect(err).is_not.to_be_nil()
    expect(err.type).to_be("unexpected_eof")
    expect(err.received).to_be(50)
    expect(err.expected).to_be(100)

    conn:close()
    server:close()
end)

test("errors/broken-pipe-closed-connection", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())

    client:close()
    socket.sleep(0.2)

    local got_error = false
    for _ = 1, 20 do
        local big_data = string.rep("x", 65536)
        local ok, err = conn:write_all(big_data)
        if not ok then
            got_error = true
            expect(
                err.type == "broken_pipe"
                or err.type == "connection_reset"
                or err.type == "io_error"
            ).to_be(true)
            break
        end
        socket.sleep(0.02)
    end
    expect(got_error).to_be(true)

    conn:close()
    server:close()
end)

-- ============================================================================
-- Group 5: Half-close tests
-- ============================================================================

test("half-close/shutdown_write-then-read-response", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(5)

    conn:write_all("request data")
    conn:flush()
    conn:shutdown_write()

    local received_parts = {}
    while true do
        local data, err, partial = client:receive(4096)
        local chunk = data or partial
        if chunk and #chunk > 0 then
            received_parts[#received_parts + 1] = chunk
        end
        if err == "closed" then break end
    end
    local received = table.concat(received_parts)
    expect(received).to_be("request data")

    client:send("DONE\n")
    client:close()

    local response = assert(conn:read_line())
    expect(response).to_be("DONE\n")

    conn:close()
    server:close()
end)

-- ============================================================================
-- Group 6: Edge cases
-- ============================================================================

test("edge-cases/empty-read_line-at-eof", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(2)

    client:send("hello\n")
    client:close()
    socket.sleep(0.1)

    local line = assert(conn:read_line())
    expect(line).to_be("hello\n")

    local eof = conn:read_line()
    expect(eof).to_be("")

    conn:close()
    server:close()
end)

test("edge-cases/zero-byte-write-succeeds", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())

    local ok, err = conn:write_all("")
    expect(ok).to_be(true)
    expect(err).to_be_nil()

    conn:close()
    client:close()
    server:close()
end)

test("edge-cases/peer_addr-returns-correct-address", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())

    local peer = assert(conn:peer_addr())
    expect(string.find(peer, "127.0.0.1", 1, true)).to_be_truthy()
    expect(string.find(peer, tostring(port), 1, true)).to_be_truthy()

    conn:close()
    client:close()
    server:close()
end)

test("edge-cases/local_addr-returns-valid-address", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())

    local addr = assert(conn:local_addr())
    expect(string.find(addr, "127.0.0.1", 1, true)).to_be_truthy()
    local local_port = tonumber(string.match(addr, ":(%d+)$"))
    expect(local_port and local_port > 0).to_be(true)

    conn:close()
    client:close()
    server:close()
end)

test("edge-cases/connect-with-nil-options", function()
    local server, port = create_listener()
    local conn, err = tcp_client.connect("127.0.0.1", port, nil)
    expect(err).to_be_nil()
    expect(conn).is_not.to_be_nil()
    local client = assert(server:accept())

    conn:close()
    client:close()
    server:close()
end)

test("edge-cases/connect-with-no-options-arg", function()
    local server, port = create_listener()
    local conn, err = tcp_client.connect("127.0.0.1", port)
    expect(err).to_be_nil()
    expect(conn).is_not.to_be_nil()
    local client = assert(server:accept())

    conn:close()
    client:close()
    server:close()
end)

test("edge-cases/read_until-at-eof-returns-remaining", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(2)

    client:send("no delimiter here")
    client:close()
    socket.sleep(0.1)

    local result = assert(conn:read_until("\0"))
    expect(result).to_be("no delimiter here")

    conn:close()
    server:close()
end)

test("edge-cases/flush-is-noop-succeeding", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())

    local ok, err = conn:flush()
    expect(ok).to_be(true)
    expect(err).to_be_nil()

    conn:close()
    client:close()
    server:close()
end)

test("edge-cases/http-like-request-response", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())
    client:settimeout(5)

    conn:write_all("GET / HTTP/1.0\r\n\r\n")
    conn:flush()

    client:receive("*l")
    client:receive("*l")
    client:send("HTTP/1.0 200 OK\r\nContent-Length: 5\r\n\r\nhello")
    client:close()

    local status = assert(conn:read_line())
    expect(string.find(status, "HTTP/1.0 200", 1, true)).to_be_truthy()

    local header = assert(conn:read_line())
    expect(string.find(header, "Content-Length", 1, true)).to_be_truthy()

    local blank = assert(conn:read_line())
    expect(blank).to_be("\r\n")

    local body = assert(conn:read_exact(5))
    expect(body).to_be("hello")

    conn:close()
    server:close()
end)

test("edge-cases/version-constant", function()
    expect(type(tcp_client.VERSION)).to_be("string")
    expect(tcp_client.VERSION).to_be("0.1.0")
end)

test("edge-cases/close-is-idempotent", function()
    local server, port = create_listener()
    local opts = tcp_client.ConnectOptions.new({
        connect_timeout = 5, read_timeout = 5, write_timeout = 5,
    })
    local conn = assert(tcp_client.connect("127.0.0.1", port, opts))
    local client = assert(server:accept())

    conn:close()
    pcall(function() conn:close() end)

    client:close()
    server:close()
end)

os.exit(Harness.run_main(suite), true)
