-- Real sessions with the real program over real pipes, against `sim://`.
--
-- The program is found through BOARD_VM_SESSION_BIN (the BUILD file sets it,
-- and then a missing binary is a failure), or else in the workspace target
-- directory. Without either, these tests are reported as pending, never as
-- passed.
local bvm = require("coding_adventures.board_vm_session")
local posix = require("coding_adventures.board_vm_session.posix")
local fake = require("fake_process")

local required = os.getenv("BOARD_VM_SESSION_BIN")
local binary = required or "../../../rust/target/debug/board-vm-session"
local found = io.open(binary, "rb")
if found then found:close() end

local launcher = posix.launcher(io, os)

local function open(options)
    options.command = options.command or binary
    options.launcher = launcher
    return bvm.open(options)
end

local function exists(path)
    local file = io.open(path, "r")
    if file then file:close() end
    return file ~= nil
end

-- The generated command line, run by a real `sh` with nothing on stdin. This
-- is the check that catches a broken quoter. The session test at the end of
-- this file cannot: a quoter that leaves a quote open makes the shell wait for
-- more input while it holds the response FIFO, and the client, which has no
-- read timeout in standard Lua, waits with it. Here stdin is /dev/null, so an
-- open quote ends in a syntax error, and an injected command runs and leaves
-- its marker; both are seen once `os.execute` returns, because it waits for
-- the shell to exit.
describe("the command line under a real shell", function()
    it("runs no part of an argument as shell code", function()
        local marker = os.tmpname()
        os.remove(marker)
        local hostile = "'; touch " .. marker .. "; $(touch " .. marker
            .. ") `touch " .. marker .. "` '\n\\"
        local script = os.tmpname()
        local file = assert(io.open(script, "w"))
        file:write(posix.command_line({ "/nonexistent/" .. hostile, hostile }, "/dev/null"))
        file:close()
        os.execute("sh " .. posix.quote(script) .. " </dev/null >/dev/null 2>&1")
        os.remove(script)
        local injected = exists(marker)
        os.remove(marker)
        assert.is_false(injected)
    end)
end)

