local bvm = require("coding_adventures.board_vm_session")
local fake = require("fake_process")

local function open(...)
    local process = fake.new({ fake.BANNER, ... })
    return bvm.open{ process = process }, process
end

describe("client", function()
    it("reads the start-up line and passes arguments to the launcher", function()
        local seen
        local board = bvm.open{
            endpoint = "tcp://h:1", board = "esp32", baud = 9600,
            timeout_ms = 50, command = "/opt/bvm",
            launcher = function(argv)
                seen = argv
                return fake.new({ fake.BANNER })
            end,
        }
        assert.are.same({ "/opt/bvm", "--endpoint", "tcp://h:1", "--board",
            "esp32", "--baud", "9600", "--timeout-ms", "50" }, seen)
        assert.are.equal("sim://", board.session.connection)
        assert.are.equal("loopback-uno-r4", board.session.board)
        assert.are.same({ "board-vm-session", "--port", "/dev/x" },
            bvm.argv{ port = "/dev/x" })
        assert.are.same({ "board-vm-session", "--port", "/dev/x",
            "--console-prefix", "#BVM" },
            bvm.argv{ console_prefix = "#BVM", port = "/dev/x" })
    end)

    it("refuses its own request line coming back", function()
        -- A shorted or looped-back program: what was written is what is read.
        for _, call in ipairs({
            function(board) return board:upload(board:program(function(p) p:sleep(1) end)) end,
            function(board) return board:ping() end,
            function(board) return board:stop() end,
        }) do
            local process = fake.new({ fake.BANNER })
            local read = process.read_line
            function process:read_line()
                return read(self) or self.written[#self.written]
            end
            local board = bvm.open{ process = process }
            assert.are.equal("bad_response", fake.failure(call, board).kind)
        end
    end)

    it("refuses bad options", function()
        for _, options in ipairs({ false, {}, { endpiont = "sim://" },
            { launcher = "board-vm-session" } }) do
            assert.are.equal("usage",
                fake.failure(bvm.open, options or nil).kind)
        end
    end)

    it("uploads and runs a program", function()
        local board, process = open(
            "ok upload program_id=2 bytes=12 crc32=0000abcd",
            (fake.RUN:gsub("program_id=1", "program_id=2")))
        local program = board:program(function(p) p:sleep(250) end)
        local report = board:run(program, { id = 2, budget = 50 })
        assert.are.same({
            "upload 2 asm push_u16:250 call:time_sleep_ms halt",
            "run 2 50",
        }, process.written)
        assert.are.equal("halted", report.status)
        assert.are.equal(2, report.program_id)
        assert.are.equal(8, report.instructions)
        assert.are.equal(250, report.elapsed_ms)
        assert.are.equal(1, report.open_handles)
        assert.are.same({ "gpio_open:13:output", "sleep:250" }, report.events)
        assert.are.equal(0, report.events_dropped)
    end)

    it("uses program 1 and a budget of 1000 by default", function()
        local board, process = open(
            "ok upload program_id=1 bytes=9 crc32=1", fake.RUN,
            "ok upload program_id=1 bytes=9 crc32=1")
        board:run({ words = { "halt" } })
        assert.are.same({ "upload 1 asm halt", "run 1 1000" }, process.written)
        assert.are.same({ program_id = 1, bytes = 9, crc32 = "1" },
            board:upload_hex("42aF"))
        assert.are.equal("upload 1 hex 42aF", process.written[3])
    end)

    it("asks for a foreground run only when told to", function()
        local board, process = open(
            "ok upload program_id=1 bytes=9 crc32=1", fake.RUN, fake.RUN)
        board:run({ words = { "halt" } }, { foreground = true, budget = 20 })
        board:run_id(1, 30, false)
        assert.are.same({ "upload 1 asm halt", "run 1 20 foreground",
            "run 1 30" }, process.written)
    end)

    it("speaks every other request", function()
        local stop = "ok stop program_id=1 status=stopped instructions=0 "
            .. "elapsed_ms=0 stack_depth=0 open_handles=0 "
            .. "returns=unit,u32:7 events_dropped=3"
        local board, process = open(
            "ok hello board=a%20b runtime=r protocol=1 max_frame_payload=256",
            "ok caps board=b runtime=r max_program_bytes=512 max_stack=8 "
                .. "max_handles=4 store_program=false "
                .. "capabilities=1:1:gpio.open,16:1:time.sleep_ms",
            "ok ping", "ok reset", stop, "ok quit")
        assert.are.equal("a b", board:hello().board)
        local caps = board:caps()
        assert.are.equal(512, caps.max_program_bytes)
        assert.is_false(caps.store_program)
        assert.are.same({ id = 16, version = 1, name = "time.sleep_ms" },
            caps.capabilities[2])
        assert.is_true(board:ping())
        assert.is_true(board:reset())
        local report = board:stop()
        assert.are.equal(3, report.events_dropped)
        assert.are.same({ type = "u32", value = 7 }, report.returns[2])
        board:close()
        board:close()
        assert.are.equal(1, process.closed)
        assert.are.equal("quit", process.written[#process.written])
        assert.are.equal("closed", fake.failure(board.ping, board).kind)
    end)

    it("shows a board's text without its control characters", function()
        -- ESC ] 0 ; ... BEL would retitle a terminal; a newline would forge
        -- a second log line. Returned strings keep every byte.
        local board = open(
            "ok hello board=x%1B%5D0%3Bpwn%07y runtime=r%0Aforged protocol=1 max_frame_payload=256",
            "err ping kind=board code=1024 message=bad%1B%5B2Jthing%C2%9Bx%E2%80%AEy",
            "ok caps board=b%07 runtime=r%C2%9B max_program_bytes=512 max_stack=8 "
                .. "max_handles=4 store_program=false capabilities=1:1:gpio%1B.open",
            "ok ping")
        local hello = board:hello()
        assert.are.equal("x?]0;pwn?y", hello.board)
        assert.are.equal("r?forged", hello.runtime)
        local failure = fake.failure(board.ping, board)
        -- C1 CSI (U+009B) and right-to-left override (U+202E) are bytes
        -- outside printable ASCII too.
        assert.are.equal("bad?[2Jthing??x???y", failure.message)
        local caps = board:caps()
        assert.are.equal("b?", caps.board)
        assert.are.equal("r??", caps.runtime)
        assert.are.equal("gpio?.open", caps.capabilities[1].name)
        assert.is_true(board:ping())
        assert.are.same({ type = "string", value = "a\27b" },
            require("coding_adventures.board_vm_session.protocol").value("string:a%1Bb"))
    end)

    it("raises what the program refused, and carries on", function()
        local board = open(
            "err run kind=board code=512 events=sleep:1 message=invalid%20program",
            "err request kind=line_too_long message=too%20long",
            "ok ping")
        local err = fake.failure(board.run_id, board, 1, 5)
        assert.are.equal("board", err.kind)
        assert.are.equal(512, err.code)
        assert.are.equal("invalid program", err.message)
        assert.are.same({ "sleep:1" }, err.events)
        assert.are.equal("board_vm_session: run: board: invalid program",
            tostring(err))
        assert.are.equal("line_too_long", fake.failure(board.ping, board).kind)
        assert.is_true(board:ping())
    end)

    it("closes the session when the answers stop making sense", function()
        local cases = {
            { "%%% garbage", "bad_response" },
            { "ok stop", "bad_response" },
            { "ok request", "bad_response" },
            { false, "closed" },
        }
        for _, case in ipairs(cases) do
            local board, process = open(case[1], "ok ping")
            assert.are.equal(case[2], fake.failure(board.ping, board).kind)
            assert.are.equal(1, process.closed)
            assert.are.equal("closed", fake.failure(board.ping, board).kind)
            board:close()
            assert.are.equal(1, process.closed)
        end
    end)

    it("treats a half-formed success as a broken session", function()
        local cases = {
            { "ok run program_id=1", function(b) b:run_id(1, 1) end },
            { (fake.RUN:gsub("returns=", "returns=what")),
                function(b) b:run_id(1, 1) end },
            { "ok upload program_id=x", function(b) b:upload_hex("00") end },
            { "ok caps capabilities=zz", function(b) b:caps() end },
            { "ok caps", function(b) b:caps() end },
        }
        for _, case in ipairs(cases) do
            local board, process = open(case[1])
            assert.are.equal("bad_response", fake.failure(case[2], board).kind)
            assert.are.equal(1, process.closed)
        end
    end)

    it("reports a broken pipe on write", function()
        local process = fake.new({ fake.BANNER }, { fail_write = 1 })
        local board = bvm.open{ process = process }
        local err = fake.failure(board.ping, board)
        assert.are.equal("closed", err.kind)
        assert.are.equal("Broken pipe", err.message)
        -- close() on a pipe that is already broken does not raise.
        local second = fake.new({ fake.BANNER }, { fail_write = 1 })
        bvm.open{ process = second }:close()
        assert.are.equal(1, second.closed)
    end)

    it("fails to open when the program says so or says nothing", function()
        for _, case in ipairs({
            { "err session kind=connect message=no%20port", "connect" },
            { false, "closed" },
        }) do
            local process = fake.new({ case[1] })
            local err = fake.failure(bvm.open, { process = process })
            assert.are.equal(case[2], err.kind)
            assert.are.equal(1, process.closed)
        end
    end)

    it("checks arguments before writing anything", function()
        local board, process = open()
        local calls = {
            function() board:pnig() end,
            function() board.ping() end,
            function() board:upload("halt") end,
            function() board:upload({ words = { "halt\nping" } }) end,
            function() board:upload({ words = { "" } }) end,
            function() board:upload({ words = { "halt" } }, 1.5) end,
            function() board:upload_hex("zz") end,
            function() board:upload_hex("") end,
            function() board:run_id(1, "10") end,
            function() board:run({ words = { "halt" } }, { budgit = 1 }) end,
            function() board:run_id(1, 10, "yes") end,
            function() board:run({ words = { "halt" } }, { foreground = 1 }) end,
            function()
                local words = {}
                for index = 1, 2000 do words[index] = "halt" end
                board:upload({ words = words })
            end,
        }
        for index, call in ipairs(calls) do
            assert.are.equal("usage", fake.failure(call).kind, index)
        end
        assert.are.same({}, process.written)
    end)
end)