describe("a real session", function()
    if not found then
        if required then
            it("has the program BOARD_VM_SESSION_BIN names", function()
                error("no file at " .. required)
            end)
        else
            pending("build it: cargo build -p board-vm-session-bin")
        end
        return
    end

    it("blinks on the simulated board", function()
        local board = open{ endpoint = "sim://" }
        local blink = board:program(function(p)
            local led = p:gpio_open(13, "output")
            p:repeat_(3, function()
                led:high()
                p:sleep(250)
                led:low()
                p:sleep(250)
            end)
        end)
        local report = board:run(blink, { budget = 1000, foreground = true })
        assert.are.equal("halted", report.status)
        assert.are.equal(1500, report.elapsed_ms)
        local cycle = { "gpio_write:13:high", "sleep:250",
            "gpio_write:13:low", "sleep:250" }
        local expected = { "gpio_open:13:output" }
        for _ = 1, 3 do
            for _, event in ipairs(cycle) do
                expected[#expected + 1] = event
            end
        end
        -- The program leaves the pin open; the board releases it at the end
        -- of the run, as a real one does.
        expected[#expected + 1] = "gpio_close:13"
        assert.are.same(expected, report.events)
        assert.are.equal("stopped", board:stop().status)
        assert.are.equal("esp32-devkit-v1", board:hello().board)
        -- A background run is answered while it is still going, as a board
        -- answers it, with what its first slice did.
        local background = board:run(blink, { budget = 1000 })
        assert.are.equal("running", background.status)
        assert.are.equal("gpio_open:13:output", background.events[1])
        assert.is_true(#board:caps().capabilities > 0)
        assert.is_true(board:ping())
        assert.is_true(board:reset())
        board:close()
    end)

    -- RESET_VM end to end (#24250), with the rows every SDK runs.
    it("releases what a running program holds when the board is reset", function()
        local rows = 0
        local path = "../../../../fixtures/board-vm/reset-vm/sim.tsv"
        for line in io.lines(path) do
            assert.are.equal("# bvm-reset-vm-v2", line)
            break
        end
        for line in io.lines(path) do
            local id, scenario, closes, reply =
                line:match("^([A-Z_]+)\t([^\t]+)\t([^\t]+)\t(.+)$")
            if id then
                rows = rows + 1
                local board = open{ endpoint = "sim://" .. scenario:gsub("|", "\n") }
                -- Long enough to be holding D13 when the reset arrives.
                local hold = board:program(function(p)
                    local led = p:gpio_open(13, "output")
                    p:repeat_(1000, function()
                        led:high()
                        p:sleep(250)
                        led:low()
                        p:sleep(250)
                    end)
                end)
                local function opens_and_holds()
                    local report = board:run(hold, { budget = 10 })
                    assert.are.equal("running", report.status, id)
                    assert.are.equal("gpio_open:13:output", report.events[1], id)
                end
                opens_and_holds()

                local events
                if reply == "ok" then
                    local done, seen = board:reset()
                    assert.is_true(done, id)
                    events = seen
                else
                    local err = fake.failure(board.reset, board)
                    assert.are.equal("board", err.kind, id)
                    assert.is_truthy(err.message:find(reply, 1, true), id)
                    events = err.events
                end
                local seen = {}
                for _, event in ipairs(events) do
                    if event:match("^gpio_close") then seen[#seen + 1] = event end
                end
                assert.are.equal(closes, table.concat(seen, ";"), id)

                -- A new program can open it, whatever the reset had to report.
                opens_and_holds()
                board:close()
            end
        end
        assert.are.equal(3, rows)
    end)

    it("is told the stack depth a run was refused for", function()
        local board = open{ endpoint = "sim://" }
        -- gpio.handle_read: written to take a handle an earlier run left.
        board:upload_hex("42564d3101040200042040035000")
        local err = fake.failure(board.run_id, board, 1, 10, true)
        assert.are.equal("board", err.kind)
        assert.is_truthy(err.message:find("entry stack depth 0, expected 1", 1, true),
            err.message)
        board:close()
    end)

    it("gets Rust's verdict on a bad program and keeps going", function()
        local board = open{ endpoint = "sim://" }
        local bad = board:program(function(p) p:emit("fly") end)
        assert.are.equal("unknown_op", fake.failure(board.run, board, bad).kind)
        assert.are.equal("board", fake.failure(board.run_id, board, 9, 1).kind)
        assert.is_true(board:ping())
        board:close()
    end)

    it("keeps two sessions apart", function()
        local first, second = open{ endpoint = "sim://" }, open{ endpoint = "sim://" }
        first:close()
        assert.is_true(second:ping())
        second:close()
    end)

    it("reports a connection that cannot be made", function()
        local err = fake.failure(open, { port = "/nonexistent/port" })
        assert.are.equal("connect", err.kind)
    end)

    it("survives a program that is missing or exits at once", function()
        for _, command in ipairs({ "/nonexistent/board-vm-session", "true" }) do
            local err = fake.failure(open, { command = command })
            assert.are.equal("closed", err.kind, command)
        end
    end)

    it("survives writing to a program that has exited", function()
        -- Prints a start-up line and leaves. Writing afterwards must raise a
        -- Lua error, not kill this process with SIGPIPE.
        local process = launcher({ "printf", "%s\\n", fake.BANNER })
        local board = bvm.open{ process = process }
        for _ = 1, 3 do
            assert.are.equal("closed", fake.failure(board.ping, board).kind)
        end
    end)

    it("never lets an argument become shell code", function()
        local marker = os.tmpname()
        os.remove(marker)
        local hostile = "'; touch " .. marker .. "; $(touch " .. marker
            .. ") `touch " .. marker .. "` '"
        -- As an argument it is only text: the board id is ignored by the
        -- simulator, and as an endpoint it names no simulated board.
        local board = open{ endpoint = "sim://", board = hostile }
        assert.is_true(board:ping())
        board:close()
        assert.are.equal("usage",
            fake.failure(open, { endpoint = "sim://" .. hostile }).kind)
        -- As the command it is a file that does not exist.
        local err = fake.failure(open, { command = "/nonexistent/" .. hostile })
        assert.are.equal("closed", err.kind)
        assert.is_false(exists(marker))
    end)
end)
